//! Ouverture, côté rendu (D3D12 / wgpu), des textures NV12 partagées par le décodeur
//! (D3D11) : affichage « zéro copie ».
//!
//! Module `unsafe` : wgpu n'expose l'import de ressources natives que par son API `hal`.
//! wgpu-hal utilise la version 0.58 du crate `windows` (le reste du projet la 0.61) :
//! ce module emploie donc ses types, renommés `windows058`.

#![allow(unsafe_code)]

use wgpu::hal::api::Dx12;
use windows058::Win32::Foundation::HANDLE;
use windows058::Win32::Graphics::Direct3D12::ID3D12Resource;
use wp_core::frame::GpuFrame;

use crate::GpuContext;

/// Texture NV12 importée et ses deux plans (Y, UV) prêts à lier au shader.
#[derive(Debug)]
pub(crate) struct ImportedFrame {
    pub key: u64,
    pub y: wgpu::TextureView,
    pub uv: wgpu::TextureView,
    _texture: wgpu::Texture,
}

/// Ouvre la texture partagée `frame` sur le périphérique de `gpu`.
pub(crate) fn import(gpu: &GpuContext, frame: GpuFrame) -> Result<ImportedFrame, String> {
    if !gpu.zero_copy_supported() {
        return Err("format NV12 non pris en charge par le GPU".into());
    }
    // SAFETY: `as_hal` donne le périphérique D3D12 natif de wgpu (backend DX12 vérifié par
    // `zero_copy_supported`). OpenSharedHandle ne fait que lire le handle NT, détenu par le
    // décodeur et valide tant que sa réserve existe (elle survit aux rendus). La ressource
    // obtenue est une texture NV12 2D de la taille annoncée, ce que `texture_from_raw`
    // exige ; wgpu en devient propriétaire.
    let hal_texture = unsafe {
        gpu.device.as_hal::<Dx12, _, _>(|device| {
            let device = device.ok_or("périphérique D3D12 indisponible")?;
            let mut resource: Option<ID3D12Resource> = None;
            device
                .raw_device()
                .OpenSharedHandle(HANDLE(frame.handle as *mut _), &mut resource)
                .map_err(|e| format!("OpenSharedHandle : {e}"))?;
            let resource = resource.ok_or("OpenSharedHandle : ressource nulle")?;
            Ok::<_, String>(wgpu::hal::dx12::Device::texture_from_raw(
                resource,
                wgpu::TextureFormat::NV12,
                wgpu::TextureDimension::D2,
                wgpu::Extent3d {
                    width: frame.width,
                    height: frame.height,
                    depth_or_array_layers: 1,
                },
                1,
                1,
            ))
        })?
    };
    let desc = wgpu::TextureDescriptor {
        label: Some("video-partagee"),
        size: wgpu::Extent3d {
            width: frame.width,
            height: frame.height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::NV12,
        usage: wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    };
    // SAFETY: la texture hal vient du même périphérique et correspond à `desc`.
    let texture = unsafe {
        gpu.device
            .create_texture_from_hal::<Dx12>(hal_texture, &desc)
    };
    let plane = |aspect, format| {
        texture.create_view(&wgpu::TextureViewDescriptor {
            label: Some("plan-partage"),
            format: Some(format),
            aspect,
            ..Default::default()
        })
    };
    Ok(ImportedFrame {
        key: frame.key,
        y: plane(wgpu::TextureAspect::Plane0, wgpu::TextureFormat::R8Unorm),
        uv: plane(wgpu::TextureAspect::Plane1, wgpu::TextureFormat::Rg8Unorm),
        _texture: texture,
    })
}
