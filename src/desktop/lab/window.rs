use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use winit::dpi::LogicalSize;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoopProxy, OwnedDisplayHandle};
use winit::keyboard::{Key, ModifiersState};
use winit::window::{CursorIcon, Window};

use super::pages::{self, View};
use super::{Act, Feed, Opened, Page, Press};
use crate::config::{DesktopConfig, GraphicsCard, Scenery as Mode};
use crate::desktop::gpu::Gpu;
use crate::desktop::paint::{NO_CLIP, Pen, Rect};
use crate::desktop::renderer::{Frame, Renderer};
use crate::desktop::scenery::Scenery;
use crate::desktop::text::{Text, UI_FAMILY};
use crate::desktop::ui::{Hit, Ink};
use crate::desktop::{UserEvent, input, logo, scroll};

const APP_ID: &str = "rhylo-debug";
const SIZE: (f64, f64) = (1060.0, 740.0);
const SMALLEST: (f64, f64) = (720.0, 480.0);
const FRAME: Duration = Duration::from_millis(16);
const IDLE: Duration = Duration::from_millis(250);
const UNANSWERED: Duration = Duration::from_millis(1000);
const PRESENTS: [wgpu::PresentMode; 3] = [wgpu::PresentMode::Mailbox, wgpu::PresentMode::Immediate, wgpu::PresentMode::Fifo];

pub enum Input {
    Feed(Box<Feed>),
    Resized(u32, u32),
    Scale(f32),
    Shown,
    Cursor(Option<(f32, f32)>),
    Button(bool),
    Wheel(MouseScrollDelta),
    Mods(ModifiersState),
    Key(Key),
    Close,
}

impl Input {
    pub fn of(event: WindowEvent) -> Option<Self> {
        Some(match event {
            WindowEvent::Resized(size) => Input::Resized(size.width, size.height),
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => Input::Scale(scale_factor as f32),
            WindowEvent::RedrawRequested => Input::Shown,
            WindowEvent::CursorMoved { position, .. } => Input::Cursor(Some((position.x as f32, position.y as f32))),
            WindowEvent::CursorLeft { .. } => Input::Cursor(None),
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => Input::Button(state == ElementState::Pressed),
            WindowEvent::MouseWheel { delta, .. } => Input::Wheel(delta),
            WindowEvent::ModifiersChanged(mods) => Input::Mods(mods.state()),
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => Input::Key(event.logical_key),
            _ => return None,
        })
    }
}

pub fn open(event_loop: &ActiveEventLoop, display: OwnedDisplayHandle, card: GraphicsCard, page: Page, proxy: EventLoopProxy<UserEvent>) -> Result<Opened> {
    let attrs = Window::default_attributes()
        .with_title("Rhylo debug")
        .with_window_icon(logo::Variant::Light.window_icon())
        .with_min_inner_size(LogicalSize::new(SMALLEST.0, SMALLEST.1))
        .with_inner_size(LogicalSize::new(SIZE.0, SIZE.1));
    #[cfg(target_os = "linux")]
    let attrs = {
        use winit::platform::wayland::WindowAttributesExtWayland;
        WindowAttributesExtWayland::with_name(attrs, APP_ID, APP_ID)
    };
    #[cfg(windows)]
    let attrs = {
        use winit::platform::windows::WindowAttributesExtWindows;
        attrs.with_class_name(APP_ID).with_no_redirection_bitmap(true).with_theme(Some(winit::window::Theme::Dark))
    };
    let window = Arc::new(event_loop.create_window(attrs).context("creating the window")?);
    let (tx, rx) = channel();
    let own = window.clone();
    let runtime = tokio::runtime::Handle::current();
    let thread = std::thread::Builder::new()
        .name("rhylo-debug".into())
        .spawn(move || {
            let _guard = runtime.enter();
            if let Err(e) = Runner::new(own, display, card, page, proxy.clone()).map(|mut r| r.run(&rx)) {
                let _ = proxy.send_event(UserEvent::Lab(Act::Failed(format!("{e:#}"))));
            }
        })
        .context("starting the window's thread")?;
    Ok(Opened { window, tx, thread })
}

struct Runner {
    window: Arc<Window>,
    gpu: Gpu,
    renderer: Renderer,
    text: Text,
    frame: Frame,
    scenery: Scenery,
    look: DesktopConfig,
    view: View,
    proxy: EventLoopProxy<UserEvent>,
    mods: ModifiersState,
    scale: f32,
    cursor_icon: CursorIcon,
    asked: Option<Instant>,
    drawn: Instant,
    dirty: bool,
    moving: bool,
}

impl Runner {
    fn new(window: Arc<Window>, display: OwnedDisplayHandle, card: GraphicsCard, page: Page, proxy: EventLoopProxy<UserEvent>) -> Result<Self> {
        let size = window.inner_size();
        let gpu = Gpu::for_target(window.clone(), display, (size.width, size.height), &PRESENTS, card)?;
        let renderer = Renderer::new(&gpu);
        let defaults = DesktopConfig::default();
        Ok(Self {
            scale: window.scale_factor() as f32,
            window,
            gpu,
            renderer,
            text: Text::new(),
            frame: Frame { dim: 1.0, ..Default::default() },
            scenery: Scenery::default(),
            look: DesktopConfig { scenery: Mode::Still, scenery_dim: 0.62, scenery_vibrance: defaults.scenery_vibrance * 0.6, ..defaults },
            view: View::new(page),
            proxy,
            mods: ModifiersState::empty(),
            cursor_icon: CursorIcon::Default,
            asked: None,
            drawn: Instant::now(),
            dirty: true,
            moving: false,
        })
    }

    fn run(&mut self, rx: &Receiver<Input>) {
        loop {
            let now = Instant::now();
            let wants = self.dirty || self.moving;
            let hidden = self.asked.is_some_and(|at| now.saturating_duration_since(at) < UNANSWERED);
            let due = self.drawn + FRAME;
            if wants && !hidden && now >= due {
                self.draw(now);
                continue;
            }
            let wait = if wants && !hidden { due.saturating_duration_since(now) } else { IDLE };
            match rx.recv_timeout(wait) {
                Ok(input) => {
                    for input in std::iter::once(input).chain(rx.try_iter()) {
                        if matches!(input, Input::Close) {
                            return;
                        }
                        self.take(input);
                    }
                }
                Err(RecvTimeoutError::Timeout) => self.dirty |= self.view.tick(),
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    fn send(&self, act: Act) {
        let _ = self.proxy.send_event(UserEvent::Lab(act));
    }

    fn take(&mut self, input: Input) {
        if !matches!(input, Input::Shown) {
            self.dirty = true;
        }
        match input {
            Input::Feed(feed) => {
                self.view.feed(*feed);
            }
            Input::Resized(w, h) => self.gpu.resize(w, h),
            Input::Scale(scale) => self.scale = scale,
            Input::Shown => self.asked = None,
            Input::Cursor(at) => {
                self.view.cursor = at;
                if let (Some((slide, track)), Some((x, _))) = (self.view.sliding, at) {
                    self.slide(slide, track, x);
                }
                self.point();
            }
            Input::Button(true) => self.press(),
            Input::Button(false) => {
                self.view.ui.pressed = None;
                self.view.sliding = None;
            }
            Input::Wheel(delta) => {
                let (x, y) = self.view.cursor.unwrap_or((0.0, 0.0));
                let (dy, smooth) = match delta {
                    MouseScrollDelta::LineDelta(_, l) => (-l * scroll::LINE * self.scale, true),
                    MouseScrollDelta::PixelDelta(p) => (-p.y as f32, false),
                };
                self.view.scrolled(dy);
                self.view.ui.scroll.wheel(x, y, dy, smooth);
            }
            Input::Mods(mods) => self.mods = mods,
            Input::Key(key) => {
                if let Some(key) = input::key_event(&key, self.mods)
                    && let Some(text) = self.view.key(key)
                {
                    self.send(Act::Copy(text, "Copied"));
                }
            }
            Input::Close => {}
        }
    }

    fn slide(&mut self, slide: super::Slide, track: Rect, x: f32) {
        let fraction = ((x - track.x) / track.w.max(1.0)).clamp(0.0, 1.0) as f64;
        let value = pages::slide_value(slide, fraction);
        self.view.slid(slide, fraction);
        self.send(Act::Slid(slide, value));
    }

    fn press(&mut self) {
        self.view.ui.pressed = self.view.cursor;
        let Some((x, y)) = self.view.cursor else { return };
        let hit = self.view.ui.hit_at(x, y);
        if !matches!(hit, Some(Hit::Lab(Press::LogFilter | Press::ClearLogFilter))) {
            self.view.filtering = false;
        }
        let Some(Hit::Lab(press)) = hit else { return };
        if let Press::Slide(slide, track) = press {
            self.view.sliding = Some((slide, track));
            self.slide(slide, track, x);
        } else if let Some(act) = self.view.press(press) {
            self.send(act);
        }
    }

    fn point(&mut self) {
        let icon = self.view.cursor.map_or(CursorIcon::Default, |(x, y)| match self.view.ui.hit_at(x, y) {
            Some(Hit::Lab(Press::Slide(..))) => CursorIcon::Grab,
            Some(Hit::Lab(Press::LogFilter)) => CursorIcon::Text,
            Some(_) => CursorIcon::Pointer,
            None => CursorIcon::Default,
        });
        if icon != self.cursor_icon {
            self.cursor_icon = icon;
            self.window.set_cursor(icon);
        }
    }

    fn draw(&mut self, now: Instant) {
        let dt = now.saturating_duration_since(self.drawn).as_secs_f64();
        let dt = if self.moving { dt.min(0.1) } else { FRAME.as_secs_f64() };
        self.drawn = now;
        self.dirty = false;
        let (w, h) = self.gpu.size();
        self.scenery.update(dt, false, &self.look);
        self.frame.scene.clear();
        self.frame.overlay.clear();
        let accent = self.view.latest().map_or(crate::desktop::ui::BRAND, |f| f.accent);
        let ink = Ink::with(accent);
        let mut pen = Pen {
            text: &mut self.text,
            layer: &mut self.frame.scene,
            clip: NO_CLIP,
            edge: [0.0; 2],
            family: UI_FAMILY,
            scale: self.scale,
        };
        self.moving = pages::draw(&mut self.view, &mut pen, &ink, Rect::new(0.0, 0.0, w as f32, h as f32), dt);
        self.frame.scenery = self.scenery.uniform((w, h), &self.look, 1.0);
        let Some(surface) = self.gpu.acquire() else {
            self.dirty = true;
            return;
        };
        let target = surface.texture.create_view(&wgpu::TextureViewDescriptor::default());
        self.renderer.render(&self.gpu, &mut self.frame, &mut self.text, &target);
        self.window.pre_present_notify();
        self.gpu.queue.present(surface);
        self.window.request_redraw();
        self.asked = Some(now);
    }
}
