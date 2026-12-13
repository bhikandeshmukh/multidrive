//! MultiDrive colours: the dark navy palette of the project banner.

use gpui_kit::component::theme::{Theme, ThemeMode};
use gpui_kit::{rgb, App, Hsla};

pub fn c(hex: u32) -> Hsla {
    rgb(hex).into()
}

pub fn bg() -> Hsla {
    c(0x0b1120)
}
pub fn panel() -> Hsla {
    c(0x0f172a)
}
pub fn card() -> Hsla {
    c(0x131c31)
}
pub fn card_hover() -> Hsla {
    c(0x1a2540)
}
pub fn border() -> Hsla {
    c(0x1e293b)
}
pub fn text() -> Hsla {
    c(0xe2e8f0)
}
pub fn muted() -> Hsla {
    c(0x94a3b8)
}
pub fn faint() -> Hsla {
    c(0x64748b)
}
pub fn sky() -> Hsla {
    c(0x38bdf8)
}
pub fn violet() -> Hsla {
    c(0xa78bfa)
}
pub fn green() -> Hsla {
    c(0x22c55e)
}
pub fn amber() -> Hsla {
    c(0xf59e0b)
}
pub fn red() -> Hsla {
    c(0xef4444)
}
/// Hugging Face yellow.
pub fn hf() -> Hsla {
    c(0xffd21e)
}
/// Telegram blue.
pub fn tg() -> Hsla {
    c(0x2aabee)
}

/// Dark mode with the MultiDrive colours for every kit component.
pub fn apply(cx: &mut App) {
    Theme::change(ThemeMode::Dark, None, cx);
    let t = Theme::global_mut(cx);
    t.background = bg();
    t.foreground = text();
    t.border = border();
    t.input = border();
    t.muted = card();
    t.muted_foreground = muted();
    t.primary = sky();
    t.primary_foreground = c(0x0b1120);
    t.accent = card_hover();
    t.accent_foreground = text();
    t.popover = panel();
    t.sidebar = panel();
    t.sidebar_border = border();
    t.list_hover = card_hover();
    t.list_active = c(0x1e3a5f);
    t.ring = sky();
    t.selection = c(0x1e3a5f);
    t.secondary = card();
    t.success = green();
    t.warning = amber();
    t.danger = red();
    t.info = sky();
}
