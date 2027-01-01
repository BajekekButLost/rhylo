pub mod view;
#[cfg(windows)]
pub mod window;

use std::time::Duration;

use self::view::View;
use super::gpu::Gpu;
use super::paint::{NO_CLIP, Pen};
use super::renderer::{Frame, Renderer};
use super::scenery::Scenery;
use super::text::{self, Text};
use crate::config::DesktopConfig;

pub struct Stage {
    pub view: View,
    renderer: Renderer,
    text: Text,
    scenery: Scenery,
    frame: Frame,
    look: DesktopConfig,
    flow: f32,
}

impl Stage {
    pub fn new(gpu: &Gpu, view: View) -> Self {
        Self {
            view,
            renderer: Renderer::new(gpu),
            text: Text::new(),
            scenery: Scenery::default(),
            frame: Frame { dim: 1.0, ..Default::default() },
            look: DesktopConfig { scenery_dim: 0.34, scenery_vibrance: 0.85, ..Default::default() },
            flow: 1.0,
        }
    }

    pub fn paint(&mut self, gpu: &Gpu, target: &wgpu::TextureView, scale: f32, dt: f64, wall: f64) {
        let pace = if self.view.working() { 3.0 } else { 1.2 };
        self.flow += (pace - self.flow) * (1.0 - (-dt as f32 * 2.0).exp());
        self.look.scenery_motion = self.flow;
        self.scenery.update(dt, true, &self.look);
        self.frame.scene.clear();
        self.frame.overlay.clear();
        let family = text::ui_family("");
        let mut pen = Pen {
            text: &mut self.text,
            layer: &mut self.frame.scene,
            clip: NO_CLIP,
            edge: [0.0; 2],
            family: &family,
            scale,
        };
        self.view.draw(&mut pen, dt, wall);
        self.frame.scenery = self.scenery.uniform(gpu.size(), &self.look, 1.0);
        self.frame.scenery_step = self.look.scenery_quality.step();
        self.frame.scenery_every = Duration::ZERO;
        self.renderer.render(gpu, &mut self.frame, &mut self.text, target);
    }
}

#[cfg(test)]
mod tests {
    use super::view::{Action, SIZE};
    use super::*;
    use crate::setup::plan::{Found, Report, Scope};

    const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

    fn shot(gpu: &Gpu, texture: &wgpu::Texture, path: &str) {
        let (w, h) = gpu.size();
        let stride = (w * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (stride * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        let layout = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(stride), rows_per_image: Some(h) };
        encoder.copy_texture_to_buffer(texture.as_image_copy(), wgpu::TexelCopyBufferInfo { buffer: &buffer, layout }, texture.size());
        gpu.queue.submit(Some(encoder.finish()));
        buffer.map_async(wgpu::MapMode::Read, .., |r| r.unwrap());
        gpu.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let mapped = buffer.get_mapped_range(..).unwrap();
        let rows: Vec<u8> = mapped.chunks_exact(stride as usize).flat_map(|row| row[..w as usize * 4].to_vec()).collect();
        image::RgbaImage::from_raw(w, h, rows).unwrap().save(path).unwrap();
    }

    #[test]
    #[ignore]
    fn preview() {
        let dir = std::env::var("RHYLO_SETUP_PREVIEW").unwrap();
        let scale = std::env::var("RHYLO_SETUP_SCALE").ok().and_then(|s| s.parse().ok()).unwrap_or(1.5f32);
        let size = ((SIZE.0 * scale) as u32, (SIZE.1 * scale) as u32);
        let gpu = Gpu::headless(size, FORMAT, crate::config::GraphicsCard::Automatic).unwrap();
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let target = texture.create_view(&Default::default());
        let folders = [r"C:\Users\Bajekek\AppData\Local\Programs\Rhylo".into(), r"C:\Program Files\Rhylo".into()];
        let found = Found { version: "1.4.0".into(), scope: Scope::User, dir: r"C:\Rhylo".into() };
        let mut wall = 0.0;
        let mut run = |stage: &mut Stage, name: &str, frames: usize, every: usize| {
            for i in 0..frames {
                stage.paint(&gpu, &target, scale, 1.0 / 60.0, wall);
                wall += 1.0 / 60.0;
                if every > 0 && i % every == 0 {
                    shot(&gpu, &texture, &format!("{dir}/{name}-{i:03}.png"));
                }
            }
            shot(&gpu, &texture, &format!("{dir}/{name}.png"));
        };
        let mut stage = Stage::new(&gpu, View::new(None, folders.clone(), "164 MB".into()));
        run(&mut stage, "1-hello", 90, 0);
        stage.view.cursor(Some((380.0 * scale, 370.0 * scale)));
        stage.view.act(Action::Next);
        run(&mut stage, "2-choose", 90, 6);
        stage.view.act(Action::Pick(Scope::Machine));
        stage.view.cursor(Some((560.0 * scale, 180.0 * scale)));
        stage.view.tab(false);
        run(&mut stage, "3-machine", 60, 0);
        stage.view.act(Action::Next);
        run(&mut stage, "4-asking", 90, 0);
        stage.view.report(Report::Progress(0.62));
        run(&mut stage, "5-working", 90, 0);
        stage.view.report(Report::Done);
        run(&mut stage, "6-done", 90, 6);
        stage.view.report(Report::Failed("There isn't enough free space on this disk, Rhylo needs about 164 MB.".into()));
        run(&mut stage, "7-failed", 90, 0);
        let mut stage = Stage::new(&gpu, View::new(Some(Found { version: "1.3.0".into(), ..found.clone() }), folders, String::new()));
        run(&mut stage, "8-update", 90, 0);
        let mut stage = Stage::new(&gpu, View::removal(found));
        run(&mut stage, "9-remove", 90, 0);
    }
}
