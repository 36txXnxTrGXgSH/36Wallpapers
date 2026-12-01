//! Création et configuration des surfaces de présentation (une par écran).

use std::sync::Arc;

use raw_window_handle::{HasDisplayHandle, HasWindowHandle};

use crate::{GpuContext, RenderError};

/// Crée et configure la surface d'une fenêtre.
///
/// `prefer_srgb` : le shader produit des couleurs linéaires (dégradé) et laisse le GPU
/// appliquer le gamma ; sinon (vidéo, déjà en gamma) on préfère un format non sRGB.
pub(crate) fn create<W>(
    gpu: &GpuContext,
    window: Arc<W>,
    size: (u32, u32),
    prefer_srgb: bool,
) -> Result<(wgpu::Surface<'static>, wgpu::SurfaceConfiguration), RenderError>
where
    W: HasWindowHandle + HasDisplayHandle + Send + Sync + 'static,
{
    let surface = gpu.instance.create_surface(window)?;
    if !gpu.adapter.is_surface_supported(&surface) {
        return Err(RenderError::SurfaceUnsupported);
    }
    let caps = surface.get_capabilities(&gpu.adapter);
    let format = caps
        .formats
        .iter()
        .copied()
        .find(|f| f.is_srgb() == prefer_srgb)
        .or_else(|| caps.formats.first().copied())
        .ok_or(RenderError::SurfaceUnsupported)?;
    let alpha_mode = if caps.alpha_modes.contains(&wgpu::CompositeAlphaMode::Opaque) {
        wgpu::CompositeAlphaMode::Opaque
    } else {
        caps.alpha_modes
            .first()
            .copied()
            .unwrap_or(wgpu::CompositeAlphaMode::Auto)
    };
    let config = wgpu::SurfaceConfiguration {
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        format,
        width: size.0.max(1),
        height: size.1.max(1),
        // Fifo = synchronisé sur l'écran, toujours disponible, pas de calcul inutile.
        present_mode: wgpu::PresentMode::Fifo,
        // Une seule image en vol : latence et VRAM minimales.
        desired_maximum_frame_latency: 1,
        alpha_mode,
        view_formats: vec![],
    };
    surface.configure(&gpu.device, &config);
    Ok((surface, config))
}

/// Récupère l'image suivante de la surface, en gérant les pertes transitoires.
///
/// `Ok(None)` : pas d'image cette fois (surface reconfigurée ou délai dépassé).
pub(crate) fn acquire(
    gpu: &GpuContext,
    surface: &wgpu::Surface<'static>,
    config: &wgpu::SurfaceConfiguration,
) -> Result<Option<wgpu::SurfaceTexture>, RenderError> {
    match surface.get_current_texture() {
        Ok(frame) => Ok(Some(frame)),
        Err(wgpu::SurfaceError::Outdated | wgpu::SurfaceError::Lost) => {
            surface.configure(&gpu.device, config);
            Ok(None)
        }
        Err(wgpu::SurfaceError::Timeout) => Ok(None),
        Err(err) => Err(RenderError::SurfaceFatal(err)),
    }
}
