//! Small window above the tray icon: every drive at a glance, like the
//! Google Drive tray panel. Closes when it loses focus.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{h_flex, v_flex, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::model::{self, Model};
use super::widgets::*;
use super::{theme, Page};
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
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let m = self.model.read(cx);
        let (up, down) = m.total_speed();
        let summary = m.busy.clone().unwrap_or_else(|| m.summary());
        let accounts = m.accounts.clone();

        let mut list = v_flex().gap_2();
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
            let id = acc.id.clone();
            list = list.child(
                h_flex()
                    .id(SharedString::from(format!("p-{}", acc.id)))
                    .gap_3()
                    .p_2p5()
                    .rounded_lg()
                    .cursor_pointer()
                    .hover(|d| d.bg(theme::card_hover()))
                    .child(drive_badge(acc, false))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(
                                h_flex()
                                    .justify_between()
                                    .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).truncate().child(acc.label.clone()))
                                    .child(div().text_xs().text_color(state_color(state)).child(state.text())),
                            )
                            .child(bar(model::used_fraction(live.as_ref()), kind_color(acc)))
                            .child(div().text_xs().text_color(theme::muted()).child(line)),
                    )
                    .on_click(move |_, window, cx| {
                        let d = drive.clone();
                        let _ = &id;
                        close_and(cx, window, move |_| super::reveal(&format!("{d}\\")));
                    }),
            );
        }
        if accounts.is_empty() {
            list = list.child(div().p_4().child(subtle("No drives yet.")));
        }

        v_flex()
            .size_full()
            .bg(theme::panel())
            .border_1()
            .border_color(theme::border())
            .rounded_xl()
            .overflow_hidden()
            .text_color(theme::text())
            .child(
                h_flex()
                    .px_4()
                    .py_3()
                    .gap_3()
                    .border_b_1()
                    .border_color(theme::border())
                    .child(icon(IconName::HardDrive, theme::sky()))
                    .child(
                        v_flex()
                            .flex_1()
                            .child(div().font_weight(FontWeight::BOLD).child("MultiDrive"))
                            .child(div().text_xs().text_color(theme::muted()).child(summary)),
                    )
                    .child(
                        Button::new("p-settings")
                            .icon(IconName::Settings)
                            .ghost()
                            .small()
                            .on_click(|_, window, cx| close_and(cx, window, |cx| super::open_main(cx, Some(Page::Settings)))),
                    ),
            )
            .child(div().id("p-list").flex_1().min_h_0().overflow_y_scroll().p_2().child(list))
            .child(
                h_flex()
                    .px_4()
                    .py_2()
                    .gap_4()
                    .border_t_1()
                    .border_color(theme::border())
                    .text_xs()
                    .text_color(theme::muted())
                    .child(h_flex().gap_1().child(icon(IconName::ArrowUp, theme::sky()).xsmall()).child(status::rate(up)))
                    .child(h_flex().gap_1().child(icon(IconName::ArrowDown, theme::violet()).xsmall()).child(status::rate(down)))
                    .child(div().flex_1())
                    .child(
                        Button::new("p-files")
                            .icon(IconName::FolderOpen)
                            .label("Files")
                            .ghost()
                            .small()
                            .on_click(|_, window, cx| close_and(cx, window, |cx| super::open_main(cx, Some(Page::Files(None))))),
                    )
                    .child(
                        Button::new("p-open")
                            .label("Open MultiDrive")
                            .primary()
                            .small()
                            .on_click(|_, window, cx| close_and(cx, window, |cx| super::open_main(cx, Some(Page::Drives)))),
                    ),
            )
            .when(false, |d| d)
    }
}
