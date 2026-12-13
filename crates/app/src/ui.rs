//! Console helpers. multidrive.exe is a GUI-subsystem program (no window for the
//! background commands), so interactive commands attach to or create a console.

use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(windows)]
use windows_sys::Win32::System::Console::{
    AllocConsole, AttachConsole, GetConsoleMode, GetStdHandle, SetConsoleMode, SetConsoleTitleW, ATTACH_PARENT_PROCESS,
    ENABLE_VIRTUAL_TERMINAL_PROCESSING, STD_OUTPUT_HANDLE,
};

pub const GREEN: &str = "\x1b[32m";
pub const RED: &str = "\x1b[31m";
pub const YELLOW: &str = "\x1b[33m";
pub const CYAN: &str = "\x1b[36m";
const RESET: &str = "\x1b[0m";

static OWN_CONSOLE: AtomicBool = AtomicBool::new(false);

/// Attaches to the parent console (when started from cmd/PowerShell) or opens a new one.
#[cfg(not(windows))]
pub fn init_console(_title: &str) {}

#[cfg(windows)]
pub fn init_console(title: &str) {
    unsafe {
        if AttachConsole(ATTACH_PARENT_PROCESS) == 0 {
            AllocConsole();
            OWN_CONSOLE.store(true, Ordering::Relaxed);
        }
        let t = crate::sys::wide(title);
        SetConsoleTitleW(t.as_ptr());
        let h = GetStdHandle(STD_OUTPUT_HANDLE);
        let mut mode = 0u32;
        if GetConsoleMode(h, &mut mode) != 0 {
            SetConsoleMode(h, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING);
        }
    }
}

pub fn colored(text: &str, color: &str) {
    println!("{color}{text}{RESET}");
}

pub fn step(msg: &str) {
    colored(&format!("[MultiDrive] {msg}"), CYAN);
}

pub fn ok(msg: &str) {
    colored(&format!("[MultiDrive] {msg}"), GREEN);
}

pub fn warn(msg: &str) {
    colored(&format!("[MultiDrive] {msg}"), YELLOW);
}

pub fn fail(msg: &str) {
    colored(&format!("[MultiDrive] {msg}"), RED);
}

pub fn info(msg: &str) {
    println!("           {msg}");
}

pub fn clear() {
    print!("\x1b[2J\x1b[H");
    let _ = std::io::stdout().flush();
}

pub fn read_line() -> String {
    let mut s = String::new();
    // stdin may be invalid in a freshly allocated console; open CONIN$ directly.
    if let Ok(f) = std::fs::OpenOptions::new().read(true).open("CONIN$") {
        use std::io::BufRead;
        let _ = std::io::BufReader::new(f).read_line(&mut s);
    } else {
        let _ = std::io::stdin().read_line(&mut s);
    }
    s
}

pub fn ask_yes_no(question: &str) -> bool {
    print!("{YELLOW}[MultiDrive] {question} (Y/N): {RESET}");
    let _ = std::io::stdout().flush();
    read_line().trim().eq_ignore_ascii_case("y")
}

/// Keeps a console that multidrive opened itself visible until Enter is pressed.
pub fn pause() {
    if OWN_CONSOLE.load(Ordering::Relaxed) {
        print!("\nPress Enter to close...");
        let _ = std::io::stdout().flush();
        let _ = read_line();
    }
}
