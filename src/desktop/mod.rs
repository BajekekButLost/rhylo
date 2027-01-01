pub(crate) mod animated;
pub(crate) mod artwork;
mod avatars;
mod check_view;
mod covers_view;
mod dialogs;
#[cfg(not(windows))]
mod drops;
mod field;
pub(crate) mod gpu;
pub(crate) mod icons;
mod ink;
pub(crate) mod input;
#[cfg(any(windows, test))]
pub(crate) mod installer;
mod intro;
mod lab;
mod library_view;
pub(crate) mod logo;
pub(crate) mod lyrics;
mod menu;
pub(crate) mod motion;
pub(crate) mod ndi_view;
mod notes_view;
mod pacing;
pub(crate) mod paint;
pub(crate) mod parts;
pub(crate) mod perf;
mod player_menu;
mod players_view;
mod posters;
mod previews;
pub(crate) mod renderer;
pub(crate) mod scenery;
mod scroll;
mod settings_view;
mod syncs_view;
pub(crate) mod text;
mod tour;
pub(crate) mod ui;
mod update_view;

use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy, OwnedDisplayHandle};
use winit::keyboard::{Key, ModifiersState, NamedKey};
#[cfg(windows)]
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::{CursorIcon, Fullscreen, Window, WindowId};

use self::gpu::Gpu;
use self::menu::Command;
use self::pacing::{Beacon, Pace};
use self::renderer::{Frame, Renderer};
use self::scenery::Scenery;
use self::text::Text;
use self::ui::{Ctx, Hit, Ui};
use crate::app::{AppMsg, Overlay};
use crate::config::ClickSeek;
use crate::ipc::Incoming;
use crate::launch::{self, Channels, Core, Launch};
use crate::player::PlayerEvent;
use crate::providers::spicy_sdk::{self, PointerKind};
use crate::ui::draw::Target;
use crate::ui::keys::Action;

pub const APP_ID: &str = "rhylo";
const IDLE_TICK: Duration = Duration::from_millis(250);
const FULLSCREEN_SETTLE: Duration = Duration::from_secs(1);
const CHROME_IDLE: Duration = Duration::from_millis(2600);
const DOUBLE_CLICK: Duration = Duration::from_millis(400);
const DEFAULT_INTERVAL: f64 = 1.0 / 60.0;
const REFRESH_CHECK: Duration = Duration::from_secs(1);

pub enum UserEvent {
    Player(PlayerEvent),
    Msg(AppMsg),
    Ipc(Incoming),
    Paste(String),
    Notice(String),
    Cover(animated::CoverEvent),
    Preview(previews::PreviewEvent),
    Dropped(Vec<String>),
    Check,
    Avatar,
    Lab(lab::Act),
}

pub fn run(launch: Launch, runtime: &tokio::runtime::Runtime) -> Result<()> {
    crate::front::set_desktop();
    #[cfg(windows)]
    crate::update::clear_leftovers();
    spicy_sdk::set_embedded(true);
    let _guard = runtime.enter();
    let event_loop = EventLoop::<UserEvent>::with_user_event().build().context("opening a connection to the display")?;
    let proxy = event_loop.create_proxy();
    let check = proxy.clone();
    avatars::set_waker(proxy.clone());
    spicy_sdk::on_challenge_change(move || {
        let _ = check.send_event(UserEvent::Check);
    });
    let start_fullscreen = launch.effective().desktop.start_fullscreen;
    let (core, channels) = launch::start(launch, crate::term::TermCaps::default());
    forward(channels, proxy.clone());
    let mut shell = Shell::new(core, event_loop.owned_display_handle(), proxy, start_fullscreen);
    event_loop.run_app(&mut shell).context("running the window")?;
    if let Some(e) = shell.error.take() {
        return Err(e);
    }
    if let Some(core) = shell.core.take() {
        core.finish(&[]);
    }
    Ok(())
}

pub(crate) fn frame_step(max_fps: u32, refresh: f64) -> Option<Duration> {
    let step = 1.0 / max_fps.clamp(10, 480) as f64;
    (max_fps > 0 && step > refresh * 1.05).then(|| Duration::from_secs_f64(step))
}

fn forward(channels: Channels, proxy: EventLoopProxy<UserEvent>) {
    let Channels {
        mut player_rx,
        mut msg_rx,
        mut ipc_rx,
    } = channels;
    tokio::spawn(async move {
        loop {
            let ev = tokio::select! {
                Some(ev) = player_rx.recv() => UserEvent::Player(ev),
                Some(m) = msg_rx.recv() => UserEvent::Msg(m),
                Some(m) = ipc_rx.recv() => UserEvent::Ipc(m),
                else => break,
            };
            if proxy.send_event(ev).is_err() {
                break;
            }
        }
    });
}

struct Shell {
    core: Option<Core>,
    display: OwnedDisplayHandle,
    proxy: EventLoopProxy<UserEvent>,
    window: Option<Arc<Window>>,
    gpu: Option<Gpu>,
    renderer: Option<Renderer>,
    text: Option<Text>,
    scenery: Scenery,
    ui: Ui,
    frame: Frame,
    perf: perf::Perf,
    mods: ModifiersState,
    cursor: Option<(f32, f32)>,
    last_motion: Instant,
    fullscreen: bool,
    start_fullscreen: bool,
    x11: bool,
    fullscreen_pending: Option<Instant>,
    start: Instant,
    last_frame: Instant,
    next_frame: Instant,
    animating: bool,
    pace: Pace,
    beacon: Beacon,
    focused: bool,
    occluded: bool,
    logo_fade: logo::Fade,
    logo_themed: bool,
    artwork: artwork::Artwork,
    previews: previews::Previews,
    #[cfg(not(windows))]
    drops: Option<drops::Drops>,
    #[cfg(not(windows))]
    ndi: crate::widget::ndi::session::Host,
    icon: Option<logo::Variant>,
    intro: Option<intro::Intro>,
    cursor_hidden: bool,
    cursor_icon: CursorIcon,
    last_click: Option<(Instant, (f32, f32))>,
    field_drag: Option<field::Placed>,
    field_clicks: Option<(Instant, u8, usize)>,
    check_inside: bool,
    check_down: bool,
    title: String,
    interval: f64,
    refresh_check: Instant,
    lab: Option<Box<lab::Lab>>,
    error: Option<anyhow::Error>,
}

impl Shell {
    fn new(core: Core, display: OwnedDisplayHandle, proxy: EventLoopProxy<UserEvent>, start_fullscreen: bool) -> Self {
        let now = Instant::now();
        let covers = proxy.clone();
        let wake = Arc::new(move |ev| {
            let _ = covers.send_event(UserEvent::Cover(ev));
        });
        let artwork = artwork::Artwork::new(wake, core.app.client.clone());
        let previews = previews::Previews::new(proxy.clone(), core.app.client.clone());
        let mut ui = Ui::default();
        ui.posters.wake_with(proxy.clone());
        let lab = crate::dev::enabled().then(|| Box::new(lab::Lab::new()));
        Self {
            core: Some(core),
            display,
            proxy,
            window: None,
            gpu: None,
            renderer: None,
            text: None,
            scenery: Scenery::default(),
            ui,
            frame: Frame::default(),
            perf: perf::Perf::default(),
            mods: ModifiersState::empty(),
            cursor: None,
            last_motion: now,
            fullscreen: false,
            start_fullscreen,
            x11: false,
            fullscreen_pending: None,
            start: now,
            last_frame: now,
            next_frame: now,
            animating: true,
            pace: Pace::Screen,
            beacon: Beacon::default(),
            focused: true,
            occluded: false,
            logo_fade: logo::Fade::default(),
            logo_themed: false,
            artwork,
            previews,
            #[cfg(not(windows))]
            drops: None,
            #[cfg(not(windows))]
            ndi: Default::default(),
            icon: None,
            intro: None,
            cursor_hidden: false,
            cursor_icon: CursorIcon::Default,
            last_click: None,
            field_drag: None,
            field_clicks: None,
            check_inside: false,
            check_down: false,
            title: "Rhylo".to_string(),
            interval: DEFAULT_INTERVAL,
            refresh_check: now,
            lab,
            error: None,
        }
    }

    fn app(&mut self) -> &mut crate::app::App {
        &mut self.core.as_mut().expect("core").app
    }

    fn create(&mut self, event_loop: &ActiveEventLoop) -> Result<()> {
        let size = self.core.as_ref().and_then(|c| c.app.state.window).unwrap_or([1180, 760]);
        let maximized = self.core.as_ref().is_some_and(|c| c.app.state.maximized);
        let mut attrs = Window::default_attributes()
            .with_title("Rhylo")
            .with_transparent(true)
            .with_maximized(maximized)
            .with_min_inner_size(LogicalSize::new(420.0, 320.0))
            .with_inner_size(LogicalSize::new(size[0].max(420) as f64, size[1].max(320) as f64));
        #[cfg(target_os = "linux")]
        {
            use winit::platform::wayland::WindowAttributesExtWayland;
            use winit::platform::x11::ActiveEventLoopExtX11;
            attrs = WindowAttributesExtWayland::with_name(attrs, APP_ID, APP_ID);
            self.x11 = event_loop.is_x11();
        }
        #[cfg(windows)]
        {
            use winit::platform::windows::WindowAttributesExtWindows;
            attrs = attrs
                .with_no_redirection_bitmap(true)
                .with_class_name(APP_ID)
                .with_theme(Some(winit::window::Theme::Dark))
                .with_window_icon(logo::Variant::Light.window_icon())
                .with_visible(false);
        }
        if self.start_fullscreen {
            attrs = attrs.with_fullscreen(Some(Fullscreen::Borderless(None)));
            self.fullscreen = true;
            self.fullscreen_pending = Some(Instant::now());
        }
        let window = Arc::new(event_loop.create_window(attrs).context("creating the window")?);
        let opened = window.inner_size();
        log::info!("opened a window of {}x{} pixels with a scale of {}", opened.width, opened.height, window.scale_factor());
        let touring = self.core.as_ref().is_some_and(|c| c.app.guide.is_some());
        self.intro = Some(intro::Intro::new(window.scale_factor() as f32, if touring { intro::TOUR_STRETCH } else { 1.0 }, !touring));
        let card = self.app().cfg.desktop.graphics_card;
        let gpu = Gpu::new(window.clone(), self.display.clone(), card)?;
        let mut renderer = Renderer::new(&gpu);
        renderer.start_intro(&gpu);
        self.ui.lyrics.preload();
        self.text = Some(Text::new());
        self.gpu = Some(gpu);
        self.renderer = Some(renderer);
        window.request_redraw();
        #[cfg(not(windows))]
        {
            self.drops = drops::Drops::new(&window, self.proxy.clone());
            log::debug!("dropping files on the window is {}", if self.drops.is_some() { "ready" } else { "not available here" });
        }
        #[cfg(windows)]
        if let Ok(RawWindowHandle::Win32(handle)) = window.window_handle().map(|h| h.as_raw()) {
            crate::win::set_window(handle.hwnd.get());
        }
        self.window = Some(window);
        self.icon = None;
        self.measure_refresh();
        #[cfg(windows)]
        {
            self.redraw();
            if let (Some(window), Some(gpu)) = (self.window.as_ref(), self.gpu.as_ref()) {
                gpu.settle();
                window.set_visible(true);
                window.request_redraw();
            }
        }
        Ok(())
    }

    fn measure_refresh(&mut self) {
        let hz = self.window.as_ref().and_then(|w| w.current_monitor()).and_then(|m| m.refresh_rate_millihertz());
        let interval = hz.filter(|mhz| *mhz >= 20_000).map(|mhz| 1000.0 / mhz as f64).unwrap_or(DEFAULT_INTERVAL);
        if interval != self.interval {
            log::info!("the screen runs at {:.1} Hz with a scale of {}", 1.0 / interval, self.scale());
        }
        self.interval = interval;
    }

    fn scale(&self) -> f32 {
        self.window.as_ref().map(|w| w.scale_factor() as f32).unwrap_or(1.0)
    }

    fn sync_artwork(&mut self, now: Instant) {
        let Some(core) = self.core.as_ref() else { return };
        let mut stage = artwork::Stage {
            app: &core.app,
            art: &mut self.ui.art,
            scenery: &mut self.scenery,
            gpu: self.gpu.as_ref(),
            renderer: self.renderer.as_mut(),
            now,
        };
        if self.artwork.sync_still(&mut stage) {
            self.animating = true;
        }
        let hidden = self.intro.as_ref().is_some_and(|i| i.hides_content(now));
        if let Some(tint) = self.artwork.sync_video(&mut stage, hidden).filter(|_| self.logo_themed) {
            self.logo_fade.follow(tint);
        }
    }

    fn sync_previews(&mut self) {
        if let (Some(gpu), Some(r)) = (self.gpu.as_ref(), self.renderer.as_mut()) {
            self.previews.frames(|slot, frame| r.set_video(gpu, slot, frame));
        }
        self.ui.live_reels = self.previews.live();
    }

    fn sync_logo(&mut self) {
        let Some(core) = self.core.as_ref() else { return };
        let app = &core.app;
        let welcome = app.guide.as_ref().is_some_and(|g| g.step == crate::ui::onboarding::Step::Welcome);
        let themed = app.cfg.appearance.album_theming && app.track.is_some() && app.artwork.is_some() && !welcome;
        self.logo_themed = themed;
        self.ui.logo = if welcome { logo::Variant::Dark } else { self.ui.logo.pick(self.artwork.lightness.filter(|_| themed)) };
        self.logo_fade.aim(self.artwork.tint.filter(|_| themed).unwrap_or(logo::Tint::BRAND));
        if self.icon != Some(self.ui.logo)
            && let Some(window) = self.window.as_ref()
        {
            window.set_window_icon(self.ui.logo.window_icon());
            self.icon = Some(self.ui.logo);
        }
    }

    fn loaded(&self) -> bool {
        if self.lab.as_ref().is_some_and(|l| l.holds_intro(Instant::now())) {
            return false;
        }
        let Some(core) = self.core.as_ref() else { return true };
        let app = &core.app;
        if app.guide.as_ref().is_some_and(|g| g.step == crate::ui::onboarding::Step::Welcome) {
            return true;
        }
        let lyrics = !matches!(app.lyrics, crate::app::LyricsState::Loading | crate::app::LyricsState::Waiting);
        let art = self.artwork.settled(app);
        let video = !self.artwork.animated.expecting() || self.artwork.animated.active().is_some();
        lyrics && art && video
    }

    fn sync_intro(&mut self, now: Instant) {
        if self.core.as_ref().is_some_and(|c| c.app.handoff) {
            self.app().handoff = false;
            self.intro = Some(intro::Intro::handoff().starting(now));
            if let (Some(gpu), Some(r)) = (self.gpu.as_ref(), self.renderer.as_mut()) {
                r.start_intro(gpu);
            }
        }
        let scale = self.scale();
        if self.core.as_mut().is_some_and(|c| std::mem::take(&mut c.app.replay_intro)) {
            let mut intro = intro::Intro::new(scale, 1.0, true).starting(now);
            intro.saw_player();
            self.intro = Some(intro);
            if let (Some(gpu), Some(r)) = (self.gpu.as_ref(), self.renderer.as_mut()) {
                r.start_intro(gpu);
            }
        }
        let loaded = self.loaded();
        let welcome = self.core.as_ref().and_then(|c| c.app.guide.as_ref()).is_some_and(|g| g.step == crate::ui::onboarding::Step::Welcome);
        self.ui.intro_hiding = self.intro.as_ref().is_some_and(|i| i.hides_content(now));
        let Some(intro) = self.intro.as_mut() else {
            self.frame.intro = None;
            return;
        };
        if welcome {
            intro.saw_player();
        }
        if let Some(frame) = intro.tick(now, loaded)
            && let (Some(gpu), Some(r)) = (self.gpu.as_ref(), self.renderer.as_mut())
        {
            r.set_intro_frame(gpu, &frame);
        }
        if intro.finished(now) {
            self.intro = None;
            self.frame.intro = None;
            return;
        }
        let size = self.gpu.as_ref().map(|g| g.size()).unwrap_or((1, 1));
        self.frame.intro = Some(intro.draw(now, (size.0 as f32, size.1 as f32), scale));    }

    fn staged(&self, now: Instant) -> Instant {
        self.lab.as_ref().map_or(now, |l| l.time.at(now))
    }

    fn redraw(&mut self) {
        let now = Instant::now();
        let staged = self.staged(now);
        let expected = self.animating;
        if std::mem::take(&mut self.ui.tour.drop) {
            self.app().end_demo();
        }
        if let Some(skipped) = self.ui.tour.done.take() {
            self.app().finish_onboarding(skipped);
        }
        self.sync_artwork(now);
        self.sync_previews();
        self.ui.cover_expected = self.artwork.animated.expecting();
        self.ui.covers = self.artwork.animated.availability();
        self.sync_logo();
        self.sync_intro(staged);
        self.ui.intro_on = self.intro.is_some();
        self.app().revealing = self.ui.intro_on && !self.ui.intro_hiding;
        let scale = self.scale();
        let Some(core) = self.core.as_mut() else { return };
        let app = &mut core.app;
        self.next_frame = self.pace.after(now, self.next_frame);
        let dt = app.begin_frame(now);
        let dt = if self.animating { dt } else { dt.min(self.interval) };
        let dt = self.lab.as_mut().map_or(dt, |l| l.time.stretch(dt));
        let (Some(gpu), Some(renderer), Some(text)) = (self.gpu.as_mut(), self.renderer.as_mut(), self.text.as_mut()) else { return };
        let (w, h) = gpu.size();
        let playing = app.clock.is_playing();
        let family = text::ui_family(&app.cfg.desktop.ui_font_family);
        let ctx = Ctx {
            size: (w as f32, h as f32),
            scale,
            now,
            dt,
            leap: false,
            wall: staged.saturating_duration_since(self.start).as_secs_f64(),
            fullscreen: self.fullscreen,
            cursor: self.cursor,
            cursor_hidden: self.cursor_hidden,
            family,
        };
        let moving = self.scenery.update(dt, playing, &app.cfg.desktop);
        let tinting = self.logo_fade.update(dt, app.cfg.desktop.animation_speed);
        self.ui.logo_tint = self.logo_fade.current();
        let build_start = Instant::now();
        let built = self.ui.build(app, text, &mut self.frame, &ctx);
        let build_time = build_start.elapsed();
        if app.cfg.desktop.show_performance {
            self.perf.sample(now);
            let stats = perf::Stats {
                quads: self.frame.scene.quads.len() + self.frame.overlay.quads.len(),
                size: (w, h),
                scale,
                pace: self.pace,
                wanted: app.cfg.desktop.max_fps,
                resting: !self.focused && !self.fullscreen && app.cfg.desktop.unfocused_fps > 0,
                refresh: self.interval,
            };
            let mut pen = paint::Pen {
                text,
                layer: &mut self.frame.overlay,
                clip: paint::NO_CLIP,
                edge: [0.0; 2],
                family: &ctx.family,
                scale,
            };
            self.perf.draw(&mut pen, w as f32, self.ui.song_right, 16.0 * scale, &gpu.adapter, &stats);
        }
        if let Some(lab) = self.lab.as_ref() {
            lab.outline(text, &mut self.frame, &self.ui, scale);
        }
        let opacity = if gpu.translucent { app.cfg.desktop.window_opacity.clamp(0.2, 1.0) } else { 1.0 };
        self.frame.scenery = self.scenery.uniform((w, h), &app.cfg.desktop, opacity);
        self.frame.scenery_step = app.cfg.desktop.scenery_quality.step();
        self.frame.scenery_every = match app.cfg.desktop.scenery_fps {
            0 => Duration::ZERO,
            fps => Duration::from_secs_f64(1.0 / fps as f64),
        };
        let light = self.ui.scenery_light.clamp(0.0, 1.0);
        self.frame.scenery.look[1] = 1.0 - (1.0 - self.frame.scenery.look[1]) * light;
        self.animating = built.animating || moving || tinting || app.needs_animation() || self.intro.is_some();
        app.dirty = false;
        let limit = app.cfg.desktop.max_fps;
        let resting = !self.focused && !self.fullscreen && app.cfg.desktop.unfocused_fps > 0;
        let acquire_start = Instant::now();
        let Some(surface) = gpu.acquire() else {
            self.animating = true;
            return;
        };
        let view = surface.texture.create_view(&wgpu::TextureViewDescriptor::default());
        let render_start = Instant::now();
        renderer.render(gpu, &mut self.frame, text, &view);
        let present_start = Instant::now();
        let free = self.pace.is_free();
        let signal = self.window.as_ref().filter(|_| !free || !self.beacon.waiting());
        if let Some(window) = signal {
            window.pre_present_notify();
        }
        gpu.queue.present(surface);
        if free && let Some(window) = signal {
            window.request_redraw();
            self.beacon.ask(now);
        }
        self.perf.record(now, now.saturating_duration_since(self.last_frame), build_time, render_start.elapsed());
        if let Some(lab) = self.lab.as_mut() {
            let marks = [now, build_start, acquire_start, render_start, present_start, Instant::now()];
            let (pace, refresh) = (self.pace, self.interval);
            lab.record(now.saturating_duration_since(self.last_frame), marks, expected, pace.fps(refresh), || {
                lab::Drawing::of(gpu, &self.frame, scale, perf::pacing(pace, refresh, limit, resting))
            });
        }
        self.last_frame = now;
    }

    fn sync_title(&mut self) {
        let Some(core) = self.core.as_ref() else { return };
        let title = match core.app.track.as_ref() {
            Some(t) if !t.artists.is_empty() => format!("{} — {} · Rhylo", crate::title::shown(&t.title, &core.app.cfg), t.artists.join(", ")),
            Some(t) if !t.title.is_empty() => format!("{} · Rhylo", crate::title::shown(&t.title, &core.app.cfg)),
            _ => "Rhylo".to_string(),
        };
        if title != self.title {
            if let Some(w) = self.window.as_ref() {
                w.set_title(&title);
            }
            self.title = title;
        }
    }

    fn update_cursor(&mut self) {
        let Some((x, y)) = self.cursor else { return };
        let seek = self.core.as_ref().is_some_and(|c| c.app.cfg.scroll.click_seek != ClickSeek::Off);
        let icon = self.ui.cursor_icon(x, y, seek);
        if icon != self.cursor_icon {
            self.cursor_icon = icon;
            if let Some(w) = self.window.as_ref() {
                w.set_cursor(icon);
            }
        }
    }

    fn toggle_fullscreen(&mut self) {
        let Some(window) = self.window.as_ref() else { return };
        self.fullscreen = !self.detect_fullscreen(window);
        window.set_fullscreen(self.fullscreen.then_some(Fullscreen::Borderless(None)));
        self.last_motion = Instant::now();
        self.fullscreen_pending = Some(self.last_motion);
        self.app().dirty = true;
    }

    fn toggle_performance(&mut self) {
        let app = self.app();
        let old = app.cfg.clone();
        app.cfg.desktop.show_performance = !old.desktop.show_performance;
        app.apply_config(&old);
    }

    fn detect_fullscreen(&self, window: &Window) -> bool {
        if !self.x11 {
            return window.fullscreen().is_some();
        }
        let Some(monitor) = window.current_monitor() else { return false };
        let Ok(position) = window.inner_position() else { return false };
        position == monitor.position() && window.inner_size() == monitor.size() && !window.is_maximized()
    }

    fn resized(&mut self, size: winit::dpi::PhysicalSize<u32>) {
        if let Some(gpu) = self.gpu.as_mut() {
            gpu.resize(size.width, size.height);
        }
        self.fullscreen_pending = None;
        self.sync_fullscreen();
        if !self.fullscreen {
            let maximized = self.window.as_ref().is_some_and(|w| w.is_maximized());
            let scale = self.scale() as f64;
            let logical = size.to_logical::<f64>(scale);
            self.app().state.maximized = maximized;
            if !maximized {
                self.app().state.window = Some([logical.width.round() as u32, logical.height.round() as u32]);
            }
        }
        self.measure_refresh();
        self.app().dirty = true;
    }

    fn sync_fullscreen(&mut self) {
        if self.fullscreen_pending.is_some_and(|at| at.elapsed() < FULLSCREEN_SETTLE) {
            return;
        }
        self.fullscreen_pending = None;
        let Some(window) = self.window.as_ref() else { return };
        let fullscreen = self.detect_fullscreen(window);
        if fullscreen != self.fullscreen {
            self.fullscreen = fullscreen;
            self.last_motion = Instant::now();
            if let Some(core) = self.core.as_mut() {
                core.app.dirty = true;
            }
        }
    }

    fn open_menu(&mut self) {
        let Some(at) = self.cursor else { return };
        let beside = self.ui.beside_dock(&self.core.as_ref().expect("core").app, at.0, at.1);
        if !(matches!(self.app().overlay, Overlay::None) || beside) || self.ui.guide_rect.is_some_and(|r| r.contains(at.0, at.1)) {
            return;
        }
        let line = self.current_line();
        let fullscreen = self.fullscreen;
        let performance = self.app().cfg.desktop.show_performance;
        let app = self.app();
        let track = app.track.is_some();
        let offset = track && app.track_offset_ms() != 0;
        let shift = |label: &str, sign: i64| {
            let steps = [50, 250].map(|ms| menu::button(&format!("{ms} ms"), Command::App(Action::Offset(sign * ms)), false, true));
            menu::row(label, steps.into())
        };
        let mut entries = vec![
            menu::entry("Choose a sync", Command::App(Action::Syncs)),
            menu::entry("Local library", Command::App(Action::Library)),
            menu::entry("Choose a player", Command::App(Action::Players)),
        ];
        if app.cover_subject().is_some() {
            entries.push(menu::entry("Choose animated artwork", Command::Artwork));
        }
        entries.push(None);
        if track {
            entries.push(shift("Lyrics earlier", 1));
            entries.push(shift("Lyrics later", -1));
            if offset {
                entries.push(menu::entry("Reset this song's timing", Command::App(Action::OffsetReset)));
            }
            entries.push(menu::entry("Fetch lyrics again", Command::App(Action::Refetch)));
            entries.push(None);
        }
        if let crate::app::LyricsState::Ready { prepared, .. } = &app.lyrics {
            let lyrics = &prepared.lyrics;
            let rise = app.cfg.appearance.style == crate::config::VisualStyle::Rise;
            entries.push(menu::row("Lyric style", vec![
                menu::button("Rise", Command::App(Action::ToggleStyle), rise, false),
                menu::button("Flow", Command::App(Action::ToggleStyle), !rise, false),
            ]));
            let toggle = |on: bool, what: &str, action: Action| menu::entry(&format!("{} {what}", if on { "Hide" } else { "Show" }), Command::App(action));
            if lyrics.has_translation() {
                entries.push(toggle(app.cfg.lyrics.translation, "translation", Action::ToggleTranslation));
            }
            if lyrics.has_romanization() {
                entries.push(toggle(app.cfg.lyrics.romanization, "romanization", Action::ToggleRomanization));
            }
            if lyrics.lines.iter().any(|l| !l.background.is_empty()) {
                entries.push(toggle(app.cfg.lyrics.background_vocals, "background vocals", Action::ToggleBackgroundVocals));
            }
        }
        if track {
            entries.push(menu::entry(if app.cfg.appearance.show_header { "Hide track info" } else { "Show track info" }, Command::App(Action::ToggleHeader)));
        }
        if app.follow.manual {
            entries.push(menu::entry("Follow the song", Command::App(Action::Follow)));
        }
        entries.push(None);
        if line.is_some() {
            entries.push(menu::entry("Copy lyric line", Command::CopyLine));
        }
        if track {
            entries.push(menu::entry("Copy song title", Command::CopyTitle));
        }
        entries.push(None);
        entries.push(menu::entry(if fullscreen { "Exit fullscreen" } else { "Fullscreen" }, Command::Fullscreen));
        entries.push(menu::entry(if performance { "Hide performance" } else { "Show performance" }, Command::Performance));
        entries.push(menu::entry("Settings", Command::App(Action::Settings)));
        entries.push(menu::entry("Quit Rhylo", Command::App(Action::Quit)));
        self.ui.menu = Some(menu::Menu::new(at, entries));
        self.app().dirty = true;
    }

    fn close_menu(&mut self) -> bool {
        let Some(m) = self.ui.menu.as_mut().filter(|m| m.open) else { return false };
        m.open = false;
        self.app().dirty = true;
        true
    }

    fn close_popover(&mut self) -> bool {
        if !self.ui.popover.open {
            return false;
        }
        self.ui.popover.open = false;
        self.app().dirty = true;
        true
    }

    fn pick_player(&mut self, choice: usize) {
        self.close_popover();
        self.app().choose_player(choice);
    }

    fn popover_key(&mut self, key: &Key) -> bool {
        if !self.ui.popover.open {
            return false;
        }
        let last = self.app().players.len();
        let focus = self.ui.popover.focus;
        match key {
            Key::Named(NamedKey::Escape) => {
                self.close_popover();
            }
            Key::Named(NamedKey::ArrowDown) => self.ui.popover.focus = (focus + 1).min(last),
            Key::Named(NamedKey::ArrowUp) => self.ui.popover.focus = focus.saturating_sub(1),
            Key::Named(NamedKey::Home) => self.ui.popover.focus = 0,
            Key::Named(NamedKey::End) => self.ui.popover.focus = last,
            Key::Named(NamedKey::Enter | NamedKey::Space) => self.pick_player(focus),
            _ => return false,
        }
        self.app().dirty = true;
        true
    }

    fn current_line(&self) -> Option<String> {
        let app = &self.core.as_ref()?.app;
        let (prepared, _) = app.prepared()?;
        let item = prepared.items.get(self.ui.last_item?)?;
        let crate::lyrics::process::ItemKind::Line(i) = item.kind else { return None };
        let text = prepared.lyrics.lines.get(i)?.lead.text();
        let text = text.trim();
        (!text.is_empty()).then(|| text.to_string())
    }

    fn run_command(&mut self, command: Command) {
        match command {
            Command::App(action) => self.app().on_action(action),
            Command::Fullscreen => self.toggle_fullscreen(),
            Command::Performance => self.toggle_performance(),
            Command::Artwork => self.app().open_covers(),
            Command::CopyLine => {
                if let Some(text) = self.current_line() {
                    self.copy(text, "Copied the lyric line");
                }
            }
            Command::CopyTitle => {
                let title = self.app().track.as_ref().map(|t| {
                    if t.artists.is_empty() {
                        t.title.clone()
                    } else {
                        format!("{} — {}", t.title, t.artists.join(", "))
                    }
                });
                if let Some(text) = title {
                    self.copy(text, "Copied the song title");
                }
            }
        }
    }

    fn copy(&mut self, text: String, done: &'static str) {
        let proxy = self.proxy.clone();
        tokio::task::spawn_blocking(move || {
            let msg = match crate::clipboard::copy(&text) {
                Ok(()) => done.to_string(),
                Err(e) => e,
            };
            let _ = proxy.send_event(UserEvent::Notice(msg));
        });
    }

    fn check_point(&self, (x, y): (f32, f32)) -> Option<(f64, f64, bool)> {
        let (r, (fw, fh)) = self.ui.check_frame?;
        let fx = (x - r.x) / r.w.max(1.0) * fw as f32;
        let fy = (y - r.y) / r.h.max(1.0) * fh as f32;
        Some((fx as f64, fy as f64, r.contains(x, y)))
    }

    fn check_move(&mut self, p: (f32, f32)) {
        let Some((x, y, inside)) = self.check_point(p) else {
            self.check_inside = false;
            self.check_down = false;
            return;
        };
        if inside || self.check_down {
            spicy_sdk::pointer(PointerKind::Move, x, y);
        } else if self.check_inside {
            spicy_sdk::pointer(PointerKind::Leave, x, y);
        }
        self.check_inside = inside || self.check_down;
    }

    fn check_leave(&mut self) {
        if self.check_inside || self.check_down {
            spicy_sdk::pointer(PointerKind::Leave, -1.0, -1.0);
        }
        self.check_inside = false;
        self.check_down = false;
    }

    fn check_press(&mut self) -> bool {
        if self.ui.check_frame.is_none() {
            return false;
        }
        let Some(p) = self.cursor else { return true };
        match self.ui.hit_at(p.0, p.1) {
            Some(Hit::CheckFrame) => {
                if let Some((x, y, _)) = self.check_point(p) {
                    spicy_sdk::pointer(PointerKind::Down, x, y);
                    self.check_down = true;
                    self.check_inside = true;
                }
            }
            Some(Hit::CheckDismiss) => self.dismiss_check(),
            _ => {}
        }
        true
    }

    fn check_release(&mut self) {
        if !std::mem::take(&mut self.check_down) {
            return;
        }
        let Some((x, y, inside)) = self.cursor.and_then(|p| self.check_point(p)) else { return };
        spicy_sdk::pointer(PointerKind::Up, x, y);
        if !inside {
            spicy_sdk::pointer(PointerKind::Leave, x, y);
            self.check_inside = false;
        }
    }

    fn dismiss_check(&mut self) {
        spicy_sdk::dismiss();
        self.check_inside = false;
        self.check_down = false;
        self.app().dirty = true;
    }

    fn hover_drop(&mut self, over: bool) {
        if self.ui.dropping != over {
            self.ui.dropping = over;
            self.app().dirty = true;
        }
    }

    fn flush_outbox(&mut self) {
        if let Some(text) = self.app().clipboard_out.take() {
            std::thread::spawn(move || {
                if let Err(e) = crate::clipboard::copy(&text) {
                    log::warn!("{e}");
                }
            });
        }
        if let Some(url) = self.app().open_link.take() {
            input::open_url(&url);
        }
    }

    fn click(&mut self, event_loop: &ActiveEventLoop) {
        let Some((x, y)) = self.cursor else { return };
        let hit = self.ui.hit_at(x, y);
        if self.ui.menu.as_ref().is_some_and(|m| m.open) {
            match hit {
                Some(Hit::Menu(i)) => {
                    let command = self.ui.menu.as_ref().and_then(|m| m.command(i));
                    self.close_menu();
                    if let Some(c) = command {
                        self.run_command(c);
                    }
                }
                Some(Hit::MenuButton(i, j)) => {
                    let button = self.ui.menu.as_ref().and_then(|m| m.button(i, j)).map(|b| (b.command, b.keep_open));
                    if let Some((command, keep_open)) = button {
                        if !keep_open {
                            self.close_menu();
                        }
                        self.run_command(command);
                        self.app().dirty = true;
                    }
                }
                Some(Hit::MenuArea) => {}
                _ => {
                    self.close_menu();
                }
            }
            return;
        }
        if self.ui.popover.open {
            match hit {
                Some(Hit::PlayerPick(i)) => self.pick_player(i),
                Some(Hit::PlayerArea) => {}
                _ => {
                    self.close_popover();
                }
            }
            return;
        }
        if self.check_press() {
            return;
        }
        if !matches!(hit, Some(Hit::GuideSave | Hit::Key(..) | Hit::RowKey(..)))
            && let Some(p) = self.ui.placed_fields.iter().find(|p| p.area.contains(x, y)).cloned()
        {
            let at = p.index_at(x);
            let now = Instant::now();
            let count = match self.field_clicks {
                Some((t, n, last)) if now.saturating_duration_since(t) < Duration::from_millis(450) && last == at => n % 3 + 1,
                _ => 1,
            };
            self.field_clicks = Some((now, count, at));
            let shift = self.mods.shift_key();
            if let Some(e) = self.app().edit_mut() {
                match count {
                    2 => e.select_word_at(at),
                    3 => e.select_all(),
                    _ => e.place(at, shift),
                }
            }
            self.field_drag = (count == 1).then_some(p);
            return;
        }
        let overlay = !matches!(self.app().overlay, Overlay::None) && !self.ui.beside_dock(&self.core.as_ref().expect("core").app, x, y);
        if overlay {
            match hit {
                Some(Hit::Target(Target::Row(i))) => self.app().overlay_activate(i),
                Some(Hit::Target(t)) => self.app().overlay_click(Some(t), true),
                Some(Hit::Modal) => self.app().overlay_click(None, true),
                Some(Hit::Close) => self.app().overlay_click(None, false),
                Some(Hit::Dock) => {
                    self.ui.docked = !self.ui.docked;
                    self.app().dirty = true;
                }
                Some(Hit::NavCollapse) => {
                    self.ui.nav_choice = Some(!self.ui.nav_collapsed);
                    self.app().clear_settings_search(false);
                }
                Some(Hit::Search) => {
                    if !self.app().focus_covers_search() {
                        self.app().focus_settings_search();
                    }
                }
                Some(Hit::ClearSearch) => {
                    if !self.app().clear_covers_search() {
                        self.app().clear_settings_search(true);
                    }
                }
                Some(Hit::Found(i)) => self.app().open_settings_result(i),
                Some(Hit::Key(row, code)) => self.app().settings_key(row, code),
                Some(Hit::RowKey(row, code)) => self.app().overlay_key(row, code),
                Some(Hit::Set(row, value)) => self.app().settings_direct(row, value),
                Some(Hit::Link(url)) => input::open_url(&url),
                #[cfg(not(windows))]
                Some(Hit::Ndi(command)) => {
                    if let Some(core) = self.core.as_mut() {
                        self.ndi.command(command, &mut core.app);
                    }
                }
                Some(Hit::Slider(row, track)) => {
                    self.ui.dragging = Some((row, track));
                    let f = ((x - track.x) / track.w.max(1.0)).clamp(0.0, 1.0) as f64;
                    self.app().settings_direct(row, crate::ui::settings::Direct::Fraction(f));
                }
                _ => self.app().overlay_click(None, false),
            }
            return;
        }
        match hit {
            Some(Hit::Action(a)) => self.app().on_action(a),
            Some(Hit::Guide(Target::Row(i))) => self.app().guide_key(i, crossterm::event::KeyCode::Enter),
            Some(Hit::GuideKey(i, code)) => self.app().guide_key(i, code),
            Some(Hit::GuideSave) => self.app().guide_press(crossterm::event::KeyCode::Enter),
            Some(Hit::GuideNext) => self.app().guide_continue(),
            Some(Hit::GuideSkip) => self.app().leave_onboarding(true),
            Some(Hit::GuideBack) => self.app().guide_back(),
            Some(Hit::GuideJump(i)) => self.app().guide_jump(i),
            Some(Hit::GuideSet(i, value)) => self.app().guide_direct(i, value),
            Some(Hit::GuideFont(name)) => self.app().guide_font(name),
            Some(Hit::GuideFold(folded)) => self.app().guide_fold(folded),
            Some(Hit::GuideSlider(row, track)) => {
                self.ui.dragging = Some((row, track));
                let f = ((x - track.x) / track.w.max(1.0)).clamp(0.0, 1.0) as f64;
                self.app().guide_direct(row, crate::ui::settings::Direct::Fraction(f));
            }
            Some(Hit::GuideArea) if self.app().guide.as_ref().is_some_and(|g| g.editing.is_some()) => self.app().guide_press(crossterm::event::KeyCode::Enter),
            Some(Hit::Seek) => {
                if let Some(bar) = self.ui.bar {
                    self.ui.scrub = Some(((x - bar.x) / bar.w.max(1.0)).clamp(0.0, 1.0) as f64);
                }
            }
            Some(Hit::Volume) => {
                if let Some(bar) = self.ui.volume_bar {
                    let level = ((x - bar.x) / bar.w.max(1.0)).clamp(0.0, 1.0) as f64;
                    if self.app().can_control() {
                        self.drag_volume(level);
                    } else {
                        self.app().set_volume(level, false);
                    }
                }
            }
            Some(Hit::Lyric(time)) => {
                if self.app().cfg.scroll.click_seek != ClickSeek::Off {
                    self.app().seek_lyric(time);
                }
            }
            Some(Hit::Link(url)) => input::open_url(&url),
            Some(Hit::Drag) => {
                if let Some(w) = self.window.as_ref() {
                    let _ = w.drag_window();
                }
            }
            None => {
                let now = Instant::now();
                let double = self
                    .last_click
                    .is_some_and(|(at, (px, py))| now.saturating_duration_since(at) < DOUBLE_CLICK && (px - x).abs() + (py - y).abs() < 8.0 * self.scale());
                if double {
                    self.last_click = None;
                    self.toggle_fullscreen();
                    return;
                }
                self.last_click = Some((now, (x, y)));
            }
            _ => {}
        }
        if self.app().fullscreen_toggle {
            self.app().fullscreen_toggle = false;
            self.toggle_fullscreen();
        }
        let _ = event_loop;
    }

    fn shortcut(&mut self, key: &Key) -> bool {
        let ctrl = self.mods.control_key();
        if matches!(key, Key::Named(NamedKey::Escape)) && self.close_menu() {
            return true;
        }
        if matches!(key, Key::Named(NamedKey::Escape)) && self.ui.check_frame.is_some() {
            self.dismiss_check();
            return true;
        }
        if self.popover_key(key) {
            return true;
        }
        let is = |c: &str| matches!(key, Key::Character(s) if s.eq_ignore_ascii_case(c));
        let overlay = !matches!(self.app().overlay, Overlay::None);
        if ctrl && (is("q") || is("w") && !self.app().editing()) {
            self.app().on_action(Action::Quit);
            return true;
        }
        if ctrl && is(",") {
            if matches!(self.app().overlay, Overlay::Settings(_)) {
                self.app().close_overlay();
            } else {
                self.app().on_action(Action::Settings);
            }
            return true;
        }
        if ctrl && is("f") && matches!(self.app().overlay, Overlay::Settings(_)) {
            self.app().focus_settings_search();
            return true;
        }
        if ctrl && is("f") && self.app().focus_covers_search() {
            return true;
        }
        match key {
            Key::Named(NamedKey::F11) => {
                self.app().on_action(Action::Fullscreen);
                true
            }
            Key::Named(NamedKey::F3) => {
                self.toggle_performance();
                true
            }
            Key::Named(NamedKey::Escape) if !overlay && self.app().guide.is_none() => {
                self.app().on_action(Action::Settings);
                true
            }
            _ => false,
        }
    }

    fn drag_volume(&mut self, level: f64) {
        self.ui.volume_drag = Some(level);
        self.app().drag_volume(level);
    }

    fn wheel(&mut self, delta: MouseScrollDelta) {
        let scale = self.scale();
        let (x, y) = self.cursor.unwrap_or((0.0, 0.0));
        self.ui.keyboard = false;
        if self.ui.check_frame.is_some() {
            return;
        }
        self.close_menu();
        if !self.ui.popover.covers(self.cursor) {
            self.close_popover();
        }
        let (dy, smooth) = match delta {
            MouseScrollDelta::LineDelta(_, l) => (-l * scroll::LINE * scale, true),
            MouseScrollDelta::PixelDelta(p) => (-p.y as f32, false),
        };
        self.app().dirty = true;
        if self.ui.scroll.wheel(x, y, dy, smooth).is_some() || self.ui.popover.covers(self.cursor) {
            return;
        }
        let overlay = !matches!(self.app().overlay, Overlay::None) && !self.ui.beside_dock(&self.core.as_ref().expect("core").app, x, y);
        if overlay || self.ui.guide_rect.is_some_and(|r| r.contains(x, y)) {
            return;
        }
        if matches!(self.ui.hit_at(x, y), Some(Hit::Volume | Hit::Action(Action::Mute))) {
            let steps = match delta {
                MouseScrollDelta::LineDelta(_, l) => l as f64,
                MouseScrollDelta::PixelDelta(p) => p.y / 20.0,
            };
            self.app().nudge_volume(steps, false);
            return;
        }
        match delta {
            MouseScrollDelta::LineDelta(_, l) => self.app().scroll_by(-l as f64 * 3.0),
            MouseScrollDelta::PixelDelta(p) => {
                let row = lyrics::row_height(&self.app().cfg, scale) as f64;
                self.app().drag_by(-p.y / row);
            }
        }
    }
}

impl ApplicationHandler<UserEvent> for Shell {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        if let Err(e) = self.create(event_loop) {
            self.error = Some(e);
            event_loop.exit();
        }
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, event: UserEvent) {
        let event = match event {
            UserEvent::Lab(act) => return self.lab_act(act),
            event => event,
        };
        if let (UserEvent::Player(PlayerEvent::Active(_) | PlayerEvent::Error(_)), Some(intro)) = (&event, self.intro.as_mut()) {
            intro.saw_player();
        }
        let app = self.app();
        match event {
            UserEvent::Player(ev) => app.on_player(ev),
            UserEvent::Msg(m) => app.on_msg(m),
            UserEvent::Ipc(m) => app.on_ipc(m),
            UserEvent::Paste(text) => app.paste(&text),
            UserEvent::Notice(text) => {
                app.notify(text);
                app.dirty = true;
            }
            UserEvent::Cover(ev) => {
                app.dirty = true;
                self.artwork.animated.on_event(ev);
            }
            UserEvent::Preview(ev) => {
                app.dirty = true;
                self.previews.on_event(ev);
            }
            UserEvent::Dropped(sources) => {
                app.drop_sources(&sources);
                #[cfg(not(windows))]
                if let Some(d) = self.drops.as_mut() {
                    d.finish();
                }
            }
            UserEvent::Check | UserEvent::Avatar | UserEvent::Lab(_) => app.dirty = true,
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if self.window.as_ref().is_some_and(|w| w.id() != id) {
            if self.lab.as_ref().is_some_and(|l| l.owns(id)) {
                self.lab_event(event);
            }
            return;
        }
        if matches!(event, WindowEvent::MouseInput { state: ElementState::Pressed, .. } | WindowEvent::MouseWheel { .. })
            && self.intro.as_ref().is_some_and(|i| i.hides_content(Instant::now()))
        {
            return;
        }
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => self.resized(size),
            WindowEvent::ScaleFactorChanged { .. } => {
                self.measure_refresh();
                self.app().dirty = true;
            }
            WindowEvent::Moved(_) => {
                self.sync_fullscreen();
                self.measure_refresh();
            }
            WindowEvent::Occluded(o) => {
                log::debug!("the window is {}", if o { "hidden" } else { "visible" });
                self.occluded = o;
                self.app().dirty = true;
            }
            WindowEvent::Focused(focused) => {
                self.focused = focused;
                self.app().dirty = true;
            }
            WindowEvent::RedrawRequested => {
                let expected = self.beacon.answer();
                if !self.pace.is_free() {
                    self.redraw();
                    self.update_cursor();
                } else if !expected {
                    self.app().dirty = true;
                }
            }
            WindowEvent::ModifiersChanged(m) => self.mods = m.state(),
            WindowEvent::KeyboardInput { event, .. } => {
                if event.state != ElementState::Pressed {
                    return;
                }
                if self.lab_key(&event.logical_key, event.repeat, event_loop) {
                    return;
                }
                self.last_motion = Instant::now();
                self.ui.keyboard = true;
                if input::is_paste(&event.logical_key, self.mods) {
                    let proxy = self.proxy.clone();
                    tokio::spawn(async move {
                        if let Ok(text) = crate::library::read_clipboard().await {
                            let _ = proxy.send_event(UserEvent::Paste(text));
                        }
                    });
                    return;
                }
                if self.shortcut(&event.logical_key) {
                    return;
                }
                if let Some(key) = input::key_event(&event.logical_key, self.mods) {
                    self.app().key(key);
                }
                self.flush_outbox();
                if self.app().fullscreen_toggle {
                    self.app().fullscreen_toggle = false;
                    self.toggle_fullscreen();
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let p = (position.x as f32, position.y as f32);
                if self.cursor.is_some_and(|c| (c.0 - p.0).abs() + (c.1 - p.1).abs() > 1.0) {
                    self.ui.keyboard = false;
                }
                self.cursor = Some(p);
                self.last_motion = Instant::now();
                if self.ui.check_frame.is_some() || self.check_inside || self.check_down {
                    self.check_move(p);
                }
                if let (Some(_), Some(bar)) = (self.ui.scrub, self.ui.bar) {
                    self.ui.scrub = Some(((p.0 - bar.x) / bar.w.max(1.0)).clamp(0.0, 1.0) as f64);
                    self.app().dirty = true;
                }
                if let (Some(_), Some(bar)) = (self.ui.volume_drag, self.ui.volume_bar) {
                    self.drag_volume(((p.0 - bar.x) / bar.w.max(1.0)).clamp(0.0, 1.0) as f64);
                }
                if let Some((row, track)) = self.ui.dragging {
                    let f = ((p.0 - track.x) / track.w.max(1.0)).clamp(0.0, 1.0) as f64;
                    let value = crate::ui::settings::Direct::Fraction(f);
                    if self.app().guide.is_some() && matches!(self.app().overlay, Overlay::None) {
                        self.app().guide_direct(row, value);
                    } else {
                        self.app().settings_direct(row, value);
                    }
                }
                if let Some(at) = self.field_drag.as_ref().map(|f| f.index_at(p.0))
                    && let Some(e) = self.app().edit_mut()
                {
                    e.place(at, true);
                }
                let hover = self.ui.hit_at(p.0, p.1);
                if hover != self.ui.hover {
                    self.ui.hover = hover;
                    self.app().dirty = true;
                }
                if self.ui.corner.is_some() {
                    self.app().dirty = true;
                }
                if self.cursor_hidden {
                    if let Some(w) = self.window.as_ref() {
                        w.set_cursor_visible(true);
                    }
                    self.cursor_hidden = false;
                }
                self.update_cursor();
            }
            WindowEvent::CursorLeft { .. } => {
                self.check_leave();
                self.cursor = None;
                self.ui.hover = None;
                self.app().dirty = true;
            }
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => match state {
                ElementState::Pressed => {
                    self.ui.keyboard = false;
                    self.ui.pressed = self.cursor;
                    self.app().dirty = true;
                    self.click(event_loop);
                    self.flush_outbox();
                    self.update_cursor();
                }
                ElementState::Released => {
                    self.check_release();
                    self.ui.pressed = None;
                    self.ui.dragging = None;
                    self.field_drag = None;
                    self.app().dirty = true;
                    if let Some(frac) = self.ui.scrub.take() {
                        self.app().seek_fraction(frac);
                    }
                    if let Some(level) = self.ui.volume_drag.take() {
                        self.app().set_volume(level, false);
                    }
                    self.update_cursor();
                }
            },
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Back, .. } => {
                if self.app().guide.is_some() && matches!(self.app().overlay, Overlay::None) {
                    self.app().guide_back();
                } else if !self.close_menu() && !self.close_popover() {
                    self.app().press(crossterm::event::KeyCode::Esc);
                }
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Right, .. } => {
                self.ui.keyboard = false;
                if self.ui.check_frame.is_some() || self.app().guide.is_some() {
                    return;
                }
                if !self.close_popover() {
                    self.open_menu();
                }
            }
            WindowEvent::MouseWheel { delta, .. } => self.wheel(delta),
            WindowEvent::DroppedFile(path) => {
                self.hover_drop(false);
                self.app().drop_file(&path);
            }
            WindowEvent::HoveredFile(_) => self.hover_drop(true),
            WindowEvent::HoveredFileCancelled => self.hover_drop(false),
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if !self.x11 {
            self.sync_fullscreen();
        }
        #[cfg(not(windows))]
        if let Some(over) = self.drops.as_mut().map(|d| d.poll()) {
            self.hover_drop(over);
        }
        let now = Instant::now();
        if now >= self.refresh_check {
            self.refresh_check = now + REFRESH_CHECK;
            self.measure_refresh();
            self.focused = self.window.as_ref().is_none_or(|w| w.has_focus());
        }
        let lab_wake = self.lab_tick(now);
        let Some(core) = self.core.as_mut() else { return };
        let app = &mut core.app;
        app.tick(now);
        #[cfg(not(windows))]
        {
            self.ndi.sync(app);
            if app.showing_ndi() {
                let page = self.ndi.page(app);
                if page != self.ui.ndi {
                    self.ui.ndi = page;
                    app.dirty = true;
                }
            }
        }
        if app.quit {
            if let Some(w) = self.window.as_ref() {
                w.set_visible(false);
            }
            app.drop_sandbox();
            app.state.save();
            event_loop.exit();
            return;
        }
        if app.fullscreen_toggle {
            app.fullscreen_toggle = false;
            self.toggle_fullscreen();
        }
        self.sync_title();
        let app = &mut self.core.as_mut().expect("core").app;
        let hidden = (self.occluded || self.beacon.hidden(now)) && app.cfg.desktop.pause_hidden;
        self.artwork.animated.update(app, (self.ui.wants_immersive, self.ui.wants_upright), hidden, now);
        if let Some(text) = self.artwork.animated.notice.take() {
            app.notify(text);
        }
        if self.previews.sync(&self.ui.reels, hidden, now) {
            app.dirty = true;
        }
        if let Some((key, choice)) = self.artwork.animated.revised.take() {
            app.set_cover_choice(&key, Some(choice));
        }
        if self.artwork.animated.holding(now) {
            app.dirty = true;
        }
        let hide_cursor = self.fullscreen
            && app.cfg.desktop.hide_cursor
            && now.saturating_duration_since(self.last_motion) > CHROME_IDLE
            && matches!(app.overlay, Overlay::None)
            && self.ui.check.is_none();
        if hide_cursor && !self.cursor_hidden {
            if let Some(w) = self.window.as_ref() {
                w.set_cursor_visible(false);
            }
            self.cursor_hidden = true;
            app.dirty = true;
        }
        if app.cfg.desktop.show_performance && self.perf.due(now) {
            app.dirty = true;
        }
        let wants = app.dirty || self.animating || app.needs_animation();
        let resting = !self.focused && !self.fullscreen;
        self.pace = Pace::choose(&app.cfg.desktop, self.interval, resting, self.gpu.as_ref().is_some_and(Gpu::can_run_free));
        let free = self.pace.is_free();
        let tearing = app.cfg.desktop.allow_tearing;
        if let Some(gpu) = self.gpu.as_mut() {
            gpu.present_freely(free, tearing);
        }
        let mut wake = lab_wake.map_or(now + IDLE_TICK, |at| at.min(now + IDLE_TICK));
        if wants && !hidden {
            match self.pace.wait(now, self.next_frame, self.interval) {
                Some(at) => wake = wake.min(at),
                None if free => {
                    self.redraw();
                    self.update_cursor();
                    wake = wake.min(self.next_frame);
                }
                None => {
                    if let Some(w) = self.window.as_ref() {
                        w.request_redraw();
                        self.beacon.ask(now);
                    }
                }
            }
        }
        event_loop.set_control_flow(ControlFlow::WaitUntil(wake));
    }

    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        #[cfg(not(windows))]
        {
            self.ndi.close();
            self.drops = None;
        }
        self.lab = None;
        if let Some(core) = self.core.as_mut() {
            core.app.drop_sandbox();
            core.app.state.save();
        }
    }
}
