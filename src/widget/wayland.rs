use std::ffi::c_void;
use std::ptr::NonNull;
use std::time::Instant;

use anyhow::{Context, Result, anyhow};
use raw_window_handle::{DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle, WaylandDisplayHandle, WaylandWindowHandle, WindowHandle};
use serde_json::{Map, Value, json};
use smithay_client_toolkit::compositor::{CompositorHandler, CompositorState, Region};
use smithay_client_toolkit::output::{OutputHandler, OutputState};
use smithay_client_toolkit::reexports::calloop::{self, EventLoop, channel};
use smithay_client_toolkit::reexports::calloop_wayland_source::WaylandSource;
use smithay_client_toolkit::registry::{ProvidesRegistryState, RegistryState};
use smithay_client_toolkit::seat::pointer::{BTN_LEFT, CursorIcon, PointerEvent, PointerEventKind, PointerHandler, ThemeSpec, ThemedPointer};
use smithay_client_toolkit::seat::{Capability, SeatHandler, SeatState};
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shell::wlr_layer::{Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface, LayerSurfaceConfigure};
use smithay_client_toolkit::shm::{Shm, ShmHandler};
use smithay_client_toolkit::{delegate_compositor, delegate_layer, delegate_output, delegate_pointer, delegate_registry, delegate_seat, delegate_shm, registry_handlers};
use wayland_client::globals::registry_queue_init;
use wayland_client::protocol::{wl_output, wl_pointer, wl_seat, wl_surface};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};
use wayland_protocols::wp::fractional_scale::v1::client::wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1;
use wayland_protocols::wp::fractional_scale::v1::client::wp_fractional_scale_v1::{self, WpFractionalScaleV1};
use wayland_protocols::wp::viewporter::client::wp_viewport::WpViewport;
use wayland_protocols::wp::viewporter::client::wp_viewporter::WpViewporter;

use super::options::{self, Options};
use super::shared::{self, Core, DEFAULT_INTERVAL, Event, Outcome};
use crate::desktop::gpu::Gpu;
use crate::desktop::renderer::Renderer;
use crate::launch::Launch;

#[derive(Debug, Clone, Copy)]
struct Display(NonNull<c_void>);

unsafe impl Send for Display {}
unsafe impl Sync for Display {}

impl HasDisplayHandle for Display {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        let raw = RawDisplayHandle::Wayland(WaylandDisplayHandle::new(self.0));
        Ok(unsafe { DisplayHandle::borrow_raw(raw) })
    }
}

#[derive(Debug)]
struct Target {
    display: Display,
    surface: NonNull<c_void>,
}

unsafe impl Send for Target {}
unsafe impl Sync for Target {}

impl HasDisplayHandle for Target {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        self.display.display_handle()
    }
}

impl HasWindowHandle for Target {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let raw = RawWindowHandle::Wayland(WaylandWindowHandle::new(self.surface));
        Ok(unsafe { WindowHandle::borrow_raw(raw) })
    }
}

struct Surface {
    renderer: Option<Renderer>,
    gpu: Option<Gpu>,
    viewport: Option<WpViewport>,
    fractional: Option<WpFractionalScaleV1>,
    layer: LayerSurface,
    output: Option<wl_output::WlOutput>,
    size: (u32, u32),
    configured: bool,
    whole: i32,
    fraction: Option<f64>,
    pending: bool,
    touchable: Vec<[i32; 4]>,
}

fn accept_input(compositor: &CompositorState, layer: &LayerSurface, current: &mut Vec<[i32; 4]>, rects: Vec<[i32; 4]>) {
    if rects == *current {
        return;
    }
    if let Ok(region) = Region::new(compositor) {
        for [x, y, w, h] in &rects {
            region.add(*x, *y, *w, *h);
        }
        layer.set_input_region(Some(region.wl_region()));
        *current = rects;
    }
}

impl Surface {
    fn scale(&self) -> f64 {
        match (self.viewport.as_ref(), self.fraction) {
            (Some(_), Some(f)) => f,
            _ => self.whole.max(1) as f64,
        }
    }

    fn physical(&self) -> (u32, u32) {
        let s = self.scale();
        ((self.size.0 as f64 * s).round().max(1.0) as u32, (self.size.1 as f64 * s).round().max(1.0) as u32)
    }

    fn owns(&self, surface: &wl_surface::WlSurface) -> bool {
        self.layer.wl_surface() == surface
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        self.renderer = None;
        self.gpu = None;
        if let Some(v) = self.viewport.take() {
            v.destroy();
        }
        if let Some(f) = self.fractional.take() {
            f.destroy();
        }
    }
}

struct Widget {
    registry: RegistryState,
    outputs: OutputState,
    compositor: CompositorState,
    layer_shell: LayerShell,
    seats: SeatState,
    shm: Option<Shm>,
    pointer: Option<ThemedPointer>,
    icon: Option<CursorIcon>,
    fractional: Option<WpFractionalScaleManagerV1>,
    viewporter: Option<WpViewporter>,
    conn: Connection,
    display: Display,
    qh: QueueHandle<Widget>,
    surface: Option<Surface>,
    core: Core,
    error: Option<anyhow::Error>,
    exit: bool,
}

pub fn run(opts: Options, launch: Launch) -> Result<()> {
    let conn = Connection::connect_to_env().context("connecting to the Wayland compositor; the widget needs a Wayland session, or --ndi to stream without one")?;
    let (globals, queue) = registry_queue_init::<Widget>(&conn).context("reading the compositor's globals")?;
    let qh = queue.handle();
    let compositor = CompositorState::bind(&globals, &qh).context("the compositor offers no wl_compositor")?;
    let layer_shell = LayerShell::bind(&globals, &qh).map_err(|_| {
        anyhow!("this compositor doesn't support wlr-layer-shell (GNOME doesn't), so the widget can't show; it works on Hyprland, Sway, KDE Plasma, niri, river and other wlroots-based compositors, or use --ndi to stream it instead")
    })?;
    let fractional = globals.bind::<WpFractionalScaleManagerV1, _, _>(&qh, 1..=1, ()).ok();
    let viewporter = globals.bind::<WpViewporter, _, _>(&qh, 1..=1, ()).ok();
    let (core, events) = Core::start(opts, launch)?;
    let mut event_loop: EventLoop<Widget> = EventLoop::try_new().context("starting the event loop")?;
    WaylandSource::new(conn.clone(), queue)
        .insert(event_loop.handle())
        .map_err(|e| anyhow!("watching the Wayland connection: {}", e.error))?;
    event_loop
        .handle()
        .insert_source(events, |ev, _, w: &mut Widget| {
            if let channel::Event::Msg(e) = ev {
                w.on_event(e);
            }
        })
        .map_err(|e| anyhow!("watching the player: {}", e.error))?;
    shared::catch_signals();
    let display = Display(NonNull::new(conn.backend().display_ptr() as *mut c_void).context("the Wayland connection has no display")?);
    let mut w = Widget {
        registry: RegistryState::new(&globals),
        outputs: OutputState::new(&globals, &qh),
        compositor,
        layer_shell,
        seats: SeatState::new(&globals, &qh),
        shm: Shm::bind(&globals, &qh).ok(),
        pointer: None,
        icon: None,
        fractional,
        viewporter,
        conn: conn.clone(),
        display,
        qh,
        surface: None,
        core,
        error: None,
        exit: false,
    };
    w.open();
    while !w.exit && !shared::stopped() {
        let timeout = w.core.timeout();
        match event_loop.dispatch(timeout, &mut w) {
            Ok(()) => {}
            Err(calloop::Error::IoError(e)) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => {
                if let Some(guard) = conn.prepare_read() {
                    let _ = guard.read();
                }
                w.error = Some(match conn.protocol_error() {
                    Some(p) => anyhow!("the compositor closed the connection: {} on {}@{}: {}", p.code, p.object_interface, p.object_id, p.message),
                    None => anyhow!("running the widget: {e}"),
                });
                break;
            }
        }
        w.after();
        let _ = conn.flush();
    }
    w.surface = None;
    w.core.close();
    let _ = conn.flush();
    match w.error.take() {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

fn layer_kind(l: options::Layer) -> Layer {
    match l {
        options::Layer::Background => Layer::Background,
        options::Layer::Bottom => Layer::Bottom,
        options::Layer::Top => Layer::Top,
        options::Layer::Overlay => Layer::Overlay,
    }
}

fn place(layer: &LayerSurface, opts: &Options) {
    let e = opts.anchor;
    let mut anchor = Anchor::empty();
    for (on, edge) in [(e.top, Anchor::TOP), (e.bottom, Anchor::BOTTOM), (e.left, Anchor::LEFT), (e.right, Anchor::RIGHT)] {
        if on {
            anchor |= edge;
        }
    }
    layer.set_anchor(anchor);
    layer.set_size(opts.size.0, opts.size.1);
    let [t, r, b, l] = opts.margin;
    layer.set_margin(t, r, b, l);
    layer.set_exclusive_zone(-1);
    layer.set_keyboard_interactivity(KeyboardInteractivity::None);
}

impl Widget {
    fn find_output(&self, name: &str) -> Option<wl_output::WlOutput> {
        self.outputs.outputs().find(|o| self.outputs.info(o).and_then(|i| i.name).as_deref() == Some(name))
    }

    fn open(&mut self) {
        if self.surface.is_some() {
            return;
        }
        let output = match self.core.opts.output.as_deref() {
            None => None,
            Some(name) => match self.find_output(name) {
                Some(o) => Some(o),
                None => return,
            },
        };
        let wl = self.compositor.create_surface(&self.qh);
        let namespace = format!("rhylo-widget-{}", self.core.opts.name);
        let layer = self.layer_shell.create_layer_surface(&self.qh, wl, layer_kind(self.core.opts.layer), Some(namespace), output.as_ref());
        place(&layer, &self.core.opts);
        if let Ok(region) = Region::new(&self.compositor) {
            layer.set_input_region(Some(region.wl_region()));
        }
        let fractional = self.fractional.as_ref().map(|m| m.get_fractional_scale(layer.wl_surface(), &self.qh, ()));
        let viewport = self.viewporter.as_ref().map(|v| v.get_viewport(layer.wl_surface(), &self.qh, ()));
        layer.commit();
        self.surface = Some(Surface {
            renderer: None,
            gpu: None,
            viewport,
            fractional,
            layer,
            output,
            size: self.core.opts.size,
            configured: false,
            whole: 1,
            fraction: None,
            pending: false,
            touchable: Vec::new(),
        });
        self.core.app.dirty = true;
    }

    fn ensure_gpu(&mut self) -> bool {
        let Some(surf) = self.surface.as_mut() else { return false };
        if !surf.configured {
            return false;
        }
        let phys = surf.physical();
        match surf.viewport.as_ref() {
            Some(v) => {
                v.set_destination(surf.size.0 as i32, surf.size.1 as i32);
                let _ = surf.layer.set_buffer_scale(1);
            }
            None => {
                let _ = surf.layer.set_buffer_scale(surf.whole.max(1) as u32);
            }
        }
        if let Some(gpu) = surf.gpu.as_mut() {
            gpu.resize(phys.0, phys.1);
            return true;
        }
        let Some(ptr) = NonNull::new(surf.layer.wl_surface().id().as_ptr() as *mut c_void) else { return false };
        let target = Target { display: self.display, surface: ptr };
        let card = self.core.app.cfg.desktop.graphics_card;
        match Gpu::for_target(target, self.display, phys, &[wgpu::PresentMode::Mailbox, wgpu::PresentMode::Immediate, wgpu::PresentMode::Fifo], card) {
            Ok(gpu) => {
                surf.renderer = Some(Renderer::new(&gpu));
                self.core.view.renewed();
                self.core.text.atlas = Default::default();
                surf.gpu = Some(gpu);
                true
            }
            Err(e) => {
                self.error = Some(e);
                self.exit = true;
                false
            }
        }
    }

    fn draw(&mut self) {
        if !self.ensure_gpu() {
            return;
        }
        let now = Instant::now();
        let Some(surf) = self.surface.as_mut() else { return };
        let scale = surf.scale() as f32;
        let (Some(gpu), Some(renderer)) = (surf.gpu.as_mut(), surf.renderer.as_mut()) else { return };
        self.core.build(gpu, renderer, scale, now);
        let Some(texture) = gpu.acquire() else {
            self.core.animating = true;
            return;
        };
        let target = texture.texture.create_view(&wgpu::TextureViewDescriptor::default());
        renderer.render(gpu, &mut self.core.view.frame, &mut self.core.text, &target);
        accept_input(&self.compositor, &surf.layer, &mut surf.touchable, self.core.touchable(surf.size, scale));
        let wl = surf.layer.wl_surface();
        wl.frame(&self.qh, wl.clone());
        surf.pending = true;
        gpu.queue.present(texture);
        self.core.paced(now);
    }

    fn after(&mut self) {
        let now = Instant::now();
        self.core.tick(now);
        self.update_pointer(now);
        let Some(surf) = self.surface.as_ref() else { return };
        if !surf.configured || surf.pending {
            return;
        }
        if self.core.due(now) {
            self.draw();
        }
    }

    fn update_pointer(&mut self, now: Instant) {
        let Some(pointer) = self.pointer.as_ref().filter(|_| self.core.pointer_at.is_some()) else { return };
        if self.core.pointer_idle(now) {
            if self.icon.is_some() && pointer.hide_cursor().is_ok() {
                self.icon = None;
                self.core.rest_pointer();
            }
            return;
        }
        let icon = self.core.pointer_icon();
        if self.icon != Some(icon) && pointer.set_cursor(&self.conn, icon).is_ok() {
            self.icon = Some(icon);
        }
    }

    fn on_event(&mut self, ev: Event) {
        match self.core.on_event(ev) {
            Outcome::Done => {}
            Outcome::State(reply) => {
                let _ = reply.send(self.core.state(self.status()));
            }
            Outcome::Changed(before) => self.apply(&before),
        }
    }

    fn apply(&mut self, before: &Options) {
        let opts = &self.core.opts;
        if opts.output != before.output || opts.layer != before.layer {
            self.surface = None;
            self.open();
        } else if opts.placement() != before.placement()
            && let Some(s) = self.surface.as_ref()
        {
            place(&s.layer, opts);
            s.layer.commit();
        }
    }

    fn status(&self) -> Map<String, Value> {
        let surf = self.surface.as_ref();
        let output = surf.and_then(|s| s.output.as_ref()).and_then(|o| self.outputs.info(o)).and_then(|i| i.name);
        let v = json!({
            "mapped": surf.is_some_and(|s| s.configured),
            "output": output,
            "size": surf.map(|s| [s.size.0, s.size.1]),
            "scale": surf.map(|s| s.scale()),
        });
        match v {
            Value::Object(m) => m,
            _ => Map::new(),
        }
    }

    fn refresh_from(&mut self, output: &wl_output::WlOutput) {
        let hz = self.outputs.info(output).and_then(|i| i.modes.iter().find(|m| m.current).map(|m| m.refresh_rate));
        self.core.interval = hz.filter(|mhz| *mhz >= 20_000).map(|mhz| 1000.0 / mhz as f64).unwrap_or(DEFAULT_INTERVAL);
    }
}

impl CompositorHandler for Widget {
    fn scale_factor_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, surface: &wl_surface::WlSurface, factor: i32) {
        if let Some(s) = self.surface.as_mut().filter(|s| s.owns(surface))
            && s.whole != factor
        {
            s.whole = factor;
            self.core.app.dirty = true;
        }
    }

    fn transform_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: wl_output::Transform) {}

    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, surface: &wl_surface::WlSurface, _: u32) {
        if let Some(s) = self.surface.as_mut().filter(|s| s.owns(surface)) {
            s.pending = false;
        }
    }

    fn surface_enter(&mut self, _: &Connection, _: &QueueHandle<Self>, surface: &wl_surface::WlSurface, output: &wl_output::WlOutput) {
        if let Some(s) = self.surface.as_mut().filter(|s| s.owns(surface)) {
            s.output = Some(output.clone());
            self.refresh_from(output);
        }
    }

    fn surface_leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: &wl_output::WlOutput) {}
}

impl OutputHandler for Widget {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }

    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {
        self.open();
    }

    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, output: wl_output::WlOutput) {
        if self.surface.as_ref().and_then(|s| s.output.as_ref()) == Some(&output) {
            self.refresh_from(&output);
        }
        self.open();
    }

    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, output: wl_output::WlOutput) {
        if self.core.opts.output.is_some() && self.surface.as_ref().and_then(|s| s.output.as_ref()) == Some(&output) {
            self.surface = None;
        }
    }
}

impl SeatHandler for Widget {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seats
    }

    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}

    fn new_capability(&mut self, _: &Connection, qh: &QueueHandle<Self>, seat: wl_seat::WlSeat, capability: Capability) {
        if capability != Capability::Pointer || self.pointer.is_some() {
            return;
        }
        let Some(shm) = self.shm.as_ref() else { return };
        let cursor = self.compositor.create_surface(qh);
        self.pointer = self.seats.get_pointer_with_theme(qh, &seat, shm.wl_shm(), cursor, ThemeSpec::System).ok();
    }

    fn remove_capability(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat, capability: Capability) {
        if capability == Capability::Pointer {
            self.pointer = None;
            self.icon = None;
            self.core.pointer_left();
        }
    }

    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

impl PointerHandler for Widget {
    fn pointer_frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_pointer::WlPointer, events: &[PointerEvent]) {
        let now = Instant::now();
        for ev in events {
            let Some(scale) = self.surface.as_ref().filter(|s| s.owns(&ev.surface)).map(|s| s.scale() as f32) else { continue };
            let at = (ev.position.0 as f32 * scale, ev.position.1 as f32 * scale);
            match &ev.kind {
                PointerEventKind::Enter { .. } => {
                    self.icon = None;
                    self.core.pointer_moved(at, now);
                }
                PointerEventKind::Motion { .. } => self.core.pointer_moved(at, now),
                PointerEventKind::Leave { .. } => self.core.pointer_left(),
                PointerEventKind::Press { button: BTN_LEFT, .. } => {
                    self.core.pointer_moved(at, now);
                    self.core.pointer_pressed();
                }
                PointerEventKind::Release { button: BTN_LEFT, .. } => self.core.pointer_released(),
                PointerEventKind::Axis { vertical, .. } => {
                    self.core.pointer_moved(at, now);
                    self.core.pointer_scrolled(vertical.discrete, vertical.absolute, scale);
                }
                _ => {}
            }
        }
    }
}

impl ShmHandler for Widget {
    fn shm_state(&mut self) -> &mut Shm {
        self.shm.as_mut().expect("shm events only arrive once it is bound")
    }
}

impl LayerShellHandler for Widget {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface) {
        if self.surface.as_ref().is_some_and(|s| &s.layer == layer) {
            self.surface = None;
            if self.core.opts.output.is_none() && self.outputs.outputs().next().is_some() {
                self.open();
            }
        }
    }

    fn configure(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface, configure: LayerSurfaceConfigure, _: u32) {
        let want = self.core.opts.size;
        let Some(s) = self.surface.as_mut().filter(|s| &s.layer == layer) else { return };
        let (w, h) = configure.new_size;
        s.size = (if w == 0 { want.0.max(1) } else { w }, if h == 0 { want.1.max(1) } else { h });
        s.configured = true;
        let pending = s.pending;
        self.core.app.dirty = true;
        if !pending {
            self.draw();
        }
    }
}

impl Dispatch<WpFractionalScaleManagerV1, ()> for Widget {
    fn event(_: &mut Self, _: &WpFractionalScaleManagerV1, _: <WpFractionalScaleManagerV1 as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<WpFractionalScaleV1, ()> for Widget {
    fn event(w: &mut Self, proxy: &WpFractionalScaleV1, event: wp_fractional_scale_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        let wp_fractional_scale_v1::Event::PreferredScale { scale } = event else { return };
        let Some(s) = w.surface.as_mut().filter(|s| s.fractional.as_ref() == Some(proxy)) else { return };
        let f = scale as f64 / 120.0;
        if s.fraction != Some(f) {
            s.fraction = Some(f);
            w.core.app.dirty = true;
        }
    }
}

impl Dispatch<WpViewporter, ()> for Widget {
    fn event(_: &mut Self, _: &WpViewporter, _: <WpViewporter as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<WpViewport, ()> for Widget {
    fn event(_: &mut Self, _: &WpViewport, _: <WpViewport as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl ProvidesRegistryState for Widget {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }

    registry_handlers![OutputState, SeatState];
}

delegate_seat!(Widget);
delegate_pointer!(Widget);
delegate_shm!(Widget);
delegate_compositor!(Widget);
delegate_output!(Widget);
delegate_layer!(Widget);
delegate_registry!(Widget);
