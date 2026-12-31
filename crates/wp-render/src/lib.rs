//! Rendu GPU des fonds d'écran.
//!
//! - [`GpuContext`] : instance, adaptateur, device et file wgpu, partagés entre tous les
//!   écrans (une seule allocation de device → VRAM minimale, important car la carte
//!   est partagée avec d'autres services).
//! - [`VideoRenderer`] : affiche des images NV12 (conversion YUV → RVB et recadrage sur
//!   le GPU).
//! - [`scene`] : scènes de l'onglet Créer, à l'écran ou en mémoire.
//! - [`GradientRenderer`] : dégradé animé, affiché quand aucune vidéo n'est choisie.

mod gradient;
pub mod scene;
mod shared;
mod surface;
mod video;

pub use gradient::GradientRenderer;
pub use video::VideoRenderer;

use std::sync::Arc;

/// Erreurs du rendu.
#[derive(Debug, thiserror::Error)]
pub enum RenderError {
    #[error("aucun adaptateur GPU compatible : {0}")]
    NoAdapter(#[from] wgpu::RequestAdapterError),
    #[error("création du device GPU impossible : {0}")]
    Device(#[from] wgpu::RequestDeviceError),
    #[error("création de la surface impossible : {0}")]
    CreateSurface(#[from] wgpu::CreateSurfaceError),
    #[error("la surface n'est pas compatible avec l'adaptateur choisi")]
    SurfaceUnsupported,
    #[error("scène : {0}")]
    Scene(String),
    #[error("surface perdue définitivement : {0}")]
    SurfaceFatal(wgpu::SurfaceError),
}

/// Backend graphique demandé.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Backend {
    /// DirectX 12 (par défaut sous Windows).
    #[default]
    Dx12,
    /// Vulkan, en repli si DX12 pose problème sur la fenêtre du bureau.
    Vulkan,
}

impl Backend {
    fn to_wgpu(self) -> wgpu::Backends {
        match self {
            Self::Dx12 => wgpu::Backends::DX12,
            Self::Vulkan => wgpu::Backends::VULKAN,
        }
    }
}

/// Contexte GPU partagé par tous les rendus.
#[derive(Debug)]
pub struct GpuContext {
    pub(crate) instance: wgpu::Instance,
    pub(crate) adapter: wgpu::Adapter,
    pub(crate) device: wgpu::Device,
    pub(crate) queue: wgpu::Queue,
    pub(crate) zero_copy: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl GpuContext {
    /// Initialise le GPU haute performance avec le backend demandé.
    pub fn new(backend: Backend) -> Result<Arc<Self>, RenderError> {
        Self::open(backend, false)
    }

    /// Contexte calculé par le processeur (WARP) : essais sur un PC sans carte graphique.
    pub fn software() -> Result<Arc<Self>, RenderError> {
        Self::open(Backend::Dx12, true)
    }

    fn open(backend: Backend, software: bool) -> Result<Arc<Self>, RenderError> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: backend.to_wgpu(),
            ..Default::default()
        });
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            force_fallback_adapter: software,
            compatible_surface: None,
        }))?;
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
                label: Some("36Wallpapers"),
                // NV12 : affichage zéro copie des images du décodeur, si le GPU le permet.
                // Mesure du temps de calcul : qualité automatique des scènes.
                required_features: adapter.features()
                    & (wgpu::Features::TEXTURE_FORMAT_NV12 | wgpu::Features::TIMESTAMP_QUERY),
                required_limits: wgpu::Limits::default(),
                // Fond d'écran : on privilégie une faible empreinte mémoire à la vitesse d'allocation.
                memory_hints: wgpu::MemoryHints::MemoryUsage,
                trace: wgpu::Trace::Off,
            }))?;
        device.on_uncaptured_error(Box::new(|err| {
            tracing::error!(%err, "erreur GPU non capturée");
        }));
        let mut context = Self {
            instance,
            adapter,
            device,
            queue,
            zero_copy: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        };
        let supported = context.zero_copy_supported();
        context.zero_copy = Arc::new(std::sync::atomic::AtomicBool::new(supported));
        tracing::info!(zero_copie = supported, "GPU prêt");
        Ok(Arc::new(context))
    }

    /// Vrai si les images du décodeur peuvent être affichées sans copie (DX12 + NV12).
    pub fn zero_copy_supported(&self) -> bool {
        self.adapter.get_info().backend == wgpu::Backend::Dx12
            && self
                .device
                .features()
                .contains(wgpu::Features::TEXTURE_FORMAT_NV12)
    }

    /// Drapeau partagé avec les décodeurs : vrai tant que le zéro copie fonctionne.
    /// Un rendu qui n'arrive pas à importer une texture le remet à faux (repli par la RAM).
    pub fn zero_copy_flag(&self) -> std::sync::Arc<std::sync::atomic::AtomicBool> {
        std::sync::Arc::clone(&self.zero_copy)
    }

    /// Description lisible de l'adaptateur (nom, backend, pilote).
    pub fn describe(&self) -> String {
        let info = self.adapter.get_info();
        format!(
            "{} ({:?}, pilote {} {})",
            info.name, info.backend, info.driver, info.driver_info
        )
    }
}

#[cfg(test)]
mod shader_tests {
    /// Les shaders sont compilés par le GPU au démarrage : on les valide dès les tests.
    fn validate(source: &str) {
        let module = naga::front::wgsl::parse_str(source)
            .unwrap_or_else(|e| panic!("{}", e.emit_to_string(source)));
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        )
        .validate(&module)
        .unwrap_or_else(|e| panic!("{e:?}"));
    }

    #[test]
    fn shaders_are_valid_wgsl() {
        validate(include_str!("video.wgsl"));
        validate(include_str!("gradient.wgsl"));
        validate(include_str!("blit.wgsl"));
    }
}
