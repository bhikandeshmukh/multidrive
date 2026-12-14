//! Non-Windows stand-ins for sys.rs, so the app (and its GUI) can be
//! type-checked and unit-tested on Linux. MultiDrive itself only runs on Windows.
#![allow(dead_code)]

use std::path::Path;
use std::process::Output;
use std::time::{Duration, Instant};

pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}
pub fn local_timestamp() -> String {
    String::new()
}
pub fn run_hidden(program: &str, args: &[&str]) -> std::io::Result<Output> {
    std::process::Command::new(program).args(args).output()
}
pub fn system32(exe: &str) -> String {
    exe.to_string()
}
pub fn is_admin() -> bool {
    false
}
pub fn run_elevated(_exe: &Path, _args: &str) -> Result<u32, String> {
    Err("not supported on this OS".into())
}
pub fn wait_until(timeout: Duration, mut check: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + timeout;
    while Instant::now() < end {
        if check() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    check()
}
pub fn drive_mapping(_drive: &str) -> Option<String> {
    None
}
pub fn drive_reachable(_drive: &str) -> bool {
    false
}
pub fn delete_mapping(_drive: &str) {}
pub fn umount(_drive: &str) {}
pub fn remove_drive_label(_share: &str) {}
pub fn winfsp_dir() -> Option<std::path::PathBuf> {
    None
}
pub fn set_autostart(_name: &str, _command: &str) -> std::io::Result<()> {
    Ok(())
}
pub fn get_autostart(_name: &str) -> Option<String> {
    None
}
pub fn remove_autostart(_name: &str) {}
pub fn spawn_detached(exe: &Path, args: &[&str]) -> std::io::Result<()> {
    std::process::Command::new(exe).args(args).spawn().map(|_| ())
}
pub fn single_instance(_name: &str) -> bool {
    true
}
pub fn mutex_exists(_name: &str) -> bool {
    false
}
pub fn lock_to_current_user(_path: &Path) {}
pub fn current_user() -> String {
    std::env::var("USER").unwrap_or_default()
}
pub fn process_running(_image: &str) -> bool {
    false
}
pub fn open(_target: &str) {}
pub fn close_window_class(_class: &str) {}
pub fn undo_explorer_registration() {}
