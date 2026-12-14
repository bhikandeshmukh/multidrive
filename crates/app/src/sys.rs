//! Thin wrappers over Windows facilities: hidden child processes, UAC
//! elevation, port checks, drive mappings and the Explorer label.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use windows_sys::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject, INFINITE};
use windows_sys::Win32::UI::Shell::{IsUserAnAdmin, ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;

pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

pub fn local_timestamp() -> String {
    unsafe {
        let mut t = std::mem::zeroed();
        GetLocalTime(&mut t);
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
            t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
        )
    }
}

/// Runs a program without a console window and captures its output.
pub fn run_hidden(program: &str, args: &[&str]) -> std::io::Result<Output> {
    Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
}

pub fn system32(exe: &str) -> String {
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    format!("{windir}\\System32\\{exe}")
}

pub fn is_admin() -> bool {
    unsafe { IsUserAnAdmin() != 0 }
}

/// Starts `exe args` elevated (one UAC prompt), waits, returns the exit code.
pub fn run_elevated(exe: &Path, args: &str) -> Result<u32, String> {
    let verb = wide("runas");
    let file = wide(&exe.to_string_lossy());
    let params = wide(args);
    unsafe {
        let mut info: SHELLEXECUTEINFOW = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
        info.fMask = SEE_MASK_NOCLOSEPROCESS;
        info.lpVerb = verb.as_ptr();
        info.lpFile = file.as_ptr();
        info.lpParameters = params.as_ptr();
        info.nShow = SW_HIDE;
        if ShellExecuteExW(&mut info) == 0 || info.hProcess.is_null() {
            return Err("Administrator permission was denied (UAC).".into());
        }
        let mut code: u32 = 1;
        if WaitForSingleObject(info.hProcess, INFINITE) == WAIT_OBJECT_0 {
            GetExitCodeProcess(info.hProcess, &mut code);
        }
        CloseHandle(info.hProcess);
        Ok(code)
    }
}

pub fn wait_until(timeout: Duration, mut check: impl FnMut() -> bool) -> bool {
    let start = Instant::now();
    loop {
        if check() {
            return true;
        }
        if start.elapsed() > timeout {
            return false;
        }
        std::thread::sleep(Duration::from_secs(2));
    }
}

/// Remote path mapped to `drive` (e.g. "U:") in this logon session, from `net use`.
pub fn drive_mapping(drive: &str) -> Option<String> {
    let out = run_hidden(&system32("net.exe"), &["use"]).ok()?;
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let mut prev_was_drive = false;
        for p in parts.by_ref() {
            if prev_was_drive && p.starts_with("\\\\") {
                return Some(p.to_string());
            }
            prev_was_drive = p.eq_ignore_ascii_case(drive);
        }
    }
    None
}

pub fn drive_reachable(drive: &str) -> bool {
    Path::new(&format!("{drive}\\")).exists()
}

pub fn delete_mapping(drive: &str) {
    let _ = run_hidden(&system32("net.exe"), &["use", drive, "/delete", "/y"]);
}

pub fn umount(drive: &str) {
    let umount = system32("umount.exe");
    if Path::new(&umount).exists() {
        let _ = run_hidden(&umount, &["-f", drive]);
    }
}

/// Removes the Explorer name the old NFS version stored for its share.
pub fn remove_drive_label(share: &str) {
    let key_name = share.replace('\\', "#");
    let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    let _ = hkcu.delete_subkey_all(format!(
        "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\MountPoints2\\{key_name}"
    ));
}

/// WinFsp install folder from the registry, if WinFsp is installed.
pub fn winfsp_dir() -> Option<std::path::PathBuf> {
    let hklm = winreg::RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE);
    for key in ["SOFTWARE\\WOW6432Node\\WinFsp", "SOFTWARE\\WinFsp"] {
        if let Ok(k) = hklm.open_subkey(key) {
            if let Ok(dir) = k.get_value::<String, _>("InstallDir") {
                let p = std::path::PathBuf::from(dir.trim_end_matches('\\'));
                if p.join("bin").join("winfsp-x64.dll").exists() {
                    return Some(p);
                }
            }
        }
    }
    None
}

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";

/// Starts `command` at every login of this user (HKCU Run key, no admin needed).
pub fn set_autostart(name: &str, command: &str) -> std::io::Result<()> {
    let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    let (key, _) = hkcu.create_subkey(RUN_KEY)?;
    key.set_value(name, &command.to_string())
}

pub fn get_autostart(name: &str) -> Option<String> {
    let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    hkcu.open_subkey(RUN_KEY).ok()?.get_value::<String, _>(name).ok()
}

pub fn remove_autostart(name: &str) {
    let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    if let Ok(key) = hkcu.open_subkey_with_flags(RUN_KEY, winreg::enums::KEY_SET_VALUE) {
        let _ = key.delete_value(name);
    }
}

/// Starts a process that outlives the caller and its console.
pub fn spawn_detached(exe: &Path, args: &[&str]) -> std::io::Result<()> {
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
    let spawn = |flags: u32| {
        Command::new(exe)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(flags)
            .spawn()
            .map(|_| ())
    };
    // Breakaway fails when the parent's job forbids it; retry without.
    spawn(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_BREAKAWAY_FROM_JOB)
        .or_else(|_| spawn(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP))
}

/// Creates a named mutex; false if another process already holds the name.
pub fn single_instance(name: &str) -> bool {
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
    use windows_sys::Win32::System::Threading::CreateMutexW;
    let n = wide(name);
    unsafe {
        let m = CreateMutexW(std::ptr::null(), 1, n.as_ptr());
        // The handle is intentionally leaked: it lives as long as the process.
        !(m.is_null() || GetLastError() == ERROR_ALREADY_EXISTS)
    }
}

/// True if a named mutex is currently held by some process.
pub fn mutex_exists(name: &str) -> bool {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::OpenMutexW;
    const SYNCHRONIZE: u32 = 0x0010_0000;
    let n = wide(name);
    unsafe {
        let h = OpenMutexW(SYNCHRONIZE, 0, n.as_ptr());
        if h.is_null() {
            false
        } else {
            CloseHandle(h);
            true
        }
    }
}

/// Restricts a file to the current user only (used for .env with the token).
pub fn lock_to_current_user(path: &Path) {
    let user = current_user();
    let p = path.to_string_lossy().to_string();
    let grant = format!("{user}:(R,W)");
    let _ = run_hidden(&system32("icacls.exe"), &[&p, "/inheritance:r", "/grant:r", &grant]);
}

pub fn current_user() -> String {
    let domain = std::env::var("USERDOMAIN").unwrap_or_default();
    let user = std::env::var("USERNAME").unwrap_or_default();
    if domain.is_empty() {
        user
    } else {
        format!("{domain}\\{user}")
    }
}

pub fn process_running(image: &str) -> bool {
    let filter = format!("IMAGENAME eq {image}");
    match run_hidden(&system32("tasklist.exe"), &["/FI", &filter, "/NH"]) {
        Ok(out) => String::from_utf8_lossy(&out.stdout)
            .to_ascii_lowercase()
            .contains(&image.to_ascii_lowercase()),
        Err(_) => false,
    }
}

/// Opens a path or URL with the default handler (Explorer, browser, Notepad).
/// ShellExecuteW (not `cmd /c start`) so names with & ^ % ( ) work.
pub fn open(target: &str) {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let verb = wide("open");
    let file = wide(target);
    unsafe {
        ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), file.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL);
    }
}

/// Posts WM_CLOSE to the window of a given class (used to close old tray icons).
pub fn close_window_class(class: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW, WM_CLOSE};
    let c = wide(class);
    unsafe {
        let hwnd = FindWindowW(c.as_ptr(), std::ptr::null());
        if !hwnd.is_null() {
            PostMessageW(hwnd, WM_CLOSE, 0, 0);
        }
    }
}

/// MultiDrive 0.5.x shipped MultiDrive Explorer (a rustyfiles fork), which could
/// register itself to open folders, Win+E, archives and the Open/Save dialogs.
/// Removes every such per-user registration that points at multidrive-explorer
/// (a real rustyfiles install is left alone) and puts back any folder handler it
/// replaced. Safe to run every start.
pub fn undo_explorer_registration() {
    use winreg::enums::*;
    use winreg::RegKey;
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let Ok(classes) = hkcu.open_subkey_with_flags(r"Software\Classes", KEY_ALL_ACCESS) else { return };
    let value = |path: &str| -> String { classes.open_subkey(path).and_then(|k| k.get_value::<String, _>("")).unwrap_or_default().to_lowercase() };
    let ours = |path: &str| value(path).contains("multidrive-explorer");
    let mut changed = false;

    const WIN_E: &str = r"CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}";
    for (command, tree) in [
        (r"Folder\shell\open\command".to_string(), r"Folder\shell\open".to_string()),
        (r"Folder\shell\explore\command".to_string(), r"Folder\shell\explore".to_string()),
        (format!(r"{WIN_E}\shell\opennewwindow\command"), WIN_E.to_string()),
    ] {
        if ours(&command) {
            let _ = classes.delete_subkey_all(&tree);
            changed = true;
        }
    }

    // Directory\shell\open: give back what it replaced (saved under Software\rustyfiles\FolderHandlerBackup).
    if ours(r"Directory\shell\open\command") {
        let backup = hkcu.open_subkey(r"Software\rustyfiles\FolderHandlerBackup").ok();
        let saved = |name: &str| backup.as_ref().and_then(|b| b.get_value::<String, _>(name).ok()).unwrap_or_default();
        let (open, default) = (saved("OpenCommand"), saved("ShellDefault"));
        if open.is_empty() {
            let _ = classes.delete_subkey_all(r"Directory\shell\open");
        } else if let Ok((k, _)) = classes.create_subkey(r"Directory\shell\open\command") {
            let _ = k.set_value("", &open);
            let _ = k.delete_value("DelegateExecute");
        }
        if let Ok(shell) = classes.open_subkey_with_flags(r"Directory\shell", KEY_ALL_ACCESS) {
            let _ = if default.is_empty() { shell.delete_value("") } else { shell.set_value("", &default) };
        }
        let _ = hkcu.delete_subkey_all(r"Software\rustyfiles\FolderHandlerBackup");
        changed = true;
    }

    // Open / Save dialogs (a DLL that is not shipped with MultiDrive: only remove one in the MultiDrive folder).
    for clsid in ["{DC1C5A9C-E88A-4dde-A5A1-60F82A20AEF7}", "{C0B4E2F3-BA21-4773-8DBA-335EC946EB8B}"] {
        let dll = value(&format!(r"CLSID\{clsid}\InprocServer32"));
        if dll.ends_with("rustyfiles_dialog.dll") && dll.contains("multidrive") {
            let _ = classes.delete_subkey_all(format!(r"CLSID\{clsid}"));
            changed = true;
        }
    }

    // Archive "Open with" registration.
    if ours(r"rustyfiles.Archive\shell\open\command") {
        let _ = classes.delete_subkey_all("rustyfiles.Archive");
        for ext in [".zip", ".7z", ".rar", ".tar", ".tgz", ".txz", ".tzst", ".tbz2", ".tbz"] {
            if let Ok(k) = classes.open_subkey_with_flags(format!(r"{ext}\OpenWithProgids"), KEY_ALL_ACCESS) {
                let _ = k.delete_value("rustyfiles.Archive");
            }
        }
        if let Ok(k) = hkcu.open_subkey_with_flags(r"Software\RegisteredApplications", KEY_ALL_ACCESS) {
            let _ = k.delete_value("rustyfiles");
        }
        let _ = hkcu.delete_subkey_all(r"Software\rustyfiles\Capabilities");
        changed = true;
    }

    if changed {
        // Tell Explorer the associations changed.
        unsafe {
            windows_sys::Win32::UI::Shell::SHChangeNotify(
                windows_sys::Win32::UI::Shell::SHCNE_ASSOCCHANGED as i32,
                windows_sys::Win32::UI::Shell::SHCNF_IDLIST,
                std::ptr::null(),
                std::ptr::null(),
            );
        }
    }
}
