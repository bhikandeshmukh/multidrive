//! Small building blocks shared by the windows.

use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex, Icon, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::model::DriveState;
use super::theme;
use crate::accounts::{Account, Kind};

pub fn icon(name: IconName, color: Hsla) -> Icon {
    Icon::new(name).text_color(color)
}

/// Rounded panel.
pub fn card() -> Div {
    div().bg(theme::card()).border_1().border_color(theme::border()).rounded_xl()
}

pub fn heading(text: impl Into<SharedString>) -> Div {
    div().text_xl().font_weight(FontWeight::BOLD).text_color(theme::text()).child(text.into())
}

pub fn subtle(text: impl Into<SharedString>) -> Div {
    div().text_sm().text_color(theme::muted()).child(text.into())
}

pub fn label(text: impl Into<SharedString>) -> Div {
    div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(theme::muted()).child(text.into())
}

/// Coloured dot + text.
pub fn state_chip(state: DriveState) -> Div {
    let color = state_color(state);
    h_flex()
        .gap_1p5()
        .px_2()
        .py_0p5()
        .rounded_full()
        .bg(color.opacity(0.12))
        .child(div().size_2().rounded_full().bg(color))
        .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(color).child(state.text()))
}

pub fn state_color(state: DriveState) -> Hsla {
    match state {
        DriveState::Disabled => theme::faint(),
        DriveState::Starting => theme::amber(),
        DriveState::UpToDate => theme::green(),
        DriveState::Uploading => theme::sky(),
        DriveState::Error => theme::red(),
    }
}

/// Square tile with the service logo colour and the drive letter.
pub fn drive_badge(acc: &Account, big: bool) -> Div {
    let color = kind_color(acc);
    let size = if big { px(48.) } else { px(34.) };
    div()
        .size(size)
        .flex_none()
        .rounded_lg()
        .bg(color.opacity(0.14))
        .border_1()
        .border_color(color.opacity(0.4))
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .text_color(color)
                .font_weight(FontWeight::BOLD)
                .when(big, |d| d.text_lg())
                .when(!big, |d| d.text_sm())
                .child(format!("{}:", acc.letter)),
        )
}

pub fn kind_color(acc: &Account) -> Hsla {
    match acc.kind {
        Kind::Hf { .. } => theme::hf(),
        Kind::Tg { .. } => theme::tg(),
    }
}

pub fn kind_icon(acc: &Account) -> IconName {
    match acc.kind {
        Kind::Hf { .. } => IconName::Bot,
        Kind::Tg { .. } => IconName::Send,
    }
}

/// Thin progress bar (0.0 ..= 1.0).
pub fn bar(fraction: f32, color: Hsla) -> Div {
    let f = fraction.clamp(0.0, 1.0);
    div()
        .w_full()
        .h(px(6.))
        .rounded_full()
        .bg(theme::border())
        .child(div().h_full().rounded_full().bg(color).w(relative(f.max(if f > 0.0 { 0.01 } else { 0.0 }))))
}

/// Label above a value.
pub fn stat(name: &str, value: impl Into<SharedString>) -> Div {
    v_flex()
        .gap_0p5()
        .child(label(name.to_string()))
        .child(div().text_sm().text_color(theme::text()).child(value.into()))
}

pub fn small_icon(name: IconName, color: Hsla) -> Icon {
    icon(name, color).small()
}
