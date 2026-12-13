//! Live transfer status for desktop front-ends (HF Drive tray app).
//!
//! When `HF_MOUNT_STATUS_FILE` is set, a background task writes a small JSON
//! document to that path once per second:
//!
//! ```json
//! {"pending_files":3,"pending_bytes":1048576,"uploading_files":2,
//!  "upload_session_bytes":900000,"upload_session_done":450000,
//!  "upload_transfer_total":123456,"download_total":7890,
//!  "uploaded_files_total":10,"uploaded_bytes_total":5000000,
//!  "committed_files_total":10,"errors_total":0,"last_error":"",
//!  "quota_bytes":100000000000,"free_bytes":99000000000,"updated_unix":1765530000}
//! ```
//!
//! - pending_*: files written locally but not committed to the bucket yet
//!   (exact, from the inode table).
//! - upload_session_*: progress of the upload running right now.
//! - upload_transfer_total / download_total: cumulative network bytes since
//!   start; a front-end derives live speeds from their deltas.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::virtual_fs::VirtualFs;

pub static UPLOADING_FILES: AtomicU64 = AtomicU64::new(0);
pub static UPLOAD_SESSION_BYTES: AtomicU64 = AtomicU64::new(0);
pub static UPLOAD_SESSION_DONE: AtomicU64 = AtomicU64::new(0);
pub static UPLOAD_TRANSFER_TOTAL: AtomicU64 = AtomicU64::new(0);
pub static DOWNLOAD_TOTAL: AtomicU64 = AtomicU64::new(0);
pub static UPLOADED_FILES_TOTAL: AtomicU64 = AtomicU64::new(0);
pub static UPLOADED_BYTES_TOTAL: AtomicU64 = AtomicU64::new(0);
pub static COMMITTED_FILES_TOTAL: AtomicU64 = AtomicU64::new(0);
pub static ERRORS_TOTAL: AtomicU64 = AtomicU64::new(0);

static LAST_ERROR: Mutex<String> = Mutex::new(String::new());

const DEFAULT_VOLUME_BYTES: u64 = 1024 * 1024 * 1024 * 1024;
pub static QUOTA_BYTES: AtomicU64 = AtomicU64::new(DEFAULT_VOLUME_BYTES);
pub static FREE_BYTES: AtomicU64 = AtomicU64::new(DEFAULT_VOLUME_BYTES);

/// Publishes the volume size shown by Explorer (both backends) and the status file.
pub fn set_volume_size(total: u64, free: u64) {
    let free = free.min(total);
    QUOTA_BYTES.store(total, Ordering::Relaxed);
    FREE_BYTES.store(free, Ordering::Relaxed);
    #[cfg(feature = "nfs")]
    nfsserve::fs_stats::set(total, free);
}

/// `(total, free)` in bytes.
pub fn volume_size() -> (u64, u64) {
    (QUOTA_BYTES.load(Ordering::Relaxed), FREE_BYTES.load(Ordering::Relaxed))
}

pub fn record_error(msg: &str) {
    ERRORS_TOTAL.fetch_add(1, Ordering::Relaxed);
    if let Ok(mut e) = LAST_ERROR.lock() {
        *e = msg.chars().take(300).collect();
    }
}

pub fn add_download(bytes: u64) {
    DOWNLOAD_TOTAL.fetch_add(bytes, Ordering::Relaxed);
}

/// Called when an upload session starts / ends.
pub fn upload_started(files: usize, bytes: u64) {
    UPLOADING_FILES.store(files as u64, Ordering::Relaxed);
    UPLOAD_SESSION_BYTES.store(bytes, Ordering::Relaxed);
    UPLOAD_SESSION_DONE.store(0, Ordering::Relaxed);
}

pub fn upload_finished() {
    UPLOADING_FILES.store(0, Ordering::Relaxed);
    UPLOAD_SESSION_BYTES.store(0, Ordering::Relaxed);
    UPLOAD_SESSION_DONE.store(0, Ordering::Relaxed);
}

/// Tracks the per-session transfer counter and folds its growth into the
/// cumulative `UPLOAD_TRANSFER_TOTAL`.
#[derive(Default)]
pub struct TransferSampler {
    last: u64,
}

impl TransferSampler {
    pub fn sample(&mut self, session_total: u64, session_done: u64, transfer_done: u64) {
        if session_total > 0 {
            UPLOAD_SESSION_BYTES.store(session_total, Ordering::Relaxed);
        }
        UPLOAD_SESSION_DONE.store(session_done, Ordering::Relaxed);
        if transfer_done > self.last {
            UPLOAD_TRANSFER_TOTAL.fetch_add(transfer_done - self.last, Ordering::Relaxed);
            self.last = transfer_done;
        }
    }
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

/// Starts the writer task if `HF_MOUNT_STATUS_FILE` is set.
pub fn spawn(runtime: &tokio::runtime::Handle, vfs: Arc<VirtualFs>) {
    let Some(path) = std::env::var_os("HF_MOUNT_STATUS_FILE").map(PathBuf::from) else {
        return;
    };
    runtime.spawn(async move {
        let tmp = path.with_extension("tmp");
        loop {
            let (pending_files, pending_bytes) = vfs.dirty_summary();
            let (quota, free) = volume_size();
            let last_error = LAST_ERROR.lock().map(|e| e.clone()).unwrap_or_default();
            let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            let body = format!(
                "{{\"pending_files\":{},\"pending_bytes\":{},\"uploading_files\":{},\
                 \"upload_session_bytes\":{},\"upload_session_done\":{},\
                 \"upload_transfer_total\":{},\"download_total\":{},\
                 \"uploaded_files_total\":{},\"uploaded_bytes_total\":{},\
                 \"committed_files_total\":{},\"errors_total\":{},\"last_error\":\"{}\",\
                 \"quota_bytes\":{},\"free_bytes\":{},\"updated_unix\":{}}}",
                pending_files,
                pending_bytes,
                UPLOADING_FILES.load(Ordering::Relaxed),
                UPLOAD_SESSION_BYTES.load(Ordering::Relaxed),
                UPLOAD_SESSION_DONE.load(Ordering::Relaxed),
                UPLOAD_TRANSFER_TOTAL.load(Ordering::Relaxed),
                DOWNLOAD_TOTAL.load(Ordering::Relaxed),
                UPLOADED_FILES_TOTAL.load(Ordering::Relaxed),
                UPLOADED_BYTES_TOTAL.load(Ordering::Relaxed),
                COMMITTED_FILES_TOTAL.load(Ordering::Relaxed),
                ERRORS_TOTAL.load(Ordering::Relaxed),
                json_escape(&last_error),
                quota,
                free,
                now
            );
            if std::fs::write(&tmp, body.as_bytes()).is_ok() {
                let _ = std::fs::rename(&tmp, &path);
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    });
}
