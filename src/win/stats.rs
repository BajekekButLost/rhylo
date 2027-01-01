use windows::Win32::Foundation::{CloseHandle, FILETIME};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1};
use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next};
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::Threading::{GetCurrentProcess, GetCurrentProcessId, GetCurrentThread, GetProcessTimes, GetSystemTimes, GetThreadTimes};

pub const TICKS_PER_SECOND: f32 = 10_000_000.0;

fn ticks(t: FILETIME) -> u64 {
    (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64
}

pub fn process() -> Option<(u64, u32)> {
    let (mut created, mut exited, mut kernel, mut user) = Default::default();
    unsafe { GetProcessTimes(GetCurrentProcess(), &mut created, &mut exited, &mut kernel, &mut user) }.ok()?;
    Some((ticks(kernel) + ticks(user), threads().unwrap_or(0)))
}

pub fn thread_seconds() -> Option<f64> {
    let (mut created, mut exited, mut kernel, mut user) = Default::default();
    unsafe { GetThreadTimes(GetCurrentThread(), &mut created, &mut exited, &mut kernel, &mut user) }.ok()?;
    Some((ticks(kernel) + ticks(user)) as f64 / TICKS_PER_SECOND as f64)
}

pub fn system() -> Option<(u64, u64)> {
    let (mut idle, mut kernel, mut user) = Default::default();
    unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.ok()?;
    let all = ticks(kernel) + ticks(user);
    Some((all.saturating_sub(ticks(idle)), all))
}

pub fn memory_mb() -> Option<f32> {
    let mut counters = PROCESS_MEMORY_COUNTERS::default();
    let size = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, size) }.ok()?;
    Some(counters.WorkingSetSize as f32 / 1_048_576.0)
}

fn threads() -> Option<u32> {
    unsafe {
        let own = GetCurrentProcessId();
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0).ok()?;
        let mut entry = THREADENTRY32 {
            dwSize: std::mem::size_of::<THREADENTRY32>() as u32,
            ..Default::default()
        };
        let mut count = 0;
        let mut more = Thread32First(snapshot, &mut entry).is_ok();
        while more {
            count += u32::from(entry.th32OwnerProcessID == own);
            more = Thread32Next(snapshot, &mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
        Some(count)
    }
}

pub fn display_gpus() -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    let Ok(factory) = (unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }) else { return out };
    let mut index = 0;
    while let Ok(adapter) = unsafe { factory.EnumAdapters1(index) } {
        index += 1;
        if unsafe { adapter.EnumOutputs(0) }.is_err() {
            continue;
        }
        if let Ok(desc) = unsafe { adapter.GetDesc1() }
            && !out.contains(&(desc.VendorId, desc.DeviceId))
        {
            out.push((desc.VendorId, desc.DeviceId));
        }
    }
    out
}
