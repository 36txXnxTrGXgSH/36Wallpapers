//! Décodage matériel D3D11VA (NVDEC sur NVIDIA, équivalents AMD/Intel).
//!
//! Seul module du crate où `unsafe` est autorisé : ffmpeg-next n'expose pas
//! l'accélération matérielle, il faut passer par les fonctions C d'FFmpeg.

#![allow(unsafe_code)]

use ffmpeg_next as ffmpeg;
use ffmpeg_next::ffi as sys;
use std::ptr;

/// Référence au périphérique matériel FFmpeg, libérée à la destruction.
#[derive(Debug)]
pub(crate) struct HwDevice(*mut sys::AVBufferRef);

// SAFETY: un AVBufferRef de contexte matériel est compté par référence de façon atomique
// par FFmpeg ; il n'est utilisé que par le thread décodeur qui le possède.
unsafe impl Send for HwDevice {}

impl Drop for HwDevice {
    fn drop(&mut self) {
        // SAFETY: pointeur obtenu par av_hwdevice_ctx_create ; av_buffer_unref le remet à NULL.
        unsafe { sys::av_buffer_unref(&raw mut self.0) };
    }
}

/// Branche D3D11VA sur un contexte de décodeur **pas encore ouvert**.
///
/// Renvoie `None` (décodage logiciel) si le GPU ou le pilote ne le permettent pas.
pub(crate) fn attach_d3d11va(ctx: &mut ffmpeg::codec::Context) -> Option<HwDevice> {
    let mut device: *mut sys::AVBufferRef = ptr::null_mut();
    // SAFETY: `device` est un pointeur de sortie valide ; options NULL = périphérique par défaut.
    let ret = unsafe {
        sys::av_hwdevice_ctx_create(
            &raw mut device,
            sys::AVHWDeviceType::AV_HWDEVICE_TYPE_D3D11VA,
            ptr::null(),
            ptr::null_mut(),
            0,
        )
    };
    if ret < 0 || device.is_null() {
        tracing::warn!(erreur = %ffmpeg::Error::from(ret), "D3D11VA indisponible, décodage logiciel");
        return None;
    }
    let device = HwDevice(device);
    // SAFETY: le contexte n'est pas encore ouvert (avcodec_open2 non appelé), seul moment
    // où hw_device_ctx et get_format peuvent être fixés. av_buffer_ref ajoute une référence
    // que le contexte libérera lui-même à sa destruction.
    unsafe {
        let raw = ctx.as_mut_ptr();
        (*raw).hw_device_ctx = sys::av_buffer_ref(device.0);
        (*raw).get_format = Some(choose_format);
    }
    Some(device)
}

/// Rappel FFmpeg : préfère les surfaces D3D11, sinon le premier format logiciel proposé.
unsafe extern "C" fn choose_format(
    _ctx: *mut sys::AVCodecContext,
    formats: *const sys::AVPixelFormat,
) -> sys::AVPixelFormat {
    let mut fallback = sys::AVPixelFormat::AV_PIX_FMT_NONE;
    let mut cursor = formats;
    // SAFETY: FFmpeg fournit une liste terminée par AV_PIX_FMT_NONE, valide pendant l'appel.
    unsafe {
        while *cursor != sys::AVPixelFormat::AV_PIX_FMT_NONE {
            let format = *cursor;
            if format == sys::AVPixelFormat::AV_PIX_FMT_D3D11 {
                return format;
            }
            let desc = sys::av_pix_fmt_desc_get(format);
            let is_hw = !desc.is_null()
                && ((*desc).flags & u64::from(sys::AV_PIX_FMT_FLAG_HWACCEL as u32)) != 0;
            if !is_hw && fallback == sys::AVPixelFormat::AV_PIX_FMT_NONE {
                fallback = format;
            }
            cursor = cursor.add(1);
        }
    }
    fallback
}

/// Vrai si l'image est en mémoire GPU (à rapatrier avec [`download`]).
pub(crate) fn is_hw_frame(frame: &ffmpeg::frame::Video) -> bool {
    // SAFETY: lecture d'un champ entier d'une AVFrame valide.
    let format = unsafe { (*frame.as_ptr()).format };
    format == sys::AVPixelFormat::AV_PIX_FMT_D3D11 as i32
}

/// Copie une image GPU vers la mémoire système (NV12 ou P010 selon la source).
pub(crate) fn download(
    src: &ffmpeg::frame::Video,
    dst: &mut ffmpeg::frame::Video,
) -> Result<(), ffmpeg::Error> {
    // SAFETY: `dst` est réinitialisé (unref) puis rempli par FFmpeg, qui alloue ses tampons ;
    // `src` est une image matérielle valide renvoyée par le décodeur.
    let ret = unsafe {
        sys::av_frame_unref(dst.as_mut_ptr());
        let ret = sys::av_hwframe_transfer_data(dst.as_mut_ptr(), src.as_ptr(), 0);
        if ret >= 0 {
            // Conserve l'horodatage, que le transfert ne recopie pas.
            (*dst.as_mut_ptr()).pts = (*src.as_ptr()).pts;
            (*dst.as_mut_ptr()).best_effort_timestamp = (*src.as_ptr()).best_effort_timestamp;
        }
        ret
    };
    if ret < 0 {
        Err(ffmpeg::Error::from(ret))
    } else {
        Ok(())
    }
}
