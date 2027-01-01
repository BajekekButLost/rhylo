use bytemuck::{Pod, Zeroable};

use super::gpu::{self, PipelineSpec, SCENE_FORMAT};
use crate::anim::Rgb;
use crate::render::pixel::ink::{ATLAS_SIDE, Inst, Upload};

pub const LYRICS_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

const ADD: wgpu::BlendState = wgpu::BlendState {
    color: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Add,
    },
    alpha: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Add,
    },
};

const ATTRS: [wgpu::VertexAttribute; 7] = wgpu::vertex_attr_array![
    0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4, 5 => Float32x4, 6 => Float32x4
];

#[derive(Default)]
pub struct Batch {
    pub width: u32,
    pub height: u32,
    pub insts: Vec<Inst>,
    pub uploads: Vec<Upload>,
    pub text: Rgb,
    pub lit: Rgb,
    pub glow: Rgb,
    pub keep: f32,
    pub snapshot: bool,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable, Default)]
struct Canvas {
    size: [f32; 2],
    atlas: [f32; 2],
    text: [f32; 4],
    lit: [f32; 4],
    glow: [f32; 4],
}

struct Sheets {
    size: (u32, u32),
    sums: wgpu::TextureView,
    before: wgpu::Texture,
    resolve: wgpu::BindGroup,
}

pub struct InkPass {
    stamp: wgpu::RenderPipeline,
    resolve: wgpu::RenderPipeline,
    resolve_layout: wgpu::BindGroupLayout,
    uniform: wgpu::Buffer,
    atlas: wgpu::Texture,
    stamp_group: wgpu::BindGroup,
    insts: (wgpu::Buffer, usize),
    sheets: Option<Sheets>,
}

fn instances(device: &wgpu::Device, bytes: usize) -> (wgpu::Buffer, usize) {
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("ink"),
        size: bytes as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    (buffer, bytes)
}

fn tinted(c: Rgb, a: f32) -> [f32; 4] {
    [c.r, c.g, c.b, a]
}

impl InkPass {
    pub fn new(device: &wgpu::Device, sampler: &wgpu::Sampler) -> Self {
        let stamp_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ink"),
            entries: &[gpu::uniform_entry(0), gpu::texture_entry(1), gpu::sampler_entry(2)],
        });
        let resolve_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ink-resolve"),
            entries: &[gpu::uniform_entry(0), gpu::texture_entry(1), gpu::texture_entry(3)],
        });
        let stamp_shader = gpu::shader(device, "ink", include_str!("shaders/ink.wgsl"));
        let resolve_shader = gpu::shader(device, "ink-resolve", include_str!("shaders/ink_resolve.wgsl"));
        let stamp = gpu::pipeline(device, PipelineSpec {
            label: "ink",
            shader: &stamp_shader,
            layouts: &[&stamp_layout],
            buffers: &[wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<Inst>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &ATTRS,
            }],
            format: SCENE_FORMAT,
            blend: Some(ADD),
            fragment: "fs",
        });
        let resolve = gpu::pipeline(device, PipelineSpec {
            label: "ink-resolve",
            shader: &resolve_shader,
            layouts: &[&resolve_layout],
            buffers: &[],
            format: LYRICS_FORMAT,
            blend: None,
            fragment: "fs",
        });
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ink"),
            size: std::mem::size_of::<Canvas>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let atlas = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("ink-atlas"),
            size: extent(ATLAS_SIDE, ATLAS_SIDE),
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let stamp_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ink"),
            layout: &stamp_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&atlas.create_view(&Default::default())) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(sampler) },
            ],
        });
        Self {
            stamp,
            resolve,
            resolve_layout,
            uniform,
            atlas,
            stamp_group,
            insts: instances(device, 1 << 16),
            sheets: None,
        }
    }

    fn sheets(&mut self, device: &wgpu::Device, size: (u32, u32)) -> bool {
        if self.sheets.as_ref().is_some_and(|s| s.size == size) {
            return false;
        }
        let sums = gpu::target(device, "ink-sums", size.0, size.1, SCENE_FORMAT);
        let before = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("ink-before"),
            size: extent(size.0, size.1),
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: LYRICS_FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let resolve = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ink-resolve"),
            layout: &self.resolve_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: self.uniform.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&sums) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&before.create_view(&Default::default())) },
            ],
        });
        self.sheets = Some(Sheets { size, sums, before, resolve });
        true
    }

    pub fn load(&self, queue: &wgpu::Queue, uploads: &mut Vec<Upload>) {
        for u in uploads.drain(..) {
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.atlas,
                    mip_level: 0,
                    origin: wgpu::Origin3d { x: u.x, y: u.y, z: 0 },
                    aspect: wgpu::TextureAspect::All,
                },
                &u.data,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(u.w),
                    rows_per_image: Some(u.h),
                },
                extent(u.w, u.h),
            );
        }
    }

    pub fn draw(&mut self, gpu: &gpu::Gpu, encoder: &mut wgpu::CommandEncoder, batch: &mut Batch, lyrics: &wgpu::Texture) {
        let (device, queue) = (&gpu.device, &gpu.queue);
        let size = (lyrics.width(), lyrics.height());
        let fresh = self.sheets(device, size);
        let bytes: &[u8] = bytemuck::cast_slice(&batch.insts);
        if bytes.len() > self.insts.1 {
            self.insts = instances(device, bytes.len().next_power_of_two());
        }
        if !bytes.is_empty() {
            queue.write_buffer(&self.insts.0, 0, bytes);
        }
        let Some(s) = self.sheets.as_ref() else { return };
        if std::mem::take(&mut batch.snapshot) && !fresh {
            encoder.copy_texture_to_texture(lyrics.as_image_copy(), s.before.as_image_copy(), extent(size.0, size.1));
        }
        let keep = if fresh { 0.0 } else { batch.keep };
        queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&Canvas {
            size: [size.0 as f32, size.1 as f32],
            atlas: [ATLAS_SIDE as f32; 2],
            text: tinted(batch.text, keep),
            lit: tinted(batch.lit, 0.0),
            glow: tinted(batch.glow, 0.0),
        }));
        let (w, h) = (batch.width.min(size.0), batch.height.min(size.1));
        {
            let mut pass = super::renderer::begin(encoder, &s.sums, "ink");
            if w > 0 && h > 0 && !batch.insts.is_empty() {
                pass.set_scissor_rect(0, 0, w, h);
                pass.set_pipeline(&self.stamp);
                pass.set_bind_group(0, &self.stamp_group, &[]);
                pass.set_vertex_buffer(0, self.insts.0.slice(..bytes.len() as u64));
                pass.draw(0..4, 0..batch.insts.len() as u32);
            }
        }
        let view = lyrics.create_view(&Default::default());
        let mut pass = super::renderer::begin(encoder, &view, "ink-resolve");
        if w > 0 && h > 0 {
            pass.set_scissor_rect(0, 0, w, h);
            pass.set_pipeline(&self.resolve);
            pass.set_bind_group(0, &s.resolve, &[]);
            pass.draw(0..3, 0..1);
        }
    }
}

fn extent(width: u32, height: u32) -> wgpu::Extent3d {
    wgpu::Extent3d { width, height, depth_or_array_layers: 1 }
}

#[cfg(test)]
mod tests {
    use ratatui::layout::Rect;

    use super::*;
    use crate::config::{AppearanceConfig, Background, LyricsConfig, ScrollConfig, VisualStyle};
    use crate::lyrics::process::{PrepareOptions, prepare};
    use crate::render::pixel::{PixelRenderer, bench, load_fonts};
    use crate::render::{Follow, FrameInput, TextLook};
    use crate::theme::Theme;

    fn read(gpu: &gpu::Gpu, tex: &wgpu::Texture) -> Vec<u8> {
        let (w, h) = (tex.width(), tex.height());
        let stride = (w * 4).next_multiple_of(256);
        let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (stride * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            tex.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(stride), rows_per_image: Some(h) },
            },
            extent(w, h),
        );
        gpu.queue.submit(Some(encoder.finish()));
        buffer.map_async(wgpu::MapMode::Read, .., |r| r.unwrap());
        gpu.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let view = buffer.get_mapped_range(..).unwrap();
        view.chunks_exact(stride as usize).flat_map(|row| row[..w as usize * 4].to_vec()).collect()
    }

    #[test]
    #[ignore]
    fn gpu_lyrics_look_like_the_cpu_ones() {
        let cells = Rect::new(0, 0, 88, 42);
        let cell = (12.0, 24.0);
        let lyrics = bench::song();
        let mut gpu = gpu::Gpu::headless((64, 64), LYRICS_FORMAT, crate::config::GraphicsCard::Automatic).unwrap();
        println!("{}", gpu.adapter);
        for (style, highlight) in [(VisualStyle::Rise, None), (VisualStyle::Flow, None), (VisualStyle::Rise, Some(Rgb::new(1.0, 0.8, 0.3)))] {
            let appearance = AppearanceConfig { style, font_scale: 2.0, font_weight: 700, ..Default::default() };
            let prepared = prepare(&lyrics, PrepareOptions { interludes: true, interlude_threshold: 3.0, extend_lines: None, join_split_words: false, fix_background: false, background_interludes: true, hold_background: false });
            let mut theme = Theme::build(&appearance, None, None);
            theme.paint = Background::None;
            let look = TextLook { highlight, ..TextLook::APP };
            let mut cpu = PixelRenderer::new(load_fonts());
            let mut inked = PixelRenderer::new(load_fonts());
            inked.use_ink(true);
            let sampler = gpu::linear_sampler(&gpu.device);
            let mut pass = InkPass::new(&gpu.device, &sampler);
            let mut target = None;
            let mut batch = Batch::default();
            for frame in 0..600 {
                let t = 0.5 + frame as f64 / 60.0;
                let input = FrameInput {
                    look: &look,
                    prepared: &prepared,
                    t,
                    length: 240.0,
                    wall: t,
                    dt: 1.0 / 60.0,
                    theme: &theme,
                    appearance: &appearance,
                    lyrics: &LyricsConfig::default(),
                    scroll: &ScrollConfig::default(),
                    follow: &Follow::default(),
                    screen_height: cells.height,
                    show_cursor: false,
                    hover: &[],
                    press: None,
                    credit_source: None,
                };
                cpu.render(&input, 1, cells, cells, cell);
                inked.render(&input, 1, cells, cells, cell);
                let (w, h) = (cpu.canvas.w as u32, cpu.canvas.h as u32);
                let ink = inked.ink().unwrap();
                std::mem::swap(&mut batch.insts, &mut ink.insts);
                batch.uploads.append(&mut ink.uploads);
                (batch.width, batch.height, batch.text, batch.glow) = (w, h, theme.text, ink.glow_color);
                batch.lit = highlight.unwrap_or(theme.text);
                if frame % 24 != 0 || frame == 0 {
                    continue;
                }
                gpu.resize(w, h);
                let target = target.get_or_insert_with(|| {
                    gpu.device.create_texture(&wgpu::TextureDescriptor {
                        label: None,
                        size: extent(w, h),
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: LYRICS_FORMAT,
                        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                        view_formats: &[],
                        texture_binding_view_dimension: None,
                    })
                });
                let mut encoder = gpu.device.create_command_encoder(&Default::default());
                pass.load(&gpu.queue, &mut batch.uploads);
                pass.draw(&gpu, &mut encoder, &mut batch, target);
                gpu.queue.submit(Some(encoder.finish()));
                let got = read(&gpu, target);
                let want = &cpu.canvas.px;
                let diffs: Vec<u8> = got.iter().zip(want).map(|(a, b)| a.abs_diff(*b)).collect();
                let max = diffs.iter().max().unwrap();
                let inside: Vec<f64> = diffs.iter().zip(want).filter(|(_, w)| **w > 0).map(|(d, _)| *d as f64).collect();
                let mean = inside.iter().sum::<f64>() / inside.len().max(1) as f64;
                let off = diffs.iter().filter(|d| **d > 24).count() as f64 / inside.len().max(1) as f64;
                println!("{style:?} {t:5.2} glyphs {:4} max {max:3} mean over ink {mean:5.2} off by over 24: {:.3}%", batch.insts.len(), off * 100.0);
                if std::env::var("SAVE").is_ok() {
                    let name = format!("/tmp/rhylo-perf/cmp/{style:?}-{}-{frame}", highlight.is_some());
                    image::RgbaImage::from_raw(w, h, got).unwrap().save(format!("{name}-gpu.png")).unwrap();
                    image::RgbaImage::from_raw(w, h, want.clone()).unwrap().save(format!("{name}-cpu.png")).unwrap();
                }
                assert!(mean < 6.0, "{style:?} at {t}: {mean}");
            }
        }
    }
}
