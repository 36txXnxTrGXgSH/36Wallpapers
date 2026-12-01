//! Rendu de démonstration : dégradé animé plein écran.

use std::sync::Arc;

use raw_window_handle::{HasDisplayHandle, HasWindowHandle};

use crate::{GpuContext, RenderError};

/// Taille du bloc d'uniformes (4 × f32).
const PARAMS_SIZE: u64 = 16;

/// Rendu d'un dégradé animé sur une fenêtre.
#[derive(Debug)]
pub struct GradientRenderer {
    gpu: Arc<GpuContext>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    pipeline: wgpu::RenderPipeline,
    params: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    seed: f32,
}

impl GradientRenderer {
    /// Crée la surface wgpu sur `window` et prépare le pipeline.
    ///
    /// `seed` différencie visuellement les écrans.
    pub fn new<W>(
        gpu: Arc<GpuContext>,
        window: Arc<W>,
        size: (u32, u32),
        seed: f32,
    ) -> Result<Self, RenderError>
    where
        W: HasWindowHandle + HasDisplayHandle + Send + Sync + 'static,
    {
        // Format sRGB : les couleurs du shader sont en linéaire, conversion gratuite par le GPU.
        let (surface, config) = crate::surface::create(&gpu, window, size, true)?;
        let format = config.format;

        let shader = gpu
            .device
            .create_shader_module(wgpu::include_wgsl!("gradient.wgsl"));
        let params = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("gradient-params"),
            size: PARAMS_SIZE,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let layout = gpu
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("gradient-layout"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(PARAMS_SIZE),
                    },
                    count: None,
                }],
            });
        let bind_group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("gradient-bind"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: params.as_entire_binding(),
            }],
        });
        let pipeline_layout = gpu
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("gradient-pipeline-layout"),
                bind_group_layouts: &[&layout],
                push_constant_ranges: &[],
            });
        let pipeline = gpu
            .device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("gradient"),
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
                        format,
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

        Ok(Self {
            gpu,
            surface,
            config,
            pipeline,
            params,
            bind_group,
            seed,
        })
    }

    /// Format de surface retenu (pour les logs).
    pub fn format(&self) -> wgpu::TextureFormat {
        self.config.format
    }

    /// Dessine et présente une image au temps `time` (secondes).
    ///
    /// Bloque jusqu'au prochain rafraîchissement de l'écran (mode Fifo).
    /// Les pertes transitoires de surface sont gérées ici ; seules les erreurs
    /// définitives remontent.
    pub fn render(&mut self, time: f32) -> Result<(), RenderError> {
        let frame = match self.surface.get_current_texture() {
            Ok(frame) => frame,
            Err(wgpu::SurfaceError::Outdated | wgpu::SurfaceError::Lost) => {
                self.surface.configure(&self.gpu.device, &self.config);
                return Ok(());
            }
            Err(wgpu::SurfaceError::Timeout) => return Ok(()),
            Err(err) => return Err(RenderError::SurfaceFatal(err)),
        };

        let params = encode_params(time, self.seed, self.config.width, self.config.height);
        self.gpu.queue.write_buffer(&self.params, 0, &params);

        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("gradient"),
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
            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.draw(0..3, 0..1);
        }
        self.gpu.queue.submit([encoder.finish()]);
        frame.present();
        Ok(())
    }
}

/// Sérialise les uniformes au format attendu par le shader (4 × f32 little-endian).
fn encode_params(time: f32, seed: f32, width: u32, height: u32) -> [u8; PARAMS_SIZE as usize] {
    let mut out = [0u8; PARAMS_SIZE as usize];
    #[allow(clippy::cast_precision_loss)] // tailles d'écran < 2^24, exactes en f32
    let values = [time, seed, width as f32, height as f32];
    for (chunk, value) in out.as_chunks_mut::<4>().0.iter_mut().zip(values) {
        chunk.copy_from_slice(&value.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn params_layout() {
        let bytes = encode_params(1.5, 2.0, 3440, 1440);
        let read = |i: usize| f32::from_le_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap());
        assert_eq!(
            [read(0), read(1), read(2), read(3)],
            [1.5, 2.0, 3440.0, 1440.0]
        );
    }
}
