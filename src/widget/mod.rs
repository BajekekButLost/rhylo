mod options;
mod socket;
mod view;

use std::ffi::c_void;
use std::path::PathBuf;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

use anyhow::{Context, Result, anyhow};
use raw_window_handle::{DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle, WaylandDisplayHandle, WaylandWindowHandle, WindowHandle};
use serde_json::{Map, Value, json};
use smithay_client_toolkit::compositor::{CompositorHandler, CompositorState, Region};
use smithay_client_toolkit::output::{OutputHandler, OutputState};
use smithay_client_toolkit::reexports::calloop::{self, EventLoop, channel};
use smithay_client_toolkit::reexports::calloop_wayland_source::WaylandSource;
use smithay_client_toolkit::registry::{ProvidesRegistryState, RegistryState};
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shell::wlr_layer::{Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface, LayerSurfaceConfigure};
use smithay_client_toolkit::{delegate_compositor, delegate_layer, delegate_output, delegate_registry, registry_handlers};
use tokio::sync::mpsc;
use wayland_client::globals::registry_queue_init;
use wayland_client::protocol::{wl_output, wl_surface};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};
use wayland_protocols::wp::fractional_scale::v1::client::wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1;
use wayland_protocols::wp::fractional_scale::v1::client::wp_fractional_scale_v1::{self, WpFractionalScaleV1};
use wayland_protocols::wp::viewporter::client::wp_viewport::WpViewport;
use wayland_protocols::wp::viewporter::client::wp_viewporter::WpViewporter;

pub use self::options::Options;
use self::socket::Request;
use self::view::{Ctx, Geometry, View};
use crate::app::{App, AppMsg, LyricsState};
use crate::desktop::frame_step;
use crate::desktop::gpu::Gpu;
use crate::desktop::renderer::Renderer;
use crate::desktop::text::Text;
use crate::ipc::{self, Server};
use crate::launch::Launch;
use crate::overrides::Override;
use crate::player::{self, PlayerEvent};
use crate::state::State;

const IDLE_TICK: Duration = Duration::from_millis(250);
const STATE_CHECK: Duration = Duration::from_secs(1);
const DEFAULT_INTERVAL: f64 = 1.0 / 60.0;

static STOP: AtomicBool = AtomicBool::new(false);

extern "C" fn on_signal(_: libc::c_int) {
    STOP.store(true, Ordering::Relaxed);
}

enum Event {
    Player(PlayerEvent),
    Msg(AppMsg),
    Ipc(socket::Incoming),
}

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
    fractional: Option<WpFractionalScaleManagerV1>,
    viewporter: Option<WpViewporter>,
    display: Display,
    qh: QueueHandle<Widget>,
    surface: Option<Surface>,
    text: Option<Text>,
    view: View,
    app: App,
    opts: Options,
    geo: Geometry,
    runtime: Vec<Override>,
    server: Option<Server>,
    socket: PathBuf,
    start: Instant,
    next_frame: Instant,
    wake: Option<Instant>,
    interval: f64,
    animating: bool,
    state_stamp: Option<(SystemTime, u64)>,
    next_state_check: Instant,
    error: Option<anyhow::Error>,
    exit: bool,
}

pub fn run(opts: Options, launch: Launch, runtime: &tokio::runtime::Runtime) -> Result<()> {
    crate::front::set_desktop();
    let _guard = runtime.enter();
    let conn = Connection::connect_to_env().context("connecting to the Wayland compositor; the widget needs a Wayland session")?;
    let (globals, queue) = registry_queue_init::<Widget>(&conn).context("reading the compositor's globals")?;
    let qh = queue.handle();
    let compositor = CompositorState::bind(&globals, &qh).context("the compositor offers no wl_compositor")?;
    let layer_shell = LayerShell::bind(&globals, &qh).map_err(|_| {
        anyhow!("this compositor doesn't support wlr-layer-shell (GNOME doesn't), so the widget can't show; it works on Hyprland, Sway, KDE Plasma, niri, river and other wlroots-based compositors")
    })?;
    let fractional = globals.bind::<WpFractionalScaleManagerV1, _, _>(&qh, 1..=1, ()).ok();
    let viewporter = globals.bind::<WpViewporter, _, _>(&qh, 1..=1, ()).ok();
    let path = socket::path(&opts.name);
    let (ipc_tx, ipc_rx) = mpsc::unbounded_channel();
    let Some(server) = ipc::serve(path.clone(), ipc_tx) else {
        return Err(anyhow!("a widget named “{}” is already running, or its socket {} can't be made; pick another --name", opts.name, path.display()));
    };
    let effective = launch.effective();
    let (player_tx, player_rx) = player::spawn(effective.player.clone());
    let (msg_tx, msg_rx) = mpsc::unbounded_channel();
    let mut app = App::new(launch.cfg, launch.stamp, crate::term::TermCaps::default(), player_tx, msg_tx);
    app.persist = false;
    app.state.read_only = true;
    app.set_layers(socket::defaults(), socket::forced());
    let mut event_loop: EventLoop<Widget> = EventLoop::try_new().context("starting the event loop")?;
    WaylandSource::new(conn.clone(), queue)
        .insert(event_loop.handle())
        .map_err(|e| anyhow!("watching the Wayland connection: {}", e.error))?;
    let (tx, rx) = channel::channel::<Event>();
    event_loop
        .handle()
        .insert_source(rx, |ev, _, w: &mut Widget| {
            if let channel::Event::Msg(e) = ev {
                w.on_event(e);
            }
        })
        .map_err(|e| anyhow!("watching the player: {}", e.error))?;
    forward(player_rx, msg_rx, ipc_rx, tx);
    unsafe {
        libc::signal(libc::SIGTERM, on_signal as *const () as libc::sighandler_t);
        libc::signal(libc::SIGINT, on_signal as *const () as libc::sighandler_t);
        libc::signal(libc::SIGHUP, on_signal as *const () as libc::sighandler_t);
    }
    let display = Display(NonNull::new(conn.backend().display_ptr() as *mut c_void).context("the Wayland connection has no display")?);
    let now = Instant::now();
    let mut w = Widget {
        registry: RegistryState::new(&globals),
        outputs: OutputState::new(&globals, &qh),
        compositor,
        layer_shell,
        fractional,
        viewporter,
        display,
        qh,
        surface: None,
        text: None,
        view: View::default(),
        app,
        opts,
        geo: Geometry::default(),
        runtime: Vec::new(),
        server: Some(server),
        socket: path,
        start: now,
        next_frame: now,
        wake: None,
        interval: DEFAULT_INTERVAL,
        animating: true,
        state_stamp: State::stamp(),
        next_state_check: now + STATE_CHECK,
        error: None,
        exit: false,
    };
    w.open();
    while !w.exit && !STOP.load(Ordering::Relaxed) {
        let timeout = w.timeout();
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
    w.server = None;
    let _ = conn.flush();
    match w.error.take() {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

fn forward(
    mut player_rx: mpsc::UnboundedReceiver<PlayerEvent>,
    mut msg_rx: mpsc::UnboundedReceiver<AppMsg>,
    mut ipc_rx: mpsc::UnboundedReceiver<socket::Incoming>,
    tx: channel::Sender<Event>,
) {
    tokio::spawn(async move {
        loop {
            let ev = tokio::select! {
                Some(ev) = player_rx.recv() => Event::Player(ev),
                Some(m) = msg_rx.recv() => Event::Msg(m),
                Some(m) = ipc_rx.recv() => Event::Ipc(m),
                else => break,
            };
            if tx.send(ev).is_err() {
                break;
            }
        }
    });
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

fn lyrics_name(state: &LyricsState) -> &'static str {
    match state {
        LyricsState::NoPlayer => "no-player",
        LyricsState::NoTrack => "no-track",
        LyricsState::Unsupported(_) => "unsupported",
        LyricsState::Waiting | LyricsState::Loading => "loading",
        LyricsState::Ready { .. } => "ready",
        LyricsState::NotFound => "not-found",
    }
}

impl Widget {
    fn find_output(&self, name: &str) -> Option<wl_output::WlOutput> {
        self.outputs.outputs().find(|o| self.outputs.info(o).and_then(|i| i.name).as_deref() == Some(name))
    }

    fn open(&mut self) {
        if self.surface.is_some() {
            return;
        }
        let output = match self.opts.output.as_deref() {
            None => None,
            Some(name) => match self.find_output(name) {
                Some(o) => Some(o),
                None => return,
            },
        };
        let wl = self.compositor.create_surface(&self.qh);
        let namespace = format!("rhylo-widget-{}", self.opts.name);
        let layer = self.layer_shell.create_layer_surface(&self.qh, wl, layer_kind(self.opts.layer), Some(namespace), output.as_ref());
        place(&layer, &self.opts);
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
            size: self.opts.size,
            configured: false,
            whole: 1,
            fraction: None,
            pending: false,
        });
        self.app.dirty = true;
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
        } else {
            let Some(ptr) = NonNull::new(surf.layer.wl_surface().id().as_ptr() as *mut c_void) else { return false };
            let target = Target { display: self.display, surface: ptr };
            match Gpu::for_target(target, self.display, phys, &[wgpu::PresentMode::Mailbox, wgpu::PresentMode::Immediate, wgpu::PresentMode::Fifo]) {
                Ok(gpu) => {
                    surf.renderer = Some(Renderer::new(&gpu));
                    surf.gpu = Some(gpu);
                }
                Err(e) => {
                    self.error = Some(e);
                    self.exit = true;
                    return false;
                }
            }
        }
        if self.text.is_none() {
            self.text = Some(Text::new());
        }
        true
    }

    fn draw(&mut self) {
        if !self.ensure_gpu() {
            return;
        }
        let now = Instant::now();
        let (Some(surf), Some(text)) = (self.surface.as_mut(), self.text.as_mut()) else { return };
        let scale = surf.scale() as f32;
        let (Some(gpu), Some(renderer)) = (surf.gpu.as_mut(), surf.renderer.as_mut()) else { return };
        let dt = self.app.begin_frame(now);
        let dt = if self.animating { dt.max(self.interval) } else { dt.min(self.interval) };
        let (pw, ph) = gpu.size();
        let ctx = Ctx {
            size: (pw as f32, ph as f32),
            scale,
            dt,
            wall: now.saturating_duration_since(self.start).as_secs_f64(),
            now,
        };
        self.animating = self.view.build(&mut self.app, text, &self.opts, &self.geo, &ctx);
        let texture = match gpu.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t) | wgpu::CurrentSurfaceTexture::Suboptimal(t) => t,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                gpu.reconfigure();
                self.animating = true;
                return;
            }
            _ => {
                self.animating = true;
                return;
            }
        };
        let target = texture.texture.create_view(&wgpu::TextureViewDescriptor::default());
        renderer.render(gpu, &self.view.frame, text, &target);
        let wl = surf.layer.wl_surface();
        wl.frame(&self.qh, wl.clone());
        surf.pending = true;
        gpu.queue.present(texture);
        if let Some(step) = frame_step(self.app.cfg.desktop.max_fps, self.interval) {
            let next = self.next_frame + step;
            self.next_frame = if next > now { next } else { now + step };
        }
    }

    fn timeout(&self) -> Duration {
        let now = Instant::now();
        match self.wake {
            Some(at) => IDLE_TICK.min(at.saturating_duration_since(now)),
            None => IDLE_TICK,
        }
    }

    fn after(&mut self) {
        let now = Instant::now();
        self.app.tick(now);
        self.watch_state(now);
        self.wake = None;
        let Some(surf) = self.surface.as_ref() else { return };
        if !surf.configured || surf.pending {
            return;
        }
        let hidden = self.view.settled_hidden(&self.app, &self.opts, &self.geo);
        let wants = !hidden && (self.app.dirty || self.animating || self.app.needs_animation());
        if !wants {
            return;
        }
        let early = Duration::from_secs_f64(self.interval * 0.5);
        if frame_step(self.app.cfg.desktop.max_fps, self.interval).is_some() && now + early < self.next_frame {
            self.wake = Some(self.next_frame);
            return;
        }
        self.draw();
    }

    fn watch_state(&mut self, now: Instant) {
        if now < self.next_state_check {
            return;
        }
        self.next_state_check = now + STATE_CHECK;
        let stamp = State::stamp();
        if stamp != self.state_stamp {
            self.state_stamp = stamp;
            self.app.state_changed(State::load());
        }
    }

    fn on_event(&mut self, ev: Event) {
        match ev {
            Event::Player(e) => self.app.on_player(e),
            Event::Msg(m) => self.app.on_msg(m),
            Event::Ipc(m) => self.on_request(m),
        }
    }

    fn forward(&mut self, request: ipc::Request, reply: tokio::sync::oneshot::Sender<Value>) {
        self.app.on_ipc(ipc::Incoming { request, reply });
    }

    fn on_request(&mut self, m: socket::Incoming) {
        let answer = match m.request {
            Request::NowPlaying => return self.forward(ipc::Request::NowPlaying, m.reply),
            Request::ReloadConfig => return self.forward(ipc::Request::ReloadConfig, m.reply),
            Request::LibraryChanged(c) => return self.forward(ipc::Request::LibraryChanged(c), m.reply),
            Request::Geometry(map) => match socket::geometry(&map, &self.geo) {
                Ok(g) => {
                    if g != self.geo {
                        self.geo = g;
                        self.app.dirty = true;
                    }
                    ipc::ok(json!({}))
                }
                Err(e) => ipc::error(e),
            },
            Request::Set(map) => self.set(&map),
            Request::Show | Request::Hide => {
                self.geo.visible = matches!(m.request, Request::Show);
                self.app.dirty = true;
                ipc::ok(json!({}))
            }
            Request::State => ipc::ok(self.state()),
        };
        let _ = m.reply.send(answer);
    }

    fn set(&mut self, map: &Map<String, Value>) -> Value {
        let pairs = match socket::pairs(map) {
            Ok(p) => p,
            Err(e) => return ipc::error(e),
        };
        let mut opts = self.opts.clone();
        let mut runtime = self.runtime.clone();
        for (key, value) in &pairs {
            let result = match options::canonical(key) {
                Some("name") if value.trim() != opts.name => Err("the name can't change while the widget runs; start another one with --name".to_string()),
                Some(name) => opts.set(name, value),
                None => socket::settings(key, value).map(|list| {
                    for o in list {
                        runtime.retain(|r| r.key != o.key);
                        runtime.push(o);
                    }
                }),
            };
            if let Err(e) = result {
                return ipc::error(e);
            }
        }
        if let Some(e) = opts.placement_error() {
            return ipc::error(e);
        }
        let moved = opts.placement() != self.opts.placement();
        let reopen = opts.output != self.opts.output || opts.layer != self.opts.layer;
        self.opts = opts;
        if runtime != self.runtime {
            self.runtime = runtime;
            let mut after = self.runtime.clone();
            after.extend(socket::forced());
            self.app.set_layers(socket::defaults(), after);
        }
        if reopen {
            self.surface = None;
            self.open();
        } else if moved && let Some(s) = self.surface.as_ref() {
            place(&s.layer, &self.opts);
            s.layer.commit();
        }
        self.app.dirty = true;
        ipc::ok(json!({ "options": self.opts.describe() }))
    }

    fn state(&self) -> Value {
        let surf = self.surface.as_ref();
        let output = surf.and_then(|s| s.output.as_ref()).and_then(|o| self.outputs.info(o)).and_then(|i| i.name);
        json!({
            "name": self.opts.name,
            "socket": self.socket.display().to_string(),
            "mapped": surf.is_some_and(|s| s.configured),
            "output": output,
            "size": surf.map(|s| [s.size.0, s.size.1]),
            "scale": surf.map(|s| s.scale()),
            "visible": self.geo.visible,
            "shown": self.view.shown(),
            "idle": view::idle(&self.app),
            "playing": self.app.clock.is_playing(),
            "lyrics": lyrics_name(&self.app.lyrics),
            "geometry": {
                "content": self.geo.content,
                "clip": self.geo.clip,
                "radius": self.geo.radius,
                "opacity": self.geo.opacity,
            },
            "options": self.opts.describe(),
            "track": crate::now_playing::snapshot(&self.app, Instant::now()),
        })
    }

    fn refresh_from(&mut self, output: &wl_output::WlOutput) {
        let hz = self.outputs.info(output).and_then(|i| i.modes.iter().find(|m| m.current).map(|m| m.refresh_rate));
        self.interval = hz.filter(|mhz| *mhz >= 20_000).map(|mhz| 1000.0 / mhz as f64).unwrap_or(DEFAULT_INTERVAL);
    }

    fn rescale(&mut self) {
        self.app.dirty = true;
    }
}

impl CompositorHandler for Widget {
    fn scale_factor_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, surface: &wl_surface::WlSurface, factor: i32) {
        if let Some(s) = self.surface.as_mut().filter(|s| s.owns(surface))
            && s.whole != factor
        {
            s.whole = factor;
            self.rescale();
        }
    }

    fn transform_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: wl_output::Transform) {}

    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, surface: &wl_surface::WlSurface, _: u32) {
        if let Some(s) = self.surface.as_mut().filter(|s| s.owns(surface)) {
            s.pending = false;
        }
    }

    fn surface_enter(&mut self, _: &Connection, _: &QueueHandle<Self>, surface: &wl_surface::WlSurface, output: &wl_output::WlOutput) {
        if self.surface.as_ref().is_some_and(|s| s.owns(surface)) {
            if let Some(s) = self.surface.as_mut() {
                s.output = Some(output.clone());
            }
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
        if self.opts.output.is_some() && self.surface.as_ref().and_then(|s| s.output.as_ref()) == Some(&output) {
            self.surface = None;
        }
    }
}

impl LayerShellHandler for Widget {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface) {
        if self.surface.as_ref().is_some_and(|s| &s.layer == layer) {
            self.surface = None;
            if self.opts.output.is_none() && self.outputs.outputs().next().is_some() {
                self.open();
            }
        }
    }

    fn configure(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface, configure: LayerSurfaceConfigure, _: u32) {
        let want = self.opts.size;
        let Some(s) = self.surface.as_mut().filter(|s| &s.layer == layer) else { return };
        let (w, h) = configure.new_size;
        s.size = (if w == 0 { want.0.max(1) } else { w }, if h == 0 { want.1.max(1) } else { h });
        s.configured = true;
        let pending = s.pending;
        self.app.dirty = true;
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
            w.rescale();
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

    registry_handlers![OutputState];
}

delegate_compositor!(Widget);
delegate_output!(Widget);
delegate_layer!(Widget);
delegate_registry!(Widget);
