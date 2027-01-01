use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyEvent};

use super::logs::{LEVELS, Logs};
use super::meter::{Meter, STAGES, Sample};
use super::scenes::{Group, SCENES};
use super::{Act, Feed, LookupState, Outline, Page, Press, Slide, outline};
use crate::desktop::field;
use crate::desktop::icons::Icon;
use crate::desktop::motion::{self, EASE, EASE_OUT, FADE};
use crate::desktop::paint::{Color, NO_CLIP, Panel, Pen, Rect, TextAlign, mix_color};
use crate::desktop::perf::Probe;
use crate::desktop::settings_view::switch;
use crate::desktop::ui::{Hit, Ink, Ui};
use crate::ui::draw::fmt_time;
use crate::ui::textedit::{Edit, TextEdit};

const SIDEBAR: f32 = 212.0;
const PAD: f32 = 20.0;
const NAV_ROW: f32 = 34.0;
const NAV_HEAD: f32 = 30.0;
const HEAD: f32 = 64.0;
const GAP: f32 = 10.0;
const CARD_W: f32 = 228.0;
const CARD_H: f32 = 62.0;
const LOG_ROW: f32 = 19.0;
const FACT_ROW: f32 = 22.0;
const PROBE_EVERY: Duration = Duration::from_millis(500);
const SLOWEST: f64 = 0.1;
const SPAN: f64 = 20.0;
const SNAP: f64 = 0.04;
const BAD: Color = [1.0, 0.42, 0.4, 1.0];
const WARN: Color = [1.0, 0.76, 0.32, 1.0];
const GOOD: Color = [0.42, 0.9, 0.56, 1.0];

pub fn slide_value(slide: Slide, fraction: f64) -> f64 {
    if slide == Slide::Scrub {
        return fraction;
    }
    let value = SLOWEST * SPAN.powf(fraction);
    if (value - 1.0).abs() < SNAP { 1.0 } else { (value * 100.0).round() / 100.0 }
}

fn slide_fraction(value: f64) -> f32 {
    ((value / SLOWEST).ln() / SPAN.ln()).clamp(0.0, 1.0) as f32
}

pub struct View {
    pub ui: Ui,
    pub cursor: Option<(f32, f32)>,
    pub sliding: Option<(Slide, Rect)>,
    pub filtering: bool,
    page: Page,
    feed: Option<Feed>,
    meter: Meter,
    probe: Probe,
    probed: Option<Instant>,
    logs: Logs,
    filter: TextEdit,
    height: f32,
}

impl View {
    pub fn new(page: Page) -> Self {
        Self {
            ui: Ui::default(),
            cursor: None,
            sliding: None,
            filtering: false,
            page,
            feed: None,
            meter: Meter::default(),
            probe: Probe::default(),
            probed: None,
            logs: Logs::default(),
            filter: TextEdit::default(),
            height: 0.0,
        }
    }

    pub fn latest(&self) -> Option<&Feed> {
        self.feed.as_ref()
    }

    pub fn feed(&mut self, mut feed: Feed) {
        self.meter.add(&feed.frames);
        if let (Some((slide, _)), Some(old)) = (self.sliding, self.feed.as_ref()) {
            match slide {
                Slide::Scrub => feed.playing.position = old.playing.position,
                Slide::Speed => feed.speed = old.speed,
                Slide::Pace => feed.pace = old.pace,
            }
        }
        self.feed = Some(feed);
        self.tick();
    }

    pub fn tick(&mut self) -> bool {
        let now = Instant::now();
        if self.probed.is_none_or(|at| now.saturating_duration_since(at) >= PROBE_EVERY) {
            self.probed = Some(now);
            self.probe.take(now);
        }
        self.logs.pull() && self.page == Page::Log
    }

    pub fn slid(&mut self, slide: Slide, fraction: f64) {
        let Some(feed) = self.feed.as_mut() else { return };
        let value = slide_value(slide, fraction);
        match slide {
            Slide::Scrub => feed.playing.position = fraction * feed.playing.length,
            Slide::Speed => feed.speed = value,
            Slide::Pace => feed.pace = value,
        }
    }

    pub fn scrolled(&mut self, dy: f32) {
        if self.page == Page::Log {
            self.logs.scroll(-dy);
        }
    }

    pub fn press(&mut self, press: Press) -> Option<Act> {
        match &press {
            Press::Page(page) => self.page = *page,
            Press::HoldGraph(on) => self.meter.held = *on,
            Press::ResetGraph => self.meter.reset(),
            Press::LogLevel(level) => self.logs.show(*level),
            Press::LogFilter => self.filtering = true,
            Press::ClearLogFilter => {
                self.filter = TextEdit::default();
                self.logs.filter("");
                self.filtering = true;
            }
            Press::HoldLog(on) => self.logs.hold(*on),
            Press::CopyLog => return Some(Act::Copy(self.logs.text(), "Copied the log")),
            _ => return Some(Act::Press(press)),
        }
        matches!(press, Press::Page(_)).then_some(Act::Press(press))
    }

    pub fn key(&mut self, key: KeyEvent) -> Option<String> {
        if !self.filtering {
            return None;
        }
        if matches!(key.code, KeyCode::Esc | KeyCode::Enter) {
            self.filtering = false;
            return None;
        }
        match self.filter.key(key) {
            Edit::Copy(text) => {
                self.logs.filter(self.filter.text());
                Some(text)
            }
            Edit::Changed => {
                self.logs.filter(self.filter.text());
                None
            }
            _ => None,
        }
    }
}

struct Kit<'a, 'b> {
    ui: &'a mut Ui,
    pen: &'a mut Pen<'b>,
    ink: &'a Ink,
}

impl Kit<'_, '_> {
    fn s(&self) -> f32 {
        self.pen.scale
    }

    fn hit(&mut self, r: Rect, press: Press) {
        self.ui.hits.push((r, Hit::Lab(press)));
    }

    fn width(&mut self, label: &str, icon: bool) -> f32 {
        self.pen.measure(label, 13.0, 600) + if icon { 48.0 } else { 30.0 } * self.s()
    }

    fn button(&mut self, r: Rect, label: &str, icon: Option<Icon>, press: Press, on: bool) {
        let (s, ink) = (self.s(), self.ink);
        let key = motion::key(label, 3) as usize;
        let hot = self.ui.hover("lab-button", key, r);
        let down = self.ui.press("lab-button", key, r);
        let alpha = if on { 1.0 } else { 0.4 };
        let look = ink.button(r.h / 2.0, s, if on { hot } else { 0.0 }, if on { down } else { 0.0 });
        let r = r.scale_about_center(1.0 - 0.03 * if on { down } else { 0.0 });
        self.pen.panel(r, &look.faded(alpha));
        let cy = r.y + r.h / 2.0;
        match icon {
            Some(icon) => {
                self.pen.icon(icon, r.x + 20.0 * s, cy, 14.0, ink.t(0.8 * alpha));
                self.pen.label_mid(label, r.x + 33.0 * s, cy, 13.0, 600, ink.t(0.95 * alpha));
            }
            None => {
                self.pen.label_mid_center(label, r.x + r.w / 2.0, cy, 13.0, 600, ink.t(0.95 * alpha));
            }
        }
        if on {
            self.hit(r, press);
        }
    }

    fn buttons(&mut self, x: f32, y: f32, list: Vec<(&str, Icon, Press, bool)>) -> f32 {
        let s = self.s();
        let mut at = x;
        for (label, icon, press, on) in list {
            let w = self.width(label, true);
            self.button(Rect::new(at, y, w, 32.0 * s), label, Some(icon), press, on);
            at += w + GAP * s;
        }
        at
    }

    fn pane(&mut self, r: Rect) {
        let look = self.ink.pane(16.0 * self.s(), self.s(), 0.0);
        self.pen.panel(r, &look);
    }

    fn heading(&mut self, text: &str, x: f32, y: f32) -> f32 {
        self.pen.label_mid(text, x, y, 14.0, 700, self.ink.t(0.92));
        y + 20.0 * self.s()
    }

    fn fact(&mut self, name: &str, value: &str, r: Rect, split: f32) {
        let cy = r.y + r.h / 2.0;
        self.pen.fitted_mid(name, r.x, cy, split - 8.0 * self.s(), 12.5, 500, self.ink.t(0.55));
        self.pen.fitted_mid(value, r.x + split, cy, r.w - split, 12.5, 600, self.ink.t(0.92));
    }

    fn slider(&mut self, r: Rect, slide: Slide, fraction: f32, on: bool) {
        let (s, ink) = (self.s(), self.ink);
        let alpha = if on { 1.0 } else { 0.35 };
        let cy = r.y + r.h / 2.0;
        let bar = Rect::new(r.x, cy - 3.5 * s, r.w, 7.0 * s);
        let hot = if on { self.ui.hover("lab-slider", slide as usize, r) } else { 0.0 };
        self.pen.panel(bar, &ink.well(bar.h / 2.0, s).faded(alpha));
        let lit = Rect::new(bar.x, bar.y, bar.w * fraction, bar.h).inset(1.0 * s);
        if lit.w > 0.5 {
            self.pen.panel(lit, &ink.gloss(crate::desktop::paint::rgba(ink.bright(), 0.95 * alpha), lit.h / 2.0, s));
        }
        let k = (16.0 + 2.0 * hot) * s;
        self.pen.panel(Rect::new(r.x + r.w * fraction - k / 2.0, cy - k / 2.0, k, k), &ink.knob(k / 2.0, s).faded(alpha));
        if on {
            self.hit(r, Press::Slide(slide, r));
        }
    }
}

pub fn draw(view: &mut View, pen: &mut Pen, ink: &Ink, full: Rect, dt: f64) -> bool {
    let s = pen.scale;
    let View { ui, feed, meter, probe, logs, page, filter, filtering, height, cursor, .. } = view;
    ui.start(dt, *cursor);
    let Some(feed) = feed.as_ref() else {
        pen.label_mid_center("Connecting to the app…", full.w / 2.0, full.h / 2.0, 14.0, 500, ink.t(0.6));
        return false;
    };
    let mut kit = Kit { ui, pen, ink };
    sidebar(&mut kit, *page, Rect::new(PAD * s, PAD * s, SIDEBAR * s, full.h - PAD * 2.0 * s));
    let x = (PAD * 2.0 + SIDEBAR + 4.0) * s;
    let body = Rect::new(x, PAD * s, full.w - x - PAD * s, full.h - PAD * 2.0 * s);
    header(&mut kit, *page, feed, Rect::new(body.x, body.y, body.w, HEAD * s));
    let list = Rect::new(body.x, body.y + HEAD * s, body.w, body.h - HEAD * s);

    if *page == Page::Log {
        log_page(&mut kit, logs, filter, *filtering, list);
        return kit.ui.motion.busy || kit.ui.scroll.busy;
    }
    let key = motion::key("lab-page", motion::key(&format!("{page:?}"), 0) as usize);
    let offset = kit.ui.scroll.view(key, list, *height);
    let keep = kit.ui.hits.len();
    kit.pen.clip = [list.x - 4.0 * s, list.y, list.right() + 4.0 * s, full.h];
    kit.pen.edge = kit.ui.scroll.edges(key, 24.0 * s);
    let at = Rect::new(list.x, list.y - offset, list.w, list.h);
    let end = match *page {
        Page::Scenes(group) => scenes_page(&mut kit, group, feed, at),
        Page::Performance => performance_page(&mut kit, meter, probe, feed, at),
        Page::Inspector => inspector_page(&mut kit, feed, at),
        Page::Time => time_page(&mut kit, feed, at),
        Page::Layout => layout_page(&mut kit, feed, at),
        Page::Report => report_page(&mut kit, feed, at),
        Page::Log => at.y,
    };
    *height = end - at.y + PAD * s;
    kit.pen.clip = NO_CLIP;
    kit.pen.edge = [0.0; 2];
    kit.ui.clip_hits(keep, list);
    kit.ui.scroll.indicator(kit.pen, key, list, list.right() + 7.0 * s, ink, 1.0);
    kit.ui.motion.busy || kit.ui.scroll.busy
}

fn tool(page: Page) -> (&'static str, &'static str, Icon) {
    match page {
        Page::Scenes(group) => (group.title(), group.about(), group.icon()),
        Page::Performance => ("Performance", "Times of the main window. This window draws on its own thread and isn't counted.", Icon::GAUGE),
        Page::Log => ("Log", "Everything the app writes down, as it happens.", Icon::LOGS),
        Page::Inspector => ("Inspector", "What the app knows right now.", Icon::MICROSCOPE),
        Page::Time => ("Time", "Slow down, stop or step through the main window.", Icon::TIMER),
        Page::Layout => ("Layout", "Outlines in the main window.", Icon::SCAN),
        Page::Report => ("Report", "For bug reports. Your home folder, keys and song titles are left out.", Icon::REPORT),
    }
}

fn sidebar(kit: &mut Kit, page: Page, r: Rect) {
    let (s, ink) = (kit.s(), kit.ink);
    kit.pane(r);
    let view = r.inset(8.0 * s);
    let pages: Vec<Option<Page>> = std::iter::once(None)
        .chain(Group::ALL.iter().map(|g| Some(Page::Scenes(*g))))
        .chain(std::iter::once(None))
        .chain(Page::TOOLS.into_iter().map(Some))
        .collect();
    let total: f32 = pages.iter().map(|p| if p.is_some() { NAV_ROW } else { NAV_HEAD } * s).sum();
    let key = motion::key("lab-nav", 0);
    let offset = kit.ui.scroll.view(key, view, total);
    let keep = kit.ui.hits.len();
    kit.pen.clip = view.clip();
    kit.pen.edge = kit.ui.scroll.edges(key, 24.0 * s);
    let mut y = view.y - offset;
    let mut heads = ["Scenarios", "Tools"].into_iter();
    for (i, entry) in pages.iter().enumerate() {
        let Some(target) = entry else {
            let head = heads.next().unwrap_or_default();
            kit.pen.label_mid(head, view.x + 10.0 * s, y + NAV_HEAD * s * 0.56, 11.5, 700, ink.t(0.45));
            y += NAV_HEAD * s;
            continue;
        };
        let row = Rect::new(view.x, y, view.w, (NAV_ROW - 3.0) * s);
        let on = *target == page;
        let hot = kit.ui.hover("lab-nav", i, row);
        let down = kit.ui.press("lab-nav", i, row);
        let lit = kit.ui.motion.latch(motion::key("lab-nav-on", i), on, FADE, FADE, EASE);
        if hot > 0.0 && !on {
            kit.pen.panel(row.scale_about_center(1.0 - 0.02 * down), &ink.pane(10.0 * s, s, 0.0).faded(hot));
        }
        if lit > 0.0 {
            kit.pen.panel(row, &ink.tinted(10.0 * s, s, 0.0).faded(lit));
        }
        let (title, _, icon) = tool(*target);
        let color = ink.t(0.66 + 0.16 * hot * (1.0 - lit) + 0.34 * lit);
        let cy = row.y + row.h / 2.0;
        kit.pen.icon(icon, row.x + 18.0 * s, cy, 15.0, mix_color(color, ink.a(1.0), lit));
        kit.pen.label_mid(title, row.x + 36.0 * s, cy, 13.5, if on { 600 } else { 500 }, color);
        kit.hit(row, Press::Page(*target));
        y += NAV_ROW * s;
    }
    kit.pen.clip = NO_CLIP;
    kit.pen.edge = [0.0; 2];
    kit.ui.clip_hits(keep, view);
    kit.ui.scroll.indicator(kit.pen, key, view, r.right() - 7.0 * s, ink, 1.0);
}

fn header(kit: &mut Kit, page: Page, feed: &Feed, r: Rect) {
    let (s, ink) = (kit.s(), kit.ink);
    let (title, about, _) = tool(page);
    let live_w = kit.width("Back to live", true);
    let h = 32.0 * s;
    let live = Rect::new(r.right() - live_w, r.y, live_w, h);
    kit.button(live, "Back to live", Some(Icon::RESET), Press::Live, !feed.live);

    let state = match (feed.sandbox, feed.live) {
        (true, _) => feed.scene.and_then(|i| SCENES.get(i)).map_or("Simulated".to_string(), |scene| format!("Simulated: {}", scene.name)),
        (false, true) => "Live".to_string(),
        (false, false) => "Live, with tools on".to_string(),
    };
    let max = (r.w * 0.4).max(80.0 * s);
    let state = kit.pen.fit(&state, 12.5, 600, max);
    let w = kit.pen.measure(&state, 12.5, 600) + 34.0 * s;
    let pill = Rect::new(live.x - GAP * s - w, r.y, w, h);
    kit.pen.panel(pill, &ink.well(h / 2.0, s));
    let dot = Rect::new(pill.x + 13.0 * s, pill.y + h / 2.0 - 4.0 * s, 8.0 * s, 8.0 * s);
    kit.pen.fill(dot, if feed.sandbox { WARN } else { GOOD }, 4.0 * s);
    kit.pen.label_mid(&state, pill.x + 27.0 * s, pill.y + h / 2.0, 12.5, 600, ink.t(0.85));

    kit.pen.fitted_mid(title, r.x, r.y + h / 2.0, pill.x - r.x - 12.0 * s, 20.0, 700, ink.t(0.96));
    kit.pen.fitted_mid(about, r.x, r.y + h + 12.0 * s, r.w, 12.5, 500, ink.t(0.55));
}

fn scenes_page(kit: &mut Kit, group: Group, feed: &Feed, at: Rect) -> f32 {
    let (s, ink) = (kit.s(), kit.ink);
    let gap = GAP * s;
    let columns = (((at.w + gap) / (CARD_W * s + gap)).floor() as usize).max(1);
    let w = (at.w - gap * (columns - 1) as f32) / columns as f32;
    let scenes: Vec<usize> = (0..SCENES.len()).filter(|i| SCENES[*i].group == group).collect();
    for (n, i) in scenes.iter().enumerate() {
        let scene = &SCENES[*i];
        let r = Rect::new(at.x + (n % columns) as f32 * (w + gap), at.y + (n / columns) as f32 * (CARD_H * s + gap), w, CARD_H * s);
        let on = feed.scene == Some(*i) && feed.sandbox;
        let hot = kit.ui.hover("lab-card", *i, r);
        let down = kit.ui.press("lab-card", *i, r);
        let lit = kit.ui.motion.latch(motion::key("lab-card-on", *i), on, FADE, FADE, EASE_OUT);
        let card = r.scale_about_center(1.0 - 0.015 * down);
        kit.pen.panel(card, &ink.button(14.0 * s, s, hot, down));
        if lit > 0.0 {
            kit.pen.panel(card, &ink.tinted(14.0 * s, s, hot).faded(lit));
        }
        let (x, max) = (card.x + 14.0 * s, card.w - 28.0 * s);
        if scene.about.is_empty() {
            kit.pen.fitted_mid(scene.name, x, card.y + card.h / 2.0, max, 14.0, 600, ink.t(0.95));
        } else {
            kit.pen.fitted_mid(scene.name, x, card.y + 22.0 * s, max, 14.0, 600, ink.t(0.95));
            kit.pen.fitted_mid(scene.about, x, card.y + 42.0 * s, max, 12.0, 500, ink.t(0.58));
        }
        kit.hit(r, Press::Run(*i));
    }
    let end = at.y + scenes.len().div_ceil(columns) as f32 * (CARD_H * s + gap);
    if group == Group::Providers { lookups(kit, feed, Rect::new(at.x, end + 14.0 * s, at.w, 0.0)) } else { end }
}

fn lookups(kit: &mut Kit, feed: &Feed, at: Rect) -> f32 {
    let (s, ink) = (kit.s(), kit.ink);
    let y = kit.heading("Ask the real providers", at.x, at.y + 8.0 * s);
    let about = "Looks up the song your own player is playing now, without the cache, and shows who has it. Nothing is saved.";
    let h = kit.pen.paragraph(about, Rect::new(at.x, y - 4.0 * s, at.w, 0.0), 12.5, 500, ink.t(0.55), TextAlign::Left);
    let y = y + h + 8.0 * s;
    let w = kit.width("Look up", true);
    kit.button(Rect::new(at.x, y, w, 32.0 * s), "Look up", Some(Icon::SEARCH), Press::Lookup, true);
    let y = y + 44.0 * s;
    if feed.lookups.is_empty() {
        return y;
    }
    let row = 32.0 * s;
    let pane = Rect::new(at.x, y, at.w, row * feed.lookups.len() as f32 + 12.0 * s);
    kit.pane(pane);
    for (i, l) in feed.lookups.iter().enumerate() {
        let cy = y + 6.0 * s + row * (i as f32 + 0.5);
        let x = at.x + 16.0 * s;
        kit.pen.label_mid(l.provider, x, cy, 13.0, 600, ink.t(0.92));
        let (text, color, ms) = match &l.state {
            LookupState::Waiting => ("asking…".to_string(), ink.t(0.5), None),
            LookupState::Found { what, ms } => (what.clone(), GOOD, Some(ms)),
            LookupState::Nothing { ms } => ("has no lyrics for it".to_string(), ink.t(0.6), Some(ms)),
            LookupState::Failed { error, ms } => (error.clone(), BAD, Some(ms)),
        };
        kit.pen.fitted_mid(&text, x + 140.0 * s, cy, at.w - 250.0 * s, 13.0, 500, color);
        if let Some(ms) = ms {
            kit.pen.label_mid_right(&format!("{ms} ms"), at.right() - 16.0 * s, cy, 12.5, 600, ink.t(0.7));
        }
    }
    pane.bottom()
}

fn frame_color(f: &Sample, ink: &Ink) -> Color {
    match f.gap / f.budget.max(0.1) {
        _ if !f.expected => ink.t(0.14),
        k if k > 2.5 => BAD,
        k if k > 1.5 => WARN,
        _ => ink.a(0.85),
    }
}

fn performance_page(kit: &mut Kit, meter: &Meter, probe: &Probe, feed: &Feed, at: Rect) -> f32 {
    let (s, ink) = (kit.s(), kit.ink);
    let gap = GAP * s;
    let sum = meter.summary();
    let d = &feed.drawing;
    let budget = meter.frames.back().map_or(1000.0 / 60.0, |f| f.budget.max(0.1));
    let tiles = [
        ("Frames per second", format!("{:.0}", sum.fps.max(0.0)), format!("aims for {:.0}", 1000.0 / budget)),
        ("Slowest 1%", format!("{:.0}", sum.low), "frames per second".to_string()),
        ("Average frame", format!("{:.1} ms", sum.average), format!("longest {:.1} ms", sum.worst)),
        ("Slow frames", meter.slow_count.to_string(), format!("of {}", meter.counted)),
    ];
    let w = (at.w - gap * 3.0) / 4.0;
    for (i, (name, value, note)) in tiles.iter().enumerate() {
        let r = Rect::new(at.x + i as f32 * (w + gap), at.y, w, 78.0 * s);
        kit.pane(r);
        let (x, max) = (r.x + 14.0 * s, r.w - 28.0 * s);
        kit.pen.fitted_mid(name, x, r.y + 17.0 * s, max, 12.0, 500, ink.t(0.55));
        kit.pen.figures(value, x, r.y + 40.0 * s, 20.0, 700, ink.t(0.96), false);
        kit.pen.fitted_mid(note, x, r.y + 62.0 * s, max, 11.5, 500, ink.t(0.45));
    }
    let mut y = at.y + 78.0 * s + gap;

    let pane = Rect::new(at.x, y, at.w, 178.0 * s);
    kit.pane(pane);
    let graph = Rect::new(pane.x + 14.0 * s, pane.y + 38.0 * s, pane.w - 28.0 * s, pane.h - 52.0 * s);
    let top = budget * 3.0;
    kit.pen.label_mid("Time between frames", graph.x, pane.y + 20.0 * s, 13.0, 600, ink.t(0.85));
    kit.pen.label_mid_right(&format!("line: {budget:.1} ms, top: {top:.0} ms"), graph.right(), pane.y + 20.0 * s, 11.5, 500, ink.t(0.45));
    let bar = 3.0 * s;
    let room = (graph.w / bar) as usize;
    let shown = meter.frames.len().min(room);
    for (i, f) in meter.frames.iter().skip(meter.frames.len() - shown).enumerate() {
        let h = graph.h * (f.gap / top).clamp(0.012, 1.0);
        let x = graph.right() - (shown - i) as f32 * bar;
        kit.pen.fill(Rect::new(x, graph.bottom() - h, bar - s.max(1.0), h), frame_color(f, ink), 0.0);
    }
    kit.pen.fill(Rect::new(graph.x, graph.bottom() - graph.h / 3.0, graph.w, s.max(1.0)), ink.t(0.3), 0.0);
    y = pane.bottom() + gap;

    let held = meter.held;
    kit.buttons(at.x, y, vec![
        (if held { "Continue" } else { "Hold" }, if held { Icon::PLAY } else { Icon::PAUSE }, Press::HoldGraph(!held), true),
        ("Start over", Icon::RESET, Press::ResetGraph, true),
    ]);
    y += 44.0 * s;

    let half = (at.w - gap) / 2.0;
    let rows = STAGES.len() as f32;
    let stages = Rect::new(at.x, y, half, (rows * 30.0 + 44.0) * s);
    kit.pane(stages);
    kit.pen.label_mid("Time per stage", stages.x + 14.0 * s, stages.y + 20.0 * s, 13.0, 600, ink.t(0.85));
    kit.pen.label_mid_right("average / longest, ms", stages.right() - 14.0 * s, stages.y + 20.0 * s, 11.5, 500, ink.t(0.45));
    let peak = sum.stages.iter().map(|p| p.1).fold(0.1, f32::max);
    for (i, (name, (average, longest))) in STAGES.iter().zip(sum.stages).enumerate() {
        let cy = stages.y + (50.0 + i as f32 * 30.0) * s;
        let x = stages.x + 14.0 * s;
        kit.pen.label_mid(name, x, cy, 12.5, 500, ink.t(0.75));
        let track = Rect::new(x + 108.0 * s, cy - 4.0 * s, (stages.w - 228.0 * s).max(10.0), 8.0 * s);
        kit.pen.fill(track, ink.t(0.06), 4.0 * s);
        kit.pen.fill(Rect::new(track.x, track.y, track.w * (longest / peak).min(1.0), track.h), ink.a(0.3), 4.0 * s);
        kit.pen.fill(Rect::new(track.x, track.y, track.w * (average / peak).min(1.0), track.h), ink.a(0.95), 4.0 * s);
        kit.pen.figures(&format!("{average:.2} / {longest:.2}"), stages.right() - 14.0 * s, cy, 12.0, 600, ink.t(0.85), true);
    }
    let system = Rect::new(at.x + half + gap, y, half, stages.h);
    kit.pane(system);
    kit.pen.label_mid("System", system.x + 14.0 * s, system.y + 20.0 * s, 13.0, 600, ink.t(0.85));
    let facts = [
        ("Graphics", d.gpu.clone()),
        ("Processor", format!("{:.1}% of a core", probe.app())),
        ("This window", format!("{:.1}% of a core", probe.own)),
        ("Memory", format!("{:.0} MB, {} threads", probe.memory, probe.threads)),
        ("Pace", d.pacing.clone()),
        ("Drawn", format!("{} × {}, {} shapes, {} letters", d.size.0, d.size.1, d.quads, d.glyphs)),
    ];
    let row = (system.h - 44.0 * s) / facts.len() as f32;
    for (i, (name, value)) in facts.iter().enumerate() {
        kit.fact(name, value, Rect::new(system.x + 14.0 * s, system.y + 36.0 * s + i as f32 * row, system.w - 28.0 * s, row), 92.0 * s);
    }
    y = system.bottom() + gap;

    let count = meter.slow.len().min(12);
    let list = Rect::new(at.x, y, at.w, (count.max(1) as f32 * 24.0 + 46.0) * s);
    kit.pane(list);
    kit.pen.label_mid("Latest slow frames", list.x + 14.0 * s, list.y + 20.0 * s, 13.0, 600, ink.t(0.85));
    if count == 0 {
        kit.pen.label_mid("None so far. Frames count as slow when they take 1.5 times as long as they should.", list.x + 14.0 * s, list.y + 46.0 * s, 12.5, 500, ink.t(0.5));
    }
    let end = meter.frames.back().map_or(0.0, |f| f.at);
    for (i, f) in meter.slow.iter().take(count).enumerate() {
        let cy = list.y + (46.0 + i as f32 * 24.0) * s;
        let x = list.x + 14.0 * s;
        let most = f.busiest();
        let cause = if f.work() < f.gap * 0.4 {
            format!("the app was busy for only {:.1} ms of it", f.work())
        } else {
            format!("mostly “{}”, {:.1} ms", STAGES[most], f.stages[most])
        };
        kit.pen.figures(&format!("{:.1} ms", f.gap), x + 60.0 * s, cy, 12.5, 700, frame_color(f, ink), true);
        kit.pen.figures(&format!("{:.0} s ago", (end - f.at).max(0.0)), x + 140.0 * s, cy, 12.5, 500, ink.t(0.55), true);
        kit.pen.fitted_mid(&cause, x + 158.0 * s, cy, list.w - 186.0 * s, 12.5, 500, ink.t(0.8));
    }
    list.bottom()
}

fn log_page(kit: &mut Kit, logs: &mut Logs, filter: &TextEdit, filtering: bool, at: Rect) {
    let (s, ink) = (kit.s(), kit.ink);
    let h = 34.0 * s;
    let held = logs.held();
    let mut right = at.right();
    for (label, icon, press) in [("Copy", Icon::COPY, Press::CopyLog), (if held { "Continue" } else { "Hold" }, if held { Icon::PLAY } else { Icon::PAUSE }, Press::HoldLog(!held))] {
        let w = kit.width(label, true);
        kit.button(Rect::new(right - w, at.y, w, h), label, Some(icon), press, true);
        right -= w + GAP * s;
    }
    let widths: Vec<f32> = LEVELS.iter().map(|l| kit.pen.measure(l, 13.0, 600) + 22.0 * s).collect();
    let total = widths.iter().sum::<f32>() + 8.0 * s;
    let levels = Rect::new(right - total, at.y, total, h);
    crate::desktop::settings_view::segmented(kit.ui, kit.pen, levels, levels.y + h / 2.0, &LEVELS, &widths, total, logs.level(), &|i| Hit::Lab(Press::LogLevel(i)), "lab-level", ink, 1.0);
    let search = Rect::new(at.x, at.y, (levels.x - GAP * s - at.x).max(60.0 * s), h);
    kit.hit(search, Press::LogFilter);
    field::draw(kit.ui, kit.pen, field::Field {
        rect: search,
        text: filter.text(),
        placeholder: "Filter by text or module",
        edit: filtering.then_some(filter),
        secret: false,
        id: motion::key("lab-log-filter", 0),
        alpha: 1.0,
        icon: Some(Icon::SEARCH),
        save: None,
        clear: Some(Hit::Lab(Press::ClearLogFilter)),
    }, ink);

    let pane = Rect::new(at.x, at.y + h + GAP * s, at.w, at.h - h - GAP * s);
    kit.pen.panel(pane, &ink.well(14.0 * s, s));
    let view = pane.inset(8.0 * s);
    let row = LOG_ROW * s;
    let lines = logs.window((view.h / row) as usize, row);
    if lines.is_empty() {
        kit.pen.label_mid_center("Nothing to show yet", view.x + view.w / 2.0, view.y + view.h / 2.0, 13.0, 500, ink.t(0.45));
    }
    kit.pen.clip = view.clip();
    for (i, line) in lines.iter().enumerate() {
        let cy = view.y + (i as f32 + 0.5) * row;
        let color = match line.level {
            0 => BAD,
            1 => WARN,
            2 => ink.t(0.92),
            3 => ink.t(0.7),
            _ => ink.t(0.5),
        };
        kit.pen.label_mid(&line.time, view.x + 4.0 * s, cy, 11.5, 500, ink.t(0.42));
        kit.pen.label_mid(LEVELS[line.level.min(LEVELS.len() - 1)], view.x + 88.0 * s, cy, 11.5, 600, color);
        kit.pen.fitted_mid(&line.target, view.x + 138.0 * s, cy, 130.0 * s, 11.5, 500, ink.a(0.75));
        kit.pen.label_mid(&line.text, view.x + 276.0 * s, cy, 12.0, 500, color);
    }
    kit.pen.clip = NO_CLIP;
}

fn inspector_page(kit: &mut Kit, feed: &Feed, at: Rect) -> f32 {
    let (s, ink) = (kit.s(), kit.ink);
    let gap = GAP * s;
    let columns = if at.w > 560.0 * s { 2 } else { 1 };
    let w = (at.w - gap * (columns - 1) as f32) / columns as f32;
    let mut ends = vec![at.y; columns];
    for group in &feed.facts {
        let col = (0..columns).fold(0, |best, i| if ends[i] < ends[best] { i } else { best });
        let r = Rect::new(at.x + col as f32 * (w + gap), ends[col], w, (group.rows.len() as f32 * FACT_ROW + 48.0) * s);
        kit.pane(r);
        kit.pen.label_mid(group.title, r.x + 14.0 * s, r.y + 20.0 * s, 13.0, 700, ink.a(0.95));
        for (i, (name, value)) in group.rows.iter().enumerate() {
            kit.fact(name, value, Rect::new(r.x + 14.0 * s, r.y + (36.0 + i as f32 * FACT_ROW) * s, r.w - 28.0 * s, FACT_ROW * s), 106.0 * s);
        }
        ends[col] = r.bottom() + gap;
    }
    ends.into_iter().fold(at.y, f32::max)
}

fn time_page(kit: &mut Kit, feed: &Feed, at: Rect) -> f32 {
    let (s, ink) = (kit.s(), kit.ink);
    let p = &feed.playing;
    let on = feed.sandbox;
    let pane = Rect::new(at.x, at.y, at.w, 190.0 * s);
    kit.pane(pane);
    let (x, w) = (pane.x + 18.0 * s, pane.w - 36.0 * s);
    let title = if p.title.is_empty() { "No song" } else { &p.title };
    kit.pen.fitted_mid(title, x, pane.y + 24.0 * s, w, 14.0, 700, ink.t(0.94));
    let cy = pane.y + 58.0 * s;
    let size = 34.0 * s;
    let play = Rect::new(x, cy - size / 2.0, size, size);
    let hot = kit.ui.hover("lab-play", 0, play);
    let down = kit.ui.press("lab-play", 0, play);
    let alpha = if on { 1.0 } else { 0.4 };
    kit.pen.panel(play.scale_about_center(1.0 - 0.06 * down), &ink.button(size / 2.0, s, hot, down).faded(alpha));
    kit.pen.icon(if p.playing { Icon::PAUSE } else { Icon::PLAY }, play.x + size / 2.0, cy, 15.0, ink.t(0.95 * alpha));
    if on {
        kit.hit(play, Press::PlayPause);
    }
    let track = Rect::new(play.right() + 18.0 * s, cy - 14.0 * s, w - size - 140.0 * s, 28.0 * s);
    let fraction = if p.length > 0.0 { (p.position / p.length).clamp(0.0, 1.0) as f32 } else { 0.0 };
    kit.slider(track, Slide::Scrub, fraction, on && p.length > 0.0);
    kit.pen.figures(&format!("{} / {}", fmt_time(p.position), fmt_time(p.length)), x + w, cy, 12.5, 600, ink.t(0.8), true);
    labelled(kit, "Song speed", feed.speed, Slide::Speed, on, Rect::new(x, pane.y + 90.0 * s, w, 32.0 * s));
    let note = if on {
        "The song loops. Only the simulated player can be moved and slowed down."
    } else {
        "This is your real player, so it can only be watched. Run a scenario to move and slow down its song."
    };
    kit.pen.paragraph(note, Rect::new(x, pane.y + 138.0 * s, w, 0.0), 12.5, 500, ink.t(0.55), TextAlign::Left);

    let pane = Rect::new(at.x, pane.bottom() + GAP * s, at.w, 174.0 * s);
    kit.pane(pane);
    kit.pen.label_mid("Everything in the main window", x, pane.y + 24.0 * s, 14.0, 700, ink.t(0.94));
    labelled(kit, "Animation speed", feed.pace, Slide::Pace, true, Rect::new(x, pane.y + 44.0 * s, w, 32.0 * s));
    let changed = feed.frozen || feed.pace != 1.0 || feed.speed != 1.0;
    kit.buttons(x, pane.y + 86.0 * s, vec![
        (if feed.frozen { "Unfreeze" } else { "Freeze" }, if feed.frozen { Icon::PLAY } else { Icon::SNOWFLAKE }, Press::Freeze(!feed.frozen), true),
        ("One frame", Icon::STEP, Press::Step, true),
        ("Normal speed", Icon::RESET, Press::NormalTime, changed),
    ]);
    let note = "Slows down the intro, dialogs, lyrics and scrolling together, with the simulated song. “One frame” freezes first, then moves on by 1/60 second.";
    kit.pen.paragraph(note, Rect::new(x, pane.y + 130.0 * s, w, 0.0), 12.5, 500, ink.t(0.55), TextAlign::Left);
    pane.bottom()
}

fn labelled(kit: &mut Kit, name: &str, value: f64, slide: Slide, on: bool, r: Rect) {
    let (s, ink) = (kit.s(), kit.ink);
    let cy = r.y + r.h / 2.0;
    let alpha = if on { 1.0 } else { 0.4 };
    kit.pen.label_mid(name, r.x, cy, 13.0, 500, ink.t(0.85 * alpha));
    let track = Rect::new(r.x + 130.0 * s, cy - 14.0 * s, r.w - 218.0 * s, 28.0 * s);
    kit.slider(track, slide, slide_fraction(value), on);
    kit.pen.figures(&format!("{value:.2}×"), r.right(), cy, 13.0, 600, ink.t(0.9 * alpha), true);
}

fn layout_page(kit: &mut Kit, feed: &Feed, at: Rect) -> f32 {
    let (s, ink) = (kit.s(), kit.ink);
    let rows = [
        (Outline::Parts, "Parts", "The lyrics, cover, progress bar, dialogs and where messages may not go"),
        (Outline::Clicks, "Click areas", "Everything that reacts to the mouse"),
        (Outline::Lines, "Lyric lines", "The space each visible line takes"),
    ];
    let row = 62.0 * s;
    let pane = Rect::new(at.x, at.y, at.w, row * rows.len() as f32);
    kit.pane(pane);
    for (i, (which, name, about)) in rows.into_iter().enumerate() {
        let r = Rect::new(pane.x, pane.y + row * i as f32, pane.w, row);
        let on = feed.outlines[which as usize];
        let x = r.x + 18.0 * s;
        kit.pen.panel(Rect::new(x, r.y + row / 2.0 - 8.0 * s, 16.0 * s, 16.0 * s), &Panel {
            border: 2.0 * s,
            stroke: outline::COLORS[which as usize],
            ..Panel::flat([0.0; 4], 3.0 * s)
        });
        kit.pen.label_mid(name, x + 32.0 * s, r.y + 22.0 * s, 14.0, 600, ink.t(0.94));
        kit.pen.fitted_mid(about, x + 32.0 * s, r.y + 42.0 * s, r.w - 140.0 * s, 12.5, 500, ink.t(0.55));
        let sw = Rect::new(r.right() - 62.0 * s, r.y + row / 2.0 - 13.0 * s, 44.0 * s, 26.0 * s);
        switch(kit.ui, kit.pen, sw, on, motion::key("lab-outline", i), ink, 1.0);
        kit.hit(r, Press::Outline(which, !on));
    }
    pane.bottom()
}

fn report_page(kit: &mut Kit, feed: &Feed, at: Rect) -> f32 {
    let (s, ink) = (kit.s(), kit.ink);
    kit.buttons(at.x, at.y, vec![("Copy the report", Icon::COPY, Press::CopyReport, true)]);
    let lines: Vec<&str> = feed.report.lines().collect();
    let row = 19.0 * s;
    let pane = Rect::new(at.x, at.y + 44.0 * s, at.w, lines.len() as f32 * row + 28.0 * s);
    kit.pen.panel(pane, &ink.well(14.0 * s, s));
    for (i, line) in lines.iter().enumerate() {
        let inside = line.starts_with(' ');
        let x = pane.x + if inside { 30.0 } else { 16.0 } * s;
        let cy = pane.y + 14.0 * s + (i as f32 + 0.5) * row;
        kit.pen.fitted_mid(line.trim_start(), x, cy, pane.right() - x - 14.0 * s, 12.5, if inside { 500 } else { 600 }, ink.t(if inside { 0.75 } else { 0.95 }));
    }
    pane.bottom()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speed_sliders_reach_normal_speed() {
        assert_eq!(slide_value(Slide::Pace, 0.0), 0.1);
        assert_eq!(slide_value(Slide::Pace, 1.0), 2.0);
        for value in [0.1, 0.25, 1.0, 2.0] {
            assert!((slide_value(Slide::Speed, slide_fraction(value) as f64) - value).abs() < 0.011, "{value}");
        }
        assert_eq!(slide_value(Slide::Scrub, 0.37), 0.37);
    }
}
