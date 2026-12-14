//! MultiDrive: this file manager shows only the drives MultiDrive mounts.
//!
//! The drive letters come from `%LOCALAPPDATA%\MultiDrive\accounts.json`
//! (written by multidrive.exe). Every other place (C:, user folders,
//! libraries, network, recent items) is left out, and a navigation to a
//! path outside these drives goes to the drives page instead.

use std::path::Path;

#[derive(Clone, Debug)]
pub struct MdDrive {
    pub letter: char,
    pub label: String,
    pub enabled: bool,
}

fn accounts_file() -> Option<std::path::PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")?;
    Some(std::path::PathBuf::from(base).join("MultiDrive").join("accounts.json"))
}

/// The MultiDrive drives, from accounts.json (empty when MultiDrive has none).
pub fn drives() -> Vec<MdDrive> {
    let Some(file) = accounts_file() else { return Vec::new() };
    let Ok(text) = std::fs::read_to_string(file) else { return Vec::new() };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else { return Vec::new() };
    v["accounts"]
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(|a| {
                    let letter = a["letter"].as_str()?.chars().next()?.to_ascii_uppercase();
                    Some(MdDrive {
                        letter,
                        label: a["label"].as_str().unwrap_or_default().to_string(),
                        enabled: a["enabled"].as_bool().unwrap_or(true),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn letters() -> Vec<char> {
    drives().into_iter().filter(|d| d.enabled).map(|d| d.letter).collect()
}

/// True when `path` is on one of the MultiDrive drives.
pub fn allowed(path: &Path) -> bool {
    let s = path.to_string_lossy();
    let b = s.as_bytes();
    if b.len() < 2 || b[1] != b':' {
        return false;
    }
    let letter = (b[0] as char).to_ascii_uppercase();
    letters().contains(&letter)
}

/// Opens MultiDrive's "Add drive" page (multidrive.exe next to this exe;
/// a running MultiDrive shows its window on that page).
pub fn open_add_drive() {
    let Some(exe) = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.join("multidrive.exe"))) else { return };
    let mut cmd = std::process::Command::new(exe);
    cmd.arg("add");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0000_0008); // DETACHED_PROCESS
    }
    let _ = cmd.spawn();
}
