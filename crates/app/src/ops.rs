//! Account and drive operations shared by the GUI and the command line.
//! Every function here may block (file I/O, UAC prompt, waiting for a
//! drive), so the GUI calls them on a background thread.

use std::time::Duration;

use crate::accounts::{Account, Accounts, Kind};
use crate::{secrets, server, sys};

/// True when the WinFsp driver is installed.
pub fn winfsp_installed() -> bool {
    sys::winfsp_dir().is_some()
}

const WINFSP_URL: &str = "https://github.com/winfsp/winfsp/releases/download/v2.1/winfsp-2.1.25156.msi";
const WINFSP_MSI_MIN_BYTES: u64 = 1_000_000;

/// winfsp.msi next to multidrive.exe (installer and zip ship it).
pub fn bundled_winfsp_msi() -> Option<std::path::PathBuf> {
    let dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    Some(dir.join("winfsp.msi")).filter(|p| p.exists())
}

/// winfsp.msi from the exe folder, or downloaded from the official WinFsp
/// release when multidrive.exe was downloaded on its own.
fn winfsp_msi() -> Result<std::path::PathBuf, String> {
    if let Some(p) = bundled_winfsp_msi() {
        return Ok(p);
    }
    let dest = crate::accounts::data_dir().join("winfsp.msi");
    if dest.metadata().map(|m| m.len() >= WINFSP_MSI_MIN_BYTES).unwrap_or(false) {
        return Ok(dest);
    }
    std::fs::create_dir_all(crate::accounts::data_dir()).map_err(|e| e.to_string())?;
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
    let bytes = rt.block_on(async {
        let resp = reqwest::get(WINFSP_URL).await.map_err(|e| format!("Cannot download WinFsp: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("Cannot download WinFsp (HTTP {}).", resp.status().as_u16()));
        }
        resp.bytes().await.map_err(|e| format!("Cannot download WinFsp: {e}"))
    })?;
    if (bytes.len() as u64) < WINFSP_MSI_MIN_BYTES {
        return Err("The WinFsp download looks incomplete.".into());
    }
    let tmp = dest.with_extension("part");
    std::fs::write(&tmp, &bytes).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &dest).map_err(|e| e.to_string())?;
    Ok(dest)
}

/// Installs WinFsp with one UAC prompt (msiexec runs elevated).
pub fn install_winfsp() -> Result<(), String> {
    if winfsp_installed() {
        return Ok(());
    }
    let msi = winfsp_msi()?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let args = format!("admin install-winfsp \"{}\"", msi.display());
    match sys::run_elevated(&exe, &args)? {
        0 => Ok(()),
        16 => Err("winfsp.msi could not be found. Reinstall MultiDrive.".into()),
        code => Err(format!("WinFsp install failed (code {code}). See logs\\winfsp-install.log")),
    }
}

/// Command line Windows runs at login.
pub fn autostart_command() -> String {
    let exe = std::env::current_exe().unwrap_or_default();
    format!("\"{}\" --tray", exe.display())
}

pub fn autostart_enabled() -> bool {
    sys::get_autostart("MultiDrive").is_some()
}

/// Remembers that the user turned autostart off, so start_all leaves it off.
fn autostart_off_marker() -> std::path::PathBuf {
    crate::accounts::data_dir().join("autostart-off")
}

pub fn set_autostart(enabled: bool) -> Result<(), String> {
    if enabled {
        let _ = std::fs::remove_file(autostart_off_marker());
        sys::set_autostart("MultiDrive", &autostart_command()).map_err(|e| e.to_string())
    } else {
        sys::remove_autostart("MultiDrive");
        let _ = std::fs::create_dir_all(crate::accounts::data_dir());
        std::fs::write(autostart_off_marker(), b"off").map_err(|e| e.to_string())
    }
}

/// Makes sure the driver is there and the supervisor runs. Also keeps the
/// autostart entry pointing at this exe (it may have moved).
pub fn start_all() -> Result<(), String> {
    let accs = Accounts::load();
    if accs.accounts.is_empty() {
        return Ok(());
    }
    install_winfsp()?;
    if let Some(cmd) = sys::get_autostart("MultiDrive") {
        if cmd != autostart_command() {
            let _ = set_autostart(true);
        }
    } else if !autostart_off_marker().exists() {
        let _ = set_autostart(true);
    }
    server::ensure_started()
}

pub fn stop_all() -> bool {
    server::stop_all(Duration::from_secs(240))
}

/// Saves a new account (and its secret) and starts mounting it.
pub fn add_account(acc: Account, secret: Option<&str>) -> Result<(), String> {
    let mut accs = Accounts::load();
    accs.validate(&acc)?;
    if accs.get(&acc.id).is_some() {
        return Err(format!("An account with id {} already exists.", acc.id));
    }
    if let Some(s) = secret {
        secrets::save(&acc, s)?;
    }
    accs.accounts.push(acc);
    accs.save()?;
    start_all()
}

/// Updates name, letter, cache size, read-only and the secret of an account.
/// The supervisor restarts the mount with the new settings.
pub fn update_account(acc: Account, secret: Option<&str>) -> Result<(), String> {
    let mut accs = Accounts::load();
    accs.validate(&acc)?;
    let Some(slot) = accs.accounts.iter_mut().find(|a| a.id == acc.id) else {
        return Err("This account no longer exists.".into());
    };
    if let Some(s) = secret.filter(|s| !s.is_empty()) {
        secrets::save(&acc, s)?;
    }
    *slot = acc;
    accs.save()
}

pub fn set_enabled(id: &str, enabled: bool) -> Result<(), String> {
    let mut accs = Accounts::load();
    let acc = accs.accounts.iter_mut().find(|a| a.id == id).ok_or("No such account.")?;
    acc.enabled = enabled;
    accs.save()?;
    if enabled {
        start_all()?;
    }
    Ok(())
}

/// Removes an account: unmounts it (pending uploads finish first), then
/// deletes its local cache, login and logs. Remote files are not touched.
pub fn remove_account(id: &str) -> Result<(), String> {
    let mut accs = Accounts::load();
    let acc = accs.get(id).cloned().ok_or("No such account.")?;
    accs.accounts.retain(|a| a.id != id);
    accs.save()?;
    sys::wait_until(Duration::from_secs(240), || !sys::drive_reachable(&acc.drive()));
    std::thread::sleep(Duration::from_secs(2));
    let _ = std::fs::remove_dir_all(acc.dir());
    Ok(())
}

/// Next free drive letter, preferring `preferred`.
pub fn suggest_letter(preferred: char) -> char {
    Accounts::load().free_letter(preferred).unwrap_or(preferred)
}

/// Builds a new account with defaults.
pub fn new_account(label: &str, kind: Kind, letter: char) -> Account {
    let accs = Accounts::load();
    let fallback = match kind {
        Kind::Hf { .. } => "HF Drive",
        Kind::Tg { .. } => "TG Drive",
    };
    let label = if label.trim().is_empty() { fallback.to_string() } else { label.trim().to_string() };
    Account {
        id: accs.new_id(&label),
        kind,
        letter,
        label,
        enabled: true,
        cache_gb: 10,
        read_only: false,
        quota_gb: None,
    }
}

/// Checks a Hugging Face token and bucket before the account is saved.
/// Returns the account name the token belongs to.
pub fn check_hf(token: &str, bucket: &str) -> Result<String, String> {
    if !token.starts_with("hf_") {
        return Err("That does not look like a Hugging Face token (it starts with hf_).".into());
    }
    let parts: Vec<&str> = bucket.split('/').filter(|p| !p.is_empty()).collect();
    if parts.len() < 2 {
        return Err("Bucket must look like owner/bucket.".into());
    }
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
    rt.block_on(async {
        let client = reqwest::Client::new();
        let who = client
            .get("https://huggingface.co/api/whoami-v2")
            .bearer_auth(token)
            .send()
            .await
            .map_err(|e| format!("Cannot reach huggingface.co: {e}"))?;
        if who.status().as_u16() == 401 {
            return Err("Hugging Face rejected this token.".to_string());
        }
        let who: serde_json::Value = who.json().await.map_err(|e| e.to_string())?;
        let name = who["name"].as_str().unwrap_or("").to_string();
        let url = format!("https://huggingface.co/api/buckets/{}/{}", parts[0], parts[1]);
        let b = client.get(url).bearer_auth(token).send().await.map_err(|e| e.to_string())?;
        match b.status().as_u16() {
            200 => Ok(name),
            404 => Err(format!("Bucket {}/{} was not found (or the token cannot see it).", parts[0], parts[1])),
            401 | 403 => Err("This token cannot access that bucket.".to_string()),
            s => Err(format!("Hugging Face answered HTTP {s} for the bucket.")),
        }
    })
}
