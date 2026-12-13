//! MultiDrive: Hugging Face buckets and Telegram channels as Windows drives,
//! with any number of accounts (one drive letter each).
//!
//! Copyright (C) 2026 Bhikan Deshmukh. Licensed under GPL-3.0-or-later.
//!
//! Commands (the GUI arrives in a later phase; these work today):
//!   multidrive                         start everything (supervisor)
//!   multidrive add-hf                  add a Hugging Face account (asks for details)
//!   multidrive add-tg                  add a Telegram account (asks for details, logs in)
//!   multidrive list                    accounts and their state
//!   multidrive enable|disable <id>     mount / unmount one account
//!   multidrive remove <id>             unmount and remove an account (remote data untouched)
//!   multidrive start | stop            start / stop all drives
//!   multidrive migrate                 import HF Drive and TG Drive setups
//! Internal: server (supervisor), mount <id> (one account), admin <action> (elevated).

#![windows_subsystem = "windows"]

mod accounts;
mod engine;
mod gui;
mod migrate;
mod ops;
mod secrets;
mod server;
mod status;
#[cfg(windows)]
mod sys;
#[cfg(not(windows))]
#[path = "sys_stub.rs"]
mod sys;
mod ui;

use std::time::Duration;

use accounts::{Account, Accounts, Kind};
use ui::{fail, info, ok, step, warn};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first().map(|s| s.to_ascii_lowercase()).unwrap_or_default();
    let arg1 = args.get(1).cloned().unwrap_or_default();

    let code = match cmd.as_str() {
        // Background, no console.
        "server" => server::run(),
        "mount" => match engine::run(&arg1) {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("ERROR: {e}");
                1
            }
        },
        "admin" => admin(&arg1),
        // Installer / uninstaller: close the app and stop drives, no window.
        "shutdown" => shutdown(false),
        "uninstall" => shutdown(true),
        // Used by CI to prove the exe starts on a PC without WinFsp.
        "version" | "--version" => {
            println!("multidrive {}", env!("CARGO_PKG_VERSION"));
            0
        }

        // Desktop app (tray + windows).
        "" | "start" | "gui" | "open" => gui::run(true),
        "--tray" | "tray" => gui::run(false),

        // Command line.
        "start-cli" => console("MultiDrive", start),
        "stop" => console("MultiDrive", stop),
        "list" | "status" => console("MultiDrive", list),
        "add-hf" => console("MultiDrive - add Hugging Face account", add_hf),
        "add-tg" => console("MultiDrive - add Telegram account", add_tg),
        "enable" => console("MultiDrive", || set_enabled(&arg1, true)),
        "disable" => console("MultiDrive", || set_enabled(&arg1, false)),
        "remove" => console("MultiDrive", || remove(&arg1)),
        "migrate" => console("MultiDrive - import", migrate::run),
        _ => console("MultiDrive", || {
            println!("Usage: multidrive [open|--tray|start-cli|stop|list|add-hf|add-tg|enable <id>|disable <id>|remove <id>|migrate|version]");
            2
        }),
    };
    std::process::exit(code);
}

/// Closes the desktop app, stops all drives (pending uploads finish first)
/// and, for `uninstall`, removes the autostart entry. Never asks anything.
fn shutdown(uninstall: bool) -> i32 {
    let _ = std::fs::create_dir_all(accounts::data_dir());
    let _ = std::fs::write(gui::quit_flag(), b"quit");
    let stopped = ops::stop_all();
    sys::wait_until(Duration::from_secs(10), || !sys::mutex_exists(gui::GUI_MUTEX));
    let _ = std::fs::remove_file(gui::quit_flag());
    if uninstall {
        sys::remove_autostart("MultiDrive");
    }
    if stopped { 0 } else { 1 }
}

fn console(title: &str, f: impl FnOnce() -> i32) -> i32 {
    ui::init_console(title);
    let code = f();
    ui::pause();
    code
}

fn prompt(q: &str) -> String {
    use std::io::Write;
    print!("  {q}: ");
    let _ = std::io::stdout().flush();
    ui::read_line().trim().to_string()
}

/// One UAC prompt to install WinFsp, if it is missing.
pub fn ensure_winfsp() -> bool {
    if sys::winfsp_dir().is_some() {
        return true;
    }
    step("Installing WinFsp (file system driver, one UAC prompt)...");
    let exe = std::env::current_exe().unwrap_or_default();
    match sys::run_elevated(&exe, "admin install-winfsp") {
        Ok(0) => {
            ok("WinFsp installed.");
            true
        }
        Ok(code) => {
            fail(&format!("WinFsp install failed (code {code}). See logs\\winfsp-install.log"));
            false
        }
        Err(e) => {
            fail(&e);
            false
        }
    }
}

fn admin(action: &str) -> i32 {
    if !sys::is_admin() {
        return 10;
    }
    match action {
        "install-winfsp" => {
            let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf()));
            let Some(msi) = exe_dir.map(|d| d.join("winfsp.msi")).filter(|p| p.exists()) else { return 16 };
            let _ = std::fs::create_dir_all(accounts::log_dir());
            let log = accounts::log_dir().join("winfsp-install.log");
            let out = sys::run_hidden(
                &sys::system32("msiexec.exe"),
                &["/i", &msi.to_string_lossy(), "/qn", "/norestart", "/l*v", &log.to_string_lossy()],
            );
            match out.ok().and_then(|o| o.status.code()) {
                Some(0) | Some(3010) | Some(1641) if sys::winfsp_dir().is_some() => 0,
                Some(c) => c,
                None => 17,
            }
        }
        _ => 2,
    }
}

fn start() -> i32 {
    let accs = Accounts::load();
    if accs.accounts.is_empty() {
        warn("No accounts yet. Add one with: multidrive add-hf  or  multidrive add-tg");
        info("Coming from HF Drive / TG Drive? Run: multidrive migrate");
        return 1;
    }
    if !ensure_winfsp() {
        return 6;
    }
    if let Err(e) = ops::start_all() {
        fail(&format!("Cannot start: {e}"));
        return 2;
    }
    step("Mounting drives...");
    for acc in accs.accounts.iter().filter(|a| a.enabled) {
        let drive = acc.drive();
        if sys::wait_until(Duration::from_secs(90), || sys::drive_reachable(&drive)) {
            ok(&format!("{drive}  {}  ({} {})", acc.label, acc.kind_name(), acc.target()));
        } else {
            fail(&format!("{drive}  {} did not appear. See {}", acc.label, acc.log_file().display()));
        }
    }
    0
}

pub fn start_after_import() -> i32 {
    start()
}

fn stop() -> i32 {
    step("Stopping all drives (pending uploads finish first)...");
    if server::stop_all(Duration::from_secs(240)) {
        ok("Stopped.");
        0
    } else {
        warn("Some drives did not stop in time.");
        1
    }
}

fn list() -> i32 {
    let accs = Accounts::load();
    println!();
    ui::colored("MultiDrive accounts", ui::CYAN);
    println!();
    if accs.accounts.is_empty() {
        println!("  (none)  Add one with: multidrive add-hf  or  multidrive add-tg");
    }
    for a in &accs.accounts {
        let live = status::read(&a.status_file());
        let state = if !a.enabled {
            "disabled".to_string()
        } else if let Some(l) = &live {
            if l.busy() {
                format!("uploading, {} pending", l.pending_files.max(l.uploading_files))
            } else {
                "up to date".to_string()
            }
        } else {
            "not running".to_string()
        };
        let used = live.as_ref().map(|l| status::human(l.used_bytes())).unwrap_or_else(|| "-".into());
        println!(
            "  {}  {:<16} {:<13} {:<34} {:<22} used {}",
            a.drive(),
            a.label,
            a.kind_name(),
            a.target(),
            state,
            used
        );
        println!("      id: {}", a.id);
    }
    println!();
    info(&format!("Supervisor: {}", if server::is_running() { "running" } else { "stopped" }));
    0
}

fn choose_letter(accs: &Accounts, preferred: char) -> Option<char> {
    let suggested = accs.free_letter(preferred)?;
    let answer = prompt(&format!("Drive letter [{suggested}]"));
    let c = answer.trim_end_matches(':').to_ascii_uppercase().chars().next().unwrap_or(suggested);
    Some(c)
}

fn add_hf() -> i32 {
    let mut accs = Accounts::load();
    println!();
    let label = prompt("Name for this drive (e.g. HF Work)");
    let bucket = prompt("Bucket (owner/bucket, e.g. bhikandeshmukh/ultron)");
    let token = prompt("Hugging Face token with write access (hf_...)");
    if !token.starts_with("hf_") {
        fail("That does not look like a Hugging Face token (hf_...).");
        return 1;
    }
    let Some(letter) = choose_letter(&accs, 'U') else {
        fail("No free drive letter.");
        return 1;
    };
    let acc = Account {
        id: accs.new_id(&label),
        kind: Kind::Hf { bucket: bucket.trim().to_string() },
        letter,
        label: if label.is_empty() { "HF Drive".into() } else { label },
        enabled: true,
        cache_gb: 10,
        read_only: false,
        quota_gb: None,
    };
    finish_add(&mut accs, acc, Some(&token))
}

fn add_tg() -> i32 {
    let mut accs = Accounts::load();
    println!();
    info("Use a separate Telegram account for storage. Get API ID/hash at https://my.telegram.org");
    let label = prompt("Name for this drive (e.g. TG Archive)");
    let api_id: i32 = match prompt("API ID (number)").parse() {
        Ok(v) => v,
        Err(_) => {
            fail("API ID must be a number.");
            return 1;
        }
    };
    let api_hash = prompt("API hash (32 characters)");
    if api_hash.len() != 32 {
        fail("API hash must be 32 characters.");
        return 1;
    }
    let channel = {
        let c = prompt("Storage channel name [MultiDrive]");
        if c.is_empty() { "MultiDrive".to_string() } else { c }
    };
    let Some(letter) = choose_letter(&accs, 'T') else {
        fail("No free drive letter.");
        return 1;
    };
    let acc = Account {
        id: accs.new_id(&label),
        kind: Kind::Tg { channel: channel.clone(), api_id },
        letter,
        label: if label.is_empty() { "TG Drive".into() } else { label },
        enabled: true,
        cache_gb: 10,
        read_only: false,
        quota_gb: None,
    };
    if let Err(e) = accs.validate(&acc) {
        fail(&e);
        return 1;
    }
    let _ = std::fs::create_dir_all(acc.dir());
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("runtime");
    if let Err(e) = rt.block_on(tg_engine::login(&acc.session_file(), api_id, &api_hash, &channel)) {
        fail(&format!("Telegram login failed: {e}"));
        return 1;
    }
    sys::lock_to_current_user(&acc.session_file());
    finish_add(&mut accs, acc, Some(&api_hash))
}

fn finish_add(accs: &mut Accounts, acc: Account, secret: Option<&str>) -> i32 {
    if let Err(e) = accs.validate(&acc) {
        fail(&e);
        return 1;
    }
    if let Some(s) = secret {
        if let Err(e) = secrets::save(&acc, s) {
            fail(&e);
            return 1;
        }
    }
    let (id, drive) = (acc.id.clone(), acc.drive());
    accs.accounts.push(acc);
    if let Err(e) = accs.save() {
        fail(&e);
        return 1;
    }
    ok(&format!("Account \"{id}\" added on {drive}."));
    start()
}

fn set_enabled(id: &str, enabled: bool) -> i32 {
    let mut accs = Accounts::load();
    let Some(acc) = accs.accounts.iter_mut().find(|a| a.id == id) else {
        fail(&format!("No account with id \"{id}\". See: multidrive list"));
        return 1;
    };
    acc.enabled = enabled;
    let drive = acc.drive();
    if let Err(e) = accs.save() {
        fail(&e);
        return 1;
    }
    if enabled {
        let _ = server::ensure_started();
        ok(&format!("{drive} will mount in a few seconds."));
    } else {
        ok(&format!("{drive} will unmount after pending uploads finish."));
    }
    0
}

fn remove(id: &str) -> i32 {
    let mut accs = Accounts::load();
    let Some(acc) = accs.get(id).cloned() else {
        fail(&format!("No account with id \"{id}\". See: multidrive list"));
        return 1;
    };
    if !ui::ask_yes_no(&format!(
        "Remove {} ({})? Files in {} stay untouched; local cache and login are deleted.",
        acc.label,
        acc.drive(),
        acc.target()
    )) {
        return 1;
    }
    accs.accounts.retain(|a| a.id != id);
    if let Err(e) = accs.save() {
        fail(&e);
        return 1;
    }
    step("Waiting for the drive to unmount...");
    sys::wait_until(Duration::from_secs(240), || !sys::drive_reachable(&acc.drive()));
    std::thread::sleep(Duration::from_secs(2));
    let _ = std::fs::remove_dir_all(acc.dir());
    ok("Removed.");
    0
}
