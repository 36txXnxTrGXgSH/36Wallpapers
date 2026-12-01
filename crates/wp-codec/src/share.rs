//! Affichage « zéro copie » : les images décodées par D3D11VA restent dans la carte
//! graphique. Chaque image est copiée (copie GPU → GPU, quelques dixièmes de ms) dans
//! une texture NV12 **partagée** d'une petite réserve tournante ; le rendu (D3D12, wgpu)
//! l'ouvre par son handle NT. Plus de transfert GPU → RAM → GPU.
//!
//! Synchronisation : la copie est attendue (requête « événement » D3D11) avant de
//! publier l'image ; la réserve compte assez de textures pour qu'une texture ne soit
//! réécrite qu'après plusieurs images, quand plus aucun rendu ne la lit.
//!
//! Module `unsafe` : FFmpeg n'expose son périphérique D3D11 qu'en C.

#![allow(unsafe_code)]

use std::sync::atomic::{AtomicU64, Ordering};

use ffmpeg_next as ffmpeg;
use ffmpeg_next::ffi as sys;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_SHADER_RESOURCE, D3D11_BOX, D3D11_QUERY_DESC, D3D11_QUERY_EVENT,
    D3D11_RESOURCE_MISC_SHARED, D3D11_RESOURCE_MISC_SHARED_NTHANDLE, D3D11_TEXTURE2D_DESC,
    D3D11_USAGE_DEFAULT, ID3D11Device, ID3D11DeviceContext, ID3D11Query, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_NV12, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{
    DXGI_SHARED_RESOURCE_READ, DXGI_SHARED_RESOURCE_WRITE, IDXGIResource1,
};
use windows::core::{BOOL, Interface, PCWSTR};
use wp_core::frame::GpuFrame;

use crate::CodecError;

/// Textures de la réserve : une image est réécrite au plus tôt 8 images plus tard.
const RING: usize = 8;

/// Compteur global : clés uniques des textures (un handle peut être réutilisé).
static NEXT_KEY: AtomicU64 = AtomicU64::new(1);

struct Shared {
    texture: ID3D11Texture2D,
    handle: HANDLE,
    key: u64,
}

/// Réserve tournante de textures NV12 partagées, sur le périphérique du décodeur.
pub(crate) struct ShareRing {
    context: ID3D11DeviceContext,
    query: ID3D11Query,
    textures: Vec<Shared>,
    size: (u32, u32),
    next: usize,
}

// SAFETY: la réserve n'est utilisée que par le thread décodeur qui la possède ; les
// interfaces D3D11 sont libres de threads (le périphérique d'FFmpeg est protégé en
// multithread).
unsafe impl Send for ShareRing {}

impl std::fmt::Debug for ShareRing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ShareRing")
            .field("size", &self.size)
            .finish_non_exhaustive()
    }
}

impl Drop for ShareRing {
    fn drop(&mut self) {
        for t in &self.textures {
            // SAFETY: handle NT créé par CreateSharedHandle, fermé une seule fois.
            let _ = unsafe { CloseHandle(t.handle) };
        }
    }
}

/// L'image matérielle est-elle en NV12 (8 bits) ? Le 10 bits (P010, HDR) passe par la RAM.
pub(crate) fn is_nv12(frame: &ffmpeg::frame::Video) -> bool {
    // SAFETY: lecture de champs d'une image valide et de son contexte d'images.
    unsafe {
        let frames_ref = (*frame.as_ptr()).hw_frames_ctx;
        !frames_ref.is_null()
            && (*(*frames_ref).data.cast::<sys::AVHWFramesContext>()).sw_format
                == sys::AVPixelFormat::AV_PIX_FMT_NV12
    }
}

/// Périphérique D3D11 d'une image matérielle FFmpeg.
///
/// # Safety
/// `frame` doit être une image D3D11 valide (format `AV_PIX_FMT_D3D11`).
unsafe fn frame_device(frame: &ffmpeg::frame::Video) -> Option<ID3D11Device> {
    // SAFETY: chaîne de pointeurs documentée d'FFmpeg pour une image D3D11 ; chaque
    // maillon est vérifié non nul. Le périphérique est emprunté puis cloné (AddRef).
    unsafe {
        let frames_ref = (*frame.as_ptr()).hw_frames_ctx;
        if frames_ref.is_null() {
            return None;
        }
        let frames = (*frames_ref).data.cast::<sys::AVHWFramesContext>();
        let device_ctx = (*frames).device_ctx;
        if device_ctx.is_null() {
            return None;
        }
        let d3d = (*device_ctx).hwctx.cast::<sys::AVD3D11VADeviceContext>();
        let raw = (*d3d).device.cast::<std::ffi::c_void>();
        ID3D11Device::from_raw_borrowed(&raw).cloned()
    }
}

impl ShareRing {
    /// Crée la réserve pour des images `width`×`height` sur le périphérique de `frame`.
    pub(crate) fn new(frame: &ffmpeg::frame::Video) -> Result<Self, CodecError> {
        let fail = |what: &'static str| move |_| CodecError::Hardware(what);
        // Tailles paires (exigence du NV12).
        let (w, h) = (frame.width() & !1, frame.height() & !1);
        // SAFETY: `frame` vient du décodeur D3D11VA (vérifié par l'appelant) ; création de
        // ressources D3D11 standard sur ce périphérique, structures entièrement remplies.
        unsafe {
            let device = frame_device(frame).ok_or(CodecError::Hardware("périphérique D3D11"))?;
            let context = device
                .GetImmediateContext()
                .map_err(fail("GetImmediateContext"))?;
            let mut query = None;
            device
                .CreateQuery(
                    &D3D11_QUERY_DESC {
                        Query: D3D11_QUERY_EVENT,
                        MiscFlags: 0,
                    },
                    Some(&raw mut query),
                )
                .map_err(fail("CreateQuery"))?;
            let query = query.ok_or(CodecError::Hardware("CreateQuery"))?;
            let desc = D3D11_TEXTURE2D_DESC {
                Width: w,
                Height: h,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_NV12,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                CPUAccessFlags: 0,
                MiscFlags: (D3D11_RESOURCE_MISC_SHARED_NTHANDLE.0 | D3D11_RESOURCE_MISC_SHARED.0)
                    as u32,
            };
            let mut textures = Vec::with_capacity(RING);
            for _ in 0..RING {
                let mut texture = None;
                device
                    .CreateTexture2D(&raw const desc, None, Some(&raw mut texture))
                    .map_err(fail("CreateTexture2D (partagée)"))?;
                let texture: ID3D11Texture2D =
                    texture.ok_or(CodecError::Hardware("CreateTexture2D"))?;
                let resource: IDXGIResource1 = texture.cast().map_err(fail("IDXGIResource1"))?;
                let handle = resource
                    .CreateSharedHandle(
                        None,
                        DXGI_SHARED_RESOURCE_READ.0 | DXGI_SHARED_RESOURCE_WRITE.0,
                        PCWSTR::null(),
                    )
                    .map_err(fail("CreateSharedHandle"))?;
                textures.push(Shared {
                    texture,
                    handle,
                    key: NEXT_KEY.fetch_add(1, Ordering::Relaxed),
                });
            }
            Ok(Self {
                context,
                query,
                textures,
                size: (w, h),
                next: 0,
            })
        }
    }

    /// Taille des images acceptées.
    pub(crate) fn size(&self) -> (u32, u32) {
        self.size
    }

    /// Copie l'image matérielle `frame` dans la texture suivante de la réserve, attend la
    /// fin de la copie et renvoie la texture à afficher.
    pub(crate) fn copy(&mut self, frame: &ffmpeg::frame::Video) -> Result<GpuFrame, CodecError> {
        let slot = &self.textures[self.next];
        self.next = (self.next + 1) % self.textures.len();
        let (w, h) = self.size;
        // SAFETY: pour une image D3D11, data[0] est l'ID3D11Texture2D (tableau de textures
        // du décodeur) et data[1] l'indice de la tranche ; la texture est empruntée le temps
        // de la copie. Le contexte immédiat n'est utilisé que par ce thread (décodeur).
        unsafe {
            let raw = (*frame.as_ptr()).data[0].cast::<std::ffi::c_void>();
            let index = (*frame.as_ptr()).data[1] as usize as u32;
            let source = ID3D11Texture2D::from_raw_borrowed(&raw)
                .ok_or(CodecError::Hardware("texture du décodeur"))?;
            let area = D3D11_BOX {
                left: 0,
                top: 0,
                front: 0,
                right: w,
                bottom: h,
                back: 1,
            };
            self.context.CopySubresourceRegion(
                &slot.texture,
                0,
                0,
                0,
                0,
                source,
                index,
                Some(&raw const area),
            );
            self.context.End(&self.query);
            self.context.Flush();
            // Attente de la fin de la copie (typiquement < 0,5 ms).
            let mut done = BOOL(0);
            let started = std::time::Instant::now();
            while self
                .context
                .GetData(
                    &self.query,
                    Some((&raw mut done).cast()),
                    size_of::<BOOL>() as u32,
                    0,
                )
                .is_err()
                || !done.as_bool()
            {
                if started.elapsed() > std::time::Duration::from_millis(500) {
                    return Err(CodecError::Hardware("copie GPU trop longue"));
                }
                std::thread::yield_now();
            }
        }
        Ok(GpuFrame {
            handle: slot.handle.0 as usize,
            key: slot.key,
            width: w,
            height: h,
        })
    }
}
