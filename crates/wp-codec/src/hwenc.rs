//! Images GPU pour l'encodeur matériel : la texture capturée est copiée **dans la carte
//! graphique** vers une texture qu'FFmpeg/NVENC sait encoder, sans passer par la RAM.
//!
//! Module `unsafe` : FFmpeg n'expose les contextes D3D11 qu'en C.

#![allow(unsafe_code)]

use std::ffi::c_void;

use ffmpeg_next as ffmpeg;
use ffmpeg_next::ffi as sys;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_RENDER_TARGET, D3D11_BOX, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
};
use windows::core::Interface;

use crate::CodecError;

/// Contexte de textures D3D11 (BGRA) partagé entre la capture et l'encodeur.
#[derive(Debug)]
pub struct HwFrames {
    device_ref: *mut sys::AVBufferRef,
    frames_ref: *mut sys::AVBufferRef,
    context: ID3D11DeviceContext,
    width: u32,
    height: u32,
    hdr: bool,
}

// SAFETY: les AVBufferRef sont comptés atomiquement par FFmpeg et l'allocation de
// textures du pool est protégée par un verrou interne ; le contexte D3D11 a été rendu
// sûr en multithread (`SetMultithreadProtected`) par son créateur.
unsafe impl Send for HwFrames {}
// SAFETY: voir ci-dessus ; `upload` ne modifie aucun état Rust partagé.
unsafe impl Sync for HwFrames {}

impl HwFrames {
    /// Crée un pool de textures BGRA `width`×`height` sur `device`.
    ///
    /// `device` doit avoir été rendu sûr en multithread (voir `wp_ffi::capture::D3dDevice`).
    pub fn new(device: &ID3D11Device, width: u32, height: u32) -> Result<Self, CodecError> {
        Self::with_format(device, width, height, false)
    }

    /// Comme [`Self::new`] ; `hdr` : images P010 (YUV 4:2:0 10 bits, HDR10) remplies par
    /// le convertisseur de `wp_ffi::hdr` au lieu de copies BGRA.
    pub fn with_format(
        device: &ID3D11Device,
        width: u32,
        height: u32,
        hdr: bool,
    ) -> Result<Self, CodecError> {
        // SAFETY: séquence documentée d'FFmpeg pour fournir son propre périphérique D3D11 :
        // allocation, renseignement de `device` (FFmpeg en prend une référence, libérée à la
        // destruction du contexte), puis initialisation. Tous les pointeurs sont vérifiés.
        unsafe {
            let mut device_ref =
                sys::av_hwdevice_ctx_alloc(sys::AVHWDeviceType::AV_HWDEVICE_TYPE_D3D11VA);
            if device_ref.is_null() {
                return Err(CodecError::Hardware("av_hwdevice_ctx_alloc"));
            }
            let device_ctx = (*device_ref).data.cast::<sys::AVHWDeviceContext>();
            let d3d_ctx = (*device_ctx).hwctx.cast::<sys::AVD3D11VADeviceContext>();
            (*d3d_ctx).device = device.clone().into_raw().cast();
            if sys::av_hwdevice_ctx_init(device_ref) < 0 {
                sys::av_buffer_unref(&raw mut device_ref);
                return Err(CodecError::Hardware("av_hwdevice_ctx_init"));
            }

            let mut frames_ref = sys::av_hwframe_ctx_alloc(device_ref);
            if frames_ref.is_null() {
                sys::av_buffer_unref(&raw mut device_ref);
                return Err(CodecError::Hardware("av_hwframe_ctx_alloc"));
            }
            let frames_ctx = (*frames_ref).data.cast::<sys::AVHWFramesContext>();
            (*frames_ctx).format = sys::AVPixelFormat::AV_PIX_FMT_D3D11;
            (*frames_ctx).sw_format = if hdr {
                sys::AVPixelFormat::AV_PIX_FMT_P010LE
            } else {
                sys::AVPixelFormat::AV_PIX_FMT_BGRA
            };
            (*frames_ctx).width = i32::try_from(width).unwrap_or(i32::MAX);
            (*frames_ctx).height = i32::try_from(height).unwrap_or(i32::MAX);
            // 0 = textures allouées à la demande puis recyclées (pas de tableau fixe).
            (*frames_ctx).initial_pool_size = 0;
            let d3d_frames = (*frames_ctx).hwctx.cast::<sys::AVD3D11VAFramesContext>();
            (*d3d_frames).BindFlags = D3D11_BIND_RENDER_TARGET.0 as u32;
            if sys::av_hwframe_ctx_init(frames_ref) < 0 {
                sys::av_buffer_unref(&raw mut frames_ref);
                sys::av_buffer_unref(&raw mut device_ref);
                return Err(CodecError::Hardware("av_hwframe_ctx_init"));
            }

            let context = device
                .GetImmediateContext()
                .map_err(|_| CodecError::Hardware("GetImmediateContext"))?;
            Ok(Self {
                device_ref,
                frames_ref,
                context,
                width,
                height,
                hdr,
            })
        }
    }

    /// Images P010 HDR10.
    pub fn is_hdr(&self) -> bool {
        self.hdr
    }

    /// Prend une image vide du pool et sa texture de destination (indice de tranche) :
    /// à remplir par le convertisseur HDR avant de l'envoyer à l'encodeur.
    pub fn alloc(&self) -> Result<(ffmpeg::frame::Video, ID3D11Texture2D, u32), CodecError> {
        let mut frame = ffmpeg::frame::Video::empty();
        // SAFETY: même séquence que `upload` ; la texture est clonée (AddRef) pour être
        // rendue à l'appelant, l'image en garde sa propre référence.
        unsafe {
            if sys::av_hwframe_get_buffer(self.frames_ref, frame.as_mut_ptr(), 0) < 0 {
                return Err(CodecError::Hardware("av_hwframe_get_buffer"));
            }
            let raw = (*frame.as_ptr()).data[0].cast::<c_void>();
            let index = u32::try_from((*frame.as_ptr()).data[1] as usize).unwrap_or(0);
            let target = ID3D11Texture2D::from_raw_borrowed(&raw)
                .cloned()
                .ok_or(CodecError::Hardware("texture de destination absente"))?;
            Ok((frame, target, index))
        }
    }

    /// Taille des images encodées.
    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Copie `source` (texture BGRA du même périphérique) dans une image du pool.
    /// La copie part du point `origin` de la source (capture d'une zone : coin de la zone
    /// dans l'écran ; sinon `(0, 0)`). Si la source est plus grande (fenêtre agrandie),
    /// elle est rognée ; plus petite, le reste de l'image garde son contenu précédent.
    pub fn upload(
        &self,
        source: &ID3D11Texture2D,
        source_size: (u32, u32),
        origin: (u32, u32),
    ) -> Result<ffmpeg::frame::Video, CodecError> {
        let mut frame = ffmpeg::frame::Video::empty();
        // SAFETY: `frame` est une AVFrame vide valide ; FFmpeg y place une texture du pool
        // (data[0] = ID3D11Texture2D*, data[1] = indice dans le tableau, 0 ici).
        // `from_raw_borrowed` ne prend pas de référence : la texture reste détenue par
        // `frame`, qui vit au-delà de la copie.
        unsafe {
            if sys::av_hwframe_get_buffer(self.frames_ref, frame.as_mut_ptr(), 0) < 0 {
                return Err(CodecError::Hardware("av_hwframe_get_buffer"));
            }
            let raw = (*frame.as_ptr()).data[0].cast::<c_void>();
            let index = u32::try_from((*frame.as_ptr()).data[1] as usize).unwrap_or(0);
            let Some(target) = ID3D11Texture2D::from_raw_borrowed(&raw) else {
                return Err(CodecError::Hardware("texture de destination absente"));
            };
            let region = D3D11_BOX {
                left: origin.0.min(source_size.0),
                top: origin.1.min(source_size.1),
                front: 0,
                right: origin.0.saturating_add(self.width).min(source_size.0),
                bottom: origin.1.saturating_add(self.height).min(source_size.1),
                back: 1,
            };
            if region.right <= region.left || region.bottom <= region.top {
                return Err(CodecError::Hardware("zone hors de la source"));
            }
            self.context.CopySubresourceRegion(
                target,
                index,
                0,
                0,
                0,
                source,
                0,
                Some(&raw const region),
            );
        }
        Ok(frame)
    }
}

impl Drop for HwFrames {
    fn drop(&mut self) {
        // SAFETY: références obtenues dans `new`, libérées une seule fois (remises à NULL).
        unsafe {
            sys::av_buffer_unref(&raw mut self.frames_ref);
            sys::av_buffer_unref(&raw mut self.device_ref);
        }
    }
}

/// Marque un encodeur (non ouvert) comme HDR10 : primaires BT.2020, courbe PQ (SMPTE
/// ST 2084), matrice BT.2020 non constante, plage limitée. Les lecteurs l'affichent alors
/// en HDR.
pub(crate) fn mark_hdr10(enc: &mut ffmpeg::encoder::video::Video) {
    // SAFETY: champs entiers du contexte, écrits avant ouverture.
    unsafe {
        let raw = enc.as_mut_ptr();
        (*raw).color_primaries = sys::AVColorPrimaries::AVCOL_PRI_BT2020;
        (*raw).color_trc = sys::AVColorTransferCharacteristic::AVCOL_TRC_SMPTE2084;
        (*raw).colorspace = sys::AVColorSpace::AVCOL_SPC_BT2020_NCL;
        (*raw).color_range = sys::AVColorRange::AVCOL_RANGE_MPEG;
    }
}

/// Configure un contexte d'encodeur (non ouvert) pour recevoir les images de `frames`.
pub(crate) fn attach_frames(
    ctx: &mut ffmpeg::codec::Context,
    frames: &HwFrames,
) -> Result<(), CodecError> {
    // SAFETY: contexte pas encore ouvert ; av_buffer_ref ajoute une référence que le
    // contexte libérera lui-même.
    unsafe {
        let raw = ctx.as_mut_ptr();
        (*raw).pix_fmt = sys::AVPixelFormat::AV_PIX_FMT_D3D11;
        (*raw).hw_frames_ctx = sys::av_buffer_ref(frames.frames_ref);
        if (*raw).hw_frames_ctx.is_null() {
            return Err(CodecError::Hardware("av_buffer_ref"));
        }
    }
    Ok(())
}
