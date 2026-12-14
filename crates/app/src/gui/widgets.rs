//! Fluent controls drawn the rustyfiles way: quiet fills, 1 px strokes,
//! 4 / 6 / 8 px corners, accent only where it means something.

use gpui_kit::assets::IconName as L;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::model::DriveState;
use super::theme::{icon, Palette, RADIUS, RADIUS_SM, RADIUS_XS};
use crate::accounts::{Account, Kind as AccKind};

/// Fluent standard button: label (and optional icon), 32 px high.
pub fn button(id: impl Into<ElementId>, label: impl Into<SharedString>, ic: Option<L>, p: &Palette) -> Stateful<Div> {
    let (hover, pressed) = (p.tile_hover, p.pressed);
    h_flex()
        .id(id.into())
        .h(px(32.))
        .px_3()
        .gap_2()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(RADIUS_XS)
        .bg(p.button_bg)
        .border_1()
        .border_color(p.button_border)
        .text_sm()
        .text_color(p.text)
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .active(move |s| s.bg(pressed))
        .when_some(ic, |d, i| d.child(icon(i, 16., p.text)))
        .child(label.into())
}

/// Fluent accent button.
pub fn accent_button(id: impl Into<ElementId>, label: impl Into<SharedString>, ic: Option<L>, p: &Palette) -> Stateful<Div> {
    let a = p.accent;
    h_flex()
        .id(id.into())
        .h(px(32.))
        .px_3()
        .gap_2()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(RADIUS_XS)
        .bg(a)
        .text_sm()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(p.accent_text)
        .cursor_pointer()
        .hover(move |s| s.bg(a.opacity(0.9)))
        .active(move |s| s.bg(a.opacity(0.8)))
        .when_some(ic, |d, i| d.child(icon(i, 16., p.accent_text)))
        .child(label.into())
}

/// A disabled-looking copy of any button.
pub fn disabled(d: Stateful<Div>, on: bool) -> Stateful<Div> {
    if on {
        d.opacity(0.4).cursor_default()
    } else {
        d
    }
}

/// Square ghost icon button (toolbar, nav row).
pub fn icon_button(id: impl Into<ElementId>, ic: L, p: &Palette) -> Stateful<Div> {
    let (hover, pressed) = (p.hover, p.pressed);
    div()
        .id(id.into())
        .size(px(32.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(RADIUS_SM)
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .active(move |s| s.bg(pressed))
        .child(icon(ic, 16., p.text))
}

/// Command bar button: icon, optional label, ghost.
pub fn command(id: impl Into<ElementId>, ic: L, label: Option<&str>, p: &Palette) -> Stateful<Div> {
    let (hover, pressed) = (p.hover, p.pressed);
    h_flex()
        .id(id.into())
        .h(px(32.))
        .px(px(if label.is_some() { 10. } else { 8. }))
        .gap_2()
        .flex_none()
        .items_center()
        .rounded(RADIUS_XS)
        .text_sm()
        .text_color(p.text)
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .active(move |s| s.bg(pressed))
        .child(icon(ic, 16., p.text))
        .when_some(label.map(str::to_string), |d, l| d.child(l))
}

/// 1 px vertical separator in a command bar.
pub fn vsep(p: &Palette) -> Div {
    div().w(px(1.)).h(px(20.)).mx_1().bg(p.divider)
}

pub fn hsep(p: &Palette) -> Div {
    div().h(px(1.)).w_full().bg(p.divider)
}

/// Card on the content layer.
pub fn card(p: &Palette) -> Div {
    div().bg(p.tile_bg).border_1().border_color(p.border).rounded(RADIUS)
}

/// Windows Settings style row: icon, title + description, control on the right.
pub fn setting_row(p: &Palette, ic: L, title: &str, desc: &str, control: impl IntoElement) -> Div {
    h_flex()
        .min_h(px(68.))
        .px_4()
        .py_3()
        .gap_4()
        .items_center()
        .child(icon(ic, 20., p.text))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap_0p5()
                .child(div().text_sm().text_color(p.text).child(title.to_string()))
                .when(!desc.is_empty(), |d| d.child(div().text_xs().text_color(p.text_secondary).child(desc.to_string()))),
        )
        .child(control)
}

/// Small section caption ("Drives", "Pinned").
pub fn caption(p: &Palette, text: &str) -> Div {
    div().px_3().pt_3().pb_1().text_xs().text_color(p.text_tertiary).child(text.to_string())
}

pub fn page_title(p: &Palette, text: &str) -> Div {
    div().text_2xl().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(text.to_string())
}

/// Explorer's drive usage bar: accent, red when nearly full.
pub fn usage_bar(fraction: f32, p: &Palette) -> Div {
    let f = fraction.clamp(0.0, 1.0);
    let color = if f > 0.9 { p.danger } else { p.accent };
    div()
        .w_full()
        .h(px(6.))
        .rounded_full()
        .bg(p.hover)
        .child(div().h_full().rounded_full().bg(color).w(relative(if f > 0.0 { f.max(0.015) } else { 0.0 })))
}

pub fn state_color(state: DriveState, p: &Palette) -> Hsla {
    match state {
        DriveState::Disabled => p.text_tertiary,
        DriveState::Starting => p.warning,
        DriveState::UpToDate => p.success,
        DriveState::Uploading => p.accent,
        DriveState::Error => p.danger,
    }
}

/// Dot + text, e.g. "● Up to date".
pub fn state_label(state: DriveState, p: &Palette) -> Div {
    let c = state_color(state, p);
    h_flex()
        .gap_1p5()
        .items_center()
        .child(div().size(px(7.)).rounded_full().bg(c))
        .child(div().text_xs().text_color(p.text_secondary).child(state.text()))
}

pub fn service_color(acc: &Account) -> Hsla {
    match acc.kind {
        AccKind::Hf { .. } => super::theme::hex(0xFFD21E),
        AccKind::Tg { .. } => super::theme::hex(0x2AABEE),
    }
}

pub fn service_name(acc: &Account) -> &'static str {
    match acc.kind {
        AccKind::Hf { .. } => "Hugging Face",
        AccKind::Tg { .. } => "Telegram",
    }
}

/// Drive icon with a small service dot, as a "This PC" tile glyph.
pub fn drive_glyph(acc: &Account, size: f32, p: &Palette) -> Div {
    div()
        .relative()
        .size(px(size))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .child(icon(L::HardDrive, size * 0.9, p.text_secondary))
        .child(
            div()
                .absolute()
                .right(px(-1.))
                .bottom(px(size * 0.06))
                .size(px((size * 0.34).max(7.)))
                .rounded_full()
                .border_2()
                .border_color(p.card_bg)
                .bg(service_color(acc)),
        )
}

/// "HF Work (U:)" as Explorer names drives.
pub fn drive_name(acc: &Account) -> String {
    format!("{} ({}:)", acc.label, acc.letter)
}

/// The selection marker of rustyfiles' lists: a short accent bar on the left edge.
pub fn selection_pill(p: &Palette) -> Div {
    div().absolute().left(px(0.)).top(px(8.)).bottom(px(8.)).w(px(3.)).rounded(px(1.5)).bg(p.accent)
}

/// Text input frame (Fluent text box: bottom accent line when focused is drawn by the kit).
pub fn field(p: &Palette, label: &str, hint: &str, input: impl IntoElement) -> Div {
    v_flex()
        .gap_1p5()
        .child(div().text_sm().text_color(p.text).child(label.to_string()))
        .child(input)
        .when(!hint.is_empty(), |d| d.child(div().text_xs().text_color(p.text_tertiary).child(hint.to_string())))
}

/// Info bar (Fluent InfoBar): coloured left edge, icon, message.
pub fn info_bar(p: &Palette, severity: Severity, text: impl Into<SharedString>) -> Div {
    let (c, ic) = match severity {
        Severity::Error => (p.danger, L::CircleAlert),
        Severity::Warning => (p.warning, L::CircleAlert),
        Severity::Success => (p.success, L::Check),
        Severity::Info => (p.accent, L::Info),
    };
    h_flex()
        .relative()
        .gap_3()
        .px_4()
        .py_2p5()
        .items_center()
        .rounded(RADIUS_SM)
        .bg(c.opacity(0.12))
        .border_1()
        .border_color(c.opacity(0.35))
        .child(icon(ic, 16., c))
        .child(div().flex_1().text_sm().text_color(p.text).child(text.into()))
}

#[derive(Clone, Copy)]
pub enum Severity {
    Error,
    Warning,
    Success,
    Info,
}

/// Progress of an operation: always the accent colour.
pub fn progress_bar(fraction: f32, p: &Palette) -> Div {
    let f = fraction.clamp(0.0, 1.0);
    div()
        .w_full()
        .h(px(4.))
        .rounded_full()
        .bg(p.hover)
        .child(div().h_full().rounded_full().bg(p.accent).w(relative(f)))
}

/// The MultiDrive logo (tools/brand/make_logo.py), `size` px square.
pub fn logo(size: f32) -> impl IntoElement {
    static LOGO: std::sync::OnceLock<std::sync::Arc<Image>> = std::sync::OnceLock::new();
    let image = LOGO
        .get_or_init(|| std::sync::Arc::new(Image::from_bytes(ImageFormat::Png, include_bytes!("../../res/logo-256.png").to_vec())))
        .clone();
    img(image).size(px(size)).flex_none()
}
