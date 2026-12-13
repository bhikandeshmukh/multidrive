//! Process-wide filesystem size reported by FSSTAT (what `df` and
//! Windows Explorer show for the mount). The embedding application can
//! update these at any time; the defaults keep the previous behaviour (1 TiB).

use std::sync::atomic::{AtomicU64, Ordering};

const DEFAULT_BYTES: u64 = 1024 * 1024 * 1024 * 1024;

static TOTAL_BYTES: AtomicU64 = AtomicU64::new(DEFAULT_BYTES);
static FREE_BYTES: AtomicU64 = AtomicU64::new(DEFAULT_BYTES);

/// Sets the reported total and free size in bytes. `free` is clamped to `total`.
pub fn set(total: u64, free: u64) {
    TOTAL_BYTES.store(total, Ordering::Relaxed);
    FREE_BYTES.store(free.min(total), Ordering::Relaxed);
}

/// Returns `(total, free)` in bytes.
pub fn get() -> (u64, u64) {
    (TOTAL_BYTES.load(Ordering::Relaxed), FREE_BYTES.load(Ordering::Relaxed))
}
