use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy, OwnedDisplayHandle};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::platform::windows::{CornerPreference, WindowAttributesExtWindows};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::{CursorIcon, Window, WindowId};

use super::Stage;
use super::view::{Action, Outcome, SIZE, View};
use crate::config::GraphicsCard;
use crate::desktop::gpu::Gpu;
use crate::desktop::logo::Variant;
use crate::setup::apply::{self, Source};
use crate::setup::plan::{Plan, Report, folder_for};

const HIDDEN_TICK: Duration = Duration::from_millis(200);

enum Event {
    Report(Report),
    Folder(PathBuf),
}

struct Shell {
    view: Option<View>,
    source: Option<Arc<Source>>,
    display: OwnedDisplayHandle,
    proxy: EventLoopProxy<Event>,
    window: Option<Arc<Window>>,
    gpu: Option<Gpu>,
    stage: Option<Stage>,
    mods: ModifiersState,
    start: Instant,
    last: Instant,
    hidden: bool,
    error: Option<anyhow::Error>,
}

pub fn run(view: View, source: Option<Source>) -> Result<()> {
    let event_loop = EventLoop::<Event>::with_user_event().build().context("opening the installer window")?;
    let now = Instant::now();
    let mut shell = Shell {
        view: Some(view),
        source: source.map(Arc::new),
        display: event_loop.owned_display_handle(),
        proxy: event_loop.create_proxy(),
        window: None,
        gpu: None,
        stage: None,
        mods: ModifiersState::empty(),
        start: now,
        last: now,
        hidden: false,
        error: None,
    };
    event_loop.run_app(&mut shell).context("running the installer window")?;
    shell.error.take().map_or(Ok(()), Err)
}

impl Shell {
    fn create(&mut self, event_loop: &ActiveEventLoop) -> Result<()> {
        let removing = self.view.as_ref().is_some_and(|v| v.removing);
        let attrs = Window::default_attributes()
            .with_title(if removing { "Remove Rhylo" } else { "Install Rhylo" })
            .with_inner_size(LogicalSize::new(SIZE.0 as f64, SIZE.1 as f64))
            .with_resizable(false)
            .with_decorations(false)
            .with_visible(false)
            .with_transparent(true)
            .with_window_icon(Variant::Light.window_icon())
            .with_no_redirection_bitmap(true)
            .with_undecorated_shadow(true)
            .with_corner_preference(CornerPreference::Round)
            .with_class_name("rhylo-setup");
        let window = Arc::new(event_loop.create_window(attrs).context("creating the installer window")?);
        if let Some(monitor) = window.current_monitor() {
            let (area, at, size) = (monitor.size(), monitor.position(), window.outer_size());
            let middle = |from: i32, room: u32, need: u32| from + (room as i32 - need as i32) / 2;
            window.set_outer_position(PhysicalPosition::new(middle(at.x, area.width, size.width), middle(at.y, area.height, size.height)));
        }
        if let Ok(RawWindowHandle::Win32(handle)) = window.window_handle().map(|h| h.as_raw()) {
            crate::win::set_window(handle.hwnd.get());
        }
        let gpu = Gpu::new(window.clone(), self.display.clone(), GraphicsCard::Automatic)?;
        self.stage = self.view.take().map(|view| Stage::new(&gpu, view));
        self.gpu = Some(gpu);
        self.window = Some(window);
        self.start = Instant::now();
        self.last = self.start;
        self.redraw();
        if let (Some(window), Some(gpu)) = (&self.window, &self.gpu) {
            gpu.settle();
            window.set_visible(true);
            window.focus_window();
            window.request_redraw();
        }
        Ok(())
    }

    fn redraw(&mut self) {
        let (Some(gpu), Some(stage), Some(window)) = (self.gpu.as_ref(), self.stage.as_mut(), self.window.as_ref()) else { return };
        let Some(surface) = gpu.acquire() else { return };
        let now = Instant::now();
        let dt = now.saturating_duration_since(self.last).as_secs_f64();
        self.last = now;
        let target = surface.texture.create_view(&wgpu::TextureViewDescriptor::default());
        stage.paint(gpu, &target, window.scale_factor() as f32, dt, now.saturating_duration_since(self.start).as_secs_f64());
        window.pre_present_notify();
        gpu.queue.present(surface);
    }

    fn act(&mut self, event_loop: &ActiveEventLoop, action: Action) {
        let Some(stage) = self.stage.as_mut() else { return };
        match stage.view.act(action) {
            Outcome::Stay => {}
            Outcome::Start(plan) => self.work(plan),
            Outcome::Browse(from) => {
                let proxy = self.proxy.clone();
                tokio::spawn(async move {
                    if let Ok(Some(dir)) = crate::win::chooser::pick_folder("Where should Rhylo go?", from).await {
                        let _ = proxy.send_event(Event::Folder(folder_for(dir)));
                    }
                });
            }
            Outcome::Launch(dir) => {
                let _ = std::process::Command::new(dir.join("rhylo.exe")).current_dir(&dir).spawn();
                event_loop.exit();
            }
            Outcome::Close => event_loop.exit(),
        }
    }

    fn work(&self, plan: Plan) {
        let (proxy, source) = (self.proxy.clone(), self.source.clone());
        std::thread::spawn(move || {
            let result = apply::execute(&plan, source.as_deref(), &mut |r| {
                let _ = proxy.send_event(Event::Report(r));
            });
            let _ = proxy.send_event(Event::Report(result));
        });
    }

    fn key(&mut self, event_loop: &ActiveEventLoop, key: &Key) {
        let shift = self.mods.shift_key();
        let Some(stage) = self.stage.as_mut() else { return };
        let action = match key {
            Key::Named(NamedKey::Tab | NamedKey::ArrowDown | NamedKey::ArrowRight) => {
                stage.view.tab(shift);
                None
            }
            Key::Named(NamedKey::ArrowUp | NamedKey::ArrowLeft) => {
                stage.view.tab(true);
                None
            }
            Key::Named(NamedKey::Enter) => stage.view.confirm(false),
            Key::Named(NamedKey::Space) => stage.view.confirm(true),
            Key::Named(NamedKey::Escape) => stage.view.escape(),
            _ => None,
        };
        if let Some(action) = action {
            self.act(event_loop, action);
        }
    }
}

impl ApplicationHandler<Event> for Shell {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_none()
            && let Err(e) = self.create(event_loop)
        {
            self.error = Some(e);
            event_loop.exit();
        }
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, event: Event) {
        let Some(stage) = self.stage.as_mut() else { return };
        match event {
            Event::Report(report) => stage.view.report(report),
            Event::Folder(dir) => stage.view.dir = dir,
        }
        if let Some(window) = &self.window
            && !stage.view.working()
        {
            window.focus_window();
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => {
                if self.stage.as_ref().is_none_or(|s| !s.view.working()) {
                    event_loop.exit();
                }
            }
            WindowEvent::Resized(size) => {
                self.hidden = size.width == 0 || size.height == 0;
                if let Some(gpu) = self.gpu.as_mut().filter(|_| !self.hidden) {
                    gpu.resize(size.width, size.height);
                }
            }
            WindowEvent::RedrawRequested => self.redraw(),
            WindowEvent::ModifiersChanged(m) => self.mods = m.state(),
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed && !event.repeat => self.key(event_loop, &event.logical_key),
            WindowEvent::CursorMoved { position, .. } => {
                if let (Some(stage), Some(window)) = (self.stage.as_mut(), self.window.as_ref()) {
                    stage.view.cursor(Some((position.x as f32, position.y as f32)));
                    window.set_cursor(if stage.view.hit().is_some() { CursorIcon::Pointer } else { CursorIcon::Default });
                }
            }
            WindowEvent::CursorLeft { .. } => {
                if let Some(stage) = self.stage.as_mut() {
                    stage.view.cursor(None);
                }
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => {
                if let (Some(stage), Some(window)) = (self.stage.as_mut(), self.window.as_ref())
                    && !stage.view.press()
                {
                    let _ = window.drag_window();
                }
            }
            WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Left, .. } => {
                if let Some(action) = self.stage.as_mut().and_then(|s| s.view.release()) {
                    self.act(event_loop, action);
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.hidden {
            event_loop.set_control_flow(ControlFlow::WaitUntil(Instant::now() + HIDDEN_TICK));
            return;
        }
        if let Some(window) = &self.window {
            window.request_redraw();
        }
        event_loop.set_control_flow(ControlFlow::Wait);
    }
}
