//! Images vidéo décodées et leur partage entre le décodeur et les rendus.
//!
//! Le format NV12 (luminance pleine résolution + chrominance entrelacée à demi
//! résolution) est celui que produisent les décodeurs matériels : la conversion en RVB
//! est faite par le GPU dans le shader de rendu, pas par le CPU.
//!
//! Ces types sont ici (et non dans `wp-codec`) pour que le rendu n'ait pas à lier FFmpeg.

use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// Matrice de conversion YUV → RVB.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorMatrix {
    /// SD (DVD, anciennes vidéos).
    Bt601,
    /// HD — le cas de loin le plus courant.
    Bt709,
    /// UHD.
    Bt2020,
}

impl ColorMatrix {
    /// Coefficients (Y, Cb, Cr) → (R, G, B), une ligne par composante de sortie.
    pub fn coefficients(self) -> [[f32; 3]; 3] {
        // Kr, Kb des normes ; les autres termes s'en déduisent.
        let (kr, kb) = match self {
            Self::Bt601 => (0.299, 0.114),
            Self::Bt709 => (0.2126, 0.0722),
            Self::Bt2020 => (0.2627, 0.0593),
        };
        let kg = 1.0 - kr - kb;
        let r_cr = 2.0 * (1.0 - kr);
        let b_cb = 2.0 * (1.0 - kb);
        let g_cb = -b_cb * kb / kg;
        let g_cr = -r_cr * kr / kg;
        [[1.0, 0.0, r_cr], [1.0, g_cb, g_cr], [1.0, b_cb, 0.0]]
    }
}

/// Informations colorimétriques d'une image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColorInfo {
    pub matrix: ColorMatrix,
    /// Plage complète 0-255 (sinon plage « TV » 16-235, la norme en vidéo).
    pub full_range: bool,
    /// Courbe PQ (HDR10) : à ramener en SDR à l'affichage ([`pq_to_sdr`]).
    pub pq: bool,
}

/// Convertit une couleur HDR10 (R'G'B' BT.2020 encodés PQ, 0..1) en couleur SDR BT.709
/// encodée gamma 2,2 (0..1) : PQ → nits, BT.2020 → BT.709, blanc SDR à 203 nits et
/// compression douce des hautes lumières. Identique au shader `video.wgsl`.
pub fn pq_to_sdr(c: [f32; 3]) -> [f32; 3] {
    const M1: f32 = 0.159_301_76;
    const M2: f32 = 78.843_75;
    const C1: f32 = 0.835_937_5;
    const C2: f32 = 18.851_563;
    const C3: f32 = 18.687_5;
    let nits = c.map(|v| {
        let p = v.max(0.0).powf(1.0 / M2);
        ((p - C1).max(0.0) / (C2 - C3 * p)).powf(1.0 / M1) * 10_000.0
    });
    let m = [
        [1.6605, -0.5876, -0.0728],
        [-0.1246, 1.1329, -0.0083],
        [-0.0182, -0.1006, 1.1187],
    ];
    [0, 1, 2].map(|i| {
        let x = (m[i][0] * nits[0] + m[i][1] * nits[1] + m[i][2] * nits[2]).max(0.0) / 203.0;
        // Linéaire jusqu'à 75 % du blanc, puis approche douce de 1.
        let k = 0.75;
        let t = if x <= k {
            x
        } else {
            k + (1.0 - k) * (1.0 - (-(x - k) / (1.0 - k)).exp())
        };
        t.clamp(0.0, 1.0).powf(1.0 / 2.2)
    })
}

impl ColorInfo {
    /// (décalage Y, échelle Y, échelle chroma) pour ramener les valeurs normalisées
    /// à Y ∈ [0, 1] et Cb, Cr ∈ [-0.5, 0.5].
    pub fn range_params(self) -> [f32; 3] {
        if self.full_range {
            [0.0, 1.0, 1.0]
        } else {
            [16.0 / 255.0, 255.0 / 219.0, 255.0 / 224.0]
        }
    }
}

/// Image restée dans la carte graphique (affichage « zéro copie ») : texture NV12
/// partagée entre le décodeur (D3D11) et le rendu (D3D12) par un handle NT.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GpuFrame {
    /// Handle NT de la texture partagée (valeur brute), détenu par le décodeur.
    pub handle: usize,
    /// Identifiant unique de la texture (le handle seul peut être réutilisé par Windows).
    pub key: u64,
    /// Taille de la texture (paire).
    pub width: u32,
    pub height: u32,
}

/// Image décodée en NV12, en mémoire système — ou dans la carte graphique (`gpu`).
#[derive(Debug, Clone)]
pub struct VideoFrame {
    pub width: u32,
    pub height: u32,
    /// Plan Y : `y_stride * height` octets.
    pub y: Vec<u8>,
    pub y_stride: usize,
    /// Plan UV entrelacé : `uv_stride * ceil(height/2)` octets.
    pub uv: Vec<u8>,
    pub uv_stride: usize,
    pub color: ColorInfo,
    /// Fondu de boucle : part (0 à 1) de l'image de boucle ([`FrameSlot::loop_frame`]) à
    /// mélanger à celle-ci. 0 hors des dernières secondes d'une boucle avec fondu.
    pub fade: f32,
    /// Image restée dans la carte graphique : `y` et `uv` sont alors vides.
    pub gpu: Option<GpuFrame>,
}

impl VideoFrame {
    /// Image vide, à remplir (tampon recyclable).
    pub fn empty() -> Self {
        Self {
            width: 0,
            height: 0,
            y: Vec::new(),
            y_stride: 0,
            uv: Vec::new(),
            uv_stride: 0,
            color: ColorInfo {
                matrix: ColorMatrix::Bt709,
                full_range: false,
                pq: false,
            },
            fade: 0.0,
            gpu: None,
        }
    }

    /// Taille du plan de chrominance (demi-résolution arrondie au supérieur).
    pub fn chroma_size(&self) -> (u32, u32) {
        (self.width.div_ceil(2), self.height.div_ceil(2))
    }

    /// Vérifie que les tampons couvrent bien les dimensions annoncées.
    pub fn is_consistent(&self) -> bool {
        if let Some(gpu) = self.gpu {
            return self.width > 0
                && self.height > 0
                && gpu.width >= self.width
                && gpu.height >= self.height;
        }
        let (cw, ch) = self.chroma_size();
        let (w, h, cw, ch) = (
            self.width as usize,
            self.height as usize,
            cw as usize,
            ch as usize,
        );
        w > 0
            && h > 0
            && self.y_stride >= w
            && self.uv_stride >= cw * 2
            && self.y.len() >= self.y_stride * (h - 1) + w
            && self.uv.len() >= self.uv_stride * (ch - 1) + cw * 2
    }
}

/// Dernière image publiée, partagée entre le décodeur et les rendus.
///
/// Sémantique « dernière valeur » : un rendu lent saute des images au lieu d'accumuler
/// du retard ou de la mémoire.
#[derive(Debug, Default)]
pub struct FrameSlot {
    state: Mutex<SlotState>,
    changed: Condvar,
}

#[derive(Debug, Default)]
struct SlotState {
    frame: Option<Arc<VideoFrame>>,
    seq: u64,
    closed: bool,
    /// Première image de la boucle, vers laquelle la fin se fond.
    loop_frame: Option<Arc<VideoFrame>>,
}

/// Résultat d'une attente sur le slot.
#[derive(Debug)]
pub enum SlotWait {
    /// Nouvelle image, avec son numéro de séquence.
    Frame(Arc<VideoFrame>, u64),
    /// Rien de nouveau avant l'expiration du délai.
    Timeout,
    /// Le décodeur est arrêté.
    Closed,
}

impl FrameSlot {
    /// Publie une image et réveille les rendus.
    pub fn publish(&self, frame: Arc<VideoFrame>) {
        let mut state = self.lock();
        state.frame = Some(frame);
        state.seq += 1;
        drop(state);
        self.changed.notify_all();
    }

    /// Définit (ou retire) l'image de début de boucle utilisée par le fondu.
    pub fn set_loop_frame(&self, frame: Option<Arc<VideoFrame>>) {
        self.lock().loop_frame = frame;
    }

    /// Image de début de boucle, s'il y a un fondu.
    pub fn loop_frame(&self) -> Option<Arc<VideoFrame>> {
        self.lock().loop_frame.clone()
    }

    /// Signale l'arrêt du décodeur.
    pub fn close(&self) {
        self.lock().closed = true;
        self.changed.notify_all();
    }

    /// Attend une image plus récente que `last_seq`, au plus `timeout`.
    pub fn wait_newer(&self, last_seq: u64, timeout: Duration) -> SlotWait {
        let state = self.lock();
        let (state, _) = self
            .changed
            .wait_timeout_while(state, timeout, |s| s.seq <= last_seq && !s.closed)
            .unwrap_or_else(PoisonError::into_inner);
        match &state.frame {
            Some(frame) if state.seq > last_seq => SlotWait::Frame(Arc::clone(frame), state.seq),
            _ if state.closed => SlotWait::Closed,
            _ => SlotWait::Timeout,
        }
    }

    fn lock(&self) -> MutexGuard<'_, SlotState> {
        // Un panic du décodeur ne doit pas bloquer les rendus : on récupère l'état.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame() -> Arc<VideoFrame> {
        Arc::new(VideoFrame {
            width: 2,
            height: 2,
            y: vec![0; 4],
            y_stride: 2,
            uv: vec![0; 2],
            uv_stride: 2,
            color: ColorInfo {
                matrix: ColorMatrix::Bt709,
                full_range: false,
                pq: false,
            },
            fade: 0.0,
            gpu: None,
        })
    }

    #[test]
    fn slot_timeout_then_frame_then_closed() {
        let slot = FrameSlot::default();
        assert!(matches!(
            slot.wait_newer(0, Duration::from_millis(5)),
            SlotWait::Timeout
        ));
        slot.publish(frame());
        let SlotWait::Frame(_, seq) = slot.wait_newer(0, Duration::ZERO) else {
            panic!("image attendue");
        };
        assert_eq!(seq, 1);
        assert!(matches!(
            slot.wait_newer(seq, Duration::from_millis(5)),
            SlotWait::Timeout
        ));
        slot.close();
        assert!(matches!(
            slot.wait_newer(seq, Duration::ZERO),
            SlotWait::Closed
        ));
    }

    #[test]
    fn slot_wakes_waiter_from_other_thread() {
        let slot = Arc::new(FrameSlot::default());
        let waiter = {
            let slot = Arc::clone(&slot);
            std::thread::spawn(move || slot.wait_newer(0, Duration::from_secs(5)))
        };
        std::thread::sleep(Duration::from_millis(20));
        slot.publish(frame());
        assert!(matches!(waiter.join().unwrap(), SlotWait::Frame(_, 1)));
    }

    #[test]
    fn bt709_matches_reference_values() {
        let m = ColorMatrix::Bt709.coefficients();
        let close = |a: f32, b: f32| (a - b).abs() < 1e-3;
        assert!(close(m[0][2], 1.5748));
        assert!(close(m[1][1], -0.1873));
        assert!(close(m[1][2], -0.4681));
        assert!(close(m[2][1], 1.8556));
    }

    #[test]
    fn grey_stays_grey() {
        // Cb = Cr = 0 → R = G = B = Y, pour toutes les matrices.
        for matrix in [ColorMatrix::Bt601, ColorMatrix::Bt709, ColorMatrix::Bt2020] {
            for row in matrix.coefficients() {
                assert!((row[0] - 1.0).abs() < f32::EPSILON);
            }
        }
    }

    #[test]
    fn consistency_checks_buffers() {
        let mut f = (*frame()).clone();
        assert!(f.is_consistent());
        f.uv.clear();
        assert!(!f.is_consistent());
        let odd = VideoFrame {
            width: 3,
            height: 3,
            y: vec![0; 9],
            y_stride: 3,
            uv: vec![0; 8],
            uv_stride: 4,
            ..VideoFrame::empty()
        };
        assert_eq!(odd.chroma_size(), (2, 2));
        assert!(odd.is_consistent());
    }

    #[test]
    fn pq_tone_mapping() {
        // Noir reste noir ; le blanc SDR (203 nits, PQ ≈ 0,58) devient presque blanc ;
        // 1 000 nits ne dépasse pas 1.
        assert!(pq_to_sdr([0.0; 3]).iter().all(|v| *v < 1e-3));
        let white = pq_to_sdr([0.58; 3]);
        assert!(white.iter().all(|v| *v > 0.85 && *v <= 1.0), "{white:?}");
        let bright = pq_to_sdr([0.75; 3]);
        assert!(bright.iter().all(|v| *v <= 1.0 && *v >= white[0]));
    }
}
