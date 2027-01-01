use std::time::Instant;

use super::System;
use super::gpu::Meter;
use crate::desktop::perf::{read_rss_mb, read_self_stat, read_total_stat};

pub struct Usage {
    gpu: Meter,
    ticks: Option<(u64, u64, u64)>,
}

fn share(part: u64, whole: u64) -> f32 {
    (part as f32 / whole.max(1) as f32 * 100.0).clamp(0.0, 100.0)
}

fn memory(raw: &str) -> Option<(u64, u64)> {
    let field = |name: &str| {
        let line = raw.lines().find(|l| l.split(':').next() == Some(name))?;
        line.split_whitespace().nth(1)?.parse::<u64>().ok()
    };
    let total = field("MemTotal")?;
    Some((total.saturating_sub(field("MemAvailable")?) * 1024, total * 1024))
}

impl Usage {
    pub fn new(pci: &str) -> Self {
        let mut usage = Self { gpu: Meter::new(pci), ticks: None };
        usage.sample(Instant::now());
        usage
    }

    pub fn sample(&mut self, now: Instant) -> System {
        let mut system = System::default();
        let ticks = read_self_stat().zip(read_total_stat()).map(|((own, _), (busy, all))| (own, busy, all));
        if let (Some((own, busy, all)), Some((own_before, busy_before, all_before))) = (ticks, self.ticks)
            && all > all_before
        {
            let whole = all - all_before;
            system.cpu = Some(share(own.saturating_sub(own_before), whole));
            system.cpu_all = Some(share(busy.saturating_sub(busy_before), whole));
        }
        self.ticks = ticks;
        system.memory = read_rss_mb().map(|mb| (mb as f64 * 1_048_576.0) as u64);
        system.memory_all = std::fs::read_to_string("/proc/meminfo").ok().as_deref().and_then(memory);
        (system.gpu, system.gpu_all) = self.gpu.sample(now);
        system
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn used_memory_leaves_out_what_is_available() {
        let raw = "MemTotal:       32000000 kB\nMemFree:         1000000 kB\nMemAvailable:   20000000 kB\n";
        assert_eq!(memory(raw), Some((12_000_000 * 1024, 32_000_000 * 1024)));
        assert_eq!(memory("MemTotal: 5 kB\n"), None);
    }

    #[test]
    fn shares_stay_between_nothing_and_everything() {
        assert_eq!(share(25, 100), 25.0);
        assert_eq!(share(5, 0), 100.0);
        assert_eq!(share(0, 0), 0.0);
    }
}
