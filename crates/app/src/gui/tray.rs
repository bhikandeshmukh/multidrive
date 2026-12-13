//! Notification-area (tray) icon: left click opens the status popup, right
//! click shows the menu. Events are polled on the UI thread.

use std::time::Duration;

use gpui_kit::*;
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use super::Page;

struct Tray {
    icon: TrayIcon,
    last_tooltip: String,
}

struct TrayGlobal(std::rc::Rc<std::cell::RefCell<Option<Tray>>>);
impl Global for TrayGlobal {}

pub fn install(cx: &mut App) {
    let menu = Menu::new();
    let open = MenuItem::with_id("open", "Open MultiDrive", true, None);
    let files = MenuItem::with_id("files", "Files", true, None);
    let explorer = MenuItem::with_id("explorer", "Open drives in Explorer", true, None);
    let start = MenuItem::with_id("start", "Start all drives", true, None);
    let stop = MenuItem::with_id("stop", "Stop all drives", true, None);
    let settings = MenuItem::with_id("settings", "Settings", true, None);
    let quit = MenuItem::with_id("quit", "Quit (drives keep running)", true, None);
    let quit_all = MenuItem::with_id("quit-all", "Stop drives and quit", true, None);
    let _ = menu.append_items(&[
        &open,
        &files,
        &explorer,
        &PredefinedMenuItem::separator(),
        &start,
        &stop,
        &settings,
        &PredefinedMenuItem::separator(),
        &quit,
        &quit_all,
    ]);

    let icon = tray_icon::Icon::from_resource(1, Some((32, 32))).ok();
    let mut builder = TrayIconBuilder::new()
        .with_tooltip("MultiDrive")
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false);
    if let Some(i) = icon {
        builder = builder.with_icon(i);
    }
    let tray = match builder.build() {
        Ok(icon) => Some(Tray { icon, last_tooltip: String::new() }),
        Err(e) => {
            crate::server::log(&format!("Tray icon failed: {e}"));
            None
        }
    };
    let cell = std::rc::Rc::new(std::cell::RefCell::new(tray));
    cx.set_global(TrayGlobal(cell.clone()));

    cx.spawn(async move |cx| loop {
        cx.background_executor().timer(Duration::from_millis(120)).await;
        cx.update(|cx| {
                while let Ok(ev) = TrayIconEvent::receiver().try_recv() {
                    match ev {
                        TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } => {
                            super::toggle_popup(cx)
                        }
                        TrayIconEvent::DoubleClick { button: MouseButton::Left, .. } => super::open_main(cx, None),
                        _ => {}
                    }
                }
                while let Ok(ev) = MenuEvent::receiver().try_recv() {
                    handle_menu(ev.id.0.as_str(), cx);
                }
                // Tooltip with the live summary.
                let summary = super::app_model(cx).read(cx).summary();
                if let Some(t) = cell.borrow_mut().as_mut() {
                    let tip = format!("MultiDrive — {summary}");
                    if tip != t.last_tooltip {
                        let _ = t.icon.set_tooltip(Some(&tip));
                        t.last_tooltip = tip;
                    }
                }
            });
    })
    .detach();
}

fn handle_menu(id: &str, cx: &mut App) {
    let model = super::app_model(cx);
    match id {
        "open" => super::open_main(cx, Some(Page::Drives)),
        "files" => super::open_main(cx, Some(Page::Files(None))),
        "settings" => super::open_main(cx, Some(Page::Settings)),
        "explorer" => {
            for acc in model.read(cx).accounts.iter().filter(|a| a.enabled) {
                super::reveal(&format!("{}\\", acc.drive()));
            }
        }
        "start" => model.update(cx, |m, cx| m.run_op("Starting drives", "Drives are starting.", cx, crate::ops::start_all)),
        "stop" => model.update(cx, |m, cx| {
            m.run_op("Finishing uploads and stopping drives", "All drives stopped.", cx, || {
                if crate::ops::stop_all() {
                    Ok(())
                } else {
                    Err("Some drives did not stop in time.".into())
                }
            })
        }),
        "quit" => super::quit_app(cx),
        "quit-all" => super::stop_drives_and_quit(cx),
        _ => {}
    }
}
