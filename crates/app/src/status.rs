//! Reads the live status JSON written by each mount (hf-mount live_status.rs
//! and tg-engine store.rs use the same format) and derives speeds.

use std::time::{Instant, SystemTime, UNIX_EPOCH};

use std::path::Path;

pub fn human(bytes: u64) -> String {
    let b = bytes as f64;
    if b >= 1e12 {
        format!("{:.2} TB", b / 1e12)
    } else if b >= 1e9 {
        format!("{:.2} GB", b / 1e9)
    } else if b >= 1e6 {
        format!("{:.1} MB", b / 1e6)
    } else if b >= 1e3 {
        format!("{:.0} KB", b / 1e3)
    } else {
        format!("{bytes} B")
    }
}

#[derive(Clone, Debug, Default)]
pub struct Live {
    pub pending_files: u64,
    pub pending_bytes: u64,
    pub uploading_files: u64,
    pub upload_session_bytes: u64,
    pub upload_session_done: u64,
    pub upload_transfer_total: u64,
    pub download_total: u64,
    pub uploaded_files_total: u64,
    pub uploaded_bytes_total: u64,
    pub committed_files_total: u64,
    pub errors_total: u64,
    pub last_error: String,
    pub quota_bytes: u64,
    pub free_bytes: u64,
    pub updated_unix: u64,
}

impl Live {
    /// True when there is anything not uploaded yet.
    pub fn busy(&self) -> bool {
        self.pending_files > 0 || self.uploading_files > 0
    }

    /// Upload progress of the running session in percent, if known.
    pub fn percent(&self) -> Option<u64> {
        if self.uploading_files > 0 && self.upload_session_bytes > 0 {
            Some((self.upload_session_done.min(self.upload_session_bytes) * 100) / self.upload_session_bytes)
        } else {
            None
        }
    }

    pub fn used_bytes(&self) -> u64 {
        self.quota_bytes.saturating_sub(self.free_bytes)
    }
}

fn number(json: &str, key: &str) -> u64 {
    let pat = format!("\"{key}\":");
    let Some(i) = json.find(&pat) else { return 0 };
    json[i + pat.len()..]
        .trim_start()
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect::<String>()
        .parse()
        .unwrap_or(0)
}

fn string(json: &str, key: &str) -> String {
    let pat = format!("\"{key}\":\"");
    let Some(i) = json.find(&pat) else { return String::new() };
    let mut out = String::new();
    let mut escaped = false;
    for c in json[i + pat.len()..].chars() {
        if escaped {
            out.push(c);
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == '"' {
            break;
        } else {
            out.push(c);
        }
    }
    out
}

/// Reads the status file. None if missing, unreadable or older than 15 s
/// (mount stopped).
pub fn read(path: &Path) -> Option<Live> {
    let text = std::fs::read_to_string(path).ok()?;
    if !text.trim_start().starts_with('{') {
        return None;
    }
    let live = Live {
        pending_files: number(&text, "pending_files"),
        pending_bytes: number(&text, "pending_bytes"),
        uploading_files: number(&text, "uploading_files"),
        upload_session_bytes: number(&text, "upload_session_bytes"),
        upload_session_done: number(&text, "upload_session_done"),
        upload_transfer_total: number(&text, "upload_transfer_total"),
        download_total: number(&text, "download_total"),
        uploaded_files_total: number(&text, "uploaded_files_total"),
        uploaded_bytes_total: number(&text, "uploaded_bytes_total"),
        committed_files_total: number(&text, "committed_files_total"),
        errors_total: number(&text, "errors_total"),
        last_error: string(&text, "last_error"),
        quota_bytes: number(&text, "quota_bytes"),
        free_bytes: number(&text, "free_bytes"),
        updated_unix: number(&text, "updated_unix"),
    };
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    if now.saturating_sub(live.updated_unix) > 15 {
        return None;
    }
    Some(live)
}

/// Live upload/download speed from consecutive samples (smoothed).
#[derive(Default)]
pub struct Speed {
    last: Option<(Instant, u64, u64)>,
    pub up_bps: f64,
    pub down_bps: f64,
}

impl Speed {
    pub fn update(&mut self, live: &Live) {
        let now = Instant::now();
        if let Some((t, up, down)) = self.last {
            let dt = now.duration_since(t).as_secs_f64();
            if dt > 0.2 {
                let up_rate = live.upload_transfer_total.saturating_sub(up) as f64 / dt;
                let down_rate = live.download_total.saturating_sub(down) as f64 / dt;
                // Counters restart with the server: a drop just resets the baseline.
                self.up_bps = 0.5 * self.up_bps + 0.5 * up_rate;
                self.down_bps = 0.5 * self.down_bps + 0.5 * down_rate;
                if self.up_bps < 1.0 {
                    self.up_bps = 0.0;
                }
                if self.down_bps < 1.0 {
                    self.down_bps = 0.0;
                }
            }
        }
        self.last = Some((now, live.upload_transfer_total, live.download_total));
    }

    pub fn reset(&mut self) {
        *self = Speed::default();
    }
}

pub fn rate(bps: f64) -> String {
    format!("{}/s", human(bps as u64))
}
