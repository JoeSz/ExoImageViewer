// How much memory the computer still has. Loading ahead stops before the other programs would suffer.

pub use exoimage_core::memory::{free, give_back_large_blocks, RESERVE};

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
}
