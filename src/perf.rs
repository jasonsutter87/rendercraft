//! Cross-platform system & render resource monitor (CPU %, GPU %, and Memory) with a 60-second rolling history.
//! Uses native OS APIs directly (Linux `/proc` + `/sys`, Windows Win32, macOS Mach) with zero extra crate dependencies.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Number of 1-second samples kept for the Task Manager-style rolling graphs.
pub const HISTORY: usize = 60;

pub struct Monitor {
    pub cpu: VecDeque<f32>,
    pub gpu: VecDeque<f32>,
    pub mem: VecDeque<f32>,
    pub cpu_pct: f32,
    pub gpu_pct: f32,
    pub mem_pct: f32,
    pub mem_used_gb: f32,
    pub mem_total_gb: f32,
    pub app_mb: f32,
    last: Instant,
    prev_cpu: Option<(u64, u64)>,
    prev_render_ns: u64,
}

impl Default for Monitor {
    fn default() -> Monitor {
        Monitor {
            cpu: VecDeque::from(vec![0.0; HISTORY]),
            gpu: VecDeque::from(vec![0.0; HISTORY]),
            mem: VecDeque::from(vec![0.0; HISTORY]),
            cpu_pct: 0.0,
            gpu_pct: 0.0,
            mem_pct: 0.0,
            mem_used_gb: 0.0,
            mem_total_gb: 0.0,
            app_mb: 0.0,
            last: Instant::now() - Duration::from_secs(2),
            prev_cpu: cpu_times(),
            prev_render_ns: crate::trace::render_busy_ns(),
        }
    }
}

fn push(buf: &mut VecDeque<f32>, val: f32) {
    if buf.len() >= HISTORY {
        buf.pop_front();
    }
    buf.push_back(val.clamp(0.0, 100.0));
}

impl Monitor {
    /// Samples CPU, GPU, and memory at most once per second. Returns true when a new sample was recorded.
    pub fn tick(&mut self) -> bool {
        let now = Instant::now();
        let dt = now.duration_since(self.last);
        if dt < Duration::from_secs(1) {
            return false;
        }
        self.last = now;

        if let Some((total, idle)) = cpu_times() {
            if let Some((pt, pi)) = self.prev_cpu {
                let d_total = total.saturating_sub(pt);
                let d_idle = idle.saturating_sub(pi);
                if d_total > 0 {
                    self.cpu_pct = ((1.0 - d_idle as f64 / d_total as f64) * 100.0).clamp(0.0, 100.0) as f32;
                }
            }
            self.prev_cpu = Some((total, idle));
        }

        let render_ns = crate::trace::render_busy_ns();
        let d_render = render_ns.saturating_sub(self.prev_render_ns);
        self.prev_render_ns = render_ns;
        let rc_gpu = ((d_render as f64 / dt.as_nanos().max(1) as f64) * 100.0).clamp(0.0, 100.0) as f32;
        self.gpu_pct = os_gpu_percent().map_or(rc_gpu, |os| os.max(rc_gpu));

        if let Some((used_gb, total_gb, app_mb)) = mem_stats() {
            self.mem_used_gb = used_gb;
            self.mem_total_gb = total_gb;
            self.app_mb = app_mb;
            self.mem_pct = if total_gb > 0.0 { (used_gb / total_gb * 100.0).clamp(0.0, 100.0) } else { 0.0 };
        }

        push(&mut self.cpu, self.cpu_pct);
        push(&mut self.gpu, self.gpu_pct);
        push(&mut self.mem, self.mem_pct);
        true
    }
}

#[cfg(target_os = "linux")]
fn cpu_times() -> Option<(u64, u64)> {
    let text = std::fs::read_to_string("/proc/stat").ok()?;
    let line = text.lines().next()?;
    let nums: Vec<u64> = line.split_whitespace().skip(1).filter_map(|s| s.parse().ok()).collect();
    if nums.len() < 4 {
        return None;
    }
    let total: u64 = nums.iter().sum();
    let idle = nums[3] + nums.get(4).copied().unwrap_or(0);
    Some((total, idle))
}

#[cfg(target_os = "linux")]
fn mem_stats() -> Option<(f32, f32, f32)> {
    let info = std::fs::read_to_string("/proc/meminfo").ok()?;
    let mut total_kb = 0u64;
    let mut avail_kb = 0u64;
    for line in info.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            total_kb = rest.split_whitespace().next().and_then(|s| s.parse().ok()).unwrap_or(0);
        } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
            avail_kb = rest.split_whitespace().next().and_then(|s| s.parse().ok()).unwrap_or(0);
        }
    }
    if total_kb == 0 {
        return None;
    }
    let used_gb = total_kb.saturating_sub(avail_kb) as f32 / (1024.0 * 1024.0);
    let total_gb = total_kb as f32 / (1024.0 * 1024.0);
    let rss_pages = std::fs::read_to_string("/proc/self/statm").ok().and_then(|s| s.split_whitespace().nth(1)?.parse::<u64>().ok()).unwrap_or(0);
    // SAFETY: sysconf(_SC_PAGESIZE) is a standard POSIX query with no pointer arguments.
    let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) }.max(4096) as f32;
    let app_mb = rss_pages as f32 * page / (1024.0 * 1024.0);
    Some((used_gb, total_gb, app_mb))
}

#[cfg(target_os = "linux")]
fn os_gpu_percent() -> Option<f32> {
    let mut best: Option<f32> = None;
    let entries = std::fs::read_dir("/sys/class/drm").ok()?;
    for e in entries.flatten() {
        let name = e.file_name();
        let s = name.to_string_lossy();
        if !s.starts_with("card") || s.contains('-') {
            continue;
        }
        if let Ok(val) = std::fs::read_to_string(e.path().join("device/gpu_busy_percent")) {
            if let Ok(pct) = val.trim().parse::<f32>() {
                best = Some(best.map_or(pct, |b| b.max(pct)));
            }
        }
    }
    best.map(|v| v.clamp(0.0, 100.0))
}

#[cfg(windows)]
fn cpu_times() -> Option<(u64, u64)> {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetSystemTimes(idle: *mut u64, kernel: *mut u64, user: *mut u64) -> i32;
    }
    let (mut idle, mut kernel, mut user) = (0u64, 0u64, 0u64);
    // SAFETY: writes to valid stack u64s (FILETIME is 64-bit little-endian).
    let ok = unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) };
    (ok != 0).then_some((kernel.saturating_add(user), idle))
}

#[cfg(windows)]
fn mem_stats() -> Option<(f32, f32, f32)> {
    #[repr(C)]
    struct MemoryStatusEx {
        len: u32,
        load: u32,
        total_phys: u64,
        avail_phys: u64,
        total_page: u64,
        avail_page: u64,
        total_virt: u64,
        avail_virt: u64,
        avail_ext: u64,
    }
    #[repr(C)]
    #[derive(Default)]
    struct ProcessMemoryCounters {
        cb: u32,
        page_fault_count: u32,
        peak_working_set: usize,
        working_set: usize,
        quota_peak_paged: usize,
        quota_paged: usize,
        quota_peak_non_paged: usize,
        quota_non_paged: usize,
        pagefile: usize,
        peak_pagefile: usize,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GlobalMemoryStatusEx(buf: *mut MemoryStatusEx) -> i32;
        fn GetCurrentProcess() -> isize;
        fn K32GetProcessMemoryInfo(process: isize, counters: *mut ProcessMemoryCounters, cb: u32) -> i32;
    }
    let mut ms = MemoryStatusEx { len: std::mem::size_of::<MemoryStatusEx>() as u32, load: 0, total_phys: 0, avail_phys: 0, total_page: 0, avail_page: 0, total_virt: 0, avail_virt: 0, avail_ext: 0 };
    // SAFETY: properly sized struct with `len` initialized.
    if unsafe { GlobalMemoryStatusEx(&mut ms) } == 0 || ms.total_phys == 0 {
        return None;
    }
    let total_gb = ms.total_phys as f32 / (1024.0 * 1024.0 * 1024.0);
    let used_gb = ms.total_phys.saturating_sub(ms.avail_phys) as f32 / (1024.0 * 1024.0 * 1024.0);
    let mut pmc = ProcessMemoryCounters { cb: std::mem::size_of::<ProcessMemoryCounters>() as u32, ..Default::default() };
    // SAFETY: current process handle and sized struct.
    let app_mb = if unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut pmc, pmc.cb) } != 0 { pmc.working_set as f32 / (1024.0 * 1024.0) } else { 0.0 };
    Some((used_gb, total_gb, app_mb))
}

#[cfg(windows)]
fn os_gpu_percent() -> Option<f32> {
    None
}

#[cfg(target_os = "macos")]
fn cpu_times() -> Option<(u64, u64)> {
    const HOST_CPU_LOAD_INFO: i32 = 3;
    const COUNT: u32 = 4;
    extern "C" {
        fn mach_host_self() -> u32;
        fn host_statistics(host: u32, flavor: i32, info: *mut u32, count: *mut u32) -> i32;
    }
    let mut ticks = [0u32; 4];
    let mut count = COUNT;
    // SAFETY: writes 4 u32s into `ticks`.
    let rc = unsafe { host_statistics(mach_host_self(), HOST_CPU_LOAD_INFO, ticks.as_mut_ptr(), &mut count) };
    if rc != 0 {
        return None;
    }
    let total: u64 = ticks.iter().map(|&t| u64::from(t)).sum();
    let idle = u64::from(ticks[2]);
    Some((total, idle))
}

#[cfg(target_os = "macos")]
fn mem_stats() -> Option<(f32, f32, f32)> {
    const HOST_VM_INFO64: i32 = 4;
    const VM_COUNT: u32 = 38;
    const MACH_TASK_BASIC_INFO: i32 = 20;
    const TASK_COUNT: u32 = 12;
    #[repr(C)]
    struct MachTaskBasicInfo {
        virtual_size: u64,
        resident_size: u64,
        resident_size_max: u64,
        user_time: [i32; 2],
        system_time: [i32; 2],
        policy: i32,
        suspend_count: i32,
    }
    extern "C" {
        fn mach_host_self() -> u32;
        fn mach_task_self() -> u32;
        fn host_statistics64(host: u32, flavor: i32, info: *mut u64, count: *mut u32) -> i32;
        fn task_info(task: u32, flavor: i32, info: *mut MachTaskBasicInfo, count: *mut u32) -> i32;
    }
    let mut total_bytes = 0u64;
    let mut len = std::mem::size_of::<u64>();
    let mut mib = [libc::CTL_HW, libc::HW_MEMSIZE];
    // SAFETY: standard sysctl query for hw.memsize.
    if unsafe { libc::sysctl(mib.as_mut_ptr(), 2, (&mut total_bytes as *mut u64).cast(), &mut len, std::ptr::null_mut(), 0) } != 0 || total_bytes == 0 {
        return None;
    }
    let mut vm = [0u64; 19];
    let mut count = VM_COUNT;
    // SAFETY: host_statistics64 writes up to VM_COUNT natural_t (38 * 4 = 152 bytes = 19 u64s).
    let rc = unsafe { host_statistics64(mach_host_self(), HOST_VM_INFO64, vm.as_mut_ptr(), &mut count) };
    // SAFETY: sysconf(_SC_PAGESIZE) is a standard POSIX query.
    let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) }.max(4096) as u64;
    // active (wire + active + compressed) approximate used memory cleanly
    let active_pages = if rc == 0 { (vm[0] >> 32) + (vm[1] >> 32) + (vm[2] >> 32) } else { 0 };
    let used_gb = if rc == 0 { (active_pages * page).min(total_bytes) as f32 / (1024.0 * 1024.0 * 1024.0) } else { 0.0 };
    let total_gb = total_bytes as f32 / (1024.0 * 1024.0 * 1024.0);
    let mut ti = std::mem::MaybeUninit::<MachTaskBasicInfo>::zeroed();
    let mut tc = TASK_COUNT;
    // SAFETY: task_info writes MachTaskBasicInfo for current task.
    let app_mb = if unsafe { task_info(mach_task_self(), MACH_TASK_BASIC_INFO, ti.as_mut_ptr(), &mut tc) } == 0 {
        unsafe { ti.assume_init() }.resident_size as f32 / (1024.0 * 1024.0)
    } else {
        0.0
    };
    Some((used_gb, total_gb, app_mb))
}

#[cfg(target_os = "macos")]
fn os_gpu_percent() -> Option<f32> {
    None
}

#[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
fn cpu_times() -> Option<(u64, u64)> {
    None
}

#[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
fn mem_stats() -> Option<(f32, f32, f32)> {
    None
}

#[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
fn os_gpu_percent() -> Option<f32> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monitor_tracks_60_samples_and_stays_in_range() {
        let mut m = Monitor::default();
        assert_eq!(m.cpu.len(), HISTORY);
        assert!(m.tick());
        assert!((0.0..=100.0).contains(&m.cpu_pct) && (0.0..=100.0).contains(&m.gpu_pct) && (0.0..=100.0).contains(&m.mem_pct));
        assert!(m.mem_total_gb > 0.0 && m.app_mb > 0.0);
        assert!(!m.tick(), "throttled to 1s");
    }
}
