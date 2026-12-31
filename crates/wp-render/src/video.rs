//! Rendu d'une vidéo NV12 sur un écran : cadrage, couleurs, flou, vignettage et fondu de
//! boucle, réglés par [`WallpaperSettings`] (lus à chaque image : modifiables en direct).

use std::sync::Arc;

use raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use wp_core::effects::WallpaperSettings;
use wp_core::fit::Span;
use wp_core::frame::{GpuFrame, VideoFrame};

use crate::shared::ImportedFrame;

use crate::{GpuContext, RenderError};

/// Nombre de flottants du bloc d'uniformes (2 × vec2 + 10 × vec4), voir `video.wgsl`.
const PARAMS_FLOATS: usize = 56;
const PARAMS_SIZE: u64 = (PARAMS_FLOATS * 4) as u64;

/// Textures Y et UV d'une taille de vidéo donnée.
#[derive(Debug)]
struct Planes {
    size: (u32, u32),
    y: wgpu::Texture,
    uv: wgpu::Texture,
    y_view: wgpu::TextureView,
    uv_view: wgpu::TextureView,
}

/// Affiche les images d'une vidéo sur une fenêtre.
#[derive(Debug)]
pub struct VideoRenderer {
    gpu: Arc<GpuContext>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    params: wgpu::Buffer,
    planes: Option<Planes>,
    /// Première image de la boucle (fondu), et l'adresse de l'image source déjà envoyée.
    loop_planes: Option<Planes>,
    loop_source: usize,
    bind_group: Option<wgpu::BindGroup>,
    /// Place de l'écran dans un panorama.
    span: Option<Span>,
    /// Table des courbes RVB (256×1) et les courbes qu'elle contient.
    curves_texture: wgpu::Texture,
    curves_view: wgpu::TextureView,
    curves_loaded: Option<wp_core::effects::Curves>,
    /// Textures partagées déjà ouvertes (zéro copie), avec leurs liaisons et l'image de
    /// boucle pour laquelle elles ont été faites.
    imported: Vec<(ImportedFrame, Option<(usize, wgpu::BindGroup)>)>,
}

/// Textures partagées gardées ouvertes (la réserve du décodeur en compte 8).
const MAX_IMPORTED: usize = 16;

impl VideoRenderer {
    /// Crée la surface wgpu sur `window` et prépare le pipeline.
    pub fn new<W>(
        gpu: Arc<GpuContext>,
        window: Arc<W>,
        size: (u32, u32),
    ) -> Result<Self, RenderError>
    where
        W: HasWindowHandle + HasDisplayHandle + Send + Sync + 'static,
    {
        // La vidéo est déjà en gamma : surface non sRGB pour l'écrire telle quelle.
        let (surface, config) = crate::surface::create(&gpu, window, size, false)?;
        let device = &gpu.device;
        let shader = device.create_shader_module(wgpu::include_wgsl!("video.wgsl"));

        let texture_entry = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("video-layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(PARAMS_SIZE),
                    },
                    count: None,
                },
                texture_entry(1),
                texture_entry(2),
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                texture_entry(4),
                texture_entry(6),
                texture_entry(5),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("video-pipeline-layout"),
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("video"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: config.format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });
        // Filtrage linéaire : mise à l'échelle douce de la vidéo vers la résolution de l'écran.
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("video-sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let curves_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("courbes"),
            size: wgpu::Extent3d {
                width: wp_core::effects::LUT_SIZE as u32,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("video-params"),
            size: PARAMS_SIZE,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        Ok(Self {
            gpu,
            surface,
            config,
            pipeline,
            layout,
            sampler,
            params,
            planes: None,
            loop_planes: None,
            loop_source: 0,
            bind_group: None,
            span: None,
            curves_view: curves_texture.create_view(&wgpu::TextureViewDescriptor::default()),
            curves_texture,
            curves_loaded: None,
            imported: Vec::new(),
        })
    }

    /// Place de l'écran dans un panorama (`None` : la vidéo remplit l'écran seul).
    pub fn set_span(&mut self, span: Option<Span>) {
        self.span = span;
    }

    /// Format de surface retenu (pour les logs).
    pub fn format(&self) -> wgpu::TextureFormat {
        self.config.format
    }

    /// Rend la mémoire graphique des images (textures du décodeur et copies). La surface
    /// reste en place : Windows continue d'afficher la dernière image présentée. Tout est
    /// recréé au prochain [`Self::draw`].
    pub fn release_frames(&mut self) {
        self.imported.clear();
        self.bind_group = None;
        self.planes = None;
        self.loop_planes = None;
        self.loop_source = 0;
        // wgpu ne détruit réellement les textures qu'à l'occasion d'un envoi ou d'un
        // `poll` ; en pause, plus rien n'est envoyé.
        if let Err(err) = self.gpu.device.poll(wgpu::PollType::Poll) {
            tracing::debug!(%err, "libération des textures différée");
        }
    }

    /// Envoie `frame` (et l'image de boucle si le fondu est actif) au GPU, la dessine
    /// avec les réglages `settings` et la présente.
    ///
    /// Bloque jusqu'au prochain rafraîchissement de l'écran (mode Fifo).
    pub fn draw(
        &mut self,
        frame: &VideoFrame,
        loop_frame: Option<&Arc<VideoFrame>>,
        settings: &WallpaperSettings,
    ) -> Result<(), RenderError> {
        if !frame.is_consistent() {
            tracing::warn!(
                largeur = frame.width,
                hauteur = frame.height,
                "image incohérente ignorée"
            );
            return Ok(());
        }
        // Zéro copie : la texture du décodeur est ouverte une fois puis réutilisée.
        let imported = match frame.gpu {
            Some(gpu) => match self.imported_index(gpu) {
                Some(i) => Some(i),
                None => return Ok(()),
            },
            None => None,
        };
        let Some(target) = crate::surface::acquire(&self.gpu, &self.surface, &self.config)? else {
            return Ok(());
        };

        if imported.is_none() {
            self.upload(frame);
        }
        // Le fondu n'est utile que si l'image de boucle a la taille de la vidéo.
        let loop_frame = loop_frame.filter(|l| {
            frame.fade > 0.0
                && l.is_consistent()
                && (l.width, l.height) == (frame.width, frame.height)
        });
        self.upload_loop(loop_frame);
        let fade = if loop_frame.is_some() {
            frame.fade
        } else {
            0.0
        };
        self.upload_curves(&settings.curves);
        let params = encode_params(
            frame,
            (self.config.width, self.config.height),
            self.config.format.is_srgb(),
            settings,
            fade,
            self.span,
        );
        self.gpu.queue.write_buffer(&self.params, 0, &params);

        if let Some(i) = imported {
            let loop_source = self.loop_source;
            if self.imported[i]
                .1
                .as_ref()
                .is_none_or(|(src, _)| *src != loop_source)
            {
                let group = self.make_bind_group(&self.imported[i].0.y, &self.imported[i].0.uv);
                self.imported[i].1 = Some((loop_source, group));
            }
        } else if self.bind_group.is_none() {
            self.bind_group = self.create_bind_group();
        }
        let bind_group = match imported {
            Some(i) => self.imported[i].1.as_ref().map(|(_, g)| g),
            None => self.bind_group.as_ref(),
        };
        let Some(bind_group) = bind_group else {
            return Ok(());
        };
        let view = target
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("video"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, bind_group, &[]);
            pass.draw(0..3, 0..1);
        }
        self.gpu.queue.submit([encoder.finish()]);
        target.present();
        Ok(())
    }

    /// Copie les plans Y et UV dans les textures (recréées si la taille change).
    fn upload(&mut self, frame: &VideoFrame) {
        if self
            .planes
            .as_ref()
            .is_none_or(|p| p.size != (frame.width, frame.height))
        {
            self.planes = Some(self.create_planes(frame, "video"));
            self.bind_group = None;
        }
        if let Some(planes) = &self.planes {
            self.write_planes(planes, frame);
        }
    }

    /// Envoie l'image de boucle une seule fois (elle ne change qu'à chaque tour).
    fn upload_loop(&mut self, loop_frame: Option<&Arc<VideoFrame>>) {
        let Some(frame) = loop_frame else { return };
        let source = Arc::as_ptr(frame) as usize;
        if source == self.loop_source {
            return;
        }
        if self
            .loop_planes
            .as_ref()
            .is_none_or(|p| p.size != (frame.width, frame.height))
        {
            self.loop_planes = Some(self.create_planes(frame, "boucle"));
            self.bind_group = None;
        }
        if let Some(planes) = &self.loop_planes {
            self.write_planes(planes, frame);
        }
        self.loop_source = source;
    }

    fn write_planes(&self, planes: &Planes, frame: &VideoFrame) {
        self.write_plane(
            &planes.y,
            &frame.y,
            frame.y_stride,
            (frame.width, frame.height),
        );
        self.write_plane(&planes.uv, &frame.uv, frame.uv_stride, frame.chroma_size());
    }

    fn write_plane(&self, texture: &wgpu::Texture, data: &[u8], stride: usize, size: (u32, u32)) {
        let Ok(bytes_per_row) = u32::try_from(stride) else {
            return;
        };
        self.gpu.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(bytes_per_row),
                rows_per_image: None,
            },
            wgpu::Extent3d {
                width: size.0,
                height: size.1,
                depth_or_array_layers: 1,
            },
        );
    }

    fn create_planes(&self, frame: &VideoFrame, label: &str) -> Planes {
        let device = &self.gpu.device;
        let texture = |size: (u32, u32), format| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: size.0,
                    height: size.1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            })
        };
        let y = texture((frame.width, frame.height), wgpu::TextureFormat::R8Unorm);
        let uv = texture(frame.chroma_size(), wgpu::TextureFormat::Rg8Unorm);
        tracing::debug!(
            largeur = frame.width,
            hauteur = frame.height,
            label,
            "textures vidéo créées"
        );
        Planes {
            size: (frame.width, frame.height),
            y_view: y.create_view(&wgpu::TextureViewDescriptor::default()),
            uv_view: uv.create_view(&wgpu::TextureViewDescriptor::default()),
            y,
            uv,
        }
    }

    /// Met à jour la table des courbes si elles ont changé.
    fn upload_curves(&mut self, curves: &wp_core::effects::Curves) {
        if self.curves_loaded.as_ref() == Some(curves) {
            return;
        }
        let lut = curves.lut();
        let mut bytes = Vec::with_capacity(wp_core::effects::LUT_SIZE * 4);
        for entry in &lut.0 {
            for v in entry {
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                bytes.push((v.clamp(0.0, 1.0) * 255.0).round() as u8);
            }
            bytes.push(255);
        }
        self.gpu.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.curves_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &bytes,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(wp_core::effects::LUT_SIZE as u32 * 4),
                rows_per_image: None,
            },
            wgpu::Extent3d {
                width: wp_core::effects::LUT_SIZE as u32,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        self.curves_loaded = Some(*curves);
    }

    /// Indice de la texture partagée `gpu` (ouverte au besoin). `None` si l'ouverture
    /// échoue : le zéro copie est alors désactivé pour tous les décodeurs (repli RAM).
    fn imported_index(&mut self, gpu: GpuFrame) -> Option<usize> {
        if let Some(i) = self.imported.iter().position(|(f, _)| f.key == gpu.key) {
            return Some(i);
        }
        match crate::shared::import(&self.gpu, gpu) {
            Ok(frame) => {
                if self.imported.len() >= MAX_IMPORTED {
                    self.imported.remove(0);
                }
                self.imported.push((frame, None));
                Some(self.imported.len() - 1)
            }
            Err(err) => {
                tracing::warn!(%err, "texture partagée illisible : retour à la copie par la RAM");
                self.gpu
                    .zero_copy
                    .store(false, std::sync::atomic::Ordering::Relaxed);
                None
            }
        }
    }

    /// Liaisons pour une image zéro copie (plans `y`, `uv`) et l'image de boucle.
    fn make_bind_group(&self, y: &wgpu::TextureView, uv: &wgpu::TextureView) -> wgpu::BindGroup {
        let (loop_y, loop_uv) = self
            .loop_planes
            .as_ref()
            .map_or((y, uv), |p| (&p.y_view, &p.uv_view));
        self.gpu
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("video-bind-partage"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.params.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(y),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(uv),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::TextureView(loop_y),
                    },
                    wgpu::BindGroupEntry {
                        binding: 5,
                        resource: wgpu::BindingResource::TextureView(loop_uv),
                    },
                    wgpu::BindGroupEntry {
                        binding: 6,
                        resource: wgpu::BindingResource::TextureView(&self.curves_view),
                    },
                ],
            })
    }

    /// Liaisons du shader ; sans image de boucle, ses emplacements reprennent la vidéo.
    fn create_bind_group(&self) -> Option<wgpu::BindGroup> {
        let planes = self.planes.as_ref()?;
        let looped = self.loop_planes.as_ref().unwrap_or(planes);
        Some(
            self.gpu
                .device
                .create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("video-bind"),
                    layout: &self.layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: self.params.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(&planes.y_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::TextureView(&planes.uv_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::Sampler(&self.sampler),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: wgpu::BindingResource::TextureView(&looped.y_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 5,
                            resource: wgpu::BindingResource::TextureView(&looped.uv_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 6,
                            resource: wgpu::BindingResource::TextureView(&self.curves_view),
                        },
                    ],
                }),
        )
    }
}

/// Sérialise les uniformes du shader (voir `video.wgsl`, même ordre).
#[allow(clippy::cast_precision_loss)] // dimensions d'écran < 2^24
fn encode_params(
    frame: &VideoFrame,
    screen: (u32, u32),
    linearize: bool,
    s: &WallpaperSettings,
    fade: f32,
    span: Option<Span>,
) -> [u8; PARAMS_SIZE as usize] {
    let video = (frame.width, frame.height);
    let fit = match span {
        Some(span) => span.apply(s.uv_transform(video, span.canvas), screen),
        None => s.uv_transform(video, screen),
    };
    let rows = frame.color.matrix.coefficients();
    let [y_offset, y_scale, c_scale] = frame.color.range_params();
    let hue = s.hue_matrix();
    let (w, h) = (screen.0.max(1) as f32, screen.1.max(1) as f32);
    // Le rayon de flou est exprimé pour un écran de 1920 px de large (même rendu partout).
    let blur = s.blur / 1920.0;
    let (angle_sin, angle_cos) = s.blur_angle.to_radians().sin_cos();
    let crop = s.crop_rect();
    let values: [f32; PARAMS_FLOATS] = [
        fit.scale[0],
        fit.scale[1],
        fit.offset[0],
        fit.offset[1],
        rows[0][0],
        rows[0][1],
        rows[0][2],
        if s.curves.is_identity() { 0.0 } else { 1.0 },
        rows[1][0],
        rows[1][1],
        rows[1][2],
        crop[0],
        rows[2][0],
        rows[2][1],
        rows[2][2],
        crop[1],
        y_offset,
        y_scale,
        c_scale,
        if linearize { 1.0 } else { 0.0 },
        hue[0][0],
        hue[0][1],
        hue[0][2],
        crop[2],
        hue[1][0],
        hue[1][1],
        hue[1][2],
        crop[3],
        hue[2][0],
        hue[2][1],
        hue[2][2],
        if frame.color.pq { 1.0 } else { 0.0 },
        s.gains[0],
        s.gains[1],
        s.gains[2],
        s.brightness,
        s.contrast,
        s.saturation,
        1.0 / s.gamma.max(0.01),
        s.vignette,
        blur,
        blur * w / h,
        w / h,
        fade.clamp(0.0, 1.0),
        s.blur_kind.code(),
        s.blur_focus,
        s.blur_center[0],
        s.blur_center[1],
        angle_cos,
        angle_sin,
        s.vignette_kind.code(),
        s.vignette_size,
        s.vignette_color[0],
        s.vignette_color[1],
        s.vignette_color[2],
        s.vignette_softness,
    ];
    let mut out = [0u8; PARAMS_SIZE as usize];
    for (chunk, value) in out.as_chunks_mut::<4>().0.iter_mut().zip(values) {
        chunk.copy_from_slice(&value.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use wp_core::frame::{ColorInfo, ColorMatrix};

    #[test]
    fn params_layout() {
        let frame = VideoFrame {
            width: 1920,
            height: 1080,
            color: ColorInfo {
                matrix: ColorMatrix::Bt709,
                full_range: true,
                pq: false,
            },
            ..VideoFrame::empty()
        };
        let settings = WallpaperSettings {
            contrast: 1.5,
            vignette: 0.4,
            blur: 19.2,
            ..Default::default()
        };
        let bytes = encode_params(&frame, (1920, 1080), true, &settings, 0.25, None);
        let read = |i: usize| f32::from_le_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap());
        assert_eq!([read(0), read(1), read(2), read(3)], [1.0, 1.0, 0.0, 0.0]);
        assert!((read(6) - 1.5748).abs() < 1e-3); // R ← Cr
        assert_eq!(
            [read(16), read(17), read(18), read(19)],
            [0.0, 1.0, 1.0, 1.0]
        );
        // Teinte neutre = identité.
        assert!((read(20) - 1.0).abs() < 1e-6 && read(21).abs() < 1e-6);
        assert_eq!([read(36), read(39)], [1.5, 0.4]);
        assert!((read(40) - 0.01).abs() < 1e-6); // 19,2 px / 1920
        assert_eq!(read(43), 0.25);
    }
}
