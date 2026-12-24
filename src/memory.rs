// How much memory the computer still has. Loading ahead stops before the other programs would suffer.

/// Free memory in bytes, with what the system can give back at once (file cache). None: unknown.
#[cfg(target_os = "linux")]
pub fn free() -> Option<u64> {
    in_meminfo(&std::fs::read_to_string("/proc/meminfo").ok()?, "MemAvailable:")
}

/// A line of /proc/meminfo ("MemAvailable:   12345 kB") in bytes.
#[cfg(any(target_os = "linux", test))]
fn in_meminfo(text: &str, name: &str) -> Option<u64> {
    let line = text.lines().find_map(|line| line.strip_prefix(name))?;
    Some(line.split_whitespace().next()?.parse::<u64>().ok()? * 1024)
}

#[cfg(windows)]
pub fn free() -> Option<u64> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: a structure of the right size that the call fills.
    unsafe {
        let mut status: MEMORYSTATUSEX = std::mem::zeroed();
        status.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        // What can still be reserved counts too: with a small page file it ends before the memory does.
        (GlobalMemoryStatusEx(&mut status) != 0).then_some(status.ullAvailPhys.min(status.ullAvailPageFile))
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
pub fn free() -> Option<u64> {
    None
}

/// Blocks of 1 MB and more go back to the system as soon as they are freed. Without this glibc raises the limit to
/// the size of the largest picture freed so far and keeps the memory of the next ones.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
pub fn give_back_large_blocks() {
    extern "C" {
        fn mallopt(what: std::ffi::c_int, value: std::ffi::c_int) -> std::ffi::c_int;
    }
    const M_MMAP_THRESHOLD: std::ffi::c_int = -3;
    // SAFETY: a setting of the C library, made before there are other threads.
    unsafe { mallopt(M_MMAP_THRESHOLD, 1024 * 1024) };
}

/// (The other systems do so by themselves.)
#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
pub fn give_back_large_blocks() {}

/// Always left to the other programs.
pub const RESERVE: u64 = 1024 * 1024 * 1024;

/// How many bytes the cache may hold: the size from the settings, or less when the memory runs short. `used`: what
/// it holds now.
pub fn cache_limit(setting: u64, used: u64, free: Option<u64>) -> u64 {
    match free {
        Some(free) => setting.min((used + free).saturating_sub(RESERVE)),
        None => setting,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: u64 = 1024 * 1024 * 1024;

    #[test]
    fn less_when_memory_runs_short() {
        assert_eq!(cache_limit(GB, 0, None), GB);
        assert_eq!(cache_limit(GB, 0, Some(8 * GB)), GB);
        // 1 GB is left for the others: what is free above that may be used.
        assert_eq!(cache_limit(4 * GB, GB, Some(2 * GB)), 2 * GB);
        assert_eq!(cache_limit(4 * GB, GB, Some(GB / 2)), GB / 2);
        assert_eq!(cache_limit(4 * GB, 0, Some(GB / 2)), 0);
    }

    #[test]
    fn meminfo() {
        let text = "MemTotal:       16225284 kB\nMemFree:  5 kB\nMemAvailable:    9726000 kB\n";
        assert_eq!(in_meminfo(text, "MemAvailable:"), Some(9_726_000 * 1024));
        assert_eq!(in_meminfo("", "MemAvailable:"), None);
    }
}
