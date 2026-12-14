//! Main window in the rustyfiles layout: custom title bar with a tab, a
//! navigation row with the address bar and search, a sidebar, and one
//! rounded content layer that holds the page.

use gpui_kit::assets::IconName as L;
use gpui_kit::component::input::Input;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{h_flex, v_flex, Sizable as _, TitleBar};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::account_form::{AccountForm, FormDone};
use super::files::FileBrowser;
use super::model::{self, DriveState, Model};
use super::theme::{icon, Palette, RADIUS, RADIUS_SM, SIDEBAR_W, TITLEBAR_H};
use super::widgets::*;
use super::Page;
use crate::accounts::{Account, Kind};
use crate::status;

pub struct MainWindow {
    model: Entity<Model>,
    page: Page,
    back: Vec<Page>,
    forward: Vec<Page>,
    form: Option<Entity<AccountForm>>,
    files: Entity<FileBrowser>,
    sidebar: bool,
    add_menu: bool,
    /// Drive selected on the Drives page (its details pane).
    selected: Option<String>,
    /// Account whose log the Activity page shows.
    activity_sel: Option<String>,
    confirm_remove: Option<String>,
    _subs: Vec<Subscription>,
}

impl MainWindow {
    pub fn new(model: Entity<Model>, page: Option<Page>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let files = cx.new(|cx| FileBrowser::new(model.clone(), window, cx));
        let subs = vec![
            cx.observe_in(&model, window, |this: &mut Self, model, window, cx| {
                if let Some(p) = model.update(cx, |m, _| m.requested_page.take()) {
                    this.go(p, window, cx);
                }
                cx.notify();
            }),
            cx.observe(&files, |_, _, cx| cx.notify()),
        ];
        let mut this = MainWindow {
            model,
            page: Page::Drives,
            back: Vec::new(),
            forward: Vec::new(),
            form: None,
            files,
            sidebar: true,
            add_menu: false,
            selected: None,
            activity_sel: None,
            confirm_remove: None,
            _subs: subs,
        };
        this.show(page.unwrap_or(Page::Drives), window, cx);
        this
    }

    /// Navigates and records history.
    pub fn go(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        // Files open in MultiDrive Explorer when it is installed.
        if let Page::Files(id) = &page {
            let root = id.as_ref().and_then(|id| self.model.read(cx).account(id)).map(|a| format!("{}\\", a.drive()));
            if super::open_explorer(root.as_deref()) {
                self.add_menu = false;
                cx.notify();
                return;
            }
        }
        if page != self.page {
            if !matches!(self.page, Page::AddHf | Page::AddTg | Page::Edit(_)) {
                self.back.push(self.page.clone());
            }
            self.forward.clear();
        }
        self.show(page, window, cx);
    }

    fn show(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        self.confirm_remove = None;
        self.add_menu = false;
        self.form = match &page {
            Page::AddHf => Some(cx.new(|cx| AccountForm::new_hf(self.model.clone(), window, cx))),
            Page::AddTg => Some(cx.new(|cx| AccountForm::new_tg(self.model.clone(), window, cx))),
            Page::Edit(id) => match self.model.read(cx).account(id).cloned() {
                Some(acc) => Some(cx.new(|cx| AccountForm::edit(self.model.clone(), acc, window, cx))),
                None => return,
            },
            _ => None,
        };
        if let Some(form) = &self.form {
            cx.subscribe_in(form, window, |this: &mut Self, _, _: &FormDone, window, cx| {
                this.show(Page::Drives, window, cx);
            })
            .detach();
        }
        if let Page::Files(id) = &page {
            let id = id.clone();
            self.files.update(cx, |f, cx| f.open_account(id, cx));
        }
        self.page = page;
        cx.notify();
    }

    fn can_back(&self, cx: &App) -> bool {
        (matches!(self.page, Page::Files(_)) && self.files.read(cx).can_back()) || !self.back.is_empty()
    }

    fn can_forward(&self, cx: &App) -> bool {
        (matches!(self.page, Page::Files(_)) && self.files.read(cx).can_forward()) || !self.forward.is_empty()
    }

    fn nav_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.page, Page::Files(_)) && self.files.read(cx).can_back() {
            self.files.update(cx, |f, cx| f.go_back(cx));
            return;
        }
        if let Some(p) = self.back.pop() {
            self.forward.push(self.page.clone());
            self.show(p, window, cx);
        }
    }

    fn nav_forward(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.page, Page::Files(_)) && self.files.read(cx).can_forward() {
            self.files.update(cx, |f, cx| f.go_forward(cx));
            return;
        }
        if let Some(p) = self.forward.pop() {
            self.back.push(self.page.clone());
            self.show(p, window, cx);
        }
    }

    fn nav_up(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.page {
            Page::Files(_) if self.files.read(cx).can_up(cx) => self.files.update(cx, |f, cx| f.go_up(cx)),
            Page::Drives => {}
            _ => self.go(Page::Drives, window, cx),
        }
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        if matches!(self.page, Page::Files(_)) {
            self.files.update(cx, |f, cx| f.reload(cx));
        }
        self.model.update(cx, |m, cx| {
            m.refresh();
            cx.notify();
        });
    }

    fn page_title(&self, cx: &App) -> (L, String) {
        match &self.page {
            Page::Drives => (L::HardDrive, "Drives".into()),
            Page::Files(_) => (L::Folder, self.files.read(cx).location_name(cx)),
            Page::Activity => (L::Activity, "Activity".into()),
            Page::Settings => (L::Settings, "Settings".into()),
            Page::About => (L::Info, "About".into()),
            Page::AddHf => (L::CirclePlus, "Add Hugging Face bucket".into()),
            Page::AddTg => (L::CirclePlus, "Add Telegram channel".into()),
            Page::Edit(id) => (
                L::Pencil,
                format!("Edit {}", self.model.read(cx).account(id).map(|a| a.label.clone()).unwrap_or_default()),
            ),
        }
    }

    // ------------------------------------------------------------ title bar

    fn titlebar(&self, p: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let (ic, title) = self.page_title(cx);
        let hover = p.hover;
        TitleBar::new()
            .h(TITLEBAR_H)
            .bg(transparent_black())
            .border_color(transparent_black())
            .child(
                h_flex()
                    .h_full()
                    .items_end()
                    .gap_1()
                    .child(
                        div()
                            .id("sidebar-toggle")
                            .mb(px(4.))
                            .size(px(28.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(RADIUS_SM)
                            .hover(move |s| s.bg(hover))
                            .child(icon(L::PanelLeft, 16., p.text_secondary))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.sidebar = !this.sidebar;
                                cx.notify();
                            })),
                    )
                    // the one tab: what the window shows
                    .child(
                        h_flex()
                            .ml_1()
                            .mb(px(3.))
                            .h(px(30.))
                            .w(px(220.))
                            .pl_3()
                            .pr_1()
                            .gap_2()
                            .items_center()
                            .rounded(RADIUS)
                            .bg(p.raised)
                            .border_1()
                            .border_color(p.border)
                            .child(icon(ic, 16., p.icon_tint))
                            .child(div().flex_1().min_w_0().truncate().text_sm().text_color(p.text).child(title))
                            .child(
                                div()
                                    .id("tab-close")
                                    .size(px(22.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(4.))
                                    .hover(move |s| s.bg(hover))
                                    .child(icon(L::X, 10., p.text_secondary))
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                    .on_click(cx.listener(|this, _, w, cx| this.go(Page::Drives, w, cx))),
                            ),
                    )
                    .child(
                        div()
                            .id("tab-add")
                            .mb(px(3.))
                            .ml_1()
                            .size(px(28.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .border_1()
                            .border_color(p.border)
                            .bg(p.raised)
                            .hover(move |s| s.bg(hover))
                            .child(icon(L::Plus, 12., p.text))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.add_menu = !this.add_menu;
                                cx.notify();
                            })),
                    ),
            )
    }

    // --------------------------------------------------------------- nav row

    fn nav_row(&self, p: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let (cb, cf) = (self.can_back(cx), self.can_forward(cx));
        let can_up = match self.page {
            Page::Files(_) => self.files.read(cx).can_up(cx),
            Page::Drives => false,
            _ => true,
        };
        let nav = |id: &'static str, ic: L, on: bool| disabled(icon_button(id, ic, p), !on);
        let hover = p.hover;

        // breadcrumbs
        let mut crumbs = h_flex().flex_1().min_w_0().h_full().items_center().gap_0p5().overflow_hidden();
        let crumb = |id: SharedString, label: String, last: bool| {
            div()
                .id(id)
                .px_2()
                .py_1()
                .rounded(px(4.))
                .text_sm()
                .text_color(if last { p.text } else { p.text_secondary })
                .when(last, |d| d.font_weight(FontWeight::SEMIBOLD))
                .hover(move |s| s.bg(hover))
                .child(label)
        };
        crumbs = crumbs.child(
            div()
                .id("crumb-home")
                .size(px(28.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.))
                .hover(move |s| s.bg(hover))
                .child(icon(L::House, 16., p.text_secondary))
                .on_click(cx.listener(|this, _, w, cx| this.go(Page::Drives, w, cx))),
        );
        let chevron = || icon(L::ChevronRight, 10., p.text_tertiary);
        match &self.page {
            Page::Files(_) => {
                let list = self.files.read(cx).crumbs(cx);
                let n = list.len();
                for (i, (label, path)) in list.into_iter().enumerate() {
                    crumbs = crumbs.child(chevron()).child(crumb(format!("crumb-{i}").into(), label, i + 1 == n).on_click(cx.listener(
                        move |this, _, _, cx| {
                            let path = path.clone();
                            this.files.update(cx, |f, cx| f.navigate(path, cx));
                        },
                    )));
                }
            }
            Page::AddHf | Page::AddTg | Page::Edit(_) => {
                crumbs = crumbs
                    .child(chevron())
                    .child(crumb("crumb-drives".into(), "Drives".into(), false).on_click(cx.listener(|this, _, w, cx| this.go(Page::Drives, w, cx))))
                    .child(chevron())
                    .child(crumb("crumb-page".into(), self.page_title(cx).1, true));
            }
            _ => {
                crumbs = crumbs.child(chevron()).child(crumb("crumb-page".into(), self.page_title(cx).1, true));
            }
        }

        let search: AnyElement = if matches!(self.page, Page::Files(_)) {
            let s = self.files.read(cx).search.clone();
            div()
                .w(px(240.))
                .child(Input::new(&s).appearance(false).cleanable(true).prefix(icon(L::Search, 14., p.text_secondary)))
                .into_any_element()
        } else {
            div().into_any_element()
        };

        h_flex()
            .h(px(52.))
            .px_2()
            .gap_1()
            .items_center()
            .child(nav("nav-back", L::ArrowLeft, cb).on_click(cx.listener(|this, _, w, cx| this.nav_back(w, cx))))
            .child(nav("nav-fwd", L::ArrowRight, cf).on_click(cx.listener(|this, _, w, cx| this.nav_forward(w, cx))))
            .child(nav("nav-up", L::ArrowUp, can_up).on_click(cx.listener(|this, _, w, cx| this.nav_up(w, cx))))
            .child(icon_button("nav-refresh", L::RotateCw, p).on_click(cx.listener(|this, _, _, cx| this.refresh(cx))))
            .child(
                h_flex()
                    .ml_1()
                    .flex_1()
                    .min_w_0()
                    .h(px(36.))
                    .px_1()
                    .items_center()
                    .rounded(RADIUS)
                    .bg(p.hover)
                    .border_1()
                    .border_color(p.border)
                    .child(crumbs)
                    .child(search),
            )
            .child(icon_button("nav-activity", L::Activity, p).on_click(cx.listener(|this, _, w, cx| this.go(Page::Activity, w, cx))))
    }

    // --------------------------------------------------------------- sidebar

    fn side_item(
        &self,
        id: impl Into<ElementId>,
        leading: AnyElement,
        label: String,
        trailing: Option<AnyElement>,
        active: bool,
        p: &Palette,
    ) -> Stateful<Div> {
        let hover = p.hover;
        h_flex()
            .id(id.into())
            .relative()
            .h(px(34.))
            .mx_2()
            .px_2p5()
            .gap_2p5()
            .items_center()
            .rounded(RADIUS)
            .border_1()
            .text_sm()
            .text_color(p.text)
            // rustyfiles: the selected place is a raised card, not a coloured bar
            .when(active, |d| d.bg(p.raised).border_color(p.border).shadow_xs())
            .when(!active, move |d| d.border_color(transparent_black()).hover(move |s| s.bg(hover)))
            .child(leading)
            .child(div().flex_1().min_w_0().truncate().child(label))
            .when_some(trailing, |d, t| d.child(t))
    }

    fn sidebar(&self, p: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let m = self.model.read(cx);
        let accounts = m.accounts.clone();
        let states: Vec<DriveState> = accounts.iter().map(|a| m.state(a)).collect();
        let files_acc = self.files.read(cx).account_id().map(str::to_string);
        let page = self.page.clone();
        let is = |pg: &Page| &page == pg;

        let mut col = v_flex().w(SIDEBAR_W).flex_none().h_full().pt_1().pb_2().gap_0p5();
        col = col.child(
            self.side_item("side-home", icon(L::House, 16., p.icon_tint), "Home".into(), None, is(&Page::Drives), p)
                .on_click(cx.listener(|this, _, w, cx| this.go(Page::Drives, w, cx))),
        );
        col = col.child(caption(p, "Drives"));
        for (acc, st) in accounts.iter().zip(states) {
            let id = acc.id.clone();
            let active = matches!(&page, Page::Files(_)) && files_acc.as_deref() == Some(acc.id.as_str());
            let dot = div().size(px(7.)).rounded_full().bg(state_color(st, p)).into_any_element();
            col = col.child(
                self.side_item(SharedString::from(format!("side-{}", acc.id)), drive_glyph(acc, 16., p).into_any_element(), drive_name(acc), Some(dot), active, p)
                    .on_click(cx.listener(move |this, _, w, cx| this.go(Page::Files(Some(id.clone())), w, cx))),
            );
        }
        col = col.child(
            self.side_item("side-add", icon(L::Plus, 16., p.icon_tint), "Add drive".into(), None, false, p)
                .text_color(p.text_secondary)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.add_menu = !this.add_menu;
                    cx.notify();
                })),
        );
        col = col.child(div().h(px(1.)).mx_3().my_2().bg(p.divider));
        col = col.child(
            self.side_item("side-activity", icon(L::Activity, 16., p.icon_tint), "Activity".into(), None, is(&Page::Activity), p)
                .on_click(cx.listener(|this, _, w, cx| this.go(Page::Activity, w, cx))),
        );
        col.child(div().flex_1())
            .child(div().h(px(1.)).mx_3().mb_2().bg(p.divider))
            .child(
                self.side_item("side-settings", icon(L::Settings, 16., p.text_secondary), "Settings".into(), None, is(&Page::Settings), p)
                    .on_click(cx.listener(|this, _, w, cx| this.go(Page::Settings, w, cx))),
            )
            .child(
                self.side_item("side-about", icon(L::Info, 16., p.text_secondary), "About".into(), None, is(&Page::About), p)
                    .on_click(cx.listener(|this, _, w, cx| this.go(Page::About, w, cx))),
            )
    }

    /// The "Add drive" menu (from the + tab button or the sidebar).
    fn add_menu(&self, p: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let hover = p.hover;
        let item = |id: &'static str, color: Hsla, title: &'static str, desc: &'static str| {
            h_flex()
                .id(id)
                .px_3()
                .py_2()
                .gap_3()
                .rounded(RADIUS_SM)
                .hover(move |s| s.bg(hover))
                .child(div().size(px(10.)).rounded_full().bg(color))
                .child(
                    v_flex()
                        .child(div().text_sm().text_color(p.text).child(title))
                        .child(div().text_xs().text_color(p.text_secondary).child(desc)),
                )
        };
        deferred(
            anchored().snap_to_window().child(
                v_flex()
                    .occlude()
                    .mt(px(44.))
                    .ml(px(if self.sidebar { 8. } else { 40. }))
                    .w(px(300.))
                    .p_1()
                    .rounded(RADIUS)
                    .bg(p.card_bg)
                    .border_1()
                    .border_color(p.border)
                    .shadow_lg()
                    .child(item("menu-hf", super::theme::hex(0xFFD21E), "Hugging Face bucket", "100 GB free private storage").on_click(
                        cx.listener(|this, _, w, cx| this.go(Page::AddHf, w, cx)),
                    ))
                    .child(item("menu-tg", super::theme::hex(0x2AABEE), "Telegram channel", "Private channel, no storage cap").on_click(
                        cx.listener(|this, _, w, cx| this.go(Page::AddTg, w, cx)),
                    ))
                    .child(div().h(px(1.)).mx_2().my_1().bg(p.divider))
                    .child(item("menu-import", p.text_tertiary, "Import", "From HF Drive / TG Drive").on_click(cx.listener(|this, _, _, cx| {
                        this.add_menu = false;
                        spawn_self(&["migrate"]);
                        cx.notify();
                    }))),
            ),
        )
        .with_priority(1)
    }

    // ---------------------------------------------------------- Drives page

    fn status_bar(&self, p: &Palette, left: String, cx: &App) -> impl IntoElement {
        let m = self.model.read(cx);
        let (up, down) = m.total_speed();
        let busy = m.busy.clone();
        h_flex()
            .h(px(36.))
            .px_4()
            .gap_3()
            .items_center()
            .border_t_1()
            .border_color(p.divider)
            .text_xs()
            .text_color(p.text_secondary)
            .child(left)
            .child(div().flex_1())
            .when_some(busy, |d, b| d.child(h_flex().gap_2().child(Spinner::new().xsmall().color(p.accent)).child(b)))
            .child(format!("↑ {}   ↓ {}", status::rate(up), status::rate(down)))
    }

    fn drives_page(&mut self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let m = self.model.read(cx);
        let accounts = m.accounts.clone();
        let winfsp = m.winfsp;
        let busy = m.busy.is_some();
        let server = m.server_running;
        if self.selected.as_ref().is_none_or(|s| !accounts.iter().any(|a| &a.id == s)) {
            self.selected = accounts.first().map(|a| a.id.clone());
        }

        let bar = h_flex()
            .h(px(48.))
            .px_2()
            .gap_0p5()
            .items_center()
            .child(command("d-add", L::CirclePlus, Some("New"), p).child(icon(L::ChevronDown, 10., p.text_secondary)).on_click(cx.listener(|this, _, _, cx| {
                this.add_menu = !this.add_menu;
                cx.notify();
            })))
            .child(vsep(p))
            .child(disabled(command("d-start", L::Play, Some("Start all"), p), busy).on_click(cx.listener(|this, _, _, cx| {
                this.model.update(cx, |m, cx| m.run_op("Starting drives", "Drives are starting.", cx, crate::ops::start_all))
            })))
            .child(disabled(command("d-stop", L::Pause, Some("Stop all"), p), busy || !server).on_click(cx.listener(|this, _, _, cx| {
                this.model.update(cx, |m, cx| {
                    m.run_op("Finishing uploads and stopping drives", "All drives stopped.", cx, || {
                        if crate::ops::stop_all() { Ok(()) } else { Err("Some drives did not stop in time.".into()) }
                    })
                })
            })))
            .child(div().flex_1())
            .child(command("d-explorer", L::ExternalLink, Some("Open in Explorer"), p).on_click(cx.listener(|this, _, _, cx| {
                for a in this.model.read(cx).accounts.iter().filter(|a| a.enabled) {
                    super::reveal(&format!("{}\\", a.drive()));
                }
            })));

        let mut body = v_flex().id("drives-body").flex_1().min_w_0().h_full().overflow_y_scroll().p_4().gap_3();
        if !accounts.is_empty() && !winfsp && cfg!(windows) {
            body = body.child(
                info_bar(p, Severity::Warning, "The WinFsp driver is not installed. Drives need it once (one UAC prompt).").child(
                    disabled(accent_button("install-winfsp", "Install driver", None, p), busy).on_click(cx.listener(|this, _, _, cx| {
                        this.model.update(cx, |m, cx| m.run_op("Installing WinFsp", "WinFsp installed. Drives are starting.", cx, crate::ops::start_all))
                    })),
                ),
            );
        }
        if accounts.is_empty() {
            body = body.child(
                v_flex()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .gap_3()
                    .py_16()
                    .child(icon(L::HardDrive, 48., p.text_tertiary))
                    .child(div().text_xl().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("No drives yet"))
                    .child(
                        div()
                            .max_w(px(460.))
                            .text_center()
                            .text_sm()
                            .text_color(p.text_secondary)
                            .child("Mount a Hugging Face bucket or a private Telegram channel as a drive letter. Files open on demand and upload in the background."),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .pt_2()
                            .child(accent_button("empty-hf", "Add Hugging Face bucket", None, p).on_click(cx.listener(|this, _, w, cx| this.go(Page::AddHf, w, cx))))
                            .child(button("empty-tg", "Add Telegram channel", None, p).on_click(cx.listener(|this, _, w, cx| this.go(Page::AddTg, w, cx)))),
                    )
                    .child(
                        div()
                            .id("empty-import")
                            .text_sm()
                            .text_color(p.accent)
                            .cursor_pointer()
                            .child("Import from HF Drive / TG Drive")
                            .on_click(|_, _, _| spawn_self(&["migrate"])),
                    ),
            );
        } else {
            body = body.child(div().text_sm().text_color(p.text_secondary).child(format!("Devices and drives ({})", accounts.len())));
            let mut grid = div().flex().flex_wrap().gap_2();
            for acc in &accounts {
                grid = grid.child(self.drive_tile(acc, p, cx));
            }
            body = body.child(grid);
        }

        let details = self.selected.clone().and_then(|id| self.model.read(cx).account(&id).cloned()).map(|a| self.drive_details(&a, p, cx));
        let n = accounts.len();
        v_flex()
            .size_full()
            .child(bar)
            .child(h_flex().flex_1().min_h_0().child(body).when_some(details, |d, x| d.child(x)))
            .child(self.status_bar(p, format!("{n} drive{}", if n == 1 { "" } else { "s" }), cx))
            .into_any_element()
    }

    fn drive_tile(&self, acc: &Account, p: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let m = self.model.read(cx);
        let live = m.live.get(&acc.id).cloned();
        let state = m.state(acc);
        let selected = self.selected.as_deref() == Some(acc.id.as_str());
        let id = acc.id.clone();
        let free = match &live {
            Some(l) if l.quota_bytes > 0 => format!("{} free of {}", status::human(l.free_bytes.min(l.quota_bytes)), status::human(l.quota_bytes)),
            _ if !acc.enabled => "Paused".to_string(),
            _ => "Connecting…".to_string(),
        };
        let hover = p.tile_hover;
        h_flex()
            .id(SharedString::from(format!("tile-{}", acc.id)))
            .w(px(320.))
            .p_3()
            .gap_3()
            .items_center()
            .rounded(RADIUS)
            .bg(if selected { p.selection } else { p.tile_bg })
            .border_1()
            .border_color(if selected { p.accent.opacity(0.55) } else { p.border })
            .hover(move |s| s.bg(hover))
            .child(drive_glyph(acc, 40., p))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(div().text_sm().text_color(p.text).truncate().child(drive_name(acc)))
                    .child(usage_bar(model::used_fraction(live.as_ref()), p))
                    .child(
                        h_flex()
                            .justify_between()
                            .child(div().text_xs().text_color(p.text_secondary).child(free))
                            .child(state_label(state, p)),
                    ),
            )
            .on_click(cx.listener(move |this, ev: &ClickEvent, w, cx| {
                if ev.click_count() >= 2 {
                    this.go(Page::Files(Some(id.clone())), w, cx);
                } else {
                    this.selected = Some(id.clone());
                    this.confirm_remove = None;
                    cx.notify();
                }
            }))
    }

    fn drive_details(&self, acc: &Account, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let m = self.model.read(cx);
        let live = m.live.get(&acc.id).cloned();
        let speed = m.speeds.get(&acc.id).map(|s| (s.up_bps, s.down_bps)).unwrap_or((0.0, 0.0));
        let state = m.state(acc);
        let busy = m.busy.is_some();
        let id = acc.id.clone();
        let drive = acc.drive();
        let enabled = acc.enabled;
        let confirming = self.confirm_remove.as_deref() == Some(acc.id.as_str());
        let pending = live.as_ref().map(|l| l.pending_files.max(l.uploading_files)).unwrap_or(0);
        let error = live.as_ref().map(|l| l.last_error.clone()).unwrap_or_default();
        let percent = live.as_ref().and_then(|l| l.percent());
        let target = match &acc.kind {
            Kind::Hf { bucket } => bucket.clone(),
            Kind::Tg { channel, .. } => channel.clone(),
        };
        let row = |k: &str, v: String| {
            h_flex()
                .justify_between()
                .gap_3()
                .child(div().text_xs().text_color(p.text_tertiary).child(k.to_string()))
                .child(div().text_xs().text_color(p.text).truncate().child(v))
        };
        v_flex()
            .id("drive-details")
            .w(px(300.))
            .flex_none()
            .h_full()
            .overflow_y_scroll()
            .border_l_1()
            .border_color(p.divider)
            .p_4()
            .gap_3()
            .child(h_flex().gap_3().child(drive_glyph(acc, 48., p)).child(
                v_flex()
                    .min_w_0()
                    .child(div().text_base().font_weight(FontWeight::SEMIBOLD).text_color(p.text).truncate().child(drive_name(acc)))
                    .child(div().text_xs().text_color(p.text_secondary).child(service_name(acc))),
            ))
            .child(state_label(state, p))
            .child(usage_bar(model::used_fraction(live.as_ref()), p))
            .child(row("Storage", model::used_text(live.as_ref())))
            .child(row(if matches!(acc.kind, Kind::Hf { .. }) { "Bucket" } else { "Channel" }, target))
            .child(row("To upload", if pending > 0 { format!("{pending} files · {}", status::human(live.as_ref().map(|l| l.pending_bytes).unwrap_or(0))) } else { "Nothing".into() }))
            .child(row("Uploaded", live.as_ref().map(|l| format!("{} files · {}", l.uploaded_files_total, status::human(l.uploaded_bytes_total))).unwrap_or_else(|| "—".into())))
            .child(row("Speed", format!("↑ {}  ↓ {}", status::rate(speed.0), status::rate(speed.1))))
            .child(row("Cache", format!("{} GB", acc.cache_gb)))
            .when(acc.read_only, |d| d.child(row("Mode", "Read-only".into())))
            .when_some(percent, |d, pc| d.child(v_flex().gap_1().child(div().text_xs().text_color(p.accent).child(format!("Uploading… {pc}%"))).child(progress_bar(pc as f32 / 100.0, p))))
            .when(!error.is_empty() && state == DriveState::Error, |d| d.child(info_bar(p, Severity::Error, error.clone())))
            .child(
                h_flex()
                    .justify_between()
                    .pt_1()
                    .child(div().text_sm().text_color(p.text).child("Mounted"))
                    .child(Switch::new(SharedString::from(format!("enable-{id}"))).checked(enabled).on_click(cx.listener({
                        let id = id.clone();
                        move |this, checked: &bool, _, cx| {
                            let (id, on) = (id.clone(), *checked);
                            this.model.update(cx, |m, cx| m.run_op(if on { "Mounting drive" } else { "Unmounting drive" }, "", cx, move || crate::ops::set_enabled(&id, on)))
                        }
                    }))),
            )
            .child(
                v_flex()
                    .gap_2()
                    .child(
                        h_flex()
                            .gap_2()
                            .child(disabled(accent_button("dd-browse", "Browse", Some(L::FolderOpen), p), !enabled).flex_1().on_click(cx.listener({
                                let id = id.clone();
                                move |this, _, w, cx| this.go(Page::Files(Some(id.clone())), w, cx)
                            })))
                            .child(disabled(button("dd-explorer", "Explorer", Some(L::ExternalLink), p), !enabled).flex_1().on_click({
                                let drive = drive.clone();
                                move |_, _, _| super::reveal(&format!("{drive}\\"))
                            })),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .child(button("dd-edit", "Edit", Some(L::Pencil), p).flex_1().on_click(cx.listener({
                                let id = id.clone();
                                move |this, _, w, cx| this.go(Page::Edit(id.clone()), w, cx)
                            })))
                            .child(disabled(if confirming { accent_button("dd-remove", "Confirm", Some(L::Trash), p) } else { button("dd-remove", "Remove", Some(L::Trash), p) }, busy).flex_1().on_click(cx.listener({
                                let id = id.clone();
                                move |this, _, _, cx| {
                                    if this.model.read(cx).busy.is_some() {
                                        return;
                                    }
                                    if this.confirm_remove.as_deref() == Some(id.as_str()) {
                                        this.confirm_remove = None;
                                        let id2 = id.clone();
                                        this.model.update(cx, |m, cx| m.run_op("Removing drive (pending uploads finish first)", "Account removed. Remote files were not touched.", cx, move || crate::ops::remove_account(&id2)));
                                    } else {
                                        this.confirm_remove = Some(id.clone());
                                    }
                                    cx.notify();
                                }
                            }))),
                    )
                    .when(confirming, |d| d.child(div().text_xs().text_color(p.text_secondary).child("Removes the account from this PC. Files in the bucket / channel stay."))),
            )
            .into_any_element()
    }

    // -------------------------------------------------------------- Activity

    fn activity_page(&mut self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let m = self.model.read(cx);
        let accounts = m.accounts.clone();
        if self.activity_sel.as_ref().is_none_or(|s| !accounts.iter().any(|a| &a.id == s)) {
            self.activity_sel = accounts.first().map(|a| a.id.clone());
        }
        let sel = self.activity_sel.clone();
        let bar = h_flex()
            .h(px(48.))
            .px_2()
            .gap_0p5()
            .items_center()
            .child(command("a-logs", L::FolderOpen, Some("Logs folder"), p).on_click(|_, _, _| super::reveal(&model::data_dir().to_string_lossy())));
        let header = h_flex()
            .h(px(32.))
            .mx_2()
            .px_3()
            .border_b_1()
            .border_color(p.divider)
            .text_xs()
            .text_color(p.text_secondary)
            .child(div().flex_1().min_w(px(170.)).child("Drive"))
            .child(div().w(px(110.)).child("Status"))
            .child(div().w(px(120.)).child("To upload"))
            .child(div().w(px(140.)).child("Uploaded"))
            .child(div().w(px(100.)).child("Downloaded"))
            .child(div().w(px(170.)).child("Speed"))
            .child(div().w(px(50.)).text_right().child("Errors"));
        let mut rows = v_flex().pt_1();
        for acc in &accounts {
            let live = m.live.get(&acc.id).cloned().unwrap_or_default();
            let speed = m.speeds.get(&acc.id).map(|s| (s.up_bps, s.down_bps)).unwrap_or((0.0, 0.0));
            let state = m.state(acc);
            let active = sel.as_deref() == Some(acc.id.as_str());
            let id = acc.id.clone();
            let hover = p.hover;
            rows = rows.child(
                h_flex()
                    .id(SharedString::from(format!("act-{}", acc.id)))
                    .relative()
                    .h(px(36.))
                    .mx_2()
                    .px_3()
                    .items_center()
                    .rounded(RADIUS_SM)
                    .text_sm()
                    .text_color(p.text)
                    .when(active, |d| d.bg(p.selection).child(selection_pill(p)))
                    .when(!active, move |d| d.hover(move |s| s.bg(hover)))
                    .child(h_flex().flex_1().min_w(px(170.)).gap_2().child(drive_glyph(acc, 16., p)).child(div().truncate().child(drive_name(acc))))
                    .child(div().w(px(110.)).child(state_label(state, p)))
                    .child(div().w(px(120.)).text_color(p.text_secondary).child(format!("{} · {}", live.pending_files.max(live.uploading_files), status::human(live.pending_bytes))))
                    .child(div().w(px(140.)).text_color(p.text_secondary).child(format!("{} · {}", live.uploaded_files_total, status::human(live.uploaded_bytes_total))))
                    .child(div().w(px(100.)).text_color(p.text_secondary).child(status::human(live.download_total)))
                    .child(div().w(px(170.)).text_color(p.text_secondary).child(format!("↑ {}  ↓ {}", status::rate(speed.0), status::rate(speed.1))))
                    .child(div().w(px(50.)).text_right().text_color(if live.errors_total > 0 { p.danger } else { p.text_secondary }).child(live.errors_total.to_string()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.activity_sel = Some(id.clone());
                        cx.notify();
                    })),
            );
        }
        let log_text = sel.as_ref().and_then(|id| m.log_tails.get(id)).cloned().unwrap_or_default();
        let lines: Vec<String> = log_text.lines().rev().take(200).map(str::to_string).collect::<Vec<_>>().into_iter().rev().collect();
        let last_error = sel.as_ref().and_then(|id| m.live.get(id)).map(|l| l.last_error.clone()).unwrap_or_default();
        let n = accounts.len();
        v_flex()
            .size_full()
            .child(bar)
            .child(header)
            .child(rows)
            .when(!last_error.is_empty(), |d| d.child(div().px_4().pt_3().child(info_bar(p, Severity::Error, format!("Last error: {last_error}")))))
            .child(div().px_4().pt_4().pb_2().text_xs().text_color(p.text_tertiary).child("LOG"))
            .child(
                div()
                    .id("log-view")
                    .flex_1()
                    .min_h_0()
                    .mx_4()
                    .mb_4()
                    .p_3()
                    .overflow_y_scroll()
                    .rounded(RADIUS)
                    .bg(p.tile_bg)
                    .border_1()
                    .border_color(p.border)
                    .font_family("Cascadia Mono")
                    .text_xs()
                    .text_color(p.text_secondary)
                    .children(if lines.is_empty() { vec!["(no log yet)".to_string()] } else { lines }.into_iter().map(|l| div().child(l))),
            )
            .child(self.status_bar(p, format!("{n} drive{}", if n == 1 { "" } else { "s" }), cx))
            .into_any_element()
    }

    // -------------------------------------------------------------- Settings

    fn settings_page(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let m = self.model.read(cx);
        let (autostart, winfsp, server, busy) = (m.autostart, m.winfsp, m.server_running, m.busy.is_some());
        let group = |rows: Vec<AnyElement>| {
            let mut c = card(p).flex().flex_col();
            let n = rows.len();
            for (i, r) in rows.into_iter().enumerate() {
                c = c.child(r);
                if i + 1 < n {
                    c = c.child(div().h(px(1.)).bg(p.divider));
                }
            }
            c
        };
        let cap = |t: &str| div().pt_4().pb_1().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(t.to_string());

        v_flex()
            .id("settings-scroll")
            .size_full()
            .overflow_y_scroll()
            .px_8()
            .py_6()
            .gap_1()
            .child(page_title(p, "Settings"))
            .child(cap("Appearance"))
            .child(group(vec![setting_row(p, L::Sun, "Theme", "Light with MultiDrive orange, dark, or as Windows is set.", {
                let cur = super::theme::pref();
                let seg = |id: &'static str, label: &'static str, v: super::theme::ThemePref, cx: &mut Context<Self>| {
                    let on = cur == v;
                    let hover = p.hover;
                    div()
                        .id(id)
                        .px_3()
                        .h(px(28.))
                        .flex()
                        .items_center()
                        .rounded(px(4.))
                        .text_sm()
                        .cursor_pointer()
                        .when(on, |d| d.bg(p.accent).text_color(p.accent_text))
                        .when(!on, move |d| d.text_color(p.text).hover(move |s| s.bg(hover)))
                        .child(label)
                        .on_click(cx.listener(move |_, _, _, cx| super::theme::set_pref(v, cx)))
                };
                h_flex()
                    .p_0p5()
                    .gap_0p5()
                    .rounded(RADIUS_SM)
                    .bg(p.button_bg)
                    .border_1()
                    .border_color(p.button_border)
                    .child(seg("th-light", "Light", super::theme::ThemePref::Light, cx))
                    .child(seg("th-dark", "Dark", super::theme::ThemePref::Dark, cx))
                    .child(seg("th-system", "System", super::theme::ThemePref::System, cx))
            })
            .into_any_element()]))
            .child(cap("General"))
            .child(group(vec![setting_row(
                p,
                L::Power,
                "Start with Windows",
                "Mount your drives and show the tray icon when you sign in.",
                Switch::new("autostart").checked(autostart).on_click(cx.listener(|this, on: &bool, _, cx| {
                    let on = *on;
                    this.model.update(cx, |m, cx| {
                        m.run_op("Saving", if on { "MultiDrive will start with Windows." } else { "Autostart turned off." }, cx, move || crate::ops::set_autostart(on))
                    })
                })),
            )
            .into_any_element()]))
            .child(cap("Drives"))
            .child(group(vec![
                setting_row(
                    p,
                    L::HardDrive,
                    "Background service",
                    if server { "Running. Drives stay mounted when this window is closed." } else { "Stopped. Drives are not mounted." },
                    h_flex()
                        .gap_2()
                        .child(disabled(button("s-start", "Start all", None, p), busy).on_click(cx.listener(|this, _, _, cx| {
                            this.model.update(cx, |m, cx| m.run_op("Starting drives", "Drives are starting.", cx, crate::ops::start_all))
                        })))
                        .child(disabled(button("s-stop", "Stop all", None, p), busy || !server).on_click(cx.listener(|this, _, _, cx| {
                            this.model.update(cx, |m, cx| {
                                m.run_op("Finishing uploads and stopping drives", "All drives stopped.", cx, || {
                                    if crate::ops::stop_all() { Ok(()) } else { Err("Some drives did not stop in time.".into()) }
                                })
                            })
                        }))),
                )
                .into_any_element(),
                setting_row(
                    p,
                    L::Lock,
                    "WinFsp driver",
                    if winfsp { "Installed. Drives work on every Windows edition." } else { "Not installed. Needed once; one UAC prompt." },
                    if winfsp {
                        state_label(DriveState::UpToDate, p).into_any_element()
                    } else {
                        disabled(accent_button("s-driver", "Install", None, p), busy)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.model.update(cx, |m, cx| m.run_op("Installing WinFsp", "WinFsp installed.", cx, crate::ops::install_winfsp))
                            }))
                            .into_any_element()
                    },
                )
                .into_any_element(),
            ]))
            .child(cap("Data"))
            .child(group(vec![
                setting_row(
                    p,
                    L::FolderOpen,
                    "App data",
                    &model::data_dir().to_string_lossy(),
                    button("s-data", "Open", None, p).on_click(|_, _, _| super::reveal(&model::data_dir().to_string_lossy())),
                )
                .into_any_element(),
                setting_row(
                    p,
                    L::Download,
                    "Import",
                    "Bring over accounts, logins and caches from HF Drive and TG Drive.",
                    button("s-import", "Import", None, p).on_click(|_, _, _| spawn_self(&["migrate"])),
                )
                .into_any_element(),
            ]))
            .child(cap("Close"))
            .child(group(vec![setting_row(
                p,
                L::X,
                "Quit MultiDrive",
                "Quit keeps drives running in the background. Stop & quit unmounts them after pending uploads.",
                h_flex()
                    .gap_2()
                    .child(button("s-quit", "Quit", None, p).on_click(|_, _, cx| super::quit_app(cx)))
                    .child(button("s-stopquit", "Stop & quit", None, p).on_click(|_, _, cx| super::stop_drives_and_quit(cx))),
            )
            .into_any_element()]))
            .into_any_element()
    }

    // ----------------------------------------------------------------- About

    fn about_page(&self, p: &Palette) -> AnyElement {
        let link = |id: &'static str, text: &'static str, url: &'static str, ic: L| {
            button(id, text, Some(ic), p).on_click(move |_, _, cx| cx.open_url(url))
        };
        v_flex()
            .id("about-scroll")
            .size_full()
            .overflow_y_scroll()
            .px_8()
            .py_6()
            .gap_4()
            .child(page_title(p, "About"))
            .child(
                card(p).p_5().child(
                    h_flex()
                        .gap_4()
                        .child(div().size(px(64.)).rounded(RADIUS).bg(p.accent.opacity(0.15)).flex().items_center().justify_center().child(icon(L::HardDrive, 32., p.accent)))
                        .child(
                            v_flex()
                                .gap_1()
                                .child(div().text_xl().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("MultiDrive"))
                                .child(div().text_sm().text_color(p.text_secondary).child("Hugging Face buckets and Telegram channels as Windows drives"))
                                .child(div().text_xs().text_color(p.text_tertiary).child(format!("Version {} · Made by Bhikan Deshmukh · GPL-3.0-or-later", env!("CARGO_PKG_VERSION")))),
                        ),
                ),
            )
            .child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .child(link("a-repo", "Source code", "https://github.com/bhikandeshmukh/multidrive", L::Github))
                    .child(link("a-profile", "Bhikan on GitHub", "https://github.com/bhikandeshmukh", L::User))
                    .child(link("a-rel", "Updates", "https://github.com/bhikandeshmukh/multidrive/releases/latest", L::Download))
                    .child(link("a-issues", "Report a problem", "https://github.com/bhikandeshmukh/multidrive/issues", L::CircleAlert)),
            )
            .child(card(p).p_5().flex().flex_col().gap_2().child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Built on")).child(
                div().text_sm().text_color(p.text_secondary).child(
                    "hf-mount (Hugging Face, Apache-2.0) · WinFsp (Bill Zissimopoulos) · winfsp-rs · grammers · GPUI and GPUI Kit · interface design from rustyfiles by Özer Güzel (MIT)",
                ),
            ))
            .into_any_element()
    }
}

fn spawn_self(args: &[&str]) {
    if let Ok(exe) = std::env::current_exe() {
        let _ = crate::sys::spawn_detached(&exe, args);
    }
}

impl Render for MainWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_window(window);
        let toast = self.model.read(cx).toast.clone();
        let content: AnyElement = match self.page.clone() {
            Page::Drives => self.drives_page(&p, cx),
            Page::Files(_) => self.files.clone().into_any_element(),
            Page::Activity => self.activity_page(&p, cx),
            Page::Settings => self.settings_page(&p, cx),
            Page::About => self.about_page(&p),
            Page::AddHf | Page::AddTg | Page::Edit(_) => match &self.form {
                Some(f) => div().id("form-scroll").size_full().overflow_y_scroll().px_8().py_6().child(f.clone()).into_any_element(),
                None => self.drives_page(&p, cx),
            },
        };

        v_flex()
            .size_full()
            .relative()
            .bg(p.window_bg)
            .text_color(p.text)
            .child(self.titlebar(&p, cx))
            .child(self.nav_row(&p, cx))
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .when(self.sidebar, |d| d.child(self.sidebar(&p, cx)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .mr_2()
                            .mb_2()
                            .when(!self.sidebar, |d| d.ml_2())
                            .rounded(RADIUS)
                            .bg(p.content_bg)
                            .border_1()
                            .border_color(p.border)
                            .overflow_hidden()
                            .child(content),
                    ),
            )
            .when(self.add_menu, |d| d.child(self.add_menu(&p, cx)))
            .when_some(toast, |d, t| {
                d.child(
                    div().absolute().bottom(px(56.)).left_0().right_0().flex().justify_center().child(
                        div()
                            .max_w(px(640.))
                            .rounded(RADIUS_SM)
                            .bg(p.card_bg)
                            .shadow_lg()
                            .child(info_bar(&p, if t.error { Severity::Error } else { Severity::Success }, t.text)),
                    ),
                )
            })
    }
}
