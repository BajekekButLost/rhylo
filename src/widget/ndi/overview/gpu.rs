use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char, c_int, c_uint, c_ulonglong, c_void};
use std::path::{Path, PathBuf};
use std::ptr;
use std::time::Instant;

const SUCCESS: c_int = 0;
const NOT_FOUND: c_int = 6;
const INSUFFICIENT_SIZE: c_int = 7;

type Device = *mut c_void;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Rates {
    gpu: c_uint,
    memory: c_uint,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct ProcessSample {
    pid: c_uint,
    time: c_ulonglong,
    graphics: c_uint,
    memory: c_uint,
    encoder: c_uint,
    decoder: c_uint,
}

struct Nvml {
    shutdown: unsafe extern "C" fn() -> c_int,
    rates: unsafe extern "C" fn(Device, *mut Rates) -> c_int,
    processes: unsafe extern "C" fn(Device, *mut ProcessSample, *mut c_uint, c_ulonglong) -> c_int,
    device: Device,
    seen: c_ulonglong,
}

unsafe fn symbol<T: Copy>(lib: *mut c_void, name: &CStr) -> Option<T> {
    let f = unsafe { libc::dlsym(lib, name.as_ptr()) };
    (!f.is_null()).then(|| unsafe { std::mem::transmute_copy::<*mut c_void, T>(&f) })
}

impl Nvml {
    fn open(pci: &str) -> Option<Self> {
        let id = CString::new(pci).ok()?;
        unsafe {
            let lib = libc::dlopen(c"libnvidia-ml.so.1".as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL);
            if lib.is_null() {
                return None;
            }
            let init: unsafe extern "C" fn() -> c_int = symbol(lib, c"nvmlInit_v2")?;
            let find: unsafe extern "C" fn(*const c_char, *mut Device) -> c_int = symbol(lib, c"nvmlDeviceGetHandleByPciBusId_v2")?;
            let shutdown = symbol(lib, c"nvmlShutdown")?;
            let rates = symbol(lib, c"nvmlDeviceGetUtilizationRates")?;
            let processes = symbol(lib, c"nvmlDeviceGetProcessUtilization")?;
            if init() != SUCCESS {
                return None;
            }
            let mut nvml = Self { shutdown, rates, processes, device: ptr::null_mut(), seen: 0 };
            (find(id.as_ptr(), &mut nvml.device) == SUCCESS).then_some(nvml)
        }
    }

    fn everyone(&self) -> Option<f32> {
        let mut rates = Rates::default();
        (unsafe { (self.rates)(self.device, &mut rates) } == SUCCESS).then_some(rates.gpu as f32)
    }

    fn own(&mut self) -> Option<f32> {
        let mut count = 0;
        match unsafe { (self.processes)(self.device, ptr::null_mut(), &mut count, self.seen) } {
            SUCCESS | INSUFFICIENT_SIZE => {}
            NOT_FOUND => return Some(0.0),
            _ => return None,
        }
        if count == 0 {
            return Some(0.0);
        }
        let mut samples = vec![ProcessSample::default(); count as usize];
        match unsafe { (self.processes)(self.device, samples.as_mut_ptr(), &mut count, self.seen) } {
            SUCCESS => {}
            NOT_FOUND => return Some(0.0),
            _ => return None,
        }
        samples.truncate(count as usize);
        self.seen = samples.iter().map(|s| s.time).fold(self.seen, c_ulonglong::max);
        let pid = std::process::id();
        Some(samples.iter().filter(|s| s.pid == pid).max_by_key(|s| s.time).map_or(0.0, |s| s.graphics as f32))
    }
}

impl Drop for Nvml {
    fn drop(&mut self) {
        unsafe { (self.shutdown)() };
    }
}

struct Drm {
    pci: String,
    busy: PathBuf,
    before: Option<(Instant, HashMap<String, u64>)>,
}

fn engines(raw: &str, pci: &str) -> Option<(String, HashMap<String, u64>)> {
    let field = |name: &str| raw.lines().find_map(|l| l.strip_prefix(name)?.strip_prefix(':')).map(str::trim);
    if field("drm-pdev") != Some(pci) {
        return None;
    }
    let client = field("drm-client-id")?.to_string();
    let times = raw
        .lines()
        .filter_map(|l| {
            let (name, value) = l.strip_prefix("drm-engine-")?.split_once(':')?;
            let nanos = value.trim().strip_suffix("ns")?.trim().parse().ok()?;
            Some((name.to_string(), nanos))
        })
        .collect::<HashMap<_, _>>();
    let hides_unused = field("drm-driver") == Some("amdgpu");
    (hides_unused || !times.is_empty()).then_some((client, times))
}

fn busiest(before: &HashMap<String, u64>, after: &HashMap<String, u64>, nanos: f64) -> f32 {
    let most = after.iter().map(|(name, t)| t.saturating_sub(before.get(name).copied().unwrap_or(0))).max().unwrap_or(0);
    (most as f64 / nanos.max(1.0) * 100.0).clamp(0.0, 100.0) as f32
}

impl Drm {
    fn totals(&self) -> Option<HashMap<String, u64>> {
        let mut clients: HashMap<String, HashMap<String, u64>> = HashMap::new();
        for entry in std::fs::read_dir("/proc/self/fd").ok()?.flatten() {
            if !std::fs::read_link(entry.path()).is_ok_and(|p| p.starts_with("/dev/dri")) {
                continue;
            }
            let info = Path::new("/proc/self/fdinfo").join(entry.file_name());
            if let Some((client, times)) = std::fs::read_to_string(info).ok().and_then(|raw| engines(&raw, &self.pci)) {
                clients.insert(client, times);
            }
        }
        if clients.is_empty() {
            return None;
        }
        let mut totals = HashMap::new();
        for (name, nanos) in clients.into_values().flatten() {
            *totals.entry(name).or_default() += nanos;
        }
        Some(totals)
    }

    fn own(&mut self, now: Instant) -> Option<f32> {
        let after = self.totals()?;
        let share = self.before.as_ref().map(|(at, before)| busiest(before, &after, now.saturating_duration_since(*at).as_nanos() as f64));
        self.before = Some((now, after));
        share
    }

    fn everyone(&self) -> Option<f32> {
        std::fs::read_to_string(&self.busy).ok()?.trim().parse().ok()
    }
}

enum Source {
    Nvidia(Nvml),
    Kernel(Drm),
    Unknown,
}

pub struct Meter(Source);

impl Meter {
    pub fn new(pci: &str) -> Self {
        let pci = pci.to_lowercase();
        let dir = Path::new("/sys/bus/pci/devices").join(&pci);
        if pci.is_empty() || !dir.is_dir() {
            return Self(Source::Unknown);
        }
        let vendor = std::fs::read_to_string(dir.join("vendor")).unwrap_or_default();
        if vendor.trim() == "0x10de"
            && let Some(nvml) = Nvml::open(&pci)
        {
            return Self(Source::Nvidia(nvml));
        }
        Self(Source::Kernel(Drm {
            pci,
            busy: dir.join("gpu_busy_percent"),
            before: None,
        }))
    }

    pub fn sample(&mut self, now: Instant) -> (Option<f32>, Option<f32>) {
        let (own, everyone) = match &mut self.0 {
            Source::Nvidia(nvml) => (nvml.own(), nvml.everyone()),
            Source::Kernel(drm) => (drm.own(now), drm.everyone()),
            Source::Unknown => (None, None),
        };
        (own, everyone.map(|all| all.max(own.unwrap_or(0.0))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INFO: &str = "pos:\t0\ndrm-driver:\tamdgpu\ndrm-client-id:\t42\ndrm-pdev:\t0000:07:00.0\ndrm-engine-gfx:\t1500000 ns\ndrm-engine-compute:\t200 ns\ndrm-memory-vram:\t10 KiB\n";

    #[test]
    fn reads_engine_times_of_the_right_card() {
        let (client, times) = engines(INFO, "0000:07:00.0").unwrap();
        assert_eq!(client, "42");
        assert_eq!(times.len(), 2);
        assert_eq!(times["gfx"], 1_500_000);
        assert!(engines(INFO, "0000:01:00.0").is_none());
        assert!(engines("pos:\t0\n", "0000:07:00.0").is_none());
        let unused = "drm-driver:\tamdgpu\ndrm-client-id:\t7\ndrm-pdev:\t0000:07:00.0\n";
        assert!(engines(unused, "0000:07:00.0").unwrap().1.is_empty());
        assert!(engines(&unused.replace("amdgpu", "nouveau"), "0000:07:00.0").is_none());
    }

    #[test]
    fn the_busiest_engine_counts() {
        let map = |list: &[(&str, u64)]| list.iter().map(|(n, t)| (n.to_string(), *t)).collect::<HashMap<_, _>>();
        let before = map(&[("gfx", 100), ("compute", 100)]);
        let after = map(&[("gfx", 350), ("compute", 150)]);
        assert_eq!(busiest(&before, &after, 1000.0), 25.0);
        assert_eq!(busiest(&map(&[]), &after, 1000.0), 35.0);
        assert_eq!(busiest(&map(&[]), &map(&[]), 1000.0), 0.0);
        assert_eq!(busiest(&after, &before, 1000.0), 0.0);
    }
}
