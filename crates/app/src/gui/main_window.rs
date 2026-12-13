//! Main window: sidebar navigation + Drives, Files, Activity, Settings, About
//! and the add / edit account forms.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{h_flex, v_flex, Disableable as _, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::account_form::AccountForm;
use super::files::FileBrowser;
use super::model::{self, DriveState, Model};
use super::widgets::*;
use super::{theme, Page};
use crate::accounts::{Account, Kind};
use crate::status;

pub struct MainWindow {
    model: Entity<Model>,
    page: Page,
    form: Option<Entity<AccountForm>>,
    files: Entity<FileBrowser>,
    /// Account id waiting for a second click on "Remove".
    confirm_remove: Option<String>,
    _subs: Vec<Subscription>,
}

impl MainWindow {
    pub fn new(model: Entity<Model>, page: Option<Page>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let files = cx.new(|cx| FileBrowser::new(model.clone(), window, cx));
        let subs = vec![cx.observe_in(&model, window, |this: &mut Self, model, window, cx| {
            if let Some(p) = model.update(cx, |m, _| m.requested_page.take()) {
                this.go(p, window, cx);
            }
            cx.notify();
        })];
        let start = page.unwrap_or_else(|| {
            if model.read(cx).accounts.is_empty() {
                Page::Drives
            } else {
                Page::Drives
            }
        });
        let mut this = MainWindow { model, page: Page::Drives, form: None, files, confirm_remove: None, _subs: subs };
        this.go(start, window, cx);
        this
    }

    pub fn go(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        self.confirm_remove = None;
        self.form = match &page {
            Page::AddHf => Some(cx.new(|cx| AccountForm::new_hf(self.model.clone(), window, cx))),
            Page::AddTg => Some(cx.new(|cx| AccountForm::new_tg(self.model.clone(), window, cx))),
            Page::Edit(id) => {
                let acc = self.model.read(cx).account(id).cloned();
                match acc {
                    Some(acc) => Some(cx.new(|cx| AccountForm::edit(self.model.clone(), acc, window, cx))),
                    None => return,
                }
            }
            _ => None,
        };
        if let Page::Files(id) = &page {
            let id = id.clone();
            self.files.update(cx, |f, cx| f.open_account(id, window, cx));
        }
        if let Some(form) = &self.form {
            let model = self.model.clone();
            cx.subscribe_in(form, window, move |this: &mut Self, _, ev: &super::account_form::FormDone, window, cx| {
                let _ = &model;
                let _ = ev;
                this.go(Page::Drives, window, cx);
            })
            .detach();
        }
        self.page = page;
        cx.notify();
    }

    fn nav_item(&self, id: &'static str, icon_name: IconName, text: &'static str, page: Page, cx: &mut Context<Self>) -> impl IntoElement {
        let active = match (&self.page, &page) {
            (Page::Files(_), Page::Files(_)) => true,
            (Page::AddHf | Page::AddTg | Page::Edit(_), Page::Drives) => true,
            (a, b) => a == b,
        };
        h_flex()
            .id(id)
            .gap_3()
            .px_3()
            .py_2()
            .rounded_lg()
            .cursor_pointer()
            .text_sm()
            .when(active, |d| d.bg(theme::sky().opacity(0.12)).text_color(theme::sky()))
            .when(!active, |d| d.text_color(theme::muted()).hover(|d| d.bg(theme::card()).text_color(theme::text())))
            .child(icon(icon_name, if active { theme::sky() } else { theme::muted() }).small())
            .child(text)
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.go(page.clone(), window, cx)))
    }

    fn sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let m = self.model.read(cx);
        let (up, down) = m.total_speed();
        let summary = m.summary();
        let busy = m.busy.clone();
        v_flex()
            .w(px(232.))
            .flex_none()
            .h_full()
            .bg(theme::panel())
            .border_r_1()
            .border_color(theme::border())
            .p_4()
            .gap_1()
            .child(
                h_flex()
                    .gap_2()
                    .px_2()
                    .pb_5()
                    .pt_1()
                    .child(
                        div()
                            .size_8()
                            .rounded_lg()
                            .bg(theme::sky().opacity(0.15))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon(IconName::HardDrive, theme::sky()).small()),
                    )
                    .child(
                        v_flex()
                            .child(div().font_weight(FontWeight::BOLD).text_color(theme::text()).child("MultiDrive"))
                            .child(div().text_xs().text_color(theme::faint()).child("HF + Telegram drives")),
                    ),
            )
            .child(self.nav_item("nav-drives", IconName::HardDrive, "Drives", Page::Drives, cx))
            .child(self.nav_item("nav-files", IconName::FolderOpen, "Files", Page::Files(None), cx))
            .child(self.nav_item("nav-activity", IconName::Activity, "Activity", Page::Activity, cx))
            .child(self.nav_item("nav-settings", IconName::Settings, "Settings", Page::Settings, cx))
            .child(self.nav_item("nav-about", IconName::Info, "About", Page::About, cx))
            .child(div().flex_1())
            .child(
                card()
                    .p_3()
                    .gap_2()
                    .flex()
                    .flex_col()
                    .child(
                        h_flex()
                            .gap_2()
                            .when_some(busy.clone(), |d, _| d.child(Spinner::new().small().color(theme::sky())))
                            .child(div().text_xs().text_color(theme::text()).child(busy.unwrap_or(summary))),
                    )
                    .child(
                        h_flex()
                            .gap_3()
                            .text_xs()
                            .text_color(theme::muted())
                            .child(h_flex().gap_1().child(icon(IconName::ArrowUp, theme::sky()).xsmall()).child(status::rate(up)))
                            .child(h_flex().gap_1().child(icon(IconName::ArrowDown, theme::violet()).xsmall()).child(status::rate(down))),
                    ),
            )
    }

    fn page_header(&self, title: &str, subtitle: &str) -> Div {
        v_flex().gap_1().child(heading(title.to_string())).child(subtle(subtitle.to_string()))
    }

    // ---------------------------------------------------------------- Drives

    fn drives_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let m = self.model.read(cx);
        let accounts = m.accounts.clone();
        let winfsp = m.winfsp;
        let busy = m.busy.is_some();

        let header = h_flex()
            .justify_between()
            .items_end()
            .child(self.page_header("Drives", "Every account is its own drive letter in File Explorer."))
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        Button::new("add-hf")
                            .icon(IconName::Plus)
                            .label("Hugging Face")
                            .primary()
                            .on_click(cx.listener(|this, _, window, cx| this.go(Page::AddHf, window, cx))),
                    )
                    .child(
                        Button::new("add-tg")
                            .icon(IconName::Plus)
                            .label("Telegram")
                            .outline()
                            .on_click(cx.listener(|this, _, window, cx| this.go(Page::AddTg, window, cx))),
                    ),
            );

        let mut body = v_flex().gap_4().child(header);

        if !accounts.is_empty() && !winfsp && cfg!(windows) {
            body = body.child(
                card()
                    .p_4()
                    .border_color(theme::amber().opacity(0.5))
                    .child(
                        h_flex()
                            .gap_3()
                            .child(icon(IconName::CircleAlert, theme::amber()))
                            .child(
                                v_flex()
                                    .flex_1()
                                    .child(div().text_sm().text_color(theme::text()).child("The WinFsp driver is not installed"))
                                    .child(subtle("Drives need it once. Windows asks for permission (one UAC prompt).")),
                            )
                            .child(
                                Button::new("install-winfsp")
                                    .label("Install driver")
                                    .primary()
                                    .disabled(busy)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.model.update(cx, |m, cx| {
                                            m.run_op("Installing WinFsp", "WinFsp installed. Drives are starting.", cx, crate::ops::start_all)
                                        })
                                    })),
                            ),
                    ),
            );
        }

        if accounts.is_empty() {
            body = body.child(self.empty_state(cx));
        } else {
            let mut grid = div().flex().flex_wrap().gap_4();
            for acc in &accounts {
                grid = grid.child(self.drive_card(acc, cx));
            }
            body = body.child(grid);
        }
        body.into_any_element()
    }

    fn empty_state(&self, cx: &mut Context<Self>) -> impl IntoElement {
        card()
            .p_8()
            .flex()
            .flex_col()
            .items_center()
            .gap_4()
            .child(
                div()
                    .size_16()
                    .rounded_2xl()
                    .bg(theme::sky().opacity(0.12))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon(IconName::HardDriveUpload, theme::sky()).large()),
            )
            .child(heading("Add your first drive"))
            .child(
                div()
                    .max_w(px(460.))
                    .text_center()
                    .text_sm()
                    .text_color(theme::muted())
                    .child("Mount a Hugging Face Storage Bucket or a private Telegram channel as a drive letter. Files open on demand and upload in the background."),
            )
            .child(
                h_flex()
                    .gap_3()
                    .child(
                        Button::new("empty-hf")
                            .icon(IconName::Bot)
                            .label("Add Hugging Face bucket")
                            .primary()
                            .on_click(cx.listener(|this, _, window, cx| this.go(Page::AddHf, window, cx))),
                    )
                    .child(
                        Button::new("empty-tg")
                            .icon(IconName::Send)
                            .label("Add Telegram channel")
                            .outline()
                            .on_click(cx.listener(|this, _, window, cx| this.go(Page::AddTg, window, cx))),
                    ),
            )
            .child(
                Button::new("empty-import")
                    .label("Import from HF Drive / TG Drive")
                    .ghost()
                    .small()
                    .on_click(|_, _, _| spawn_self(&["migrate"])),
            )
    }

    fn drive_card(&self, acc: &Account, cx: &mut Context<Self>) -> impl IntoElement {
        let m = self.model.read(cx);
        let live = m.live.get(&acc.id).cloned();
        let speed = m.speeds.get(&acc.id).map(|s| (s.up_bps, s.down_bps)).unwrap_or((0.0, 0.0));
        let state = m.state(acc);
        let busy = m.busy.is_some();
        let id = acc.id.clone();
        let drive = acc.drive();
        let confirming = self.confirm_remove.as_deref() == Some(acc.id.as_str());
        let pending = live.as_ref().map(|l| l.pending_files.max(l.uploading_files)).unwrap_or(0);
        let pending_bytes = live.as_ref().map(|l| l.pending_bytes).unwrap_or(0);
        let error = live.as_ref().map(|l| l.last_error.clone()).unwrap_or_default();
        let percent = live.as_ref().and_then(|l| l.percent());
        let enabled = acc.enabled;

        let target = match &acc.kind {
            Kind::Hf { bucket } => format!("Hugging Face · {bucket}"),
            Kind::Tg { channel, .. } => format!("Telegram · {channel}"),
        };

        card()
            .w(px(392.))
            .p_4()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                h_flex()
                    .gap_3()
                    .child(drive_badge(acc, true))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(div().font_weight(FontWeight::SEMIBOLD).text_color(theme::text()).truncate().child(acc.label.clone()))
                            .child(div().text_xs().text_color(theme::muted()).truncate().child(target)),
                    )
                    .child(state_chip(state)),
            )
            .child(
                v_flex()
                    .gap_1p5()
                    .child(
                        h_flex()
                            .justify_between()
                            .text_xs()
                            .text_color(theme::muted())
                            .child("Storage")
                            .child(model::used_text(live.as_ref())),
                    )
                    .child(bar(model::used_fraction(live.as_ref()), kind_color(acc))),
            )
            .child(
                h_flex()
                    .gap_6()
                    .child(stat(
                        "TO UPLOAD",
                        if pending > 0 {
                            format!("{pending} · {}", status::human(pending_bytes))
                        } else {
                            "Nothing".into()
                        },
                    ))
                    .child(stat("UPLOAD", status::rate(speed.0)))
                    .child(stat("DOWNLOAD", status::rate(speed.1))),
            )
            .when_some(percent, |d, p| {
                d.child(
                    v_flex()
                        .gap_1()
                        .child(div().text_xs().text_color(theme::sky()).child(format!("Uploading… {p}%")))
                        .child(bar(p as f32 / 100.0, theme::sky())),
                )
            })
            .when(!error.is_empty() && state == DriveState::Error, |d| {
                d.child(
                    h_flex()
                        .gap_2()
                        .child(icon(IconName::CircleAlert, theme::red()).xsmall())
                        .child(div().text_xs().text_color(theme::red()).truncate().child(error.clone())),
                )
            })
            .child(div().h(px(1.)).bg(theme::border()))
            .child(
                h_flex()
                    .gap_1()
                    .child(
                        Button::new(SharedString::from(format!("open-{id}")))
                            .icon(IconName::ExternalLink)
                            .tooltip("Open in File Explorer")
                            .ghost()
                            .small()
                            .disabled(state == DriveState::Disabled)
                            .on_click({
                                let drive = drive.clone();
                                move |_, _, _| super::reveal(&format!("{drive}\\"))
                            }),
                    )
                    .child(
                        Button::new(SharedString::from(format!("browse-{id}")))
                            .icon(IconName::FolderOpen)
                            .label("Browse")
                            .ghost()
                            .small()
                            .disabled(state == DriveState::Disabled)
                            .on_click(cx.listener({
                                let id = id.clone();
                                move |this, _, window, cx| this.go(Page::Files(Some(id.clone())), window, cx)
                            })),
                    )
                    .child(
                        Button::new(SharedString::from(format!("edit-{id}")))
                            .icon(IconName::Pencil)
                            .tooltip("Edit")
                            .ghost()
                            .small()
                            .on_click(cx.listener({
                                let id = id.clone();
                                move |this, _, window, cx| this.go(Page::Edit(id.clone()), window, cx)
                            })),
                    )
                    .child(
                        Button::new(SharedString::from(format!("remove-{id}")))
                            .icon(IconName::Trash)
                            .when(confirming, |b| b.label("Remove?").danger())
                            .when(!confirming, |b| b.tooltip("Remove account").ghost())
                            .small()
                            .disabled(busy)
                            .on_click(cx.listener({
                                let id = id.clone();
                                move |this, _, _, cx| {
                                    if this.confirm_remove.as_deref() == Some(id.as_str()) {
                                        this.confirm_remove = None;
                                        let id2 = id.clone();
                                        this.model.update(cx, |m, cx| {
                                            m.run_op(
                                                "Removing drive (pending uploads finish first)",
                                                "Account removed. Remote files were not touched.",
                                                cx,
                                                move || crate::ops::remove_account(&id2),
                                            )
                                        });
                                    } else {
                                        this.confirm_remove = Some(id.clone());
                                    }
                                    cx.notify();
                                }
                            })),
                    )
                    .child(div().flex_1())
                    .child(
                        Switch::new(SharedString::from(format!("enable-{id}")))
                            .checked(enabled)
                            .label(if enabled { "On" } else { "Off" })
                            .on_click(cx.listener({
                                let id = id.clone();
                                move |this, checked: &bool, _, cx| {
                                    let (id, on) = (id.clone(), *checked);
                                    this.model.update(cx, |m, cx| {
                                        m.run_op(
                                            if on { "Mounting drive" } else { "Unmounting drive" },
                                            "",
                                            cx,
                                            move || crate::ops::set_enabled(&id, on),
                                        )
                                    });
                                }
                            })),
                    ),
            )
    }

    // -------------------------------------------------------------- Activity

    fn activity_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let m = self.model.read(cx);
        let mut body = v_flex().gap_4().child(
            h_flex()
                .justify_between()
                .items_end()
                .child(self.page_header("Activity", "Uploads, downloads and errors for each drive."))
                .child(
                    Button::new("open-logs")
                        .icon(IconName::FolderOpen)
                        .label("Logs folder")
                        .outline()
                        .on_click(|_, _, _| super::reveal(&model::data_dir().to_string_lossy())),
                ),
        );
        if m.accounts.is_empty() {
            body = body.child(card().p_6().child(subtle("No drives yet.")));
        }
        for acc in m.accounts.clone() {
            let live = m.live.get(&acc.id).cloned().unwrap_or_default();
            let running = m.live.contains_key(&acc.id);
            let speed = m.speeds.get(&acc.id).map(|s| (s.up_bps, s.down_bps)).unwrap_or((0.0, 0.0));
            let state = m.state(&acc);
            let log = m.log_tails.get(&acc.id).cloned().unwrap_or_default();
            let lines: Vec<String> = log.lines().rev().take(40).map(|s| s.to_string()).collect::<Vec<_>>().into_iter().rev().collect();
            body = body.child(
                card()
                    .p_4()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        h_flex()
                            .gap_3()
                            .child(drive_badge(&acc, false))
                            .child(
                                v_flex()
                                    .flex_1()
                                    .child(div().font_weight(FontWeight::SEMIBOLD).text_color(theme::text()).child(acc.label.clone()))
                                    .child(div().text_xs().text_color(theme::muted()).child(acc.target())),
                            )
                            .child(state_chip(state)),
                    )
                    .child(
                        h_flex()
                            .gap_8()
                            .flex_wrap()
                            .child(stat("PENDING", format!("{} files · {}", live.pending_files.max(live.uploading_files), status::human(live.pending_bytes))))
                            .child(stat("UPLOADED", format!("{} files · {}", live.uploaded_files_total, status::human(live.uploaded_bytes_total))))
                            .child(stat("DOWNLOADED", status::human(live.download_total)))
                            .child(stat("SPEED", format!("↑ {}  ↓ {}", status::rate(speed.0), status::rate(speed.1))))
                            .child(stat("ERRORS", live.errors_total.to_string()))
                            .child(stat("PROCESS", if running { "running" } else { "not running" })),
                    )
                    .when(!live.last_error.is_empty(), |d| {
                        d.child(
                            div()
                                .p_2()
                                .rounded_md()
                                .bg(theme::red().opacity(0.08))
                                .text_xs()
                                .text_color(theme::red())
                                .child(format!("Last error: {}", live.last_error)),
                        )
                    })
                    .child(
                        div()
                            .id(SharedString::from(format!("log-{}", acc.id)))
                            .max_h(px(200.))
                            .overflow_y_scroll()
                            .p_3()
                            .rounded_md()
                            .bg(theme::bg())
                            .border_1()
                            .border_color(theme::border())
                            .font_family("Cascadia Code")
                            .text_xs()
                            .text_color(theme::muted())
                            .children(if lines.is_empty() { vec!["(no log yet)".to_string()] } else { lines }.into_iter().map(|l| div().child(l))),
                    ),
            );
        }
        body.into_any_element()
    }

    // -------------------------------------------------------------- Settings

    fn settings_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let m = self.model.read(cx);
        let (autostart, winfsp, server, busy) = (m.autostart, m.winfsp, m.server_running, m.busy.is_some());
        let row = |title: &str, desc: &str| {
            v_flex()
                .flex_1()
                .gap_0p5()
                .child(div().text_sm().text_color(theme::text()).child(title.to_string()))
                .child(div().text_xs().text_color(theme::muted()).child(desc.to_string()))
        };
        let section = |title: &str| div().pt_2().text_xs().font_weight(FontWeight::BOLD).text_color(theme::faint()).child(title.to_uppercase());

        v_flex()
            .gap_3()
            .max_w(px(760.))
            .child(self.page_header("Settings", "Startup, driver and app options."))
            .child(section("General"))
            .child(
                card().p_4().child(
                    h_flex()
                        .gap_4()
                        .child(row("Start with Windows", "Mount your drives and show the tray icon when you sign in."))
                        .child(Switch::new("autostart").checked(autostart).on_click(cx.listener(|this, on: &bool, _, cx| {
                            let on = *on;
                            this.model.update(cx, |m, cx| {
                                m.run_op("Saving", if on { "MultiDrive will start with Windows." } else { "Autostart turned off." }, cx, move || {
                                    crate::ops::set_autostart(on)
                                })
                            })
                        }))),
                ),
            )
            .child(section("Drives"))
            .child(
                card()
                    .p_4()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(
                        h_flex()
                            .gap_4()
                            .child(row(
                                "Background service",
                                if server { "Running. Drives stay mounted when this window is closed." } else { "Stopped. Drives are not mounted." },
                            ))
                            .child(
                                Button::new("start-all")
                                    .icon(IconName::Play)
                                    .label("Start all")
                                    .outline()
                                    .disabled(busy)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.model.update(cx, |m, cx| m.run_op("Starting drives", "Drives are starting.", cx, crate::ops::start_all))
                                    })),
                            )
                            .child(
                                Button::new("stop-all")
                                    .icon(IconName::Pause)
                                    .label("Stop all")
                                    .outline()
                                    .disabled(busy || !server)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.model.update(cx, |m, cx| {
                                            m.run_op("Finishing uploads and stopping drives", "All drives stopped.", cx, || {
                                                if crate::ops::stop_all() {
                                                    Ok(())
                                                } else {
                                                    Err("Some drives did not stop in time.".into())
                                                }
                                            })
                                        })
                                    })),
                            ),
                    )
                    .child(div().h(px(1.)).bg(theme::border()))
                    .child(
                        h_flex()
                            .gap_4()
                            .child(row(
                                "WinFsp driver",
                                if winfsp { "Installed. Drives work on every Windows edition." } else { "Not installed. Needed once; one UAC prompt." },
                            ))
                            .child(if winfsp {
                                state_chip(DriveState::UpToDate).into_any_element()
                            } else {
                                Button::new("install-driver")
                                    .label("Install")
                                    .primary()
                                    .disabled(busy)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.model.update(cx, |m, cx| m.run_op("Installing WinFsp", "WinFsp installed.", cx, crate::ops::install_winfsp))
                                    }))
                                    .into_any_element()
                            }),
                    ),
            )
            .child(section("Data"))
            .child(
                card()
                    .p_4()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(
                        h_flex()
                            .gap_4()
                            .child(row("App data", &model::data_dir().to_string_lossy()))
                            .child(
                                Button::new("open-data")
                                    .icon(IconName::FolderOpen)
                                    .label("Open")
                                    .outline()
                                    .on_click(|_, _, _| super::reveal(&model::data_dir().to_string_lossy())),
                            ),
                    )
                    .child(div().h(px(1.)).bg(theme::border()))
                    .child(
                        h_flex()
                            .gap_4()
                            .child(row("Import", "Bring over accounts, logins and caches from HF Drive and TG Drive."))
                            .child(Button::new("import").label("Import").outline().on_click(|_, _, _| spawn_self(&["migrate"]))),
                    ),
            )
            .child(section("Quit"))
            .child(
                card().p_4().child(
                    h_flex()
                        .gap_4()
                        .child(row("Close MultiDrive", "Quit keeps drives running in the background. Stop and quit unmounts them after pending uploads."))
                        .child(Button::new("quit").label("Quit app").outline().on_click(|_, _, cx| super::quit_app(cx)))
                        .child(Button::new("stop-quit").label("Stop drives & quit").danger().on_click(|_, _, cx| super::stop_drives_and_quit(cx))),
                ),
            )
            .into_any_element()
    }

    // ----------------------------------------------------------------- About

    fn about_page(&self, _cx: &mut Context<Self>) -> AnyElement {
        let link = |id: &'static str, text: &'static str, url: &'static str, icon_name: IconName| {
            Button::new(id).icon(icon_name).label(text).outline().on_click(move |_, _, cx| cx.open_url(url))
        };
        v_flex()
            .gap_4()
            .max_w(px(760.))
            .child(
                card()
                    .p_8()
                    .bg(theme::panel())
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .text_3xl()
                            .font_weight(FontWeight::EXTRA_BOLD)
                            .text_color(theme::sky())
                            .child("MULTIDRIVE"),
                    )
                    .child(subtle("Hugging Face buckets · Telegram channels · as Windows drives"))
                    .child(div().text_xs().text_color(theme::faint()).child(format!("Version {}", env!("CARGO_PKG_VERSION")))),
            )
            .child(
                card()
                    .p_5()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(div().text_sm().text_color(theme::text()).child("Made by Bhikan Deshmukh"))
                    .child(subtle("Free software under the GNU GPL v3.0 or later. Keep the copyright notice and credit when you share it."))
                    .child(
                        h_flex()
                            .gap_2()
                            .flex_wrap()
                            .child(link("about-repo", "Source code", "https://github.com/bhikandeshmukh/multidrive", IconName::Github))
                            .child(link("about-profile", "Bhikan on GitHub", "https://github.com/bhikandeshmukh", IconName::User))
                            .child(link("about-releases", "Updates", "https://github.com/bhikandeshmukh/multidrive/releases/latest", IconName::Download))
                            .child(link("about-issues", "Report a problem", "https://github.com/bhikandeshmukh/multidrive/issues", IconName::CircleAlert)),
                    ),
            )
            .child(
                card().p_5().flex().flex_col().gap_2().child(label("BUILT ON")).child(subtle(
                    "hf-mount (Hugging Face, Apache-2.0) · WinFsp (Bill Zissimopoulos) · winfsp-rs · grammers (Telegram MTProto) · GPUI and GPUI Kit",
                )),
            )
            .into_any_element()
    }
}

/// Starts this exe again with arguments (e.g. the import console).
fn spawn_self(args: &[&str]) {
    if let Ok(exe) = std::env::current_exe() {
        let _ = crate::sys::spawn_detached(&exe, args);
    }
}

impl Render for MainWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _ = window;
        let toast = self.model.read(cx).toast.clone();
        let content: AnyElement = match self.page.clone() {
            Page::Drives => self.drives_page(cx),
            Page::Activity => self.activity_page(cx),
            Page::Settings => self.settings_page(cx),
            Page::About => self.about_page(cx),
            Page::Files(_) => self.files.clone().into_any_element(),
            Page::AddHf | Page::AddTg | Page::Edit(_) => match &self.form {
                Some(f) => f.clone().into_any_element(),
                None => self.drives_page(cx),
            },
        };
        let is_files = matches!(self.page, Page::Files(_));

        h_flex()
            .size_full()
            .bg(theme::bg())
            .text_color(theme::text())
            .child(self.sidebar(cx))
            .child(
                v_flex()
                    .flex_1()
                    .h_full()
                    .min_w_0()
                    .child(if is_files {
                        div().flex_1().min_h_0().p_6().child(content).into_any_element()
                    } else {
                        div()
                            .id("page-scroll")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .p_8()
                            .child(content)
                            .into_any_element()
                    })
                    .when_some(toast, |d, t| {
                        let color = if t.error { theme::red() } else { theme::green() };
                        d.child(
                            h_flex()
                                .mx_6()
                                .mb_4()
                                .px_4()
                                .py_2p5()
                                .gap_3()
                                .rounded_lg()
                                .bg(color.opacity(0.12))
                                .border_1()
                                .border_color(color.opacity(0.4))
                                .child(icon(if t.error { IconName::CircleAlert } else { IconName::CircleCheck }, color).small())
                                .child(div().flex_1().text_sm().text_color(theme::text()).child(t.text)),
                        )
                    }),
            )
    }
}
