use std::f32::consts::PI;
use std::path::{Path, PathBuf};

use super::super::icons::Icon;
use super::super::motion::{self, Bezier, EASE_OUT};
use super::super::paint::{Panel, Pen, Rect, TextAlign, rgba};
use super::super::settings_view::switch;
use super::super::ui::{BRAND, Ink, Ui};
use crate::anim::Rgb;
use crate::setup::plan::{Found, Plan, Report, Scope, Task};

pub const SIZE: (f32, f32) = (760.0, 520.0);
const BUTTON_H: f32 = 44.0;
const SIDE: f32 = 40.0;
const DRIFT: f32 = 26.0;
const STEP_IN: f32 = 0.7;
const STEP_OUT: f32 = 0.18;
const WAIT: f32 = 0.16;
const LEAVE: f32 = 0.62;
const LINEAR: Bezier = Bezier::new(0.25, 0.25, 0.75, 0.75);
const GREEN: Rgb = Rgb::new(0.45, 0.92, 0.62);
const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Hello,
    Choose,
    Working,
    Done,
    Failed,
}

const STEPS: [Step; 5] = [Step::Hello, Step::Choose, Step::Working, Step::Done, Step::Failed];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Next,
    Back,
    Pick(Scope),
    Browse,
    Desktop,
    Data,
    Launch,
    Close,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Stay,
    Start(Plan),
    Browse(PathBuf),
    Launch(PathBuf),
    Close,
}

pub struct View {
    pub step: Step,
    pub found: Option<Found>,
    pub removing: bool,
    pub scope: Scope,
    pub dir: PathBuf,
    pub defaults: [PathBuf; 2],
    pub desktop: bool,
    pub data: bool,
    pub size: String,
    progress: f32,
    error: String,
    forward: bool,
    focus: Option<usize>,
    hits: Vec<(Rect, Action)>,
    ui: Ui,
}

fn index(scope: Scope) -> usize {
    match scope {
        Scope::User => 0,
        Scope::Machine => 1,
    }
}

fn stagger(p: f32, i: usize) -> f32 {
    EASE_OUT.ease((p * 1.6 - i as f32 * 0.14).clamp(0.0, 1.0))
}

impl View {
    pub fn new(found: Option<Found>, defaults: [PathBuf; 2], size: String) -> Self {
        let scope = found.as_ref().map_or(Scope::User, |f| f.scope);
        let dir = found.as_ref().map_or_else(|| defaults[index(scope)].clone(), |f| f.dir.clone());
        Self {
            step: Step::Hello,
            found,
            removing: false,
            scope,
            dir,
            defaults,
            desktop: true,
            data: false,
            size,
            progress: 0.0,
            error: String::new(),
            forward: true,
            focus: None,
            hits: Vec::new(),
            ui: Ui::default(),
        }
    }

    pub fn removal(found: Found) -> Self {
        let dir = found.dir.clone();
        Self {
            removing: true,
            ..Self::new(Some(found), [dir.clone(), dir], String::new())
        }
    }

    pub fn working(&self) -> bool {
        self.step == Step::Working
    }

    fn go(&mut self, step: Step) {
        let at = |s: Step| STEPS.iter().position(|x| *x == s).unwrap_or(0);
        self.forward = at(step) >= at(self.step);
        self.step = step;
        self.focus = None;
    }

    fn plan(&self) -> Plan {
        let task = match (self.removing, self.found.is_some()) {
            (true, _) => Task::Remove { data: self.data },
            (false, true) => Task::Update,
            (false, false) => Task::Install,
        };
        Plan {
            task,
            scope: self.scope,
            dir: self.dir.clone(),
            desktop: self.desktop,
        }
    }

    fn start(&mut self) -> Outcome {
        self.progress = 0.0;
        self.go(Step::Working);
        Outcome::Start(self.plan())
    }

    pub fn act(&mut self, action: Action) -> Outcome {
        match action {
            Action::Next => match self.step {
                Step::Hello if self.found.is_none() => self.go(Step::Choose),
                Step::Hello | Step::Choose | Step::Failed => return self.start(),
                Step::Working | Step::Done => {}
            },
            Action::Back => self.go(Step::Hello),
            Action::Pick(scope) => {
                if self.dir == self.defaults[index(self.scope)] {
                    self.dir = self.defaults[index(scope)].clone();
                }
                self.scope = scope;
            }
            Action::Browse => return Outcome::Browse(self.dir.clone()),
            Action::Desktop => self.desktop = !self.desktop,
            Action::Data => self.data = !self.data,
            Action::Launch => return Outcome::Launch(self.dir.clone()),
            Action::Close => return Outcome::Close,
        }
        Outcome::Stay
    }

    pub fn report(&mut self, report: Report) {
        match report {
            Report::Progress(p) => self.progress = p.clamp(self.progress, 1.0),
            Report::Done => {
                self.progress = 1.0;
                self.go(Step::Done);
            }
            Report::Failed(e) => {
                self.error = e;
                self.go(Step::Failed);
            }
            Report::Declined => self.go(if self.found.is_some() { Step::Hello } else { Step::Choose }),
        }
    }

    pub fn cursor(&mut self, at: Option<(f32, f32)>) {
        self.ui.cursor = at;
    }

    pub fn press(&mut self) -> bool {
        self.focus = None;
        self.ui.pressed = self.ui.cursor;
        self.hit().is_some()
    }

    pub fn release(&mut self) -> Option<Action> {
        let pressed = self.ui.pressed.take()?;
        let (r, action) = self.hit()?;
        r.contains(pressed.0, pressed.1).then_some(action)
    }

    pub fn hit(&self) -> Option<(Rect, Action)> {
        let (x, y) = self.ui.cursor?;
        self.hits.iter().rev().find(|(r, _)| r.contains(x, y)).copied()
    }

    pub fn tab(&mut self, back: bool) {
        let n = self.hits.len();
        if n == 0 {
            return;
        }
        self.focus = Some(match self.focus {
            None => if back { n - 1 } else { 0 },
            Some(i) => (i + if back { n - 1 } else { 1 }) % n,
        });
    }

    pub fn confirm(&self, space: bool) -> Option<Action> {
        if let Some((_, action)) = self.focus.and_then(|i| self.hits.get(i)) {
            return Some(*action);
        }
        match self.step {
            _ if space => None,
            Step::Done if self.removing => Some(Action::Close),
            Step::Done => Some(Action::Launch),
            Step::Working => None,
            Step::Hello if self.removing => None,
            _ => Some(Action::Next),
        }
    }

    pub fn escape(&self) -> Option<Action> {
        match self.step {
            Step::Working => None,
            Step::Choose => Some(Action::Back),
            _ => Some(Action::Close),
        }
    }

    pub fn draw(&mut self, pen: &mut Pen, dt: f64, wall: f64) -> bool {
        let ink = Ink::with(BRAND);
        self.hits.clear();
        self.ui.hits.clear();
        self.ui.motion.begin(dt, 1.0);
        let s = pen.scale;
        let full = Rect::new(0.0, 0.0, SIZE.0 * s, SIZE.1 * s);
        let shown = STEPS.map(|step| {
            let on = self.step == step;
            (step, self.ui.motion.toward(motion::key("setup-step", step as usize), on, STEP_IN, STEP_OUT, LINEAR))
        });
        self.mark(pen, full, &ink, wall);
        for (step, k) in shown {
            let live = self.step == step;
            let k = if live { ((k - WAIT) / (1.0 - WAIT)).max(0.0) } else { k * LEAVE };
            if k > 0.001 {
                let side = if live == self.forward { 1.0 } else { -1.0 };
                self.page(pen, full, &ink, step, k, live, side * DRIFT * s);
            }
        }
        self.chrome(pen, full, &ink);
        self.ring(pen, &ink);
        self.ui.motion.busy
    }

    fn mark(&mut self, pen: &mut Pen, full: Rect, ink: &Ink, wall: f64) {
        let s = pen.scale;
        let cx = full.w / 2.0;
        let spot = match self.step {
            Step::Hello => (cx, 148.0 * s, 116.0 * s),
            Step::Choose => (SIDE * s + 24.0 * s, 62.0 * s, 48.0 * s),
            Step::Working | Step::Done | Step::Failed => (cx, 186.0 * s, 92.0 * s),
        };
        let mut glide = |tag: &str, v: f32| self.ui.motion.glide(motion::key(tag, 0), v, false);
        let (x, y, size) = (glide("setup-logo-x", spot.0), glide("setup-logo-y", spot.1), glide("setup-logo-s", spot.2));
        let rise = self.ui.motion.latch(motion::key("setup-rise", 0), wall > 0.05, 0.9, 0.1, EASE_OUT);
        let busy = matches!(self.step, Step::Working | Step::Done);
        let ring = self.ui.motion.toward(motion::key("setup-ring", 0), busy, 0.5, 0.25, EASE_OUT);
        let done = self.ui.motion.toward(motion::key("setup-ring-done", 0), self.step == Step::Done, 0.6, 0.2, EASE_OUT);
        let breath = if self.step == Step::Working { 1.0 + 0.012 * ((wall * 2.6).sin() as f32) } else { 1.0 };
        glow(pen, x, y, size * (1.15 + 0.35 * ring), rise * (0.75 + 0.35 * ring));
        if ring > 0.001 {
            let filled = self.ui.motion.glide(motion::key("setup-progress", 0), self.progress, false).clamp(0.0, 1.0);
            let radius = (78.0 + 8.0 * (1.0 - ring)) * s;
            let color = ink.bright().mix(GREEN, done);
            pen.arc(x, y, radius, 6.0 * s, 0.0, PI, ink.t(0.12 * ring));
            if filled > 0.002 {
                pen.arc(x, y, radius, 6.0 * s, PI * (filled - 1.0), PI * filled, rgba(color, 0.95 * ring));
            }
            let burst = done * (1.0 - done);
            if burst > 0.001 {
                pen.arc(x, y, radius * (1.0 + 0.35 * done), 3.0 * s, 0.0, PI, rgba(GREEN, burst * 1.6));
            }
        }
        let k = size * (0.7 + 0.3 * rise) * breath;
        let r = Rect::new(x - k / 2.0, y - k / 2.0, k, k);
        self.ui.logo(pen, r, rise);
        pen.chunk();
        let failed = self.ui.motion.toward(motion::key("setup-failed", 0), self.step == Step::Failed, 0.35, 0.2, EASE_OUT);
        badge(pen, r, done, GREEN, Icon::CHECK);
        badge(pen, r, failed, Rgb::new(1.0, 0.5, 0.45), Icon::CLOSE);
    }

    #[allow(clippy::too_many_arguments)]
    fn page(&mut self, pen: &mut Pen, full: Rect, ink: &Ink, step: Step, k: f32, live: bool, dx: f32) {
        let live = live && k > 0.5;
        match step {
            Step::Hello => self.hello(pen, full, ink, k, live, dx),
            Step::Choose => self.choose(pen, full, ink, k, live, dx),
            Step::Working => self.busy(pen, full, ink, k, dx),
            Step::Done => self.done(pen, full, ink, k, live, dx),
            Step::Failed => self.failed(pen, full, ink, k, live, dx),
        }
    }

    fn lines(&mut self, pen: &mut Pen, full: Rect, top: f32, ink: &Ink, k: f32, dx: f32, title: &str, line: &str) -> f32 {
        let s = pen.scale;
        let w = 540.0 * s;
        let x = (full.w - w) / 2.0;
        let mut y = top;
        for (i, (text, size, weight, alpha, gap)) in [(title, 31.0, 700, 0.97, 10.0), (line, 15.5, 500, 0.7, 0.0)].into_iter().enumerate() {
            let shape = pen.shape(text, size, weight, Some(w), TextAlign::Center);
            let a = stagger(k, i);
            pen.shaped(&shape, x + dx * (1.0 - a), y, ink.t(alpha * a));
            y += shape.height + gap * s;
        }
        y
    }

    fn row(&mut self, pen: &mut Pen, full: Rect, y: f32, ink: &Ink, k: f32, live: bool, dx: f32, buttons: &[(&str, Action, bool)]) {
        let s = pen.scale;
        let a = stagger(k, 2);
        let widths: Vec<f32> = buttons.iter().map(|(label, _, primary)| pen.measure(label, 14.5, if *primary { 650 } else { 600 }) + 56.0 * s).collect();
        let gap = 12.0 * s;
        let total = widths.iter().sum::<f32>() + gap * (buttons.len() - 1) as f32;
        let mut x = (full.w - total) / 2.0 + dx * (1.0 - a);
        for ((label, action, primary), w) in buttons.iter().zip(widths) {
            self.button(pen, Rect::new(x, y, w, BUTTON_H * s), label, *action, *primary, ink, a, live);
            x += w + gap;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn button(&mut self, pen: &mut Pen, r: Rect, label: &str, action: Action, primary: bool, ink: &Ink, a: f32, live: bool) {
        let s = pen.scale;
        let hot = self.ui.hover(label, 0, r);
        let down = self.ui.press(label, 0, r);
        let b = r.scale_about_center(1.0 - 0.03 * down);
        let (cx, cy) = (b.x + b.w / 2.0, b.y + b.h / 2.0);
        if primary {
            pen.panel(b, &Panel { shadow: (14.0 + 5.0 * hot) * s, shadow_alpha: 0.28, ..ink.gloss(ink.a(0.9 + 0.1 * hot), b.h / 2.0, s) }.faded(a));
            pen.label_mid_center(label, cx, cy, 14.5, 650, ink.on_accent(a));
        } else {
            pen.panel(b, &ink.button(b.h / 2.0, s, hot, down).faded(a));
            pen.label_mid_center(label, cx, cy, 14.5, 600, ink.t((0.8 + 0.2 * hot) * a));
        }
        if live {
            self.hits.push((r, action));
        }
    }

    fn hello(&mut self, pen: &mut Pen, full: Rect, ink: &Ink, k: f32, live: bool, dx: f32) {
        let s = pen.scale;
        let (title, line, go) = match &self.found {
            Some(_) if self.removing => ("Remove Rhylo?".to_string(), "Your settings and library stay unless you choose otherwise.".to_string(), "Remove"),
            Some(f) if f.version == VERSION => ("Repair Rhylo".to_string(), format!("Version {VERSION} is already installed. This puts its files back in place."), "Repair"),
            Some(f) => ("Update Rhylo".to_string(), format!("This brings version {} to {VERSION} and keeps your settings and library.", f.version), "Update"),
            None => ("Welcome to Rhylo".to_string(), "Lyrics that move with your music. Setting it up takes a few seconds.".to_string(), "Get started"),
        };
        let mut y = self.lines(pen, full, 236.0 * s, ink, k, dx, &title, &line) + 26.0 * s;
        if self.removing {
            let a = stagger(k, 1);
            let w = 380.0 * s;
            let r = Rect::new((full.w - w) / 2.0 + dx * (1.0 - a), y, w, 50.0 * s);
            self.toggle(pen, r, "Also delete my settings and library", self.data, Action::Data, ink, a, live);
            y += 74.0 * s;
            self.row(pen, full, y, ink, k, live, dx, &[("Keep Rhylo", Action::Close, false), (go, Action::Next, true)]);
            return;
        }
        self.row(pen, full, y + 8.0 * s, ink, k, live, dx, &[(go, Action::Next, true)]);
        let foot = if self.size.is_empty() { format!("Version {VERSION}") } else { format!("Version {VERSION} · {}", self.size) };
        pen.label_mid_center(&foot, full.w / 2.0, full.h - 32.0 * s, 12.5, 500, ink.t(0.42 * stagger(k, 3)));
    }

    fn choose(&mut self, pen: &mut Pen, full: Rect, ink: &Ink, k: f32, live: bool, dx: f32) {
        let s = pen.scale;
        let x = SIDE * s;
        let w = full.w - 2.0 * x;
        let a = stagger(k, 0);
        let shift = dx * (1.0 - a);
        pen.label_mid("Who is Rhylo for?", x + 66.0 * s + shift, 52.0 * s, 23.0, 700, ink.t(0.97 * a));
        pen.label_mid("Not sure? The settings below work for most people.", x + 66.0 * s + shift, 77.0 * s, 13.0, 500, ink.t(0.58 * a));

        let gap = 14.0 * s;
        let cw = (w - gap) / 2.0;
        let cards = [
            (Scope::User, Icon::USER, "Just me", "No administrator needed, and updates install quietly in the background."),
            (Scope::Machine, Icon::USERS, "Everyone on this PC", "Windows asks for permission now and again for every update."),
        ];
        for (i, (scope, icon, title, line)) in cards.into_iter().enumerate() {
            let a = stagger(k, 1);
            let r = Rect::new(x + i as f32 * (cw + gap) + dx * (1.0 - a), 120.0 * s, cw, 122.0 * s);
            self.card(pen, r, scope, icon, title, line, ink, a, live);
        }

        let a = stagger(k, 2);
        let r = Rect::new(x + dx * (1.0 - a), 268.0 * s, w, 62.0 * s);
        pen.panel(r, &ink.pane(18.0 * s, s, 0.0).faded(a));
        pen.icon(Icon::FOLDER, r.x + 28.0 * s, r.y + r.h / 2.0, 18.0, ink.t(0.7 * a));
        let change = "Change";
        let bw = pen.measure(change, 13.5, 600) + 34.0 * s;
        let b = Rect::new(r.right() - bw - 14.0 * s, r.y + (r.h - 34.0 * s) / 2.0, bw, 34.0 * s);
        pen.label_mid("Location", r.x + 54.0 * s, r.y + 21.0 * s, 12.5, 600, ink.t(0.55 * a));
        let path = short(pen, &self.dir, b.x - r.x - 74.0 * s);
        pen.label_mid(&path, r.x + 54.0 * s, r.y + 41.0 * s, 14.0, 600, ink.t(0.92 * a));
        let hot = self.ui.hover(change, 0, b);
        let down = self.ui.press(change, 0, b);
        pen.panel(b.scale_about_center(1.0 - 0.03 * down), &ink.button(b.h / 2.0, s, hot, down).faded(a));
        pen.label_mid_center(change, b.x + b.w / 2.0, b.y + b.h / 2.0, 13.5, 600, ink.t((0.8 + 0.2 * hot) * a));
        if live {
            self.hits.push((b, Action::Browse));
        }

        let a = stagger(k, 3);
        let r = Rect::new(x + dx * (1.0 - a), 344.0 * s, w, 54.0 * s);
        self.toggle(pen, r, "Add a desktop shortcut", self.desktop, Action::Desktop, ink, a, live);

        let a = stagger(k, 3);
        let y = full.h - 76.0 * s;
        let back = "Back";
        let bw = pen.measure(back, 14.5, 600) + 56.0 * s;
        self.button(pen, Rect::new(x + dx * (1.0 - a), y, bw, BUTTON_H * s), back, Action::Back, false, ink, a, live);
        let go = "Install";
        let gw = pen.measure(go, 14.5, 650) + 34.0 * s + 56.0 * s;
        self.button(pen, Rect::new(full.w - x - gw + dx * (1.0 - a), y, gw, BUTTON_H * s), go, Action::Next, true, ink, a, live);
    }

    #[allow(clippy::too_many_arguments)]
    fn card(&mut self, pen: &mut Pen, r: Rect, scope: Scope, icon: Icon, title: &str, line: &str, ink: &Ink, a: f32, live: bool) {
        let s = pen.scale;
        let on = self.ui.motion.latch(motion::key("setup-card", index(scope)), self.scope == scope, 0.28, 0.2, EASE_OUT);
        let hot = self.ui.hover(title, 0, r);
        let down = self.ui.press(title, 0, r);
        let b = r.scale_about_center(1.0 - 0.012 * down);
        let radius = 20.0 * s;
        pen.panel(b, &ink.pane(radius, s, hot).faded(a));
        if on > 0.001 {
            pen.panel(b, &Panel { stroke: ink.a(0.85), border: 1.6 * s, shadow: 16.0 * s, shadow_alpha: 0.2, ..ink.tinted(radius, s, hot) }.faded(on * a));
        }
        let lens = Rect::new(b.x + 18.0 * s, b.y + 18.0 * s, 36.0 * s, 36.0 * s);
        pen.panel(lens, &ink.button(lens.w / 2.0, s, hot, 0.0).faded(a));
        pen.icon(icon, lens.x + lens.w / 2.0, lens.y + lens.h / 2.0, 17.0, ink.t((0.7 + 0.3 * on) * a));
        let dot = Rect::new(b.right() - 40.0 * s, b.y + 26.0 * s, 20.0 * s, 20.0 * s);
        pen.panel(dot, &ink.well(dot.h / 2.0, s).faded(a));
        if on > 0.001 {
            pen.panel(dot.scale_about_center(0.5 + 0.5 * on), &ink.gloss(ink.a(on * a), dot.h / 2.0, s));
            pen.icon(Icon::CHECK, dot.x + dot.w / 2.0, dot.y + dot.h / 2.0, 12.0, ink.on_accent(on * a));
        }
        pen.label_mid(title, lens.right() + 12.0 * s, lens.y + lens.h / 2.0, 16.0, 650, ink.t(0.95 * a));
        pen.paragraph(line, Rect::new(b.x + 18.0 * s, lens.bottom() + 13.0 * s, b.w - 36.0 * s, 0.0), 13.0, 500, ink.t(0.62 * a), TextAlign::Left);
        if live {
            self.hits.push((r, Action::Pick(scope)));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn toggle(&mut self, pen: &mut Pen, r: Rect, label: &str, on: bool, action: Action, ink: &Ink, a: f32, live: bool) {
        let s = pen.scale;
        let hot = self.ui.hover(label, 0, r);
        pen.panel(r, &ink.pane(18.0 * s, s, hot).faded(a));
        pen.label_mid(label, r.x + 20.0 * s, r.y + r.h / 2.0, 14.0, 600, ink.t(0.9 * a));
        let track = Rect::new(r.right() - 62.0 * s, r.y + (r.h - 25.0 * s) / 2.0, 44.0 * s, 25.0 * s);
        switch(&mut self.ui, pen, track, on, motion::key(label, 7), ink, a);
        if live {
            self.hits.push((r, action));
        }
    }

    fn busy(&mut self, pen: &mut Pen, full: Rect, ink: &Ink, k: f32, dx: f32) {
        let s = pen.scale;
        let title = match (self.removing, self.found.is_some()) {
            (true, _) => "Removing Rhylo",
            (false, true) => "Updating Rhylo",
            (false, false) => "Installing Rhylo",
        };
        let waiting = self.scope == Scope::Machine && self.progress <= 0.0;
        let line = match () {
            _ if waiting => "Windows is asking for permission…".to_string(),
            _ if self.removing => "Cleaning up…".to_string(),
            _ if self.progress >= 0.97 => "Adding shortcuts…".to_string(),
            _ => format!("Copying files, {:.0}%", self.progress * 100.0),
        };
        self.lines(pen, full, 306.0 * s, ink, k, dx, title, &line);
    }

    fn done(&mut self, pen: &mut Pen, full: Rect, ink: &Ink, k: f32, live: bool, dx: f32) {
        let s = pen.scale;
        let (title, line) = if self.removing {
            ("Rhylo is gone", "Thanks for listening along.")
        } else {
            ("You're all set", "Play something in any music app and Rhylo follows along.")
        };
        let y = self.lines(pen, full, 306.0 * s, ink, k, dx, title, line) + 30.0 * s;
        if self.removing {
            self.row(pen, full, y, ink, k, live, dx, &[("Close", Action::Close, true)]);
        } else {
            self.row(pen, full, y, ink, k, live, dx, &[("Close", Action::Close, false), ("Open Rhylo", Action::Launch, true)]);
        }
    }

    fn failed(&mut self, pen: &mut Pen, full: Rect, ink: &Ink, k: f32, live: bool, dx: f32) {
        let s = pen.scale;
        let title = if self.removing { "That didn't work" } else { "Rhylo couldn't be installed" };
        let error = self.error.clone();
        let y = self.lines(pen, full, 306.0 * s, ink, k, dx, title, &error) + 26.0 * s;
        self.row(pen, full, y, ink, k, live, dx, &[("Close", Action::Close, false), ("Try again", Action::Next, true)]);
    }

    fn chrome(&mut self, pen: &mut Pen, full: Rect, ink: &Ink) {
        let s = pen.scale;
        let k = self.ui.motion.toward(motion::key("setup-close", 0), !self.working(), 0.25, 0.15, EASE_OUT);
        let r = Rect::new(full.w - 48.0 * s, 16.0 * s, 32.0 * s, 32.0 * s);
        let hot = self.ui.hover("setup-x", 0, r);
        let down = self.ui.press("setup-x", 0, r);
        if hot > 0.001 {
            pen.panel(r.scale_about_center(1.0 - 0.06 * down), &ink.button(r.h / 2.0, s, hot, down).faded(hot * k));
        }
        pen.icon(Icon::CLOSE, r.x + r.w / 2.0, r.y + r.h / 2.0, 15.0, ink.t((0.55 + 0.4 * hot) * k));
        if !self.working() {
            self.hits.push((r, Action::Close));
        }
    }

    fn ring(&mut self, pen: &mut Pen, ink: &Ink) {
        let s = pen.scale;
        let Some((r, _)) = self.focus.and_then(|i| self.hits.get(i)).copied() else { return };
        let o = r.inset(-4.0 * s);
        let radius = (o.h / 2.0).min(24.0 * s);
        pen.panel(o, &Panel { border: 2.0 * s, stroke: rgba(ink.bright(), 0.9), ..Panel::flat([0.0; 4], radius) });
    }
}

fn badge(pen: &mut Pen, logo: Rect, k: f32, color: Rgb, icon: Icon) {
    if k <= 0.001 {
        return;
    }
    let s = pen.scale;
    let size = 34.0 * s * (0.5 + 0.5 * k);
    let (cx, cy) = (logo.right() - 6.0 * s, logo.bottom() - 6.0 * s);
    let r = Rect::new(cx - size / 2.0, cy - size / 2.0, size, size);
    pen.panel(r, &Panel { shadow: 8.0 * s, shadow_alpha: 0.35 * k, border: s, stroke: [1.0, 1.0, 1.0, 0.5 * k], rim: 1.0, sheen: 0.15, ..Panel::flat(rgba(color, k), size / 2.0) });
    pen.icon(icon, cx, cy, 18.0, [0.05, 0.05, 0.07, k]);
}

fn glow(pen: &mut Pen, cx: f32, cy: f32, radius: f32, alpha: f32) {
    const RINGS: usize = 18;
    for i in 0..RINGS {
        let t = i as f32 / (RINGS - 1) as f32;
        let r = radius * (1.35 - 0.8 * t);
        pen.panel(Rect::new(cx - r, cy - r, r * 2.0, r * 2.0), &Panel::flat(rgba(BRAND, alpha * 0.022 * (0.4 + t)), r));
    }
}

fn short(pen: &mut Pen, path: &Path, max: f32) -> String {
    let text = path.display().to_string();
    if pen.measure(&text, 14.0, 600) <= max {
        return text;
    }
    let chars: Vec<char> = text.chars().collect();
    let head: String = chars.iter().take(3).collect();
    for cut in 4..chars.len() {
        let shown = format!("{head}…{}", chars[cut..].iter().collect::<String>());
        if pen.measure(&shown, 14.0, 600) <= max {
            return shown;
        }
    }
    head
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view() -> View {
        View::new(None, ["/users/me/Rhylo".into(), "/program files/Rhylo".into()], String::new())
    }

    #[test]
    fn walks_from_hello_to_the_plan() {
        let mut v = view();
        assert_eq!(v.act(Action::Next), Outcome::Stay);
        assert_eq!(v.step, Step::Choose);
        v.act(Action::Pick(Scope::Machine));
        assert_eq!(v.dir, PathBuf::from("/program files/Rhylo"));
        v.act(Action::Desktop);
        let plan = Plan { task: Task::Install, scope: Scope::Machine, dir: "/program files/Rhylo".into(), desktop: false };
        assert_eq!(v.act(Action::Next), Outcome::Start(plan));
        assert!(v.working() && v.escape().is_none());
        v.report(Report::Progress(0.5));
        v.report(Report::Progress(0.2));
        assert_eq!(v.progress, 0.5);
        v.report(Report::Declined);
        assert_eq!(v.step, Step::Choose);
        v.act(Action::Next);
        v.report(Report::Done);
        assert_eq!(v.confirm(false), Some(Action::Launch));
    }

    #[test]
    fn keeps_a_folder_the_user_picked() {
        let mut v = view();
        v.dir = "/games/Rhylo".into();
        v.act(Action::Pick(Scope::Machine));
        assert_eq!(v.dir, PathBuf::from("/games/Rhylo"));
    }

    #[test]
    fn updates_and_removals_go_straight_to_work() {
        let found = Found { version: "0.0.1".into(), scope: Scope::User, dir: "/here".into() };
        let mut v = View::new(Some(found.clone()), ["/a".into(), "/b".into()], String::new());
        assert!(matches!(v.act(Action::Next), Outcome::Start(p) if p.task == Task::Update && p.dir == Path::new("/here")));
        let mut v = View::removal(found);
        assert_eq!(v.confirm(false), None);
        v.act(Action::Data);
        assert!(matches!(v.act(Action::Next), Outcome::Start(p) if p.task == Task::Remove { data: true }));
    }
}
