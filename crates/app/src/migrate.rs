//! Imports the earlier single-account apps (HF Drive, TG Drive) as accounts:
//! token / Telegram login, drive letter, label and cache. The old app is
//! stopped cleanly first (pending uploads finish) and its autostart removed.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::accounts::{Account, Accounts, Kind};
use crate::sys;
use crate::ui::{fail, info, ok, step, warn};

fn local_app_data() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_default()
}

fn parse_env(path: &Path) -> HashMap<String, String> {
    let mut map = HashMap::new();
    if let Ok(text) = fs::read_to_string(path) {
        for line in text.lines() {
            let line = line.trim().trim_start_matches('\u{feff}');
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some((k, v)) = line.split_once('=') {
                map.insert(k.trim().to_string(), v.trim().trim_matches('"').to_string());
            }
        }
    }
    map
}

/// Stops an old app via its stop flags and waits for its mount process to exit.
fn stop_old(dir: &Path, mount_exe: &str, tray_class: &str, run_value: &str) {
    let logs = dir.join("logs");
    let _ = fs::create_dir_all(&logs);
    let _ = fs::write(logs.join("stop-server.flag"), b"stop");
    let _ = fs::write(logs.join("stop-mount.flag"), b"stop");
    sys::close_window_class(tray_class);
    if !sys::wait_until(Duration::from_secs(180), || !sys::process_running(mount_exe)) {
        warn(&format!("{mount_exe} did not stop in time; ending it."));
        let _ = sys::run_hidden(&sys::system32("taskkill.exe"), &["/F", "/IM", mount_exe]);
    }
    sys::remove_autostart(run_value);
}

fn letter_of(env: &HashMap<String, String>, default: char) -> char {
    env.get("DRIVE_LETTER")
        .and_then(|s| s.trim().trim_end_matches(':').to_ascii_uppercase().chars().next())
        .unwrap_or(default)
}

fn move_cache(old: &Path, acc: &Account) {
    if old.exists() && !acc.cache_dir().exists() {
        let _ = fs::create_dir_all(acc.dir());
        if fs::rename(old, acc.cache_dir()).is_err() {
            warn("Could not move the old cache; the drive starts with an empty cache.");
        }
    }
}

pub fn run() -> i32 {
    let mut accs = Accounts::load();
    let mut imported = 0;

    // HF Drive
    let hf_dir = local_app_data().join("HFDrive");
    let hf_env = parse_env(&hf_dir.join(".env"));
    if let (Some(token), Some(bucket)) = (hf_env.get("HF_TOKEN"), hf_env.get("HF_BUCKET")) {
        let already = accs.accounts.iter().any(|a| a.kind == Kind::Hf { bucket: bucket.clone() });
        if already {
            info(&format!("HF Drive ({bucket}) is already imported."));
        } else {
            step("Stopping HF Drive (pending uploads finish first)...");
            stop_old(&hf_dir, "hf-mount-winfsp.exe", "HFDriveTrayWindow", "HFDrive");
            let label = hf_env.get("DRIVE_LABEL").cloned().filter(|s| !s.is_empty()).unwrap_or_else(|| "HF Drive".into());
            let acc = Account {
                id: accs.new_id(&label),
                kind: Kind::Hf { bucket: bucket.clone() },
                letter: letter_of(&hf_env, 'U'),
                label,
                enabled: true,
                cache_gb: hf_env.get("CACHE_SIZE_GB").and_then(|s| s.parse().ok()).unwrap_or(10),
                read_only: hf_env.get("READ_ONLY").is_some_and(|v| v == "true" || v == "1"),
                quota_gb: hf_env.get("STORAGE_QUOTA_GB").and_then(|s| s.parse().ok()),
            };
            match accs.validate(&acc).and_then(|_| crate::secrets::save(&acc, token)) {
                Ok(()) => {
                    move_cache(&hf_dir.join("cache"), &acc);
                    ok(&format!("Imported HF Drive: {bucket} on {}", acc.drive()));
                    accs.accounts.push(acc);
                    imported += 1;
                }
                Err(e) => fail(&format!("HF Drive import failed: {e}")),
            }
        }
    }

    // TG Drive
    let tg_dir = local_app_data().join("TGDrive");
    let tg_env = parse_env(&tg_dir.join(".env"));
    let session = tg_dir.join("telegram.session");
    if let (Some(api_id), Some(api_hash)) = (tg_env.get("TG_API_ID"), tg_env.get("TG_API_HASH")) {
        let channel = tg_env.get("TG_CHANNEL").cloned().filter(|s| !s.is_empty()).unwrap_or_else(|| "TG Drive".into());
        let api_id: i32 = api_id.parse().unwrap_or(0);
        let already = accs.accounts.iter().any(|a| matches!(&a.kind, Kind::Tg { channel: c, .. } if *c == channel));
        if already {
            info(&format!("TG Drive (channel \"{channel}\") is already imported."));
        } else if !session.exists() || api_id == 0 {
            warn("TG Drive found but not logged in; add it with: multidrive add-tg");
        } else {
            step("Stopping TG Drive (pending uploads finish first)...");
            stop_old(&tg_dir, "tgdrive-mount.exe", "TGDriveTrayWindow", "TGDrive");
            let label = tg_env.get("DRIVE_LABEL").cloned().filter(|s| !s.is_empty()).unwrap_or_else(|| "TG Drive".into());
            let acc = Account {
                id: accs.new_id(&label),
                kind: Kind::Tg { channel: channel.clone(), api_id },
                letter: letter_of(&tg_env, 'T'),
                label,
                enabled: true,
                cache_gb: tg_env.get("CACHE_SIZE_GB").and_then(|s| s.parse().ok()).unwrap_or(10),
                read_only: tg_env.get("READ_ONLY").is_some_and(|v| v == "true" || v == "1"),
                quota_gb: None,
            };
            let copied = accs.validate(&acc).and_then(|_| {
                fs::create_dir_all(acc.dir()).map_err(|e| e.to_string())?;
                fs::copy(&session, acc.session_file()).map_err(|e| e.to_string())?;
                let channel_file = tg_dir.join("telegram.channel.json");
                fs::copy(&channel_file, acc.session_file().with_extension("channel.json")).map_err(|e| e.to_string())?;
                crate::secrets::save(&acc, api_hash)
            });
            match copied {
                Ok(()) => {
                    sys::lock_to_current_user(&acc.session_file());
                    move_cache(&tg_dir.join("cache"), &acc);
                    ok(&format!("Imported TG Drive: channel \"{channel}\" on {}", acc.drive()));
                    accs.accounts.push(acc);
                    imported += 1;
                }
                Err(e) => fail(&format!("TG Drive import failed: {e}")),
            }
        }
    }

    if imported == 0 {
        info("Nothing new to import.");
        return 0;
    }
    if let Err(e) = accs.save() {
        fail(&e);
        return 1;
    }
    ok(&format!("{imported} account(s) imported. The old apps' folders can be deleted after checking the drives."));
    crate::start_after_import()
}
