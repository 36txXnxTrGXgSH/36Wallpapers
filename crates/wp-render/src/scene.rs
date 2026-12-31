//! Rendu des scènes créées dans l'appli ([`wp_scene`]).
//!
//! - [`ScenePainter`] : textures et programme d'une scène, dessine sur n'importe quelle cible ;
//! - [`SceneRenderer`] : une scène sur une fenêtre du bureau, en qualité automatique ;
//! - [`SceneImage`] : une scène vers des pixels en mémoire (aperçu, vignettes, essais) ;
//! - [`trial`] : essai caché d'une scène qui contient un effet sur mesure.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use wp_scene::pace::Pace;
use wp_scene::shader::{AREAS_PER_TILE, Program};
use wp_scene::stage::{self, Frame, Inputs, Stage};
use wp_scene::{Background, Bundle, Mask, Picture, Scene, framing};

use crate::{GpuContext, RenderError, surface};

/// Panorama : canevas, taille de cet écran, position de cet écran (px).
pub type SceneSpan = ((u32, u32), (u32, u32), (u32, u32));

/// Niveaux de détail d'un monde 3D (flou des vitres, halos).
const WORLD_LEVELS: u32 = 6;
const NOISE_SIDE: u32 = 256;

fn view(texture: &wgpu::Texture) -> wgpu::TextureView {
    texture.create_view(&wgpu::TextureViewDescriptor::default())
}

fn level(texture: &wgpu::Texture, level: u32) -> wgpu::TextureView {
    texture.create_view(&wgpu::TextureViewDescriptor {
        base_mip_level: level,
        mip_level_count: Some(1),
        ..Default::default()
    })
}

/// Exécute une création GPU et transforme une erreur de validation en erreur Rust.
fn guarded<T>(gpu: &GpuContext, make: impl FnOnce() -> T) -> Result<T, RenderError> {
    gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
    let made = make();
    match pollster::block_on(gpu.device.pop_error_scope()) {
        None => Ok(made),
        Some(err) => Err(RenderError::Scene(err.to_string())),
    }
}

/// Envoie une image, avec ses niveaux de détail calculés ici (moyenne 2 × 2).
#[allow(clippy::cast_possible_truncation)]
fn upload(gpu: &GpuContext, label: &str, picture: &Picture, levels: bool) -> wgpu::Texture {
    let long = picture.width.max(picture.height).max(1);
    let count = if levels { long.ilog2() + 1 } else { 1 };
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: extent((picture.width, picture.height)),
        mip_level_count: count,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let mut size = (picture.width, picture.height);
    let mut data = std::borrow::Cow::Borrowed(&picture.rgba);
    for mip in 0..count {
        write(gpu, &texture, mip, size, &data, 4);
        if mip + 1 < count {
            let next = ((size.0 / 2).max(1), (size.1 / 2).max(1));
            data = std::borrow::Cow::Owned(halve(&data, size, next));
            size = next;
        }
    }
    texture
}

fn halve(data: &[u8], from: (u32, u32), to: (u32, u32)) -> Vec<u8> {
    let (w, h) = (from.0 as usize, from.1 as usize);
    let mut out = Vec::with_capacity(to.0 as usize * to.1 as usize * 4);
    for y in 0..to.1 as usize {
        let (y0, y1) = ((y * 2).min(h - 1), (y * 2 + 1).min(h - 1));
        for x in 0..to.0 as usize {
            let (x0, x1) = ((x * 2).min(w - 1), (x * 2 + 1).min(w - 1));
            for c in 0..4 {
                let at = |x: usize, y: usize| u16::from(data[(y * w + x) * 4 + c]);
                let mean = (at(x0, y0) + at(x1, y0) + at(x0, y1) + at(x1, y1) + 2) / 4;
                out.push(u8::try_from(mean).unwrap_or(255));
            }
        }
    }
    out
}

fn extent(size: (u32, u32)) -> wgpu::Extent3d {
    wgpu::Extent3d {
        width: size.0.max(1),
        height: size.1.max(1),
        depth_or_array_layers: 1,
    }
}

fn write(
    gpu: &GpuContext,
    texture: &wgpu::Texture,
    mip: u32,
    size: (u32, u32),
    data: &[u8],
    bytes: u32,
) {
    gpu.queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: mip,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        data,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(size.0 * bytes),
            rows_per_image: None,
        },
        extent(size),
    );
}

/// Nombre à virgule flottante sur 16 bits, pour des valeurs de 0 à 1.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn half(v: f32) -> u16 {
    if v < 6.2e-5 {
        return 0;
    }
    let bits = v.to_bits();
    let exponent = ((bits >> 23) & 0xFF) as i32 - 127 + 15;
    ((exponent as u32) << 10 | (bits >> 13) & 0x3FF) as u16
}

/// Texture de hasard, toujours la même : une scène donne la même image partout.
#[allow(clippy::cast_precision_loss)]
fn noise(gpu: &GpuContext) -> wgpu::Texture {
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("scene-hasard"),
        size: extent((NOISE_SIDE, NOISE_SIDE)),
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba16Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let mut state = 0x9E37_79B9_7F4A_7C15_u64;
    let mut data = Vec::with_capacity((NOISE_SIDE * NOISE_SIDE * 8) as usize);
    for _ in 0..NOISE_SIDE * NOISE_SIDE * 4 {
        // xorshift64*
        state ^= state >> 12;
        state ^= state << 25;
        state ^= state >> 27;
        let r = (state.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 40) as f32 / (1u64 << 24) as f32;
        data.extend_from_slice(&half(r).to_le_bytes());
    }
    write(gpu, &texture, 0, (NOISE_SIDE, NOISE_SIDE), &data, 8);
    texture
}

/// Zones empilées : trois par bande (rouge, vert, bleu).
fn zones(gpu: &GpuContext, bundle: &Bundle) -> wgpu::Texture {
    let areas: Vec<Option<Mask>> = bundle.scene.areas().map(|z| bundle.area(&z.id)).collect();
    let Some(first) = areas.iter().flatten().next() else {
        return upload(gpu, "scene-zones", &Picture::plain(1, 1, [255; 3]), false);
    };
    let (w, h) = (first.width, first.height);
    let tiles = u32::try_from(areas.len().div_ceil(AREAS_PER_TILE)).unwrap_or(1);
    let mut stack = Picture::plain(w, h * tiles, [0; 3]);
    let tile = w as usize * h as usize;
    for (i, mask) in areas.iter().enumerate() {
        let Some(mask) = mask else { continue };
        let mask = mask.resized(w, h);
        let start = i / AREAS_PER_TILE * tile;
        for (k, v) in mask.data.iter().enumerate() {
            stack.rgba[(start + k) * 4 + i % AREAS_PER_TILE] = *v;
        }
    }
    upload(gpu, "scene-zones", &stack, false)
}

/// Copies d'une texture à l'autre (niveaux de détail, agrandissement).
#[derive(Debug)]
struct Blit {
    layout: wgpu::BindGroupLayout,
    copy: wgpu::RenderPipeline,
    sharp: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
}

impl Blit {
    fn new(gpu: &GpuContext, format: wgpu::TextureFormat) -> Self {
        let device = &gpu.device;
        let shader = device.create_shader_module(wgpu::include_wgsl!("blit.wgsl"));
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("copie"),
            entries: &[texture_entry(0), sampler_entry(1)],
        });
        let pipeline = |entry| pipeline(gpu, &shader, &layout, entry, format);
        Self {
            copy: pipeline("fs_copy"),
            sharp: pipeline("fs_sharp"),
            layout,
            sampler: sampler(gpu, wgpu::AddressMode::ClampToEdge),
        }
    }

    fn run(
        &self,
        gpu: &GpuContext,
        encoder: &mut wgpu::CommandEncoder,
        from: &wgpu::TextureView,
        to: &wgpu::TextureView,
        sharp: bool,
    ) {
        let bind = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("copie"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(from),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        });
        let pipeline = if sharp { &self.sharp } else { &self.copy };
        draw(encoder, to, pipeline, &bind, None);
    }
}

fn texture_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn sampler_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    }
}

fn sampler(gpu: &GpuContext, address: wgpu::AddressMode) -> wgpu::Sampler {
    gpu.device.create_sampler(&wgpu::SamplerDescriptor {
        address_mode_u: address,
        address_mode_v: address,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    })
}

fn pipeline(
    gpu: &GpuContext,
    shader: &wgpu::ShaderModule,
    layout: &wgpu::BindGroupLayout,
    entry: &str,
    format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    let layout = gpu
        .device
        .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some(entry),
            bind_group_layouts: &[layout],
            push_constant_ranges: &[],
        });
    gpu.device
        .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(entry),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: shader,
                entry_point: Some(entry),
                targets: &[Some(format.into())],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        })
}

fn draw(
    encoder: &mut wgpu::CommandEncoder,
    target: &wgpu::TextureView,
    pipeline: &wgpu::RenderPipeline,
    bind: &wgpu::BindGroup,
    timestamps: Option<wgpu::RenderPassTimestampWrites<'_>>,
) {
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: None,
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: target,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: timestamps,
        occlusion_query_set: None,
    });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, bind, &[]);
    pass.draw(0..3, 0..1);
}

/// Image d'un monde 3D, sur laquelle jouent ensuite les effets.
#[derive(Debug)]
struct World {
    pipeline: wgpu::RenderPipeline,
    /// Texture et taille calculée.
    target: Option<(wgpu::Texture, (u32, u32))>,
}

/// Programme compilé et sa mémoire.
#[derive(Debug)]
struct Compiled {
    program: Program,
    pipeline: wgpu::RenderPipeline,
    world: Option<World>,
    uniforms: wgpu::Buffer,
}

/// Une scène prête à être dessinée.
#[derive(Debug)]
pub struct ScenePainter {
    gpu: Arc<GpuContext>,
    format: wgpu::TextureFormat,
    layout: wgpu::BindGroupLayout,
    smooth: wgpu::Sampler,
    wrap: wgpu::Sampler,
    noise: wgpu::TextureView,
    empty: wgpu::TextureView,
    blit: Blit,
    scene: Scene,
    compiled: Compiled,
    picture: wgpu::TextureView,
    picture_size: (u32, u32),
    zones: wgpu::TextureView,
    plate: wgpu::TextureView,
    /// Liaisons des deux passes, refaites quand une texture change.
    binds: Option<(wgpu::BindGroup, Option<wgpu::BindGroup>)>,
}

impl ScenePainter {
    /// Prépare `bundle` pour des images d'environ `size` points au plus.
    pub fn new(
        gpu: Arc<GpuContext>,
        bundle: &Bundle,
        format: wgpu::TextureFormat,
        size: (u32, u32),
    ) -> Result<Self, RenderError> {
        let layout = gpu
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("scene"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    sampler_entry(1),
                    texture_entry(2),
                    texture_entry(3),
                    texture_entry(4),
                    texture_entry(5),
                    sampler_entry(6),
                ],
            });
        let blit = Blit::new(&gpu, format);
        let compiled = compile(&gpu, &bundle.scene, &layout, format)?;
        let empty = view(&upload(
            &gpu,
            "scene-vide",
            &Picture::plain(1, 1, [0; 3]),
            false,
        ));
        let mut painter = Self {
            smooth: sampler(&gpu, wgpu::AddressMode::ClampToEdge),
            wrap: sampler(&gpu, wgpu::AddressMode::Repeat),
            noise: view(&noise(&gpu)),
            picture: empty.clone(),
            zones: empty.clone(),
            plate: empty.clone(),
            empty,
            picture_size: (1, 1),
            scene: bundle.scene.clone(),
            compiled,
            layout,
            blit,
            format,
            gpu,
            binds: None,
        };
        painter.load_images(bundle, size);
        Ok(painter)
    }

    /// Envoie l'image, les zones et le ciel prolongé.
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )]
    fn load_images(&mut self, bundle: &Bundle, size: (u32, u32)) {
        let mut picture = bundle.decode_picture();
        self.plate = bundle.plate(&picture).map_or_else(
            || self.empty.clone(),
            |p| view(&upload(&self.gpu, "scene-ciel", &p, false)),
        );
        // Une image bien plus grande que l'écran ne ferait qu'occuper la mémoire.
        if matches!(bundle.scene.background, Background::Picture { .. }) {
            let aspect = size.0.max(1) as f32 / size.1.max(1) as f32;
            let shown = framing::view(
                &bundle.scene,
                aspect,
                picture.width as f32 / picture.height as f32,
            );
            // Plus petite que l'écran, elle garde sa finesse : on peut encore l'agrandir.
            let needed = size.0 as f32 / shown[0].clamp(0.05, 1.0);
            let factor = needed * 1.1 / picture.width as f32;
            if factor < 0.8 {
                let long = picture.width.max(picture.height) as f32;
                picture = picture.fitted((long * factor).ceil() as u32);
            }
        }
        self.picture_size = (picture.width, picture.height);
        self.picture = view(&upload(&self.gpu, "scene-image", &picture, true));
        self.zones = view(&zones(&self.gpu, bundle));
        self.binds = None;
    }

    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    /// Reprend une scène modifiée. Les réglages passent sans rien recompiler ; `images`
    /// dit si l'image ou les zones ont changé. En cas d'erreur, l'ancienne scène reste.
    pub fn update(
        &mut self,
        bundle: &Bundle,
        images: bool,
        size: (u32, u32),
    ) -> Result<(), RenderError> {
        if Program::build(&bundle.scene).key != self.compiled.program.key {
            self.compiled = compile(&self.gpu, &bundle.scene, &self.layout, self.format)?;
            self.binds = None;
        }
        // Les nuages viennent d'être ajoutés, ou changés de zone : autre ciel à prolonger.
        let clouds = |s: &Scene| {
            s.layers
                .iter()
                .find(|l| l.effect == "clouds")
                .and_then(|l| l.zone.clone())
        };
        let images = images
            || clouds(&bundle.scene) != clouds(&self.scene)
            || bundle.scene.zones.len() != self.scene.zones.len()
            || (bundle.scene.background != self.scene.background
                && matches!(bundle.scene.background, Background::Colors { .. }));
        self.scene = bundle.scene.clone();
        if images {
            self.load_images(bundle, size);
        }
        Ok(())
    }

    /// Dessine l'image de `stage` sur `target` (`size` points).
    pub fn paint(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        size: (u32, u32),
        span: Option<SceneSpan>,
        stage: &Stage,
        timer: Option<&GpuTimer>,
    ) {
        self.prepare(size);
        let world = self.compiled.world.as_ref();
        let frame = Frame {
            size,
            picture: if world.is_some() {
                size
            } else {
                self.picture_size
            },
            span,
        };
        let values = stage.uniforms(&self.scene, &self.compiled.program, &frame);
        let bytes: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
        self.gpu
            .queue
            .write_buffer(&self.compiled.uniforms, 0, &bytes);
        let Some((main, first)) = &self.binds else {
            return;
        };
        if let (Some(world), Some(bind)) = (world, first)
            && let Some((texture, _)) = &world.target
        {
            let start = timer.map(|t| t.writes(true, false));
            draw(encoder, &level(texture, 0), &world.pipeline, bind, start);
            for i in 1..texture.mip_level_count() {
                self.blit.run(
                    &self.gpu,
                    encoder,
                    &level(texture, i - 1),
                    &level(texture, i),
                    false,
                );
            }
        }
        let times = timer.map(|t| t.writes(first.is_none(), true));
        draw(encoder, target, &self.compiled.pipeline, main, times);
    }

    /// Textures et liaisons à la bonne taille.
    fn prepare(&mut self, size: (u32, u32)) {
        if let Some(world) = &mut self.compiled.world
            && world.target.as_ref().is_none_or(|(_, s)| *s != size)
        {
            let levels = WORLD_LEVELS.min(size.0.min(size.1).max(1).ilog2() + 1);
            let texture = self.gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("scene-monde"),
                size: extent(size),
                mip_level_count: levels,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
            world.target = Some((texture, size));
            self.binds = None;
        }
        if self.binds.is_some() {
            return;
        }
        let bind = |picture: &wgpu::TextureView| {
            let texture = |binding, view| wgpu::BindGroupEntry {
                binding,
                resource: wgpu::BindingResource::TextureView(view),
            };
            self.gpu
                .device
                .create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("scene"),
                    layout: &self.layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: self.compiled.uniforms.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::Sampler(&self.smooth),
                        },
                        texture(2, picture),
                        texture(3, &self.zones),
                        texture(4, &self.plate),
                        texture(5, &self.noise),
                        wgpu::BindGroupEntry {
                            binding: 6,
                            resource: wgpu::BindingResource::Sampler(&self.wrap),
                        },
                    ],
                })
        };
        self.binds = Some(
            match self.compiled.world.as_ref().and_then(|w| w.target.as_ref()) {
                Some((texture, _)) => (bind(&view(texture)), Some(bind(&self.empty))),
                None => (bind(&self.picture), None),
            },
        );
    }
}

fn compile(
    gpu: &GpuContext,
    scene: &Scene,
    layout: &wgpu::BindGroupLayout,
    format: wgpu::TextureFormat,
) -> Result<Compiled, RenderError> {
    let started = Instant::now();
    let program = Program::build(scene);
    // Contrôlé avant d'atteindre le pilote : une scène reçue ne doit pas le surprendre.
    program.validate().map_err(RenderError::Scene)?;
    let (pipeline, world) = guarded(gpu, || {
        let shader = gpu
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("scene"),
                source: wgpu::ShaderSource::Wgsl(program.source.as_str().into()),
            });
        let main = pipeline(gpu, &shader, layout, "fs_main", format);
        let world = program.world.is_some().then(|| World {
            pipeline: pipeline(gpu, &shader, layout, "fs_world", format),
            target: None,
        });
        (main, world)
    })?;
    let uniforms = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("scene-reglages"),
        size: stage::uniform_size(&program) as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    tracing::debug!(
        ms = started.elapsed().as_millis(),
        effets = scene.layers.len(),
        "scène compilée"
    );
    Ok(Compiled {
        program,
        pipeline,
        world,
        uniforms,
    })
}

/// Temps passé par la carte graphique sur une image.
#[derive(Debug)]
pub struct GpuTimer {
    queries: Option<wgpu::QuerySet>,
    resolve: wgpu::Buffer,
    /// Lecture en cours (une à la fois : une mesure de temps en temps suffit).
    reading: Option<wgpu::Buffer>,
    /// Dernière mesure (ns) ; 0 : aucune nouvelle.
    result: Arc<AtomicU64>,
    period: f32,
}

impl GpuTimer {
    pub fn new(gpu: &GpuContext) -> Self {
        let queries = gpu
            .device
            .features()
            .contains(wgpu::Features::TIMESTAMP_QUERY)
            .then(|| {
                gpu.device.create_query_set(&wgpu::QuerySetDescriptor {
                    label: Some("scene-temps"),
                    ty: wgpu::QueryType::Timestamp,
                    count: 2,
                })
            });
        Self {
            queries,
            resolve: gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("scene-temps"),
                size: 256,
                usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            }),
            reading: None,
            result: Arc::new(AtomicU64::new(0)),
            period: gpu.queue.get_timestamp_period(),
        }
    }

    fn writes(&self, start: bool, end: bool) -> wgpu::RenderPassTimestampWrites<'_> {
        // Appelé seulement quand `ready` a renvoyé vrai : les requêtes existent.
        #[allow(clippy::expect_used)]
        let queries = self.queries.as_ref().expect("mesure de temps disponible");
        wgpu::RenderPassTimestampWrites {
            query_set: queries,
            beginning_of_pass_write_index: start.then_some(0),
            end_of_pass_write_index: end.then_some(1),
        }
    }

    /// Une nouvelle mesure peut-elle partir ?
    fn ready(&self) -> bool {
        self.queries.is_some() && self.reading.is_none()
    }

    fn finish(&mut self, gpu: &GpuContext, encoder: &mut wgpu::CommandEncoder) {
        let Some(queries) = &self.queries else { return };
        let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("scene-temps-lu"),
            size: 16,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.resolve_query_set(queries, 0..2, &self.resolve, 0);
        encoder.copy_buffer_to_buffer(&self.resolve, 0, &buffer, 0, 16);
        self.reading = Some(buffer);
    }

    /// À appeler après l'envoi des commandes.
    fn submitted(&self) {
        if let Some(buffer) = &self.reading {
            let result = Arc::clone(&self.result);
            let source = buffer.clone();
            buffer
                .slice(..)
                .map_async(wgpu::MapMode::Read, move |done| {
                    let mut ns = 1;
                    if done.is_ok() {
                        let data = source.slice(..).get_mapped_range();
                        let word = |i: usize| {
                            data.get(i..i + 8)
                                .and_then(|b| b.try_into().ok())
                                .map_or(0, u64::from_le_bytes)
                        };
                        ns = word(8).saturating_sub(word(0)).max(1);
                    }
                    result.store(ns, Ordering::Release);
                });
        }
    }

    /// Durée de la dernière image mesurée (s), une seule fois par mesure.
    #[allow(clippy::cast_precision_loss)]
    fn take(&mut self) -> Option<f32> {
        let ticks = self.result.swap(0, Ordering::Acquire);
        if ticks == 0 {
            return None;
        }
        self.reading = None;
        let seconds = ticks as f32 * self.period * 1e-9;
        // Une mesure absurde (pilote en veille) ne doit pas faire chuter la qualité.
        (seconds < 2.0).then_some(seconds)
    }
}

/// Une scène sur une fenêtre du bureau.
#[derive(Debug)]
pub struct SceneRenderer {
    gpu: Arc<GpuContext>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    painter: Option<ScenePainter>,
    span: Option<SceneSpan>,
    pace: Pace,
    timer: GpuTimer,
    /// Image calculée en qualité réduite, agrandie ensuite.
    reduced: Option<(wgpu::TextureView, (u32, u32))>,
    since_measure: f32,
}

impl SceneRenderer {
    pub fn new<W>(
        gpu: Arc<GpuContext>,
        window: Arc<W>,
        size: (u32, u32),
        span: Option<SceneSpan>,
    ) -> Result<Self, RenderError>
    where
        W: HasWindowHandle + HasDisplayHandle + Send + Sync + 'static,
    {
        let (surface, config) = surface::create(&gpu, window, size, false)?;
        // Carte sans mémoire propre : on part d'un cran plus bas, la mesure fera le reste.
        let start = match gpu.adapter.get_info().device_type {
            wgpu::DeviceType::DiscreteGpu => 0,
            wgpu::DeviceType::Cpu => 5,
            _ => 1,
        };
        Ok(Self {
            timer: GpuTimer::new(&gpu),
            gpu,
            surface,
            config,
            painter: None,
            span,
            pace: Pace::starting_at(start),
            reduced: None,
            since_measure: 0.0,
        })
    }

    fn canvas(&self) -> (u32, u32) {
        self.span
            .map_or((self.config.width, self.config.height), |s| s.0)
    }

    /// Charge une scène, ou reprend ses changements.
    pub fn load(&mut self, bundle: &Bundle, images: bool) -> Result<(), RenderError> {
        let size = self.canvas();
        match &mut self.painter {
            Some(painter) => painter.update(bundle, images, size),
            None => {
                self.painter = Some(ScenePainter::new(
                    Arc::clone(&self.gpu),
                    bundle,
                    self.config.format,
                    size,
                )?);
                Ok(())
            }
        }
    }

    pub fn is_loaded(&self) -> bool {
        self.painter.is_some()
    }

    /// Rend toute la mémoire de la scène ; la dernière image reste affichée par Windows.
    pub fn release(&mut self) {
        self.painter = None;
        self.reduced = None;
        let _ = self.gpu.device.poll(wgpu::PollType::Poll);
    }

    /// Palier de qualité en cours (0 = maximal) et part de la définition calculée.
    pub fn quality(&self) -> (usize, f32) {
        (self.pace.tier(), self.pace.scale())
    }

    /// Images par seconde à viser, sous la limite `max`.
    pub fn fps(&self, max: u32) -> u32 {
        self.pace.fps(max)
    }

    /// Dessine et présente une image. `dt` : secondes depuis la précédente.
    /// Renvoie vrai si la qualité vient de changer.
    pub fn render(&mut self, stage: &Stage, dt: f32, max_fps: u32) -> Result<bool, RenderError> {
        let Some(painter) = &mut self.painter else {
            return Ok(false);
        };
        let Some(frame) = surface::acquire(&self.gpu, &self.surface, &self.config)? else {
            return Ok(false);
        };
        let full = (self.config.width, self.config.height);
        let size = scaled(full, self.pace.scale());
        let screen = view(&frame.texture);
        let mut encoder = self
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let measured = self.timer.ready();
        let timer = measured.then_some(&self.timer);
        if size == full {
            self.reduced = None;
            painter.paint(&mut encoder, &screen, full, self.span, stage, timer);
        } else {
            if self.reduced.as_ref().is_none_or(|(_, s)| *s != size) {
                let texture = self.gpu.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("scene-reduite"),
                    size: extent(size),
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: self.config.format,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING
                        | wgpu::TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                });
                self.reduced = Some((view(&texture), size));
            }
            if let Some((small, _)) = &self.reduced {
                painter.paint(&mut encoder, small, size, self.span, stage, timer);
                painter
                    .blit
                    .run(&self.gpu, &mut encoder, small, &screen, true);
            }
        }
        if measured {
            self.timer.finish(&self.gpu, &mut encoder);
        }
        self.gpu.queue.submit([encoder.finish()]);
        if measured {
            self.timer.submitted();
        }
        frame.present();
        let _ = self.gpu.device.poll(wgpu::PollType::Poll);

        self.since_measure += dt;
        let changed = match self.timer.take() {
            Some(cost) => {
                let since = std::mem::take(&mut self.since_measure);
                self.pace.measure(cost, since, max_fps)
            }
            None => false,
        };
        Ok(changed)
    }
}

#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
fn scaled(size: (u32, u32), scale: f32) -> (u32, u32) {
    if scale >= 0.999 {
        return size;
    }
    let f = |v: u32| ((v as f32 * scale).round() as u32).max(16);
    (f(size.0), f(size.1))
}

/// Une scène dessinée hors écran, vers des pixels RGBA.
#[derive(Debug)]
pub struct SceneImage {
    gpu: Arc<GpuContext>,
    painter: ScenePainter,
    size: (u32, u32),
    texture: wgpu::Texture,
    buffer: wgpu::Buffer,
}

const IMAGE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

impl SceneImage {
    pub fn new(
        gpu: Arc<GpuContext>,
        bundle: &Bundle,
        size: (u32, u32),
    ) -> Result<Self, RenderError> {
        let painter = ScenePainter::new(Arc::clone(&gpu), bundle, IMAGE_FORMAT, size)?;
        let (texture, buffer) = Self::target(&gpu, size);
        Ok(Self {
            gpu,
            painter,
            size,
            texture,
            buffer,
        })
    }

    fn target(gpu: &GpuContext, size: (u32, u32)) -> (wgpu::Texture, wgpu::Buffer) {
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("scene-hors-ecran"),
            size: extent(size),
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: IMAGE_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("scene-lecture"),
            size: u64::from(row_bytes(size.0)) * u64::from(size.1.max(1)),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        (texture, buffer)
    }

    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    pub fn resize(&mut self, size: (u32, u32)) {
        if size != self.size {
            (self.texture, self.buffer) = Self::target(&self.gpu, size);
            self.size = size;
        }
    }

    pub fn update(&mut self, bundle: &Bundle, images: bool) -> Result<(), RenderError> {
        self.painter.update(bundle, images, self.size)
    }

    /// Dessine et lit l'image (attend la carte graphique).
    pub fn render(&mut self, stage: &Stage) -> Result<Picture, RenderError> {
        self.render_span(stage, None)
    }

    pub fn render_span(
        &mut self,
        stage: &Stage,
        span: Option<SceneSpan>,
    ) -> Result<Picture, RenderError> {
        let mut encoder = self
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        self.painter.paint(
            &mut encoder,
            &view(&self.texture),
            self.size,
            span,
            stage,
            None,
        );
        let row = row_bytes(self.size.0);
        encoder.copy_texture_to_buffer(
            self.texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &self.buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: None,
                },
            },
            extent(self.size),
        );
        self.gpu.queue.submit([encoder.finish()]);
        let slice = self.buffer.slice(..);
        let done = Arc::new(AtomicU64::new(0));
        let flag = Arc::clone(&done);
        slice.map_async(wgpu::MapMode::Read, move |r| {
            flag.store(if r.is_ok() { 1 } else { 2 }, Ordering::Release);
        });
        self.gpu
            .device
            .poll(wgpu::PollType::Wait)
            .map_err(|e| RenderError::Scene(e.to_string()))?;
        if done.load(Ordering::Acquire) != 1 {
            return Err(RenderError::Scene("lecture de l'image impossible".into()));
        }
        let data = slice.get_mapped_range();
        let mut rgba = Vec::with_capacity(self.size.0 as usize * self.size.1 as usize * 4);
        for line in data.chunks_exact(row as usize) {
            rgba.extend_from_slice(&line[..self.size.0 as usize * 4]);
        }
        drop(data);
        self.buffer.unmap();
        Ok(Picture {
            width: self.size.0,
            height: self.size.1,
            rgba,
        })
    }
}

/// Octets par ligne, alignés comme l'exige la carte graphique.
fn row_bytes(width: u32) -> u32 {
    (width.max(1) * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
}

/// Durée médiane d'une image (s), carte graphique comprise.
pub fn measure(
    gpu: &GpuContext,
    painter: &mut ScenePainter,
    size: (u32, u32),
    stage: &Stage,
    times: usize,
) -> f32 {
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("scene-mesure"),
        size: extent(size),
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: painter.format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let target = view(&texture);
    let mut timer = GpuTimer::new(gpu);
    let mut costs = Vec::new();
    // La première image prépare les textures : elle ne compte pas.
    for i in 0..=times.max(1) {
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let used = timer.ready();
        painter.paint(
            &mut encoder,
            &target,
            size,
            None,
            stage,
            used.then_some(&timer),
        );
        if used {
            timer.finish(gpu, &mut encoder);
        }
        let started = Instant::now();
        gpu.queue.submit([encoder.finish()]);
        if used {
            timer.submitted();
        }
        let _ = gpu.device.poll(wgpu::PollType::Wait);
        let cost = timer
            .take()
            .unwrap_or_else(|| started.elapsed().as_secs_f32());
        if i > 0 {
            costs.push(cost);
        }
    }
    costs.sort_by(f32::total_cmp);
    costs[costs.len() / 2]
}

/// Pourquoi un effet sur mesure est refusé à l'essai.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum TrialError {
    #[error("{0}")]
    Render(String),
    #[error("trop lent : {0:.0} ms pour une petite image")]
    Slow(f32),
    #[error("clignote {0} fois par seconde (3 au plus, à cause de l'épilepsie)")]
    Flashing(u32),
}

/// Essai caché d'une scène : petite image, deux secondes de musique et de souris simulées.
/// Refuse ce qui est trop lent, plante, ou clignote plus de trois fois par seconde.
#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
pub fn trial(gpu: &Arc<GpuContext>, bundle: &Bundle) -> Result<(), TrialError> {
    const SIZE: (u32, u32) = (160, 90);
    const FPS: u32 = 30;
    let failed = |e: RenderError| TrialError::Render(e.to_string());
    let mut image = SceneImage::new(Arc::clone(gpu), bundle, SIZE).map_err(failed)?;
    let mut stage = Stage::default();
    let mut light = Vec::new();
    let mut slowest = f32::MAX;
    for i in 0..FPS * 2 {
        let t = i as f32 / FPS as f32;
        let mut inputs = Inputs {
            dt: 1.0 / FPS as f32,
            hour: 14.0,
            mouse: Some((0.5 + 0.3 * t.sin(), 0.5)),
            ..Inputs::default()
        };
        inputs.sound.playing = true;
        inputs.sound.volume = 0.5;
        inputs.sound.bass = 0.5;
        inputs.sound.since_beat = t % 0.5;
        inputs.sound.beat = (-(t % 0.5) * 6.0).exp();
        inputs.sound.bands = [0.4; wp_scene::sound::BANDS];
        stage.advance(&bundle.scene, &inputs);
        let started = Instant::now();
        let picture = image.render(&stage).map_err(failed)?;
        // La plus rapide des images : les autres peuvent attendre un autre programme.
        slowest = slowest.min(started.elapsed().as_secs_f32() * 1000.0);
        if i == 5 && slowest > 60.0 {
            return Err(TrialError::Slow(slowest));
        }
        light.push(picture.mean(0.0, 1.0));
    }
    let changes = flashes(&light);
    // Deux inversions = un éclat ; deux secondes d'essai.
    if changes / 4 > 3 {
        return Err(TrialError::Flashing(changes / 4));
    }
    Ok(())
}

/// Nombre d'inversions de luminosité d'au moins 10 %, sur toute l'image.
fn flashes(light: &[[f32; 3]]) -> u32 {
    let mut turns = 0;
    let mut direction = 0i32;
    let mut extreme = None;
    for c in light {
        let v = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        let last = *extreme.get_or_insert(v);
        let moved = v - last;
        if direction >= 0 && v > last || direction <= 0 && v < last {
            // Même sens : l'extrême avance.
            if direction != 0 {
                extreme = Some(v);
                continue;
            }
        }
        if moved.abs() >= 0.10 {
            direction = if moved > 0.0 { 1 } else { -1 };
            turns += 1;
            extreme = Some(v);
        }
    }
    turns
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_floats() {
        assert_eq!(half(0.0), 0);
        assert_eq!(half(1.0), 0x3C00);
        assert_eq!(half(0.5), 0x3800);
    }

    #[test]
    fn halving_averages() {
        let data = [0, 0, 0, 255, 100, 0, 0, 255, 200, 0, 0, 255, 100, 0, 0, 255];
        assert_eq!(halve(&data, (2, 2), (1, 1)), [100, 0, 0, 255]);
    }

    #[test]
    fn flashes_are_counted() {
        let gray = |v: f32| [v; 3];
        let steady: Vec<_> = (0..60)
            .map(|i| gray(0.4 + 0.02 * (i as f32).sin()))
            .collect();
        assert_eq!(flashes(&steady), 0);
        let strobe: Vec<_> = (0..60)
            .map(|i| gray(f32::from(u8::from(i % 4 < 2))))
            .collect();
        assert!(flashes(&strobe) / 4 > 3, "{}", flashes(&strobe));
        let slow: Vec<_> = (0..60).map(|i| gray(i as f32 / 60.0)).collect();
        assert!(flashes(&slow) <= 1);
    }
}
