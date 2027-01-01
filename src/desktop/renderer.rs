use std::time::{Duration, Instant};

use bytemuck::{Pod, Zeroable};
use wgpu::util::DeviceExt;

use super::gpu::{self, Gpu, PipelineSpec, SCENE_FORMAT};
use super::ink::{InkPass, LYRICS_FORMAT};
use super::text::{ATLAS_H, ATLAS_W, Text};

pub const PICTURE: u32 = 512;
const LEVELS: usize = 4;

const SCENERY_STEP: u32 = 8;
const KEPT_KIND: f32 = 3.0;
const BLUR_EVERY: Duration = Duration::from_millis(15);

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable, Default)]
pub struct Quad {
    pub rect: [f32; 4],
    pub shape: [f32; 4],
    pub fill: [f32; 4],
    pub stroke: [f32; 4],
    pub shade: [f32; 4],
    pub clip: [f32; 4],
    pub extra: [f32; 4],
    pub mat: [f32; 4],
    pub edge: [f32; 4],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable, Default)]
pub struct GlyphInst {
    pub rect: [f32; 4],
    pub uv: [f32; 4],
    pub lit: [f32; 4],
    pub dim: [f32; 4],
    pub params: [f32; 4],
    pub clip: [f32; 4],
    pub flags: [f32; 4],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable, Default)]
pub struct SceneryUniform {
    pub frame: [f32; 4],
    pub look: [f32; 4],
    pub mode: [f32; 4],
    pub seeds: [[f32; 4]; 3],
    pub drift: [[f32; 4]; 2],
    pub now: [[f32; 4]; 6],
    pub before: [[f32; 4]; 6],
}

impl SceneryUniform {
    fn only_drifted(&self, last: &Self) -> bool {
        Self { seeds: last.seeds, drift: last.drift, ..*self } == *last
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable, Default)]
struct Globals {
    screen: [f32; 2],
    atlas: [f32; 2],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable, Default)]
struct PostUniform {
    texel: [f32; 2],
    spread: f32,
    dim: f32,
    clip: [f32; 4],
    shape: [f32; 4],
    fade: [f32; 4],
}

impl PostUniform {
    fn plain(texel: [f32; 2], spread: f32, dim: f32) -> Self {
        Self {
            texel,
            spread,
            dim,
            ..Default::default()
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PostMask {
    pub clip: [f32; 4],
    pub radius: f32,
    pub opacity: f32,
    pub fade: [bool; 4],
    pub feather: f32,
}

#[derive(Default)]
pub struct Layer {
    pub quads: Vec<Quad>,
    pub glyphs: Vec<GlyphInst>,
    pub chunks: Vec<(usize, usize)>,
}

impl Layer {
    pub fn chunk(&mut self) {
        let mark = (self.quads.len(), self.glyphs.len());
        if self.chunks.last() != Some(&mark) {
            self.chunks.push(mark);
        }
    }

    fn ranges(&self) -> Vec<(std::ops::Range<u32>, std::ops::Range<u32>)> {
        let mut starts = self.chunks.clone();
        if starts.first() != Some(&(0, 0)) {
            starts.insert(0, (0, 0));
        }
        let mut out = Vec::new();
        for (i, &(q, g)) in starts.iter().enumerate() {
            let (qe, ge) = starts.get(i + 1).copied().unwrap_or((self.quads.len(), self.glyphs.len()));
            if qe > q || ge > g {
                out.push((q as u32..qe as u32, g as u32..ge as u32));
            }
        }
        out
    }

    pub fn clear(&mut self) {
        self.quads.clear();
        self.glyphs.clear();
        self.chunks.clear();
    }

    pub fn mark(&self) -> (usize, usize) {
        (self.quads.len(), self.glyphs.len())
    }

    pub fn rewind(&mut self, to: (usize, usize)) {
        self.quads.truncate(to.0);
        self.glyphs.truncate(to.1);
        self.chunks.retain(|c| c.0 <= to.0 && c.1 <= to.1);
    }

    pub fn since(&self, from: (usize, usize)) -> (Vec<Quad>, Vec<GlyphInst>) {
        (self.quads[from.0.min(self.quads.len())..].to_vec(), self.glyphs[from.1.min(self.glyphs.len())..].to_vec())
    }

    pub fn replay(&mut self, (quads, glyphs): &(Vec<Quad>, Vec<GlyphInst>)) {
        self.quads.extend_from_slice(quads);
        self.glyphs.extend_from_slice(glyphs);
    }

    pub fn fade(&mut self, from: (usize, usize), k: f32) {
        if k >= 1.0 {
            return;
        }
        for q in self.quads.iter_mut().skip(from.0) {
            if q.shape[3] > 0.0 {
                q.shape[3] *= k;
                if k <= 0.0 {
                    q.fill[3] = 0.0;
                }
            } else {
                q.fill[3] *= k;
            }
            q.stroke[3] *= k;
            q.shade[3] *= k;
            q.mat[1] *= k;
            if q.extra[0] > 0.5 {
                q.extra[1] *= k;
            }
        }
        for g in self.glyphs.iter_mut().skip(from.1) {
            g.lit[3] *= k;
            g.dim[3] *= k;
        }
    }

    pub fn slide(&mut self, from: (usize, usize), (dx, dy): (f32, f32)) {
        for q in self.quads.iter_mut().skip(from.0) {
            q.rect[0] += dx;
            q.rect[1] += dy;
        }
        for g in self.glyphs.iter_mut().skip(from.1) {
            g.rect[0] += dx;
            g.rect[1] += dy;
        }
    }

    pub fn transform(&mut self, from: (usize, usize), origin: (f32, f32), scale: f32, shift: (f32, f32)) {
        if scale == 1.0 && shift == (0.0, 0.0) {
            return;
        }
        let map = |x: f32, y: f32| [origin.0 + (x - origin.0) * scale + shift.0, origin.1 + (y - origin.1) * scale + shift.1];
        let rect = |r: [f32; 4]| {
            let [x, y] = map(r[0], r[1]);
            [x, y, r[2] * scale, r[3] * scale]
        };
        let clip = |c: [f32; 4]| {
            let ([x0, y0], [x1, y1]) = (map(c[0], c[1]), map(c[2], c[3]));
            [x0, y0, x1, y1]
        };
        for q in self.quads.iter_mut().skip(from.0) {
            q.rect = rect(q.rect);
            q.clip = clip(q.clip);
            q.shape[0] *= scale;
            q.shape[2] *= scale;
            q.shade[2] *= scale;
        }
        for g in self.glyphs.iter_mut().skip(from.1) {
            g.rect = rect(g.rect);
            g.clip = clip(g.clip);
        }
    }
}

#[derive(Default)]
pub struct Frame {
    pub lyrics: super::lyrics::Drawing,
    pub lyrics_dirty: bool,
    pub scene: Layer,
    pub overlay: Layer,
    pub blur: f32,
    pub dim: f32,
    pub scenery: SceneryUniform,
    pub scenery_step: u32,
    pub scenery_every: Duration,
    pub mask: Option<PostMask>,
    pub intro: Option<IntroDraw>,
    pub posters: super::posters::Uploads,
}

#[derive(Default)]
struct Kept {
    view: Option<wgpu::TextureView>,
    held: Option<(Quad, u64)>,
    seen: Option<Quad>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IntroLogo {
    pub rect: [f32; 4],
    pub opacity: f32,
    pub blur: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IntroDraw {
    pub center: [f32; 2],
    pub radius: f32,
    pub edge: f32,
    pub wave: f32,
    pub glow: f32,
    pub logo: Option<IntroLogo>,
    pub dark: bool,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable, Default)]
struct IntroUniform {
    screen: [f32; 4],
    reveal: [f32; 4],
    wave: [f32; 4],
    logo: [f32; 4],
    look: [f32; 4],
}

const INTRO_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

struct IntroFrames {
    video: Video,
    keyed: wgpu::TextureView,
    small: wgpu::TextureView,
    key_group: wgpu::BindGroup,
    down_group: wgpu::BindGroup,
}

impl IntroFrames {
    fn new(device: &wgpu::Device, sampler: &wgpu::Sampler, layouts: (&wgpu::BindGroupLayout, &wgpu::BindGroupLayout), (w, h): (u32, u32)) -> Self {
        let video = Video::new(device, w, h);
        let keyed = gpu::target(device, "intro-keyed", w, h, INTRO_FORMAT);
        let small = gpu::target(device, "intro-small", (w / 4).max(8), (h / 4).max(8), INTRO_FORMAT);
        let group = |layout, binding, view| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("intro-prep"),
                layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding,
                        resource: wgpu::BindingResource::TextureView(view),
                    },
                ],
            })
        };
        let key_group = group(layouts.0, 4, &video.view);
        let down_group = group(layouts.1, 5, &keyed);
        Self {
            video,
            keyed,
            small,
            key_group,
            down_group,
        }
    }
}

struct IntroGpu {
    layout: wgpu::BindGroupLayout,
    key_layout: wgpu::BindGroupLayout,
    down_layout: wgpu::BindGroupLayout,
    reveal: wgpu::RenderPipeline,
    logo: wgpu::RenderPipeline,
    key: wgpu::RenderPipeline,
    down: wgpu::RenderPipeline,
    uniform: wgpu::Buffer,
    frames: IntroFrames,
    fresh: bool,
    stage: Option<((u32, u32), wgpu::TextureView)>,
    group: Option<((u32, u32), bool, wgpu::BindGroup)>,
}

impl IntroGpu {
    fn new(device: &wgpu::Device, surface_format: wgpu::TextureFormat, sampler: &wgpu::Sampler) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("intro"),
            entries: &[
                gpu::uniform_entry(0),
                gpu::sampler_entry(1),
                gpu::texture_entry(2),
                gpu::texture_entry(3),
                gpu::texture_entry(5),
                gpu::texture_entry(6),
            ],
        });
        let prep_layout = |binding| {
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("intro-prep"),
                entries: &[gpu::sampler_entry(1), gpu::texture_entry(binding)],
            })
        };
        let key_layout = prep_layout(4);
        let down_layout = prep_layout(5);
        let make = |label, source: &str, layout: &wgpu::BindGroupLayout, format, blend| {
            let shader = gpu::shader(device, label, source);
            gpu::pipeline(
                device,
                PipelineSpec {
                    label,
                    shader: &shader,
                    layouts: &[layout],
                    buffers: &[],
                    format,
                    blend,
                    fragment: "fs",
                },
            )
        };
        let reveal = make("reveal", include_str!("shaders/reveal.wgsl"), &layout, surface_format, None);
        let logo = make("intro-logo", include_str!("shaders/intro.wgsl"), &layout, surface_format, gpu::premultiplied());
        let key = make("intro-key", include_str!("shaders/intro_key.wgsl"), &key_layout, INTRO_FORMAT, None);
        let down = make("intro-down", include_str!("shaders/intro_down.wgsl"), &down_layout, INTRO_FORMAT, None);
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("intro"),
            size: std::mem::size_of::<IntroUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let frames = IntroFrames::new(device, sampler, (&key_layout, &down_layout), (2, 2));
        Self {
            layout,
            key_layout,
            down_layout,
            reveal,
            logo,
            key,
            down,
            uniform,
            frames,
            fresh: false,
            stage: None,
            group: None,
        }
    }

    fn set_frame(&mut self, gpu: &Gpu, sampler: &wgpu::Sampler, frame: &crate::covers::player::Frame) {
        if (self.frames.video.width, self.frames.video.height) != (frame.width, frame.height) {
            self.frames = IntroFrames::new(&gpu.device, sampler, (&self.key_layout, &self.down_layout), (frame.width, frame.height));
            self.group = None;
        }
        self.frames.video.write(&gpu.queue, frame);
        self.fresh = true;
    }

    fn prepare(&mut self, encoder: &mut wgpu::CommandEncoder) {
        if !std::mem::take(&mut self.fresh) {
            return;
        }
        let f = &self.frames;
        for (target, pipe, group, label) in [(&f.keyed, &self.key, &f.key_group, "intro-key"), (&f.small, &self.down, &f.down_group, "intro-down")] {
            let mut pass = begin(encoder, target, label);
            pass.set_pipeline(pipe);
            pass.set_bind_group(0, group, &[]);
            pass.draw(0..3, 0..1);
        }
    }

    fn bind(&mut self, device: &wgpu::Device, sampler: &wgpu::Sampler, t: &Targets, staged: bool) {
        if staged && self.stage.as_ref().is_none_or(|s| s.0 != t.size) {
            self.stage = Some((t.size, gpu::target(device, "intro-stage", t.size.0, t.size.1, SCENE_FORMAT)));
            self.group = None;
        }
        if self.group.as_ref().is_some_and(|g| (g.0, g.1) == (t.size, staged)) {
            return;
        }
        let front = self.stage.as_ref().filter(|_| staged).map_or(&t.scene, |s| &s.1);
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("intro"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.uniform.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(front),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&t.scenery),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::TextureView(&self.frames.keyed),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: wgpu::BindingResource::TextureView(&self.frames.small),
                },
            ],
        });
        self.group = Some((t.size, staged, group));
    }
}

struct Pipelines {
    scenery: wgpu::RenderPipeline,
    copy_scene: wgpu::RenderPipeline,
    copy_surface: wgpu::RenderPipeline,
    down: wgpu::RenderPipeline,
    up: wgpu::RenderPipeline,
    quad_scene: wgpu::RenderPipeline,
    quad_surface: wgpu::RenderPipeline,
    quad_kept: wgpu::RenderPipeline,
    glyph_scene: wgpu::RenderPipeline,
    glyph_surface: wgpu::RenderPipeline,
}

struct Targets {
    size: (u32, u32),
    step: u32,
    quad_kept: wgpu::BindGroup,
    drawn: Option<(SceneryUniform, Instant)>,
    glass: Option<(f32, Instant)>,
    scenery: wgpu::TextureView,
    scene: wgpu::TextureView,
    levels: Vec<(wgpu::TextureView, (u32, u32))>,
    scenery_copy: wgpu::BindGroup,
    scene_copy: (wgpu::Buffer, wgpu::BindGroup),
    down: Vec<(wgpu::Buffer, wgpu::BindGroup)>,
    up: Vec<(wgpu::Buffer, wgpu::BindGroup)>,
    quad_scene: wgpu::BindGroup,
    quad_blur: wgpu::BindGroup,
    quad_plain: wgpu::BindGroup,
    lyrics: wgpu::Texture,
}

pub struct Renderer {
    pipes: Pipelines,
    globals: wgpu::Buffer,
    scenery_buf: wgpu::Buffer,
    sampler: wgpu::Sampler,
    post_layout: wgpu::BindGroupLayout,
    quad_layout: wgpu::BindGroupLayout,
    glyph_group: wgpu::BindGroup,
    atlas: wgpu::Texture,
    picture: wgpu::Texture,
    picture_view: wgpu::TextureView,
    scenery_group: wgpu::BindGroup,
    targets: Option<Targets>,
    quad_buf: (wgpu::Buffer, usize),
    glyph_buf: (wgpu::Buffer, usize),
    atlas_generation: u64,
    lyrics_stale: bool,
    video: [Video; 6],
    video_changed: bool,
    posters: Option<(wgpu::Texture, wgpu::TextureView)>,
    intro: Option<IntroGpu>,
    ink: InkPass,
    kept: [Kept; 2],
    blank: wgpu::TextureView,
    covers: u64,
    quads: Vec<Quad>,
    glyphs: Vec<GlyphInst>,
}

fn texture(device: &wgpu::Device, label: &str, w: u32, h: u32, format: wgpu::TextureFormat) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    })
}

pub fn cover_texture(img: &image::RgbaImage) -> image::RgbaImage {
    let mut out = image::imageops::resize(img, PICTURE, PICTURE, image::imageops::FilterType::Triangle);
    for p in out.pixels_mut() {
        let a = p[3] as f32 / 255.0;
        for c in 0..3 {
            p[c] = (p[c] as f32 * a).round() as u8;
        }
    }
    out
}

fn upload(queue: &wgpu::Queue, tex: &wgpu::Texture, x: u32, y: u32, w: u32, h: u32, data: &[u8]) {
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: tex,
            mip_level: 0,
            origin: wgpu::Origin3d { x, y, z: 0 },
            aspect: wgpu::TextureAspect::All,
        },
        data,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(w * 4),
            rows_per_image: Some(h),
        },
        wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
    );
}

fn upload_r8(queue: &wgpu::Queue, tex: &wgpu::Texture, (x, y): (u32, u32), (w, h): (u32, u32), data: &[u8]) {
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: tex,
            mip_level: 0,
            origin: wgpu::Origin3d { x, y, z: 0 },
            aspect: wgpu::TextureAspect::All,
        },
        data,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(w),
            rows_per_image: Some(h),
        },
        wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
    );
}

struct Video {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    width: u32,
    height: u32,
}

impl Video {
    fn new(device: &wgpu::Device, width: u32, height: u32) -> Self {
        let texture = texture(device, "video", width.max(2), (height.max(2) / 2) * 3, wgpu::TextureFormat::R8Unorm);
        let view = texture.create_view(&Default::default());
        Self { texture, view, width, height }
    }

    fn write(&self, queue: &wgpu::Queue, frame: &crate::covers::player::Frame) {
        let (w, h) = (self.width, self.height);
        let y = (w * h) as usize;
        let c = y / 4;
        if frame.data.len() < y + 2 * c {
            return;
        }
        upload_r8(queue, &self.texture, (0, 0), (w, h), &frame.data[..y]);
        upload_r8(queue, &self.texture, (0, h), (w / 2, h / 2), &frame.data[y..y + c]);
        upload_r8(queue, &self.texture, (w / 2, h), (w / 2, h / 2), &frame.data[y + c..y + 2 * c]);
    }
}

fn instance_layout<T>(attrs: &[wgpu::VertexAttribute]) -> wgpu::VertexBufferLayout<'_> {
    wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<T>() as u64,
        step_mode: wgpu::VertexStepMode::Instance,
        attributes: attrs,
    }
}

const SEVEN: [wgpu::VertexAttribute; 7] = wgpu::vertex_attr_array![
    0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4, 5 => Float32x4, 6 => Float32x4
];

const NINE: [wgpu::VertexAttribute; 9] = wgpu::vertex_attr_array![
    0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4, 5 => Float32x4, 6 => Float32x4, 7 => Float32x4, 8 => Float32x4
];

impl Renderer {
    pub fn new(gpu: &Gpu) -> Self {
        let device = &gpu.device;
        let surface_format = gpu.config.format;
        let sampler = gpu::linear_sampler(device);
        let post_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("post"),
            entries: &[gpu::uniform_entry(0), gpu::texture_entry(1), gpu::sampler_entry(2)],
        });
        let quad_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("quad"),
            entries: &[
                gpu::uniform_entry(0),
                gpu::texture_entry(1),
                gpu::sampler_entry(2),
                gpu::texture_entry(3),
                gpu::texture_entry(4),
                gpu::texture_entry(5),
                gpu::texture_entry(6),
                gpu::texture_entry(7),
                gpu::texture_entry(8),
                gpu::texture_entry(9),
                gpu::texture_entry(10),
                gpu::texture_entry(11),
                gpu::texture_entry(12),
                gpu::texture_entry(13),
            ],
        });
        let glyph_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("glyph"),
            entries: &[gpu::uniform_entry(0), gpu::texture_entry(1), gpu::sampler_entry(2)],
        });
        let scenery_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("scenery"),
            entries: &[gpu::uniform_entry(0)],
        });
        let post = gpu::shader(device, "post", include_str!("shaders/post.wgsl"));
        let quad = gpu::shader(device, "quad", include_str!("shaders/quad.wgsl"));
        let glyph = gpu::shader(device, "glyph", include_str!("shaders/glyph.wgsl"));
        let scenery = gpu::shader(device, "scenery", include_str!("shaders/scenery.wgsl"));
        let quad_attrs = [instance_layout::<Quad>(&NINE)];
        let glyph_attrs = [instance_layout::<GlyphInst>(&SEVEN)];
        let make = |label: &'static str, shader: &wgpu::ShaderModule, layout: &wgpu::BindGroupLayout, buffers: &[wgpu::VertexBufferLayout], format, blend, fragment: &'static str| {
            gpu::pipeline(
                device,
                PipelineSpec {
                    label,
                    shader,
                    layouts: &[layout],
                    buffers,
                    format,
                    blend,
                    fragment,
                },
            )
        };
        let pipes = Pipelines {
            scenery: make("scenery", &scenery, &scenery_layout, &[], SCENE_FORMAT, None, "fs"),
            copy_scene: make("copy-scene", &post, &post_layout, &[], SCENE_FORMAT, None, "fs_copy"),
            copy_surface: make("copy-surface", &post, &post_layout, &[], surface_format, None, "fs_final"),
            down: make("down", &post, &post_layout, &[], SCENE_FORMAT, None, "fs_down"),
            up: make("up", &post, &post_layout, &[], SCENE_FORMAT, None, "fs_up"),
            quad_scene: make("quad-scene", &quad, &quad_layout, &quad_attrs, SCENE_FORMAT, gpu::premultiplied(), "fs"),
            quad_surface: make("quad-surface", &quad, &quad_layout, &quad_attrs, surface_format, gpu::premultiplied(), "fs"),
            quad_kept: make("quad-kept", &quad, &quad_layout, &quad_attrs, LYRICS_FORMAT, None, "fs"),
            glyph_scene: make("glyph-scene", &glyph, &glyph_layout, &glyph_attrs, SCENE_FORMAT, gpu::premultiplied(), "fs"),
            glyph_surface: make("glyph-surface", &glyph, &glyph_layout, &glyph_attrs, surface_format, gpu::premultiplied(), "fs"),
        };
        let globals = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("globals"),
            size: std::mem::size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let scenery_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("scenery"),
            size: std::mem::size_of::<SceneryUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let atlas = texture(device, "atlas", ATLAS_W, ATLAS_H, wgpu::TextureFormat::Rgba8Unorm);
        let atlas_view = atlas.create_view(&Default::default());
        let glyph_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("glyph"),
            layout: &glyph_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: globals.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&atlas_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });
        let picture = texture(device, "picture", PICTURE * 2, PICTURE, wgpu::TextureFormat::Rgba8Unorm);
        let picture_view = picture.create_view(&Default::default());
        upload(&gpu.queue, &picture, 0, 0, PICTURE * 2, PICTURE, &vec![0u8; (PICTURE * PICTURE * 8) as usize]);
        let scenery_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("scenery"),
            layout: &scenery_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: scenery_buf.as_entire_binding(),
            }],
        });
        let instance_buffer = |label: &str, size: usize| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: size as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let ink = InkPass::new(device, &sampler);
        Self {
            ink,
            kept: Default::default(),
            blank: gpu::target(device, "blank", 1, 1, LYRICS_FORMAT),
            covers: 0,
            quads: Vec::new(),
            glyphs: Vec::new(),
            pipes,
            globals,
            scenery_buf,
            sampler,
            post_layout,
            quad_layout,
            glyph_group,
            atlas,
            picture,
            picture_view,
            scenery_group,
            targets: None,
            quad_buf: (instance_buffer("quads", 1 << 16), 1 << 16),
            glyph_buf: (instance_buffer("glyphs", 1 << 18), 1 << 18),
            atlas_generation: 0,
            lyrics_stale: true,
            video: std::array::from_fn(|_| Video::new(device, 2, 2)),
            video_changed: false,
            posters: None,
            intro: None,
        }
    }

    fn load_posters(&mut self, gpu: &Gpu, uploads: &mut super::posters::Uploads) {
        if std::mem::take(&mut uploads.release) && self.posters.take().is_some() {
            for video in &mut self.video[4..] {
                *video = Video::new(&gpu.device, 2, 2);
            }
            self.video_changed = true;
        }
        for (tile, img) in uploads.fresh.drain(..) {
            if self.posters.is_none() {
                let (w, h) = super::posters::SIZE;
                let tex = texture(&gpu.device, "posters", w, h, wgpu::TextureFormat::Rgba8Unorm);
                let view = tex.create_view(&Default::default());
                self.posters = Some((tex, view));
                self.video_changed = true;
            }
            if let Some((tex, _)) = self.posters.as_ref() {
                let (x, y) = super::posters::origin(tile);
                upload(&gpu.queue, tex, x, y, img.width(), img.height(), img.as_raw());
            }
        }
    }

    pub fn set_cover(&mut self, gpu: &Gpu, texture: &image::RgbaImage, slot: u32) {
        upload(&gpu.queue, &self.picture, PICTURE * slot.min(1), 0, PICTURE, PICTURE, texture.as_raw());
        self.covers += 1;
    }

    fn post_group(&self, device: &wgpu::Device, view: &wgpu::TextureView, uniform: PostUniform) -> (wgpu::Buffer, wgpu::BindGroup) {
        let buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("post"),
            contents: bytemuck::bytes_of(&uniform),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("post"),
            layout: &self.post_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        });
        (buf, group)
    }

    fn quad_group(&self, device: &wgpu::Device, backdrop: &wgpu::TextureView, lyrics: &wgpu::TextureView, kept: bool) -> wgpu::BindGroup {
        let covers = [0, 1].map(|i: usize| self.kept[i].view.as_ref().filter(|_| kept).unwrap_or(&self.blank));
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("quad"),
            layout: &self.quad_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.globals.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(backdrop),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&self.picture_view),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(lyrics),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::TextureView(&self.video[0].view),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: wgpu::BindingResource::TextureView(&self.video[1].view),
                },
                wgpu::BindGroupEntry {
                    binding: 7,
                    resource: wgpu::BindingResource::TextureView(&self.video[2].view),
                },
                wgpu::BindGroupEntry {
                    binding: 8,
                    resource: wgpu::BindingResource::TextureView(&self.video[3].view),
                },
                wgpu::BindGroupEntry {
                    binding: 9,
                    resource: wgpu::BindingResource::TextureView(covers[0]),
                },
                wgpu::BindGroupEntry {
                    binding: 10,
                    resource: wgpu::BindingResource::TextureView(covers[1]),
                },
                wgpu::BindGroupEntry {
                    binding: 11,
                    resource: wgpu::BindingResource::TextureView(&self.video[4].view),
                },
                wgpu::BindGroupEntry {
                    binding: 12,
                    resource: wgpu::BindingResource::TextureView(&self.video[5].view),
                },
                wgpu::BindGroupEntry {
                    binding: 13,
                    resource: wgpu::BindingResource::TextureView(self.posters.as_ref().map_or(&self.blank, |p| &p.1)),
                },
            ],
        })
    }

    fn rebind_quads(&mut self, device: &wgpu::Device) {
        self.video_changed = false;
        let Some(t) = self.targets.as_ref() else { return };
        let lyrics_view = t.lyrics.create_view(&Default::default());
        let quad_scene = self.quad_group(device, &t.scenery, &lyrics_view, true);
        let quad_blur = self.quad_group(device, &t.levels[0].0, &lyrics_view, true);
        let quad_plain = self.quad_group(device, &t.scene, &lyrics_view, true);
        let quad_kept = self.quad_group(device, &t.scenery, &lyrics_view, false);
        if let Some(t) = self.targets.as_mut() {
            t.quad_kept = quad_kept;
            t.quad_scene = quad_scene;
            t.quad_blur = quad_blur;
            t.quad_plain = quad_plain;
        }
    }

    pub fn set_video(&mut self, gpu: &Gpu, slot: u32, frame: &crate::covers::player::Frame) {
        let (w, h) = (frame.width, frame.height);
        let slot = slot.min(5) as usize;
        if (self.video[slot].width, self.video[slot].height) != (w, h) {
            self.video[slot] = Video::new(&gpu.device, w, h);
            self.video_changed = true;
        }
        self.video[slot].write(&gpu.queue, frame);
        if slot < 4 {
            self.covers += 1;
        }
    }

    pub fn set_intro_frame(&mut self, gpu: &Gpu, frame: &crate::covers::player::Frame) {
        let sampler = &self.sampler;
        let intro = self.intro.get_or_insert_with(|| IntroGpu::new(&gpu.device, gpu.config.format, sampler));
        intro.set_frame(gpu, sampler, frame);
    }

    fn ensure_targets(&mut self, device: &wgpu::Device, size: (u32, u32), step: u32) {
        if self.targets.as_ref().is_some_and(|t| t.size == size && t.step == step) {
            return;
        }
        let (w, h) = (size.0.max(1), size.1.max(1));
        self.kept = Default::default();
        let scenery = gpu::target(device, "scenery", w.div_ceil(step), h.div_ceil(step), SCENE_FORMAT);
        let scene = gpu::target(device, "scene", w, h, SCENE_FORMAT);
        let mut levels = Vec::new();
        let (mut lw, mut lh) = (w, h);
        for i in 0..LEVELS {
            lw = lw.div_ceil(2).max(1);
            lh = lh.div_ceil(2).max(1);
            levels.push((gpu::target(device, &format!("blur-{i}"), lw, lh, SCENE_FORMAT), (lw, lh)));
        }
        let texel = [1.0 / w as f32, 1.0 / h as f32];
        let scenery_copy = self.post_group(device, &scenery, PostUniform::plain(texel, 0.0, 1.0)).1;
        let scene_copy = self.post_group(device, &scene, PostUniform::plain(texel, 0.0, 1.0));
        let mut down = Vec::new();
        for i in 0..LEVELS {
            let (src, (sw, sh)) = if i == 0 { (&scene, (w, h)) } else { (&levels[i - 1].0, levels[i - 1].1) };
            down.push(self.post_group(device, src, PostUniform::plain([1.0 / sw as f32, 1.0 / sh as f32], 1.0, 1.0)));
        }
        let mut up = Vec::new();
        for i in (1..LEVELS).rev() {
            let (src, (sw, sh)) = (&levels[i].0, levels[i].1);
            up.push(self.post_group(device, src, PostUniform::plain([1.0 / sw as f32, 1.0 / sh as f32], 1.0, 1.0)));
        }
        let lyrics = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("lyrics"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: LYRICS_FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let lyrics_view = lyrics.create_view(&Default::default());
        let quad_scene = self.quad_group(device, &scenery, &lyrics_view, true);
        let quad_blur = self.quad_group(device, &levels[0].0, &lyrics_view, true);
        let quad_plain = self.quad_group(device, &scene, &lyrics_view, true);
        let quad_kept = self.quad_group(device, &scenery, &lyrics_view, false);
        self.video_changed = false;
        self.targets = Some(Targets {
            size,
            step,
            quad_kept,
            drawn: None,
            glass: None,
            scenery,
            scene,
            levels,
            scenery_copy,
            scene_copy,
            down,
            up,
            quad_scene,
            quad_blur,
            quad_plain,
            lyrics,
        });
        self.lyrics_stale = true;
    }

    fn ensure_capacity(device: &wgpu::Device, buf: &mut (wgpu::Buffer, usize), bytes: usize, label: &str) {
        if bytes <= buf.1 {
            return;
        }
        let size = bytes.next_power_of_two();
        *buf = (
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: size as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            size,
        );
    }

    pub fn render(&mut self, gpu: &Gpu, frame: &mut Frame, text: &mut Text, view: &wgpu::TextureView) {
        let device = &gpu.device;
        let queue = &gpu.queue;
        let size = gpu.size();
        self.load_posters(gpu, &mut frame.posters);
        self.ensure_targets(device, size, if frame.scenery_step == 0 { SCENERY_STEP } else { frame.scenery_step });
        let mut quads = std::mem::take(&mut self.quads);
        quads.clear();
        quads.extend(frame.scene.quads.iter().chain(frame.overlay.quads.iter()));
        let mut glyphs = std::mem::take(&mut self.glyphs);
        glyphs.clear();
        glyphs.extend(frame.scene.glyphs.iter().chain(frame.overlay.glyphs.iter()));
        let fresh_covers = self.keep_covers(device, &mut quads, frame.scene.quads.len(), size);
        let blurred = frame.blur > 0.001;
        let now = Instant::now();
        let glass = self.targets.as_ref().and_then(|t| t.glass);
        let blur_kept = glass.is_some_and(|(blur, at)| blur == frame.blur && now.saturating_duration_since(at) < BLUR_EVERY);
        let opaque = frame.scenery.look[2] >= 1.0;
        let direct = frame.intro.is_none() && frame.mask.is_none() && (!blurred || blur_kept) && (frame.dim >= 1.0 || opaque);
        if !direct && let Some(t) = self.targets.as_mut() {
            t.glass = blurred.then_some((frame.blur, now));
        }
        let shade = (direct && frame.dim < 1.0).then(|| {
            quads.push(Quad {
                rect: [0.0, 0.0, size.0 as f32, size.1 as f32],
                fill: [0.0, 0.0, 0.0, 1.0 - frame.dim],
                clip: super::paint::NO_CLIP,
                ..Default::default()
            });
            quads.len() - 1
        });
        if self.video_changed {
            self.rebind_quads(device);
        }
        if text.atlas.generation != self.atlas_generation {
            self.atlas_generation = text.atlas.generation;
        }
        for (x, y, w, h, data) in text.take_uploads() {
            upload(queue, &self.atlas, x, y, w, h, &data);
        }
        queue.write_buffer(
            &self.globals,
            0,
            bytemuck::bytes_of(&Globals {
                screen: [size.0 as f32, size.1 as f32],
                atlas: [ATLAS_W as f32, ATLAS_H as f32],
            }),
        );
        let moved = match self.targets.as_ref().and_then(|t| t.drawn) {
            Some((last, at)) => {
                let early = now.saturating_duration_since(at) < frame.scenery_every.mul_f64(0.9);
                frame.scenery != last && !(early && frame.scenery.only_drifted(&last))
            }
            None => true,
        };
        if moved {
            queue.write_buffer(&self.scenery_buf, 0, bytemuck::bytes_of(&frame.scenery));
            if let Some(t) = self.targets.as_mut() {
                t.drawn = Some((frame.scenery, now));
            }
        }
        Self::ensure_capacity(device, &mut self.quad_buf, std::mem::size_of_val(quads.as_slice()), "quads");
        Self::ensure_capacity(device, &mut self.glyph_buf, std::mem::size_of_val(glyphs.as_slice()), "glyphs");
        if !quads.is_empty() {
            queue.write_buffer(&self.quad_buf.0, 0, bytemuck::cast_slice(&quads));
        }
        if !glyphs.is_empty() {
            queue.write_buffer(&self.glyph_buf.0, 0, bytemuck::cast_slice(&glyphs));
        }
        let Some(t) = self.targets.as_ref() else { return };
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("frame") });
        let redraw_lyrics = frame.lyrics_dirty || self.lyrics_stale;
        if let Some(batch) = frame.lyrics.batch.as_mut() {
            self.ink.load(queue, &mut batch.uploads);
            if redraw_lyrics {
                self.lyrics_stale = false;
                self.ink.draw(gpu, &mut encoder, batch, &t.lyrics);
            }
        }
        if redraw_lyrics && let Some(img) = frame.lyrics.image.as_ref() {
            self.lyrics_stale = false;
            let w = img.width.min(size.0.max(1));
            let h = img.height.min(size.1.max(1));
            if w > 0 && h > 0 && img.pixels.len() >= (img.width * img.height * 4) as usize {
                queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &t.lyrics,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    &img.pixels,
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(img.width * 4),
                        rows_per_image: Some(img.height),
                    },
                    wgpu::Extent3d {
                        width: w,
                        height: h,
                        depth_or_array_layers: 1,
                    },
                );
            }
        }
        if moved {
            let mut pass = begin(&mut encoder, &t.scenery, "scenery");
            pass.set_pipeline(&self.pipes.scenery);
            pass.set_bind_group(0, &self.scenery_group, &[]);
            pass.draw(0..3, 0..1);
        }
        for (kept, at) in self.kept.iter().zip(fresh_covers) {
            let (Some(view), Some(at)) = (kept.view.as_ref(), at) else { continue };
            let stride = std::mem::size_of::<Quad>() as u64;
            let mut pass = begin(&mut encoder, view, "cover");
            pass.set_pipeline(&self.pipes.quad_kept);
            pass.set_bind_group(0, &t.quad_kept, &[]);
            pass.set_vertex_buffer(0, self.quad_buf.0.slice(at as u64 * stride..(at as u64 + 1) * stride));
            pass.draw(0..4, 0..1);
        }
        if !direct {
            queue.write_buffer(
                &t.scene_copy.0,
                0,
                bytemuck::bytes_of(&post_final([1.0 / size.0 as f32, 1.0 / size.1 as f32], frame.dim, frame.mask)),
            );
            let mut pass = begin(&mut encoder, &t.scene, "scene");
            pass.set_pipeline(&self.pipes.copy_scene);
            pass.set_bind_group(0, &t.scenery_copy, &[]);
            pass.draw(0..3, 0..1);
            self.draw_layer(&mut pass, &frame.scene, 0, 0, &t.quad_scene, false);
        }
        if blurred && !direct {
            let spread = 0.5 + frame.blur.clamp(0.0, 1.0) * 2.5;
            for (buf, _) in t.down.iter().chain(t.up.iter()) {
                queue.write_buffer(buf, 8, bytemuck::bytes_of(&spread));
            }
            for i in 0..LEVELS {
                let mut pass = begin(&mut encoder, &t.levels[i].0, "down");
                pass.set_pipeline(&self.pipes.down);
                pass.set_bind_group(0, &t.down[i].1, &[]);
                pass.draw(0..3, 0..1);
            }
            for (k, i) in (0..LEVELS - 1).rev().enumerate() {
                let mut pass = begin(&mut encoder, &t.levels[i].0, "up");
                pass.set_pipeline(&self.pipes.up);
                pass.set_bind_group(0, &t.up[k].1, &[]);
                pass.draw(0..3, 0..1);
            }
        }
        let staged = frame.dim < 1.0 || !frame.overlay.quads.is_empty() || !frame.overlay.glyphs.is_empty();
        if let (Some(draw), Some(g)) = (frame.intro, self.intro.as_mut()) {
            g.prepare(&mut encoder);
            g.bind(device, &self.sampler, t, staged);
            queue.write_buffer(&g.uniform, 0, bytemuck::bytes_of(&intro_uniform(&draw, size)));
        }
        let intro = frame.intro.zip(self.intro.as_ref());
        let backdrop = if blurred { &t.quad_blur } else { &t.quad_plain };
        let overlay_at = (frame.scene.quads.len(), frame.scene.glyphs.len());
        if staged && let Some((_, stage)) = intro.as_ref().and_then(|(_, g)| g.stage.as_ref()) {
            let mut pass = begin(&mut encoder, stage, "intro-stage");
            pass.set_pipeline(&self.pipes.copy_scene);
            pass.set_bind_group(0, &t.scene_copy.1, &[]);
            pass.draw(0..3, 0..1);
            self.draw_layer(&mut pass, &frame.overlay, overlay_at.0, overlay_at.1, backdrop, false);
        }
        {
            let mut pass = begin(&mut encoder, view, "final");
            let reveal = intro.as_ref().and_then(|(_, g)| Some((g, &g.group.as_ref()?.2)));
            match reveal {
                Some((g, group)) => {
                    pass.set_pipeline(&g.reveal);
                    pass.set_bind_group(0, group, &[]);
                }
                None => {
                    pass.set_pipeline(&self.pipes.copy_surface);
                    pass.set_bind_group(0, if direct { &t.scenery_copy } else { &t.scene_copy.1 }, &[]);
                }
            }
            pass.draw(0..3, 0..1);
            if direct {
                self.draw_layer(&mut pass, &frame.scene, 0, 0, &t.quad_scene, true);
                if let Some(at) = shade {
                    let stride = std::mem::size_of::<Quad>() as u64;
                    pass.set_pipeline(&self.pipes.quad_surface);
                    pass.set_bind_group(0, &t.quad_scene, &[]);
                    pass.set_vertex_buffer(0, self.quad_buf.0.slice(at as u64 * stride..(at as u64 + 1) * stride));
                    pass.draw(0..4, 0..1);
                }
            }
            if reveal.is_none() {
                self.draw_layer(&mut pass, &frame.overlay, overlay_at.0, overlay_at.1, backdrop, true);
            }
            if let Some((draw, g)) = intro.as_ref()
                && draw.logo.is_some()
                && let Some((_, _, group)) = g.group.as_ref()
            {
                pass.set_pipeline(&g.logo);
                pass.set_bind_group(0, group, &[]);
                pass.draw(0..4, 0..1);
            }
        }
        queue.submit(Some(encoder.finish()));
        self.quads = quads;
        self.glyphs = glyphs;
        if frame.intro.is_none() {
            self.intro = None;
        }
    }

    fn keep_covers(&mut self, device: &wgpu::Device, quads: &mut Vec<Quad>, scene: usize, size: (u32, u32)) -> [Option<u32>; 2] {
        let mut fresh = [None; 2];
        let mut slot = 0;
        for i in 0..scene {
            if quads[i].extra[3] < 4.5 {
                continue;
            }
            let Some(kept) = self.kept.get_mut(slot) else { break };
            let mut q = quads[i];
            let alpha = std::mem::replace(&mut q.extra[1], 1.0);
            let steady = kept.seen.replace(q) == Some(q);
            let held = kept.held == Some((q, self.covers));
            if held || steady {
                if kept.view.is_none() {
                    kept.view = Some(gpu::target(device, "cover", size.0, size.1, LYRICS_FORMAT));
                    self.video_changed = true;
                }
                if !held {
                    kept.held = Some((q, self.covers));
                    fresh[slot] = Some(quads.len() as u32);
                    quads.push(q);
                }
                quads[i] = Quad {
                    rect: q.rect,
                    extra: [KEPT_KIND, alpha, slot as f32, 0.0],
                    ..Default::default()
                };
            }
            slot += 1;
        }
        for kept in self.kept.iter_mut().skip(slot) {
            kept.seen = None;
        }
        fresh
    }

    pub fn start_intro(&mut self, gpu: &Gpu) {
        if self.intro.is_none() {
            self.intro = Some(IntroGpu::new(&gpu.device, gpu.config.format, &self.sampler));
        }
    }

    fn draw_layer(&self, pass: &mut wgpu::RenderPass, layer: &Layer, q0: usize, g0: usize, quad_group: &wgpu::BindGroup, surface: bool) {
        let (quad_pipe, glyph_pipe) = if surface {
            (&self.pipes.quad_surface, &self.pipes.glyph_surface)
        } else {
            (&self.pipes.quad_scene, &self.pipes.glyph_scene)
        };
        let qstride = std::mem::size_of::<Quad>() as u64;
        let gstride = std::mem::size_of::<GlyphInst>() as u64;
        for (quads, glyphs) in layer.ranges() {
            if !quads.is_empty() {
                pass.set_pipeline(quad_pipe);
                pass.set_bind_group(0, quad_group, &[]);
                let start = (q0 as u64 + quads.start as u64) * qstride;
                let end = (q0 as u64 + quads.end as u64) * qstride;
                pass.set_vertex_buffer(0, self.quad_buf.0.slice(start..end));
                pass.draw(0..4, 0..quads.len() as u32);
            }
            if !glyphs.is_empty() {
                pass.set_pipeline(glyph_pipe);
                pass.set_bind_group(0, &self.glyph_group, &[]);
                let start = (g0 as u64 + glyphs.start as u64) * gstride;
                let end = (g0 as u64 + glyphs.end as u64) * gstride;
                pass.set_vertex_buffer(0, self.glyph_buf.0.slice(start..end));
                pass.draw(0..4, 0..glyphs.len() as u32);
            }
        }
    }
}

fn intro_uniform(d: &IntroDraw, size: (u32, u32)) -> IntroUniform {
    let (logo, look) = match d.logo {
        Some(l) => (l.rect, [l.opacity.clamp(0.0, 1.0), l.blur.max(0.0), 0.0, 0.0]),
        None => ([0.0; 4], [0.0; 4]),
    };
    IntroUniform {
        screen: [size.0 as f32, size.1 as f32, if d.dark { 1.0 } else { 0.0 }, 0.0],
        reveal: [d.center[0], d.center[1], d.radius, d.edge],
        wave: [d.wave, d.glow, 0.0, 0.0],
        logo,
        look,
    }
}

fn post_final(texel: [f32; 2], dim: f32, mask: Option<PostMask>) -> PostUniform {
    let mut u = PostUniform::plain(texel, 0.0, dim);
    if let Some(m) = mask {
        let [x0, y0, x1, y1] = m.clip;
        let r = m.radius.clamp(0.0, ((x1 - x0).min(y1 - y0) * 0.5).max(0.0));
        u.clip = m.clip;
        u.shape = [r, m.opacity.clamp(0.0, 1.0), m.feather.max(0.0), 1.0];
        u.fade = m.fade.map(|on| if on { 1.0 } else { 0.0 });
    }
    u
}

pub(super) fn begin<'a>(encoder: &'a mut wgpu::CommandEncoder, view: &'a wgpu::TextureView, label: &str) -> wgpu::RenderPass<'a> {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    })
}
