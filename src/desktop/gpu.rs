use std::sync::{Arc, OnceLock};

use anyhow::{Context, Result};
use winit::event_loop::OwnedDisplayHandle;
use winit::window::Window;

use crate::config::GraphicsCard;

pub const SCENE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const LATENCY: u32 = 2;
const FREE_LATENCY: u32 = 3;

pub struct Gpu {
    pub surface: Option<wgpu::Surface<'static>>,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub config: wgpu::SurfaceConfiguration,
    pub translucent: bool,
    pub adapter: String,
    #[cfg_attr(windows, allow(dead_code))]
    pub pci: String,
    pub host: Host,
    presents: Vec<wgpu::PresentMode>,
}

#[derive(Clone)]
pub struct Host {
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
}

impl Gpu {
    fn free_mode(&self, tearing: bool) -> Option<wgpu::PresentMode> {
        let order = if tearing {
            [wgpu::PresentMode::Immediate, wgpu::PresentMode::Mailbox]
        } else {
            [wgpu::PresentMode::Mailbox, wgpu::PresentMode::Immediate]
        };
        order.into_iter().find(|m| self.presents.contains(m))
    }

    pub fn can_run_free(&self) -> bool {
        self.free_mode(false).is_some()
    }

    pub fn present_freely(&mut self, free: bool, tearing: bool) {
        let mode = if free { self.free_mode(tearing) } else { None }.unwrap_or(wgpu::PresentMode::Fifo);
        if mode == self.config.present_mode {
            return;
        }
        log::debug!("the present mode is now {mode:?}");
        self.config.present_mode = mode;
        self.config.desired_maximum_frame_latency = if free { FREE_LATENCY } else { LATENCY };
        if let Some(s) = self.surface.as_ref() {
            s.configure(&self.device, &self.config);
        }
    }

    pub fn new(window: Arc<Window>, display: OwnedDisplayHandle, card: GraphicsCard) -> Result<Self> {
        let size = window.inner_size();
        Self::for_target(window, display, (size.width, size.height), &[wgpu::PresentMode::Fifo], card)
    }

    pub fn for_target<D>(target: impl Into<wgpu::SurfaceTarget<'static>>, display: D, size: (u32, u32), presents: &[wgpu::PresentMode], card: GraphicsCard) -> Result<Self>
    where
        D: wgpu::wgt::WgpuHasDisplayHandle,
    {
        let instance = wgpu::Instance::new(platform(wgpu::InstanceDescriptor::new_with_display_handle_from_env(Box::new(display))));
        let surface = instance.create_surface(target).context("creating the window surface")?;
        let adapter = match pick_adapter(&instance, &surface, card) {
            Some(a) => a,
            None => futures::executor::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::LowPower,
                compatible_surface: Some(&surface),
                ..Default::default()
            }))
            .context("no graphics adapter can draw to this window")?,
        };
        Self::on_surface(Host { instance, adapter }, surface, size, presents)
    }

    pub fn beside(host: Host, target: impl Into<wgpu::SurfaceTarget<'static>>, size: (u32, u32), presents: &[wgpu::PresentMode]) -> Result<Self> {
        let surface = host.instance.create_surface(target).context("creating the window surface")?;
        Self::on_surface(host, surface, size, presents)
    }

    fn on_surface(host: Host, surface: wgpu::Surface<'static>, size: (u32, u32), presents: &[wgpu::PresentMode]) -> Result<Self> {
        let adapter = &host.adapter;
        let (device, queue) = open_device(adapter)?;
        let caps = surface.get_capabilities(adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| matches!(f, wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm))
            .or_else(|| caps.formats.first().map(|f| f.remove_srgb_suffix()))
            .context("the window surface has no usable format")?;
        let alpha = [wgpu::CompositeAlphaMode::PreMultiplied, wgpu::CompositeAlphaMode::Inherit]
            .into_iter()
            .find(|m| caps.alpha_modes.contains(m))
            .unwrap_or(caps.alpha_modes[0]);
        let present = presents.iter().copied().find(|p| caps.present_modes.contains(p)).unwrap_or(caps.present_modes[0]);
        let mut config = surface
            .get_default_config(adapter, size.0.max(1), size.1.max(1))
            .context("the window surface cannot be configured")?;
        config.format = format;
        config.alpha_mode = alpha;
        config.present_mode = present;
        config.desired_maximum_frame_latency = LATENCY;
        config.usage = wgpu::TextureUsages::RENDER_ATTACHMENT;
        surface.configure(&device, &config);
        let info = adapter.get_info();
        log::info!("drawing with {}", describe(&info));
        log::info!("the surface is {}x{}, {:?}, {:?}, {:?}", config.width, config.height, config.format, config.present_mode, config.alpha_mode);
        Ok(Self {
            adapter: format!("{} · {:?}", info.name, info.backend),
            pci: info.device_pci_bus_id,
            surface: Some(surface),
            device,
            queue,
            config,
            translucent: alpha == wgpu::CompositeAlphaMode::PreMultiplied,
            host,
            presents: caps.present_modes,
        })
    }

    pub fn headless(size: (u32, u32), format: wgpu::TextureFormat, card: GraphicsCard) -> Result<Self> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let adapter = match chosen_card(&instance, card) {
            Some(a) => a,
            None => futures::executor::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::LowPower,
                ..Default::default()
            }))
            .context("no graphics adapter is available")?,
        };
        let (device, queue) = open_device(&adapter)?;
        let info = adapter.get_info();
        log::info!("drawing off screen with {}", describe(&info));
        Ok(Self {
            adapter: format!("{} · {:?}", info.name, info.backend),
            pci: info.device_pci_bus_id,
            surface: None,
            device,
            queue,
            config: wgpu::SurfaceConfiguration {
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                format,
                color_space: Default::default(),
                width: size.0.max(1),
                height: size.1.max(1),
                present_mode: wgpu::PresentMode::Fifo,
                desired_maximum_frame_latency: 2,
                alpha_mode: wgpu::CompositeAlphaMode::PreMultiplied,
                view_formats: Vec::new(),
            },
            translucent: true,
            host: Host { instance, adapter },
            presents: Vec::new(),
        })
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        let (w, h) = (width.max(1), height.max(1));
        if (w, h) == (self.config.width, self.config.height) {
            return;
        }
        self.config.width = w;
        self.config.height = h;
        if let Some(s) = self.surface.as_ref() {
            s.configure(&self.device, &self.config);
        }
    }

    pub fn acquire(&self) -> Option<wgpu::SurfaceTexture> {
        let surface = self.surface.as_ref()?;
        match surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t) | wgpu::CurrentSurfaceTexture::Suboptimal(t) => Some(t),
            state @ (wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost) => {
                log::debug!("the surface is {state:?}, setting it up again");
                surface.configure(&self.device, &self.config);
                None
            }
            state => {
                log::debug!("no frame to draw to: {state:?}");
                None
            }
        }
    }

    #[cfg(windows)]
    pub fn settle(&self) {
        let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
    }

    pub fn size(&self) -> (u32, u32) {
        (self.config.width, self.config.height)
    }
}

#[cfg(windows)]
const NATIVE: wgpu::Backend = wgpu::Backend::Dx12;
#[cfg(not(windows))]
const NATIVE: wgpu::Backend = wgpu::Backend::Vulkan;

#[cfg(windows)]
fn platform(mut desc: wgpu::InstanceDescriptor) -> wgpu::InstanceDescriptor {
    desc.backends &= wgpu::Backends::DX12 | wgpu::Backends::VULKAN;
    desc.backend_options.dx12.presentation_system = wgpu::Dx12SwapchainKind::DxgiFromVisual.with_env();
    desc
}

#[cfg(not(windows))]
fn platform(desc: wgpu::InstanceDescriptor) -> wgpu::InstanceDescriptor {
    desc
}

fn open_device(adapter: &wgpu::Adapter) -> Result<(wgpu::Device, wgpu::Queue)> {
    let (device, queue) = futures::executor::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("rhylo"),
        required_limits: wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits()),
        ..Default::default()
    }))
    .context("opening the graphics device")?;
    device.set_device_lost_callback(|reason, message| {
        if reason != wgpu::DeviceLostReason::Destroyed {
            log::error!("the graphics device was lost ({reason:?}): {message}");
        }
    });
    Ok((device, queue))
}

fn describe(info: &wgpu::AdapterInfo) -> String {
    format!("{} ({:?}, {:?}, {:04x}:{:04x}), driver {} {}", info.name, info.backend, info.device_type, info.vendor, info.device, info.driver, info.driver_info)
}

static CARDS: OnceLock<String> = OnceLock::new();

pub fn cards() -> &'static str {
    CARDS.get().map_or("", String::as_str)
}

fn describe_cards(adapters: &[wgpu::Adapter]) -> String {
    let mut out = String::new();
    for (kind, label) in [(wgpu::DeviceType::IntegratedGpu, "Integrated"), (wgpu::DeviceType::DiscreteGpu, "Dedicated")] {
        let found = adapters.iter().map(wgpu::Adapter::get_info).find(|i| i.device_type == kind && i.backend == NATIVE);
        if let Some(info) = found {
            out.push_str(&format!(" {label} here is {}.", info.name));
        }
    }
    out
}

fn card_type(card: GraphicsCard) -> Option<wgpu::DeviceType> {
    match card {
        GraphicsCard::Automatic => None,
        GraphicsCard::Integrated => Some(wgpu::DeviceType::IntegratedGpu),
        GraphicsCard::Dedicated => Some(wgpu::DeviceType::DiscreteGpu),
    }
}

fn chosen_card(instance: &wgpu::Instance, card: GraphicsCard) -> Option<wgpu::Adapter> {
    let wanted = card_type(card)?;
    let adapters = futures::executor::block_on(instance.enumerate_adapters(wgpu::Backends::all()));
    adapters.into_iter().filter(|a| a.get_info().device_type == wanted).min_by_key(|a| a.get_info().backend != NATIVE)
}

fn pick_adapter(instance: &wgpu::Instance, surface: &wgpu::Surface, card: GraphicsCard) -> Option<wgpu::Adapter> {
    let adapters = futures::executor::block_on(instance.enumerate_adapters(wgpu::Backends::all()));
    for a in &adapters {
        log::debug!("found {}", describe(&a.get_info()));
    }
    CARDS.get_or_init(|| describe_cards(&adapters));
    let screens = display_gpus();
    let wanted = card_type(card);
    let rank = |a: &wgpu::Adapter| {
        let info = a.get_info();
        let backend = match info.backend {
            b if b == NATIVE => 0,
            wgpu::Backend::Vulkan | wgpu::Backend::Gl => 1,
            _ => 2,
        };
        (wanted != Some(info.device_type), backend)
    };
    adapters
        .into_iter()
        .filter(|a| {
            let info = a.get_info();
            let fits = wanted == Some(info.device_type) || screens.contains(&(info.vendor, info.device));
            fits && a.is_surface_supported(surface)
        })
        .min_by_key(rank)
}

#[cfg(windows)]
use crate::win::stats::display_gpus;

#[cfg(not(windows))]
fn display_gpus() -> Vec<(u32, u32)> {
    let hex = |p: std::path::PathBuf| std::fs::read_to_string(p).ok().and_then(|s| u32::from_str_radix(s.trim().trim_start_matches("0x"), 16).ok());
    let Ok(entries) = std::fs::read_dir("/sys/class/drm") else { return Vec::new() };
    let mut out = Vec::new();
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let Some((card, _)) = name.split_once('-') else { continue };
        if !card.starts_with("card") || std::fs::read_to_string(e.path().join("status")).map(|s| s.trim() != "connected").unwrap_or(true) {
            continue;
        }
        let dev = std::path::Path::new("/sys/class/drm").join(card).join("device");
        if let (Some(v), Some(d)) = (hex(dev.join("vendor")), hex(dev.join("device")))
            && !out.contains(&(v, d))
        {
            out.push((v, d));
        }
    }
    out
}

pub fn target(device: &wgpu::Device, label: &str, width: u32, height: u32, format: wgpu::TextureFormat) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: width.max(1),
                height: height.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        })
        .create_view(&wgpu::TextureViewDescriptor::default())
}

pub fn linear_sampler(device: &wgpu::Device) -> wgpu::Sampler {
    device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("linear"),
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    })
}

pub fn texture_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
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

pub fn sampler_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    }
}

pub fn uniform_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

pub struct PipelineSpec<'a> {
    pub label: &'a str,
    pub shader: &'a wgpu::ShaderModule,
    pub layouts: &'a [&'a wgpu::BindGroupLayout],
    pub buffers: &'a [wgpu::VertexBufferLayout<'a>],
    pub format: wgpu::TextureFormat,
    pub blend: Option<wgpu::BlendState>,
    pub fragment: &'a str,
}

pub fn pipeline(device: &wgpu::Device, spec: PipelineSpec) -> wgpu::RenderPipeline {
    let layouts: Vec<Option<&wgpu::BindGroupLayout>> = spec.layouts.iter().map(|l| Some(*l)).collect();
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(spec.label),
        bind_group_layouts: &layouts,
        immediate_size: 0,
    });
    let buffers: Vec<Option<wgpu::VertexBufferLayout>> = spec.buffers.iter().cloned().map(Some).collect();
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(spec.label),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: spec.shader,
            entry_point: Some("vs"),
            compilation_options: Default::default(),
            buffers: &buffers,
        },
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleStrip,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: spec.shader,
            entry_point: Some(spec.fragment),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: spec.format,
                blend: spec.blend,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

pub fn shader(device: &wgpu::Device, label: &str, source: &str) -> wgpu::ShaderModule {
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    })
}

pub fn premultiplied() -> Option<wgpu::BlendState> {
    Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING)
}
