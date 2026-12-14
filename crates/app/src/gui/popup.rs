//! Flyout above the tray icon (Fluent flyout): every drive at a glance.
//! Closes when it loses focus.

use gpui_kit::assets::IconName as L;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::model::{self, Model};
use super::theme::{icon, Palette, RADIUS, RADIUS_SM};
use super::widgets::*;
use super::Page;
use crate::status;

pub struct Popup {
    model: Entity<Model>,
    opened: std::time::Instant,
    _subs: Vec<Subscription>,
}

impl Popup {
    pub fn new(model: Entity<Model>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let subs = vec![
            cx.observe(&model, |_, _, cx| cx.notify()),
            cx.observe_window_activation(window, |this: &mut Self, window, cx| {
                // Ignore the focus flicker while the window is being shown.
                if !window.is_window_active() && this.opened.elapsed() > std::time::Duration::from_millis(400) {
                    this.model.update(cx, |m, _| {
                        m.popup_window = None;
                        m.popup_closed_at = Some(std::time::Instant::now());
                    });
                    window.remove_window();
                }
            }),
        ];
        Popup { model, opened: std::time::Instant::now(), _subs: subs }
    }
}

fn close_and(cx: &mut App, window: &mut Window, f: impl FnOnce(&mut App) + 'static) {
    let model = super::app_model(cx);
    model.update(cx, |m, _| m.popup_window = None);
    window.remove_window();
    cx.defer(f);
}

impl Render for Popup {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_window(window);
        let m = self.model.read(cx);
        let (up, down) = m.total_speed();
        let summary = m.busy.clone().unwrap_or_else(|| m.summary());
        let accounts = m.accounts.clone();
        let hover = p.hover;

        let mut list = v_flex().gap_0p5();
        for acc in &accounts {
            let live = m.live.get(&acc.id).cloned();
            let state = m.state(acc);
            let pending = live.as_ref().map(|l| l.pending_files.max(l.uploading_files)).unwrap_or(0);
            let line = if pending > 0 {
                format!("{pending} to upload · {}", status::human(live.as_ref().map(|l| l.pending_bytes).unwrap_or(0)))
            } else {
                model::used_text(live.as_ref())
            };
            let drive = acc.drive();
            list = list.child(
                h_flex()
                    .id(SharedString::from(format!("p-{}", acc.id)))
                    .gap_3()
                    .px_3()
                    .py_2()
                    .rounded(RADIUS_SM)
                    .hover(move |s| s.bg(hover))
                    .child(drive_glyph(acc, 32., &p))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(
                                h_flex()
                                    .justify_between()
                                    .gap_2()
                                    .child(div().text_sm().text_color(p.text).truncate().child(drive_name(acc)))
                                    .child(state_label(state, &p)),
                            )
                            .child(usage_bar(model::used_fraction(live.as_ref()), &p))
                            .child(div().text_xs().text_color(p.text_secondary).child(line)),
                    )
                    .on_click(move |_, window, cx| {
                        let d = drive.clone();
                        close_and(cx, window, move |_| {
                            let root = format!("{d}\\");
                            if !super::open_explorer(Some(&root)) {
                                super::reveal(&root);
                            }
                        });
                    }),
            );
        }
        if accounts.is_empty() {
            list = list.child(div().p_4().text_sm().text_color(p.text_secondary).child("No drives yet."));
        }

        v_flex()
            .size_full()
            .bg(p.card_bg)
            .border_1()
            .border_color(p.border)
            .rounded(RADIUS)
            .overflow_hidden()
            .text_color(p.text)
            .child(
                h_flex()
                    .px_4()
                    .py_3()
                    .gap_3()
                    .items_center()
                    .child(icon(L::HardDrive, 20., p.accent))
                    .child(
                        v_flex()
                            .flex_1()
                            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child("MultiDrive"))
                            .child(div().text_xs().text_color(p.text_secondary).child(summary)),
                    )
                    .child(icon_button("p-settings", L::Settings, &p).on_click(|_, window, cx| {
                        close_and(cx, window, |cx| super::open_main(cx, Some(Page::Settings)))
                    })),
            )
            .child(hsep(&p))
            .child(div().id("p-list").flex_1().min_h_0().overflow_y_scroll().p_1().child(list))
            .child(hsep(&p))
            .child(
                h_flex()
                    .px_3()
                    .py_2()
                    .gap_2()
                    .items_center()
                    .text_xs()
                    .text_color(p.text_secondary)
                    .child(format!("↑ {}  ↓ {}", status::rate(up), status::rate(down)))
                    .child(div().flex_1())
                    .child(button("p-files", "Files", Some(L::FolderOpen), &p).on_click(|_, window, cx| {
                        close_and(cx, window, |cx| super::open_main(cx, Some(Page::Files(None))))
                    }))
                    .child(accent_button("p-open", "Open", None, &p).on_click(|_, window, cx| {
                        close_and(cx, window, |cx| super::open_main(cx, Some(Page::Drives)))
                    })),
            )
            .when(false, |d| d)
    }
}
