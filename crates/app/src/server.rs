//! Supervisor (`multidrive server`, single instance): keeps one mount process
//! per enabled account running, restarts crashed ones with back-off, stops
//! disabled ones, and shuts everything down cleanly on request.

use std::collections::HashMap;
use std::fs;
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use crate::accounts::{data_dir, log_dir, Accounts};
use crate::sys;
#[cfg(windows)]
use crate::sys::CREATE_NO_WINDOW;

pub const SERVER_MUTEX: &str = "Local\\MultiDriveServer";

pub fn stop_flag() -> PathBuf {
    data_dir().join("stop-server.flag")
}

pub fn log(msg: &str) {
    let _ = fs::create_dir_all(log_dir());
    let line = format!("{}  {}\r\n", sys::local_timestamp(), msg);
    use std::io::Write;
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(log_dir().join("server.log")) {
        let _ = f.write_all(line.as_bytes());
    }
}

pub fn is_running() -> bool {
    sys::mutex_exists(SERVER_MUTEX)
}

struct Slot {
    child: Option<Child>,
    started: Instant,
    quick_failures: u32,
    next_start: Instant,
    stopping_since: Option<Instant>,
    /// Settings the running mount was started with; a change restarts it.
    fingerprint: String,
}

fn spawn_mount(id: &str) -> Result<Child, String> {
    let accounts = Accounts::load();
    let acc = accounts.get(id).ok_or("account vanished")?;
    fs::create_dir_all(acc.dir()).map_err(|e| e.to_string())?;
    let _ = fs::remove_file(acc.stop_file());
    let log = fs::File::create(acc.log_file()).map_err(|e| e.to_string())?;
    let log_err = log.try_clone().map_err(|e| e.to_string())?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut cmd = Command::new(exe);
    cmd.args(["mount", id]).stdin(Stdio::null()).stdout(log).stderr(log_err);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd.spawn()
        .map_err(|e| e.to_string())
}

pub fn run() -> i32 {
    if !sys::single_instance(SERVER_MUTEX) {
        return 0;
    }
    let _ = fs::remove_file(stop_flag());
    log("Supervisor started.");
    let mut slots: HashMap<String, Slot> = HashMap::new();

    loop {
        let stopping_all = stop_flag().exists();
        let accounts = Accounts::load();

        // Desired state per account.
        for acc in &accounts.accounts {
            let want = acc.enabled && !stopping_all;
            let slot = slots.entry(acc.id.clone()).or_insert(Slot {
                child: None,
                started: Instant::now(),
                quick_failures: 0,
                next_start: Instant::now(),
                stopping_since: None,
                fingerprint: String::new(),
            });
            let fingerprint = serde_json::to_string(acc).unwrap_or_default();

            // Reap exited children.
            if let Some(child) = slot.child.as_mut() {
                if let Ok(Some(status)) = child.try_wait() {
                    let code = status.code().unwrap_or(-1);
                    slot.child = None;
                    if slot.stopping_since.take().is_some() || !want {
                        log(&format!("[{}] stopped (exit code {code}).", acc.id));
                    } else {
                        slot.quick_failures = if slot.started.elapsed() < Duration::from_secs(60) {
                            slot.quick_failures + 1
                        } else {
                            0
                        };
                        let delay = Duration::from_secs((5 * u64::from(slot.quick_failures)).clamp(5, 120));
                        slot.next_start = Instant::now() + delay;
                        log(&format!("[{}] exited with code {code}; restarting in {} s.", acc.id, delay.as_secs()));
                    }
                }
            }

            if want && slot.child.is_none() && Instant::now() >= slot.next_start {
                match spawn_mount(&acc.id) {
                    Ok(child) => {
                        log(&format!("[{}] started {} on {}.", acc.id, acc.target(), acc.drive()));
                        slot.child = Some(child);
                        slot.started = Instant::now();
                        slot.fingerprint = fingerprint.clone();
                    }
                    Err(e) => {
                        log(&format!("[{}] cannot start: {e}", acc.id));
                        slot.next_start = Instant::now() + Duration::from_secs(30);
                    }
                }
            }

            // Edited settings (letter, name, cache, read-only): restart the mount.
            if want && slot.child.is_some() && slot.stopping_since.is_none() && slot.fingerprint != fingerprint {
                log(&format!("[{}] settings changed; restarting.", acc.id));
                let _ = fs::write(acc.stop_file(), b"stop");
                slot.stopping_since = Some(Instant::now());
            }
            if want && slot.stopping_since.is_some_and(|t| t.elapsed() > Duration::from_secs(180)) {
                if let Some(c) = slot.child.as_mut() {
                    let _ = c.kill();
                }
            }

            if !want && slot.child.is_some() {
                match slot.stopping_since {
                    None => {
                        let _ = fs::write(acc.stop_file(), b"stop");
                        slot.stopping_since = Some(Instant::now());
                    }
                    // Pending uploads get time to finish; then the process is ended.
                    Some(t) if t.elapsed() > Duration::from_secs(180) => {
                        if let Some(c) = slot.child.as_mut() {
                            let _ = c.kill();
                        }
                    }
                    _ => {}
                }
            }
        }

        // Accounts removed from the list: stop their mounts.
        let known: Vec<String> = accounts.accounts.iter().map(|a| a.id.clone()).collect();
        for (id, slot) in slots.iter_mut() {
            if known.contains(id) {
                continue;
            }
            if let Some(child) = slot.child.as_mut() {
                if let Ok(Some(_)) = child.try_wait() {
                    slot.child = None;
                } else if slot.stopping_since.is_none() {
                    let stop = data_dir().join("accounts").join(id).join("stop-mount.flag");
                    let _ = fs::write(stop, b"stop");
                    slot.stopping_since = Some(Instant::now());
                } else if slot.stopping_since.is_some_and(|t| t.elapsed() > Duration::from_secs(180)) {
                    let _ = child.kill();
                }
            }
        }
        slots.retain(|id, s| known.contains(id) || s.child.is_some());

        if stopping_all && slots.values().all(|s| s.child.is_none()) {
            break;
        }
        std::thread::sleep(Duration::from_millis(1000));
    }
    let _ = fs::remove_file(stop_flag());
    log("Supervisor exited.");
    0
}

/// Starts the supervisor in the background if it is not running.
pub fn ensure_started() -> Result<(), String> {
    if is_running() {
        return Ok(());
    }
    let _ = fs::remove_file(stop_flag());
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    sys::spawn_detached(&exe, &["server"]).map_err(|e| e.to_string())
}

/// Asks everything to stop and waits (pending uploads finish first).
pub fn stop_all(timeout: Duration) -> bool {
    if !is_running() {
        return true;
    }
    let _ = fs::create_dir_all(data_dir());
    let _ = fs::write(stop_flag(), b"stop");
    sys::wait_until(timeout, || !is_running())
}
