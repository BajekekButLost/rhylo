use std::collections::VecDeque;

pub const STAGES: [&str; 5] = ["Prepare", "Layout", "Wait for screen", "Draw", "Present"];
const KEPT: usize = 2400;
const SLOW: f32 = 1.5;
const SLOW_KEPT: usize = 50;
const WINDOW: f32 = 1.0;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Sample {
    pub at: f32,
    pub gap: f32,
    pub stages: [f32; STAGES.len()],
    pub expected: bool,
    pub budget: f32,
}

impl Sample {
    pub fn slow(&self) -> bool {
        self.expected && self.gap > self.budget * SLOW
    }

    pub fn busiest(&self) -> usize {
        (0..STAGES.len()).fold(0, |best, i| if self.stages[i] > self.stages[best] { i } else { best })
    }

    pub fn work(&self) -> f32 {
        self.stages.iter().sum()
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Summary {
    pub fps: f32,
    pub average: f32,
    pub low: f32,
    pub worst: f32,
    pub stages: [(f32, f32); STAGES.len()],
}

#[derive(Default)]
pub struct Meter {
    pub frames: VecDeque<Sample>,
    pub slow: VecDeque<Sample>,
    pub counted: usize,
    pub slow_count: usize,
    pub held: bool,
}

impl Meter {
    pub fn add(&mut self, frames: &[Sample]) {
        if self.held {
            return;
        }
        for f in frames {
            if self.frames.len() == KEPT {
                self.frames.pop_front();
            }
            self.frames.push_back(*f);
            if !f.expected {
                continue;
            }
            self.counted += 1;
            if f.slow() {
                self.slow_count += 1;
                self.slow.push_front(*f);
                self.slow.truncate(SLOW_KEPT);
            }
        }
    }

    pub fn reset(&mut self) {
        *self = Self { held: self.held, ..Self::default() };
    }

    pub fn summary(&self) -> Summary {
        let Some(end) = self.frames.back().map(|f| f.at) else { return Summary::default() };
        let recent: Vec<&Sample> = self.frames.iter().filter(|f| end - f.at <= WINDOW).collect();
        let count = recent.len() as f32;
        let mut gaps: Vec<f32> = self.frames.iter().filter(|f| f.expected).map(|f| f.gap).collect();
        gaps.sort_by(|a, b| b.total_cmp(a));
        let slowest = (gaps.len() / 100).max(1).min(gaps.len());
        let low: f32 = gaps[..slowest].iter().sum::<f32>() / slowest.max(1) as f32;
        let steady: Vec<f32> = recent.iter().filter(|f| f.expected).map(|f| f.gap).collect();
        let stages = std::array::from_fn(|i| {
            let all = recent.iter().map(|f| f.stages[i]);
            (all.clone().sum::<f32>() / count, all.fold(0.0, f32::max))
        });
        Summary {
            fps: count - 1.0,
            average: steady.iter().sum::<f32>() / steady.len().max(1) as f32,
            low: if low > 0.0 { 1000.0 / low } else { 0.0 },
            worst: steady.iter().copied().fold(0.0, f32::max),
            stages,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(at: f32, gap: f32, expected: bool) -> Sample {
        Sample {
            at,
            gap,
            stages: [0.1, 1.0, 0.0, 0.5, 0.0],
            expected,
            budget: 10.0,
        }
    }

    #[test]
    fn a_resting_app_has_no_slow_frames() {
        let mut m = Meter::default();
        m.add(&[frame(0.0, 250.0, false), frame(0.25, 250.0, false)]);
        assert_eq!((m.counted, m.slow_count), (0, 0));
        m.add(&[frame(0.3, 10.0, true), frame(0.34, 40.0, true)]);
        assert_eq!((m.counted, m.slow_count, m.slow.len()), (2, 1, 1));
        assert_eq!(m.slow[0].busiest(), 1);
    }

    #[test]
    fn the_summary_covers_the_last_second_and_the_slowest_percent() {
        let mut m = Meter::default();
        assert_eq!(m.summary(), Summary::default());
        let frames: Vec<Sample> = (0..400).map(|i| frame(i as f32 * 0.01, if i == 10 { 50.0 } else { 10.0 }, true)).collect();
        m.add(&frames);
        let s = m.summary();
        assert!((s.fps - 100.0).abs() <= 1.0 && (s.average - 10.0).abs() < 0.01 && s.worst == 10.0);
        assert!((s.low - 1000.0 / 20.0).abs() < 0.5, "{}", s.low);
        assert!((s.stages[1].0 - 1.0).abs() < 0.01);
    }

    #[test]
    fn holding_keeps_the_graph_still() {
        let mut m = Meter { held: true, ..Default::default() };
        m.add(&[frame(0.0, 10.0, true)]);
        assert!(m.frames.is_empty());
    }
}
