//! Shared app state: accounts, live drive status and background operations.
//! Refreshed once a second; every window observes it.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use gpui_kit::{AnyWindowHandle, Context};

use crate::accounts::{self, Account, Accounts};
use crate::status::{self, Live, Speed};
use crate::{ops, server};

/// What a drive is doing right now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DriveState {
    Disabled,
    Starting,
    UpToDate,
    Uploading,
    Error,
}

impl DriveState {
    pub fn text(self) -> &'static str {
        match self {
            DriveState::Disabled => "Paused",
            DriveState::Starting => "Starting",
            DriveState::UpToDate => "Up to date",
            DriveState::Uploading => "Syncing",
            DriveState::Error => "Problem",
        }
    }
}

/// Short-lived message at the bottom of the window.
#[derive(Clone, Debug)]
pub struct Toast {
    pub text: String,
    pub error: bool,
    pub at: Instant,
}

pub struct Model {
    pub accounts: Vec<Account>,
    pub live: HashMap<String, Live>,
    pub speeds: HashMap<String, Speed>,
    pub log_tails: HashMap<String, String>,
    pub server_running: bool,
    pub winfsp: bool,
    pub autostart: bool,
    /// Operation in progress (shown with a spinner), e.g. "Installing WinFsp".
    pub busy: Option<String>,
    pub toast: Option<Toast>,
    pub main_window: Option<AnyWindowHandle>,
    pub popup_window: Option<AnyWindowHandle>,
    /// When the popup last closed by losing focus (a click on the tray icon
    /// does that too, and must not reopen it straight away).
    pub popup_closed_at: Option<Instant>,
    /// Set by other windows (tray, popup) to ask the main window for a page.
    pub requested_page: Option<super::Page>,
    tick: u64,
}

impl Model {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let mut model = Model {
            accounts: Vec::new(),
            live: HashMap::new(),
            speeds: HashMap::new(),
            log_tails: HashMap::new(),
            server_running: false,
            winfsp: false,
            autostart: false,
            busy: None,
            toast: None,
            main_window: None,
            popup_window: None,
            popup_closed_at: None,
            requested_page: None,
            tick: 0,
        };
        model.refresh();
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(1000)).await;
            let alive = this
                .update(cx, |m, cx| {
                    m.refresh();
                    cx.notify();
                })
                .is_ok();
            if !alive {
                break;
            }
        })
        .detach();
        model
    }

    /// Re-reads accounts, live status files and driver state.
    pub fn refresh(&mut self) {
        self.tick += 1;
        self.accounts = Accounts::load().accounts;
        let mut live = HashMap::new();
        for acc in &self.accounts {
            if let Some(l) = status::read(&acc.status_file()) {
                self.speeds.entry(acc.id.clone()).or_default().update(&l);
                live.insert(acc.id.clone(), l);
            } else if let Some(s) = self.speeds.get_mut(&acc.id) {
                s.reset();
            }
        }
        self.live = live;
        self.speeds.retain(|id, _| self.accounts.iter().any(|a| &a.id == id));
        if self.tick % 2 == 1 {
            for acc in &self.accounts {
                self.log_tails.insert(acc.id.clone(), tail(&acc.log_file(), 6000));
            }
            self.server_running = server::is_running();
            self.winfsp = ops::winfsp_installed();
            self.autostart = ops::autostart_enabled();
        }
        if self.toast.as_ref().is_some_and(|t| t.at.elapsed() > Duration::from_secs(6)) {
            self.toast = None;
        }
    }

    pub fn state(&self, acc: &Account) -> DriveState {
        if !acc.enabled {
            return DriveState::Disabled;
        }
        match self.live.get(&acc.id) {
            None => DriveState::Starting,
            // Files waiting, nothing uploading, and an error: uploads are stuck.
            Some(l) if l.pending_files > 0 && l.uploading_files == 0 && !l.last_error.is_empty() => DriveState::Error,
            Some(l) if l.busy() => DriveState::Uploading,
            Some(_) => DriveState::UpToDate,
        }
    }

    pub fn account(&self, id: &str) -> Option<&Account> {
        self.accounts.iter().find(|a| a.id == id)
    }

    /// One-line summary for the tray tooltip and popup header.
    pub fn summary(&self) -> String {
        if self.accounts.is_empty() {
            return "No drives yet".into();
        }
        let syncing: u64 = self
            .live
            .values()
            .map(|l| l.pending_files.max(l.uploading_files))
            .sum();
        let running = self.accounts.iter().filter(|a| self.live.contains_key(&a.id)).count();
        if syncing > 0 {
            format!("Syncing {syncing} file{}", if syncing == 1 { "" } else { "s" })
        } else if running == 0 {
            "Drives are starting".into()
        } else {
            format!("{running} drive{} up to date", if running == 1 { "" } else { "s" })
        }
    }

    pub fn total_speed(&self) -> (f64, f64) {
        self.speeds.values().fold((0.0, 0.0), |(u, d), s| (u + s.up_bps, d + s.down_bps))
    }

    pub fn notify_ok(&mut self, text: impl Into<String>) {
        self.toast = Some(Toast { text: text.into(), error: false, at: Instant::now() });
    }

    pub fn notify_err(&mut self, text: impl Into<String>) {
        self.toast = Some(Toast { text: text.into(), error: true, at: Instant::now() });
    }

    /// Runs a blocking operation off the UI thread, with a busy label and a
    /// toast for the result.
    pub fn run_op(
        &mut self,
        label: &str,
        done: &str,
        cx: &mut Context<Self>,
        op: impl FnOnce() -> Result<(), String> + Send + 'static,
    ) {
        self.busy = Some(label.to_string());
        cx.notify();
        let done = done.to_string();
        let task = cx.background_executor().spawn(async move { op() });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |m, cx| {
                m.busy = None;
                match result {
                    Ok(()) => {
                        if !done.is_empty() {
                            m.notify_ok(done)
                        }
                    }
                    Err(e) => m.notify_err(e),
                }
                m.refresh();
                cx.notify();
            });
        })
        .detach();
    }
}

/// Last `max` bytes of a text file (whole lines).
pub fn tail(path: &std::path::Path, max: u64) -> String {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut f) = std::fs::File::open(path) else { return String::new() };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let start = len.saturating_sub(max);
    let _ = f.seek(SeekFrom::Start(start));
    let mut buf = Vec::new();
    let _ = f.read_to_end(&mut buf);
    let text = String::from_utf8_lossy(&buf).to_string();
    let text = if start > 0 { text.split_once('\n').map(|(_, r)| r.to_string()).unwrap_or(text) } else { text };
    // Mount logs carry ANSI colour codes from tracing; strip them.
    strip_ansi(&text)
}

fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            if chars.peek() == Some(&'[') {
                chars.next();
                for n in chars.by_ref() {
                    if n.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

pub fn used_text(live: Option<&Live>) -> String {
    match live {
        Some(l) if l.quota_bytes > 0 => {
            format!("{} of {}", status::human(l.used_bytes()), status::human(l.quota_bytes))
        }
        _ => "—".into(),
    }
}

/// 0.0 ..= 1.0 storage used.
pub fn used_fraction(live: Option<&Live>) -> f32 {
    match live {
        Some(l) if l.quota_bytes > 0 => (l.used_bytes() as f64 / l.quota_bytes as f64).clamp(0.0, 1.0) as f32,
        _ => 0.0,
    }
}

pub fn data_dir() -> std::path::PathBuf {
    accounts::data_dir()
}
