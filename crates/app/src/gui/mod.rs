//! MultiDrive desktop app (GPUI): tray icon, tray popup, main window with
//! drives, file browser, activity, settings and the account login forms.
//!
//! The drives themselves run in the background supervisor (`multidrive
//! server`), so closing or quitting this app never interrupts an upload.

mod account_form;
mod files;
mod main_window;
pub mod model;
mod popup;
mod theme;
#[cfg(windows)]
mod tray;
mod widgets;

use std::sync::OnceLock;
use std::time::Duration;

use gpui_kit::*;

use model::Model;

pub const GUI_MUTEX: &str = "Local\\MultiDriveGui";

/// Pages of the main window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Page {
    Drives,
    Files(Option<String>),
    Activity,
    Settings,
    About,
    AddHf,
    AddTg,
    Edit(String),
}

/// Tokio runtime for network work (Telegram login, checks).
pub fn runtime() -> &'static tokio::runtime::Runtime {
    static RT: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RT.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("tokio runtime")
    })
}

fn show_flag() -> std::path::PathBuf {
    crate::accounts::data_dir().join("show-window.flag")
}

/// Written by `multidrive shutdown` (installer / uninstaller) to close the app.
pub fn quit_flag() -> std::path::PathBuf {
    crate::accounts::data_dir().join("quit-app.flag")
}

/// Runs the app. `show_window` false = start in the tray only (autostart).
pub fn run(show_window: bool) -> i32 {
    run_inner(show_window, None)
}

/// Runs the app on a page ("addhf", "addtg"): `multidrive add [hf|tg]`.
pub fn run_page(page: &str) -> i32 {
    run_inner(true, Some(page.to_string()))
}

fn page_named(name: &str) -> Option<Page> {
    match name {
        "files" => Some(Page::Files(None)),
        "activity" => Some(Page::Activity),
        "settings" => Some(Page::Settings),
        "about" => Some(Page::About),
        "addhf" => Some(Page::AddHf),
        "addtg" => Some(Page::AddTg),
        _ => None,
    }
}

fn run_inner(show_window: bool, start_page: Option<String>) -> i32 {
    // Second launch: ask the running app to show its window (on a page), then exit.
    if !crate::sys::single_instance(GUI_MUTEX) {
        let _ = std::fs::create_dir_all(crate::accounts::data_dir());
        let _ = std::fs::write(show_flag(), start_page.as_deref().unwrap_or("show").as_bytes());
        return 0;
    }
    let _ = std::fs::remove_file(show_flag());
    let _ = std::fs::remove_file(quit_flag());

    gpui_kit::application().with_assets(gpui_kit::assets::AllAssets).run(move |cx: &mut App| {
        gpui_kit::init(cx);
        theme::apply(cx);

        let model = cx.new(Model::new);
        cx.set_global(AppModel(model.clone()));

        // Driver, autostart entry and supervisor (may show one UAC prompt).
        model.update(cx, |m, cx| {
            // MULTIDRIVE_DEMO: UI screenshots without mounting anything.
            if !m.accounts.is_empty() && std::env::var_os("MULTIDRIVE_DEMO").is_none() {
                m.run_op("Starting drives", "", cx, crate::ops::start_all);
            }
        });

        #[cfg(windows)]
        tray::install(cx);

        if show_window || model.read(cx).accounts.is_empty() {
            let page = std::env::var("MULTIDRIVE_DEMO").ok().and_then(|p| page_named(&p)).or_else(|| start_page.as_deref().and_then(page_named));
            open_main(cx, page);
        }

        // "Show window" requests from a second launch; "quit" from the installer.
        cx.spawn(async move |cx| loop {
            cx.background_executor().timer(Duration::from_millis(700)).await;
            if quit_flag().exists() {
                let _ = std::fs::remove_file(quit_flag());
                cx.update(|cx| cx.quit());
                break;
            }
            if show_flag().exists() {
                let wanted = std::fs::read_to_string(show_flag()).unwrap_or_default();
                let _ = std::fs::remove_file(show_flag());
                cx.update(|cx| open_main(cx, page_named(wanted.trim())));
            }
        })
        .detach();
    });
    0
}

/// The shared model, reachable from any window.
pub struct AppModel(pub Entity<Model>);
impl Global for AppModel {}

pub fn app_model(cx: &App) -> Entity<Model> {
    cx.global::<AppModel>().0.clone()
}

/// Shows the main window (opening it if needed), optionally on a page.
pub fn open_main(cx: &mut App, page: Option<Page>) {
    let model = app_model(cx);
    if let Some(p) = page.clone() {
        model.update(cx, |m, cx| {
            m.requested_page = Some(p);
            cx.notify();
        });
    }
    if let Some(handle) = model.read(cx).main_window {
        if handle.update(cx, |_, window, _| window.activate_window()).is_ok() {
            return;
        }
    }
    let bounds = Bounds::centered(None, size(px(1080.), px(720.)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(860.), px(560.))),
        app_id: Some("MultiDrive".into()),
        // Fluent: Mica behind a custom title bar.
        window_background: if cfg!(windows) { WindowBackgroundAppearance::MicaBackdrop } else { WindowBackgroundAppearance::Opaque },
        ..gpui_kit::component::TitleBar::window_options()
    };
    let m = model.clone();
    let task = gpui_kit::open_window(options, cx, move |window, cx| {
        cx.new(|cx| main_window::MainWindow::new(m, page, window, cx))
    });
    cx.spawn(async move |cx| {
        if let Ok((handle, _)) = task.await {
            let _ = cx.update(|cx| {
                model.update(cx, |m, _| m.main_window = Some(handle));
            });
        }
    })
    .detach();
}

/// Shows or hides the small window above the tray icon.
pub fn toggle_popup(cx: &mut App) {
    let model = app_model(cx);
    if model.read(cx).popup_closed_at.is_some_and(|t| t.elapsed() < Duration::from_millis(350)) {
        return;
    }
    if let Some(handle) = model.read(cx).popup_window {
        if handle.update(cx, |_, window, _| window.remove_window()).is_ok() {
            model.update(cx, |m, _| m.popup_window = None);
            return;
        }
    }
    let (w, h) = (px(380.), px(500.));
    let origin = cx
        .primary_display()
        .map(|d| {
            let vb = d.visible_bounds();
            point(vb.origin.x + vb.size.width - w - px(12.), vb.origin.y + vb.size.height - h - px(12.))
        })
        .unwrap_or(point(px(100.), px(100.)));
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds { origin, size: size(w, h) })),
        titlebar: None,
        kind: WindowKind::PopUp,
        window_background: WindowBackgroundAppearance::Transparent,
        focus: true,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        ..Default::default()
    };
    let m = model.clone();
    let task = gpui_kit::open_window(options, cx, move |window, cx| cx.new(|cx| popup::Popup::new(m, window, cx)));
    cx.spawn(async move |cx| {
        if let Ok((handle, _)) = task.await {
            let _ = cx.update(|cx| model.update(cx, |m, _| m.popup_window = Some(handle)));
        }
    })
    .detach();
}

/// MultiDrive Explorer (the rustyfiles-based file manager) next to multidrive.exe.
pub fn explorer_exe() -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe().ok()?.parent()?.join("multidrive-explorer.exe");
    exe.is_file().then_some(exe)
}

/// Opens MultiDrive Explorer on a drive (or on its drives page). False when
/// it is not installed, so the caller can use the built-in browser.
pub fn open_explorer(path: Option<&str>) -> bool {
    let Some(exe) = explorer_exe() else { return false };
    let args: Vec<&str> = path.into_iter().collect();
    crate::sys::spawn_detached(&exe, &args).is_ok()
}

/// Opens a drive (or any folder) in File Explorer.
pub fn reveal(path: &str) {
    crate::sys::open(path);
}

/// Stops the app only; drives keep running in the background.
pub fn quit_app(cx: &mut App) {
    cx.quit();
}

/// Stops every drive (pending uploads finish first) and quits.
pub fn stop_drives_and_quit(cx: &mut App) {
    let model = app_model(cx);
    model.update(cx, |m, _| m.busy = Some("Finishing uploads and stopping drives".into()));
    let task = cx.background_executor().spawn(async move { crate::ops::stop_all() });
    cx.spawn(async move |cx| {
        task.await;
        let _ = cx.update(|cx| cx.quit());
    })
    .detach();
}
