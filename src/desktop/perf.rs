use std::collections::VecDeque;
use std::time::{Duration, Instant};

use super::pacing::Pace;
use super::paint::{Color, Pen, Rect};

const HISTORY: usize = 150;
const WINDOW: Duration = Duration::from_secs(1);
const GRAPH_BUDGETS: f32 = 3.0;
const SAMPLE_EVERY: Duration = Duration::from_millis(500);
const CPU_HISTORY: usize = 60;
const WIDTH: f32 = 300.0;
const PAD: f32 = 12.0;
const GRAPH_H: f32 = 44.0;
const CPU_H: f32 = 26.0;

const GREEN: Color = [0.42, 0.93, 0.55, 1.0];
const YELLOW: Color = [1.0, 0.82, 0.3, 1.0];
const RED: Color = [1.0, 0.4, 0.4, 1.0];
const CYAN: Color = [0.4, 0.85, 1.0, 1.0];
const MAGENTA: Color = [0.95, 0.5, 1.0, 1.0];
const ORANGE: Color = [1.0, 0.62, 0.3, 1.0];
const DIM: Color = [0.72, 0.74, 0.8, 1.0];
const FAINT: Color = [1.0, 1.0, 1.0, 0.12];

struct Sample {
    at: Instant,
    gap: f32,
    build: f32,
    render: f32,
}

pub struct Stats {
    pub quads: usize,
    pub size: (u32, u32),
    pub scale: f32,
    pub pace: Pace,
    pub wanted: u32,
    pub resting: bool,
    pub refresh: f64,
}

impl Stats {
    fn target(&self) -> f32 {
        self.pace.fps(self.refresh) as f32
    }

    fn pacing(&self) -> String {
        pacing(self.pace, self.refresh, self.wanted, self.resting)
    }
}

pub fn pacing(pace: Pace, refresh: f64, wanted: u32, resting: bool) -> String {
    let hz = (1.0 / refresh).round();
    if pace != Pace::Screen {
        let why = if resting { "unfocused" } else { "limit" };
        format!("{:.0} fps {why} · {hz} Hz screen", pace.fps(refresh))
    } else if wanted as f64 > hz + 0.5 && !resting {
        format!("{hz} Hz screen, can't go faster here")
    } else {
        format!("vsync · {hz} Hz screen")
    }
}

#[derive(Default)]
struct System {
    process: f32,
    total: f32,
    rss_mb: f32,
    threads: u32,
}

pub struct Perf {
    frames: VecDeque<Sample>,
    cpu: VecDeque<f32>,
    system: System,
    last_sample: Option<Instant>,
    last_proc: Option<(u64, Instant)>,
    last_total: Option<(u64, u64)>,
    ticks: f32,
}

impl Default for Perf {
    fn default() -> Self {
        Self {
            frames: VecDeque::with_capacity(HISTORY),
            cpu: VecDeque::with_capacity(CPU_HISTORY),
            system: System::default(),
            last_sample: None,
            last_proc: None,
            last_total: None,
            ticks: ticks_per_second(),
        }
    }
}

impl Perf {
    pub fn record(&mut self, at: Instant, gap: Duration, build: Duration, render: Duration) {
        while self.frames.len() >= HISTORY && self.frames.front().is_some_and(|f| at.saturating_duration_since(f.at) > WINDOW) {
            self.frames.pop_front();
        }
        self.frames.push_back(Sample {
            at,
            gap: gap.as_secs_f32() * 1000.0,
            build: build.as_secs_f32() * 1000.0,
            render: render.as_secs_f32() * 1000.0,
        });
    }

    pub fn due(&self, now: Instant) -> bool {
        self.last_sample.is_none_or(|t| now.saturating_duration_since(t) >= SAMPLE_EVERY)
    }

    pub fn sample(&mut self, now: Instant) {
        if !self.due(now) {
            return;
        }
        self.last_sample = Some(now);
        if let Some((ticks, threads)) = read_self_stat() {
            if let Some((prev, at)) = self.last_proc {
                let secs = now.saturating_duration_since(at).as_secs_f32().max(0.001);
                self.system.process = (ticks.saturating_sub(prev) as f32 / self.ticks) / secs * 100.0;
            }
            self.last_proc = Some((ticks, now));
            self.system.threads = threads;
        }
        if let Some((busy, all)) = read_total_stat() {
            if let Some((pb, pa)) = self.last_total {
                let d = all.saturating_sub(pa).max(1) as f32;
                self.system.total = busy.saturating_sub(pb) as f32 / d * 100.0;
            }
            self.last_total = Some((busy, all));
        }
        if let Some(rss) = read_rss_mb() {
            self.system.rss_mb = rss;
        }
        if self.cpu.len() == CPU_HISTORY {
            self.cpu.pop_front();
        }
        self.cpu.push_back(self.system.process);
    }

    pub fn draw(&self, pen: &mut Pen, w: f32, right: bool, top: f32, gpu: &str, stats: &Stats) {
        let s = pen.scale;
        let width = WIDTH * s;
        let pad = PAD * s;
        let x = if right { w - width - 16.0 * s } else { 16.0 * s };
        let r = Rect::new(x, top, width, 241.0 * s);
        pen.chunk();
        pen.fill(r, [0.0, 0.0, 0.0, 0.82], 8.0 * s);

        let recent: Vec<&Sample> = match self.frames.back().map(|f| f.at) {
            Some(t) => self.frames.iter().filter(|f| t.saturating_duration_since(f.at) <= WINDOW).collect(),
            None => Vec::new(),
        };
        let fps = recent.len().saturating_sub(1) as f32;
        let gaps: Vec<f32> = recent.iter().skip(1).map(|f| f.gap).collect();
        let avg = if gaps.is_empty() { 0.0 } else { gaps.iter().sum::<f32>() / gaps.len() as f32 };
        let worst = gaps.iter().copied().fold(0.0, f32::max);
        let n = recent.len().max(1) as f32;
        let build = recent.iter().map(|f| f.build).sum::<f32>() / n;
        let render = recent.iter().map(|f| f.render).sum::<f32>() / n;
        let target = stats.target();
        let fps_color = if fps >= target * 0.92 || recent.len() < 2 {
            GREEN
        } else if fps >= target * 0.5 {
            YELLOW
        } else {
            RED
        };

        let left = r.x + pad;
        let col = left + 120.0 * s;
        let right_edge = r.right() - pad;
        let mut y = r.y + pad + 10.0 * s;
        pen.label_mid("FPS", left, y, 11.0, 700, DIM);
        pen.figures(&format!("{fps:.0}"), left + 34.0 * s, y, 18.0, 700, fps_color, false);
        pen.figures(&format!("{avg:.1} ms avg · {worst:.1} max"), right_edge, y, 11.0, 600, DIM, true);
        y += 16.0 * s;

        let graph = Rect::new(left, y, width - pad * 2.0, GRAPH_H * s);
        pen.fill(graph, [1.0, 1.0, 1.0, 0.04], 3.0 * s);
        let budget = 1000.0 / target.max(1.0);
        let scale_ms = budget * GRAPH_BUDGETS;
        pen.fill(Rect::new(graph.x, graph.bottom() - graph.h * (budget / scale_ms).min(1.0), graph.w, s.max(1.0)), FAINT, 0.0);
        let bar_w = graph.w / HISTORY as f32;
        let skip = HISTORY.saturating_sub(self.frames.len());
        let older = self.frames.len().saturating_sub(HISTORY);
        for (i, f) in self.frames.iter().skip(older).enumerate() {
            let k = (f.gap / scale_ms).clamp(0.02, 1.0);
            let c = if f.gap <= budget * 1.08 {
                GREEN
            } else if f.gap <= budget * 2.04 {
                YELLOW
            } else {
                RED
            };
            let bx = graph.x + (skip + i) as f32 * bar_w;
            pen.fill(Rect::new(bx, graph.bottom() - graph.h * k, (bar_w - 0.5 * s).max(0.5), graph.h * k), [c[0], c[1], c[2], 0.85], 0.0);
        }
        y = graph.bottom() + 12.0 * s;

        pen.label_mid("build", left, y, 11.0, 600, DIM);
        pen.figures(&format!("{build:.2} ms"), left + 44.0 * s, y, 11.0, 700, CYAN, false);
        pen.label_mid("render", col, y, 11.0, 600, DIM);
        pen.figures(&format!("{render:.2} ms"), col + 48.0 * s, y, 11.0, 700, MAGENTA, false);
        y += 18.0 * s;

        let sys = &self.system;
        pen.label_mid("CPU", left, y, 11.0, 600, DIM);
        pen.figures(&format!("{:.1}%", sys.process), left + 44.0 * s, y, 11.0, 700, ORANGE, false);
        pen.label_mid("system", col, y, 11.0, 600, DIM);
        pen.figures(&format!("{:.0}%", sys.total), col + 48.0 * s, y, 11.0, 700, YELLOW, false);
        y += 10.0 * s;
        let cpu = Rect::new(left, y, width - pad * 2.0, CPU_H * s);
        pen.fill(cpu, [1.0, 1.0, 1.0, 0.04], 3.0 * s);
        let peak = self.cpu.iter().copied().fold(100.0, f32::max);
        let cw = cpu.w / CPU_HISTORY as f32;
        let cskip = CPU_HISTORY - self.cpu.len();
        for (i, v) in self.cpu.iter().enumerate() {
            let k = (v / peak).clamp(0.03, 1.0);
            let bx = cpu.x + (cskip + i) as f32 * cw;
            pen.fill(Rect::new(bx, cpu.bottom() - cpu.h * k, (cw - s).max(0.5), cpu.h * k), [ORANGE[0], ORANGE[1], ORANGE[2], 0.8], 0.0);
        }
        y = cpu.bottom() + 12.0 * s;

        pen.label_mid("RAM", left, y, 11.0, 600, DIM);
        pen.figures(&format!("{:.0} MB", sys.rss_mb), left + 44.0 * s, y, 11.0, 700, GREEN, false);
        pen.label_mid("threads", col, y, 11.0, 600, DIM);
        pen.figures(&format!("{}", sys.threads), col + 48.0 * s, y, 11.0, 700, CYAN, false);
        y += 17.0 * s;
        pen.label_mid("sync", left, y, 11.0, 600, DIM);
        let pacing = pen.fit(&stats.pacing(), 11.0, 700, right_edge - left - 44.0 * s);
        pen.label_mid(&pacing, left + 44.0 * s, y, 11.0, 700, CYAN);
        y += 17.0 * s;
        let info = format!("{}×{} @{:.2}x · {} quads", stats.size.0, stats.size.1, stats.scale, stats.quads);
        let info = pen.fit(&info, 11.0, 600, width - pad * 2.0);
        pen.label_mid(&info, left, y, 11.0, 600, DIM);
        y += 17.0 * s;
        let gpu = pen.fit(gpu, 11.0, 600, width - pad * 2.0);
        pen.label_mid(&gpu, left, y, 11.0, 600, MAGENTA);
        pen.chunk();
    }
}

#[derive(Default)]
pub struct Probe {
    perf: Perf,
    last: Option<(f64, Instant)>,
    pub own: f32,
    pub memory: f32,
    pub threads: u32,
}

impl Probe {
    pub fn take(&mut self, now: Instant) {
        self.perf.sample(now);
        self.memory = self.perf.system.rss_mb;
        self.threads = self.perf.system.threads;
        let Some(used) = thread_seconds() else { return };
        if let Some((before, at)) = self.last {
            let secs = now.saturating_duration_since(at).as_secs_f64().max(0.001);
            self.own = ((used - before) / secs * 100.0) as f32;
        }
        self.last = Some((used, now));
    }

    pub fn app(&self) -> f32 {
        (self.perf.system.process - self.own).max(0.0)
    }
}

#[cfg(windows)]
use crate::win::stats::thread_seconds;

#[cfg(not(windows))]
fn thread_seconds() -> Option<f64> {
    let mut time = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    let ok = unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut time) } == 0;
    ok.then_some(time.tv_sec as f64 + time.tv_nsec as f64 / 1e9)
}

#[cfg(windows)]
use crate::win::stats::{memory_mb as read_rss_mb, process as read_self_stat, system as read_total_stat};

#[cfg(windows)]
fn ticks_per_second() -> f32 {
    crate::win::stats::TICKS_PER_SECOND
}

#[cfg(not(windows))]
fn ticks_per_second() -> f32 {
    let ticks = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
    if ticks > 0 { ticks as f32 } else { 100.0 }
}

#[cfg(not(windows))]
pub fn read_self_stat() -> Option<(u64, u32)> {
    let raw = std::fs::read_to_string("/proc/self/stat").ok()?;
    let rest = raw.get(raw.rfind(')')? + 2..)?;
    let f: Vec<&str> = rest.split_whitespace().collect();
    let utime: u64 = f.get(11)?.parse().ok()?;
    let stime: u64 = f.get(12)?.parse().ok()?;
    let threads: u32 = f.get(17)?.parse().ok()?;
    Some((utime + stime, threads))
}

#[cfg(not(windows))]
pub fn read_total_stat() -> Option<(u64, u64)> {
    let raw = std::fs::read_to_string("/proc/stat").ok()?;
    let line = raw.lines().next()?;
    let v: Vec<u64> = line.split_whitespace().skip(1).filter_map(|n| n.parse().ok()).collect();
    let all: u64 = v.iter().sum();
    let idle = v.get(3).copied().unwrap_or(0) + v.get(4).copied().unwrap_or(0);
    Some((all.saturating_sub(idle), all))
}

#[cfg(not(windows))]
pub fn read_rss_mb() -> Option<f32> {
    let raw = std::fs::read_to_string("/proc/self/statm").ok()?;
    let pages: u64 = raw.split_whitespace().nth(1)?.parse().ok()?;
    let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    let page = if page > 0 { page as u64 } else { 4096 };
    Some((pages * page) as f32 / 1_048_576.0)
}
