use std::rc::Rc;
use std::time::{Duration, Instant};

use crate::app::App;
use crate::app::sandbox::Sandbox;
use crate::config::Config;
use crate::dev::songs::Song;
use crate::ui::keys::Action;

pub type Job = Box<dyn FnOnce(&mut Stage)>;
pub type Later = Box<dyn FnOnce(&mut Stage) + Send>;
type Work = futures::future::BoxFuture<'static, Later>;

pub enum Order {
    Intro { hold: Duration, tour: bool },
    Size(f64, f64),
    Fullscreen(bool),
    Menu,
    Spawn(&'static [&'static str]),
    StopSpawned,
    Work(Work),
}

#[derive(Default)]
pub struct Script {
    jobs: Vec<(Instant, Job)>,
}

impl Script {
    pub fn clear(&mut self) {
        self.jobs.clear();
    }

    pub fn due(&self) -> Option<Instant> {
        self.jobs.iter().map(|j| j.0).min()
    }

    pub fn take(&mut self, now: Instant) -> Vec<Job> {
        let (mut ready, waiting): (Vec<_>, Vec<_>) = std::mem::take(&mut self.jobs).into_iter().partition(|j| j.0 <= now);
        self.jobs = waiting;
        ready.sort_by_key(|j| j.0);
        ready.into_iter().map(|j| j.1).collect()
    }
}

pub struct Stage<'a> {
    pub app: &'a mut App,
    pub orders: &'a mut Vec<Order>,
    pub script: &'a mut Script,
    pub now: Instant,
}

impl Stage<'_> {
    pub fn order(&mut self, order: Order) {
        self.orders.push(order);
    }

    pub fn after(&mut self, ms: u64, job: impl FnOnce(&mut Stage) + 'static) {
        self.script.jobs.push((self.now + Duration::from_millis(ms), Box::new(job)));
    }

    pub fn repeat(&mut self, ms: u64, times: usize, job: impl Fn(&mut Stage, usize) + 'static) {
        let job = Rc::new(job);
        for i in 0..times {
            let job = job.clone();
            self.after(ms * i as u64, move |s| job(s, i));
        }
    }

    pub fn work(&mut self, work: impl Future<Output = Later> + Send + 'static) {
        self.orders.push(Order::Work(Box::pin(work)));
    }

    pub fn sandbox(&mut self, change: impl FnOnce(&mut Sandbox)) {
        if let Some(s) = self.app.sandbox.as_mut() {
            change(s);
        }
    }

    pub fn play(&mut self, song: Song) {
        self.app.sim_play(song);
    }

    pub fn tune(&mut self, change: impl FnOnce(&mut Config)) {
        self.app.tune(change);
    }

    pub fn act(&mut self, action: Action) {
        self.app.on_action(action);
    }

    pub fn line_start(&self, index: usize) -> f64 {
        self.app.prepared().and_then(|(p, _)| p.lyrics.lines.get(index).map(|l| l.start)).unwrap_or(0.0)
    }

    pub fn line_count(&self) -> usize {
        self.app.prepared().map_or(0, |(p, _)| p.lyrics.lines.len())
    }

    pub fn seek_line(&mut self, index: usize) {
        let at = self.line_start(index);
        self.app.seek_lyric(at + 0.06);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jobs_run_in_order_once_they_are_due() {
        let now = Instant::now();
        let mut script = Script::default();
        for ms in [30, 10, 90] {
            script.jobs.push((now + Duration::from_millis(ms), Box::new(|_| {})));
        }
        assert_eq!(script.due(), Some(now + Duration::from_millis(10)));
        assert!(script.take(now).is_empty());
        assert_eq!(script.take(now + Duration::from_millis(50)).len(), 2);
        assert_eq!(script.due(), Some(now + Duration::from_millis(90)));
        script.clear();
        assert!(script.due().is_none());
    }
}
