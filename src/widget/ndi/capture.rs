use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::Instant;

use anyhow::Result;

use super::meter::Meter;
use crate::config::GraphicsCard;
use crate::desktop::gpu::Gpu;
use crate::desktop::renderer::{Frame, Renderer};
use crate::desktop::text::Text;

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8Unorm;
const SLOTS: usize = 3;

const MAPPING: u8 = 0;
const MAPPED: u8 = 1;
const FAILED: u8 = 2;

struct Slot {
    buffer: wgpu::Buffer,
    capacity: u64,
}

impl Slot {
    fn new(device: &wgpu::Device, bytes: u64) -> Self {
        Self {
            buffer: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("ndi-readback"),
                size: bytes,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            }),
            capacity: bytes,
        }
    }
}

struct InFlight {
    slot: usize,
    size: (u32, u32),
    stride: u32,
    state: Arc<AtomicU8>,
    started: Instant,
}

pub struct Capture {
    pub gpu: Gpu,
    pub renderer: Renderer,
    pub meter: Meter,
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    slots: Vec<Slot>,
    free: Vec<usize>,
    flight: VecDeque<InFlight>,
}

fn target(device: &wgpu::Device, (width, height): (u32, u32)) -> (wgpu::Texture, wgpu::TextureView) {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("ndi-frame"),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    (texture, view)
}

fn stride(width: u32) -> u32 {
    (width * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT
}

fn unpremultiply(src: &[u8], dst: &mut [u8]) {
    for (d, s) in dst.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
        let a = s[3] as u32;
        match a {
            0 => d.copy_from_slice(&[0; 4]),
            255 => d.copy_from_slice(s),
            _ => {
                for i in 0..3 {
                    d[i] = ((s[i] as u32 * 255 + a / 2) / a).min(255) as u8;
                }
                d[3] = s[3];
            }
        }
    }
}

pub fn pack(src: &[u8], width: u32, height: u32, dst: &mut [u8]) {
    let row = width as usize * 4;
    let stride = stride(width) as usize;
    for y in 0..height as usize {
        unpremultiply(&src[y * stride..y * stride + row], &mut dst[y * row..(y + 1) * row]);
    }
}

impl Capture {
    pub fn new(size: (u32, u32), card: GraphicsCard) -> Result<Self> {
        let gpu = Gpu::headless(size, FORMAT, card)?;
        let renderer = Renderer::new(&gpu);
        let (texture, view) = target(&gpu.device, gpu.size());
        Ok(Self {
            gpu,
            renderer,
            meter: Meter::new(Instant::now()),
            texture,
            view,
            slots: Vec::new(),
            free: Vec::new(),
            flight: VecDeque::new(),
        })
    }

    pub fn resize(&mut self, size: (u32, u32)) {
        if size == self.gpu.size() {
            return;
        }
        self.gpu.resize(size.0, size.1);
        (self.texture, self.view) = target(&self.gpu.device, self.gpu.size());
    }

    pub fn busy(&self) -> bool {
        !self.flight.is_empty()
    }

    fn take_slot(&mut self, bytes: u64, send: &mut impl FnMut(u32, u32, &[u8])) -> Option<usize> {
        if self.free.is_empty() && self.slots.len() < SLOTS {
            self.slots.push(Slot::new(&self.gpu.device, bytes));
            self.free.push(self.slots.len() - 1);
        }
        while self.free.is_empty() {
            self.gpu.device.poll(wgpu::PollType::wait_indefinitely()).ok()?;
            self.collect(send);
        }
        let i = self.free.pop()?;
        if self.slots[i].capacity < bytes {
            self.slots[i] = Slot::new(&self.gpu.device, bytes);
        }
        Some(i)
    }

    pub fn render(&mut self, frame: &mut Frame, text: &mut Text, send: &mut impl FnMut(u32, u32, &[u8])) {
        self.renderer.render(&self.gpu, frame, text, &self.view);
        let size = self.gpu.size();
        let stride = stride(size.0);
        let bytes = stride as u64 * size.1 as u64;
        let Some(slot) = self.take_slot(bytes, send) else {
            self.meter.lost();
            return;
        };
        let buffer = &self.slots[slot].buffer;
        let mut encoder = self.gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("ndi-copy") });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &self.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride),
                    rows_per_image: Some(size.1),
                },
            },
            wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
        );
        self.gpu.queue.submit(Some(encoder.finish()));
        let state = Arc::new(AtomicU8::new(MAPPING));
        let done = state.clone();
        buffer.map_async(wgpu::MapMode::Read, ..bytes, move |r| {
            done.store(if r.is_ok() { MAPPED } else { FAILED }, Ordering::Release);
        });
        let started = self.meter.started();
        self.flight.push_back(InFlight { slot, size, stride, state, started });
    }

    pub fn collect(&mut self, send: &mut impl FnMut(u32, u32, &[u8])) {
        if self.flight.is_empty() {
            return;
        }
        let _ = self.gpu.device.poll(wgpu::PollType::Poll);
        while let Some(f) = self.flight.front() {
            let state = f.state.load(Ordering::Acquire);
            if state == MAPPING {
                break;
            }
            let Some(f) = self.flight.pop_front() else { break };
            let buffer = &self.slots[f.slot].buffer;
            let mut sent = false;
            if state == MAPPED {
                if let Ok(view) = buffer.get_mapped_range(..f.stride as u64 * f.size.1 as u64) {
                    send(f.size.0, f.size.1, &view[..]);
                    sent = true;
                }
                buffer.unmap();
            }
            if sent {
                self.meter.done(f.started, Instant::now());
            } else {
                self.meter.lost();
            }
            self.free.push(f.slot);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_lose_their_padding_and_alpha_comes_out_straight() {
        let width = 3;
        let stride = stride(width) as usize;
        assert_eq!(stride, 256);
        let mut src = vec![0u8; stride * 2];
        src[0..4].copy_from_slice(&[64, 32, 128, 128]);
        src[4..8].copy_from_slice(&[10, 20, 30, 255]);
        let mut dst = vec![1u8; 3 * 4 * 2];
        pack(&src, width, 2, &mut dst);
        assert_eq!(&dst[0..4], &[128, 64, 255, 128]);
        assert_eq!(&dst[4..8], &[10, 20, 30, 255]);
        assert_eq!(&dst[12..16], &[0, 0, 0, 0]);
    }
}
