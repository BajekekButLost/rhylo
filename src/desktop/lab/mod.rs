mod clock;
mod host;
mod logs;
mod meter;
mod outline;
mod pages;
mod report;
pub mod scenes;
pub mod stage;
mod window;

use std::process::Child;
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use winit::dpi::LogicalSize;
use winit::window::{Window, WindowId};

use self::clock::{Taps, Timebase};
pub use self::meter::{STAGES, Sample};
use self::scenes::Group;
use self::stage::{Later, Script};
use super::gpu::Gpu;
use super::paint::{NO_CLIP, Pen, Rect};
use super::renderer::Frame;
use super::text::{Text, UI_FAMILY};
use super::ui::Ui;
use crate::anim::Rgb;

const GRACEFUL: Duration = Duration::from_millis(400);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Scenes(Group),
    Performance,
    Log,
    Inspector,
    Time,
    Layout,
    Report,
}

impl Page {
    const TOOLS: [Page; 6] = [Page::Performance, Page::Log, Page::Inspector, Page::Time, Page::Layout, Page::Report];

    fn feed_every(self) -> Duration {
        Duration::from_millis(match self {
            Page::Performance | Page::Time => 33,
            Page::Inspector => 100,
            Page::Report => 1000,
            Page::Scenes(_) | Page::Log | Page::Layout => 250,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outline {
    Parts,
    Clicks,
    Lines,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Slide {
    Scrub,
    Speed,
    Pace,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Press {
    Page(Page),
    Run(usize),
    Live,
    Slide(Slide, Rect),
    NormalTime,
    Freeze(bool),
    Step,
    PlayPause,
    Outline(Outline, bool),
    Lookup,
    CopyReport,
    HoldGraph(bool),
    ResetGraph,
    LogLevel(usize),
    LogFilter,
    ClearLogFilter,
    HoldLog(bool),
    CopyLog,
}

pub enum Act {
    Press(Press),
    Slid(Slide, f64),
    Copy(String, &'static str),
    Lookup(Vec<Lookup>),
    Then(u64, Later),
    Failed(String),
}

#[derive(Debug, Clone)]
pub struct Lookup {
    pub provider: &'static str,
    pub state: LookupState,
}

#[derive(Debug, Clone)]
pub enum LookupState {
    Waiting,
    Found { what: String, ms: u64 },
    Nothing { ms: u64 },
    Failed { error: String, ms: u64 },
}

#[derive(Debug, Clone, Default)]
pub struct Facts {
    pub title: &'static str,
    pub rows: Vec<(&'static str, String)>,
}

#[derive(Debug, Clone, Default)]
pub struct Playing {
    pub title: String,
    pub playing: bool,
    pub position: f64,
    pub length: f64,
}

#[derive(Debug, Clone, Default)]
pub struct Drawing {
    pub size: (u32, u32),
    pub scale: f32,
    pub quads: usize,
    pub glyphs: usize,
    pub pacing: String,
    pub gpu: String,
}

impl Drawing {
    pub fn of(gpu: &Gpu, frame: &Frame, scale: f32, pacing: String) -> Self {
        Self {
            size: gpu.size(),
            scale,
            quads: frame.scene.quads.len() + frame.overlay.quads.len(),
            glyphs: frame.scene.glyphs.len() + frame.overlay.glyphs.len(),
            pacing,
            gpu: gpu.adapter.clone(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Feed {
    pub accent: Rgb,
    pub sandbox: bool,
    pub scene: Option<usize>,
    pub live: bool,
    pub playing: Playing,
    pub speed: f64,
    pub pace: f64,
    pub frozen: bool,
    pub outlines: [bool; 3],
    pub frames: Vec<Sample>,
    pub drawing: Drawing,
    pub facts: Vec<Facts>,
    pub lookups: Vec<Lookup>,
    pub report: String,
}

struct Opened {
    window: Arc<Window>,
    tx: Sender<window::Input>,
    thread: JoinHandle<()>,
}

pub struct Lab {
    opened: Option<Opened>,
    taps: Taps,
    pub time: Timebase,
    script: Script,
    runs: u64,
    scene: Option<usize>,
    page: Page,
    fed: Option<Instant>,
    frames: Vec<Sample>,
    drawing: Drawing,
    outlines: [bool; 3],
    lookups: Vec<Lookup>,
    hold_intro: Option<Instant>,
    spawned: Vec<Child>,
    born: Instant,
    shape: Option<(LogicalSize<f64>, bool)>,
}

impl Lab {
    pub fn new() -> Self {
        Self {
            born: Instant::now(),
            opened: None,
            taps: Taps::default(),
            time: Timebase::new(Instant::now()),
            script: Script::default(),
            runs: 0,
            scene: None,
            page: Page::Scenes(Group::Startup),
            fed: None,
            frames: Vec::new(),
            drawing: Drawing::default(),
            outlines: [false; 3],
            lookups: Vec::new(),
            hold_intro: None,
            spawned: Vec::new(),
            shape: None,
        }
    }

    pub fn owns(&self, id: WindowId) -> bool {
        self.opened.as_ref().is_some_and(|o| o.window.id() == id)
    }

    pub fn holds_intro(&self, now: Instant) -> bool {
        self.hold_intro.is_some_and(|until| now < until)
    }

    pub fn record(&mut self, gap: Duration, marks: [Instant; STAGES.len() + 1], expected: bool, target: f64, drawing: impl FnOnce() -> Drawing) {
        if self.opened.is_none() {
            return;
        }
        let ms = |d: Duration| d.as_secs_f32() * 1000.0;
        self.frames.push(Sample {
            at: marks[0].saturating_duration_since(self.born).as_secs_f32(),
            gap: ms(gap),
            stages: std::array::from_fn(|i| ms(marks[i + 1].saturating_duration_since(marks[i]))),
            expected,
            budget: 1000.0 / target.max(1.0) as f32,
        });
        self.drawing = drawing();
    }

    pub fn outline(&self, text: &mut Text, frame: &mut Frame, ui: &Ui, scale: f32) {
        if self.outlines == [false; 3] {
            return;
        }
        let mut pen = Pen {
            text,
            layer: &mut frame.overlay,
            clip: NO_CLIP,
            edge: [0.0; 2],
            family: UI_FAMILY,
            scale,
        };
        outline::draw(&mut pen, ui, self.outlines);
    }

    pub fn close(&mut self) {
        let Some(opened) = self.opened.take() else { return };
        let _ = opened.tx.send(window::Input::Close);
        self.frames.clear();
        let until = Instant::now() + GRACEFUL;
        while !opened.thread.is_finished() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(2));
        }
        if opened.thread.is_finished() {
            let _ = opened.thread.join();
        }
    }

    fn stop_spawned(&mut self) -> usize {
        let count = self.spawned.len();
        for mut child in self.spawned.drain(..) {
            let _ = child.kill();
            let _ = child.wait();
        }
        count
    }
}

impl Drop for Lab {
    fn drop(&mut self) {
        self.stop_spawned();
        self.close();
    }
}
