//! MultiDrive look: Windows 11 Fluent surfaces over Mica, the same palette,
//! metrics and icon glyphs as rustyfiles.
//!
//! Palette values, metrics and the Segoe Fluent glyph table are taken from
//! rustyfiles (https://github.com/gelenmedya/rustyfiles), Copyright (c) 2026
//! Özer Güzel (gelenmedya), MIT License. See NOTICE.md.

use gpui_kit::assets::IconName as L;
use gpui_kit::component::theme::{Theme, ThemeMode};
use gpui_kit::component::Icon;
use gpui_kit::*;

#[derive(Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    /// Window background over Mica (semi-transparent so the backdrop shows through).
    pub window_bg: Hsla,
    /// The content layer (file list, pages).
    pub content_bg: Hsla,
    /// Menus, dialogs, flyouts: opaque.
    pub card_bg: Hsla,
    /// Cards on the content layer (drive tiles, settings rows).
    pub tile_bg: Hsla,
    pub tile_hover: Hsla,
    pub border: Hsla,
    pub divider: Hsla,
    pub text: Hsla,
    pub text_secondary: Hsla,
    pub text_tertiary: Hsla,
    pub accent: Hsla,
    pub accent_text: Hsla,
    pub hover: Hsla,
    pub pressed: Hsla,
    pub selection: Hsla,
    pub danger: Hsla,
    pub success: Hsla,
    pub warning: Hsla,
    /// Fluent "standard button" fill and stroke.
    pub button_bg: Hsla,
    pub button_border: Hsla,
    pub input_bg: Hsla,
    /// Raised surfaces: the tab, the selected sidebar place.
    pub raised: Hsla,
    /// Sidebar and tab icons (the orange family).
    pub icon_tint: Hsla,
}

pub fn hex(c: u32) -> Hsla {
    rgb(c).into()
}

pub fn hexa(c: u32, a: f32) -> Hsla {
    let mut h: Hsla = rgb(c).into();
    h.a = a;
    h
}

/// Brand orange and its family.
pub const ORANGE: u32 = 0xFF6A1A;
pub const ORANGE_LIGHT: u32 = 0xFF8A47;
pub const ORANGE_DARK: u32 = 0xC2410C;

pub const RADIUS: Pixels = px(8.);
pub const RADIUS_SM: Pixels = px(6.);
pub const RADIUS_XS: Pixels = px(4.);
pub const ROW_H: Pixels = px(30.);
pub const TITLEBAR_H: Pixels = px(40.);
pub const SIDEBAR_W: Pixels = px(240.);

impl Palette {
    pub fn dark() -> Self {
        // MultiDrive orange (the rustyfiles brand colour), lighter on dark.
        let accent = ORANGE_LIGHT;
        Palette {
            dark: true,
            window_bg: hexa(0x202020, if cfg!(windows) { 0.40 } else { 1.0 }),
            content_bg: hexa(0x141414, 0.45),
            card_bg: hex(0x2C2C2C),
            tile_bg: hexa(0xFFFFFF, 0.0512),
            tile_hover: hexa(0xFFFFFF, 0.0837),
            border: hexa(0xFFFFFF, 0.08),
            divider: hexa(0xFFFFFF, 0.07),
            text: hexa(0xFFFFFF, 0.94),
            text_secondary: hexa(0xFFFFFF, 0.70),
            text_tertiary: hexa(0xFFFFFF, 0.46),
            accent: hex(accent),
            accent_text: hexa(0x000000, 0.90),
            hover: hexa(0xFFFFFF, 0.06),
            pressed: hexa(0xFFFFFF, 0.10),
            selection: hexa(0xFFFFFF, 0.085),
            danger: hex(0xFF99A4),
            success: hex(0x6CCB5F),
            warning: hex(0xFCE100),
            button_bg: hexa(0xFFFFFF, 0.0605),
            button_border: hexa(0xFFFFFF, 0.093),
            input_bg: hexa(0xFFFFFF, 0.0605),
            raised: hexa(0xFFFFFF, 0.09),
            icon_tint: hex(ORANGE_LIGHT),
        }
    }

    pub fn light() -> Self {
        let accent = ORANGE;
        Palette {
            dark: false,
            window_bg: hexa(0xE9E9E9, if cfg!(windows) { 0.30 } else { 1.0 }),
            content_bg: hexa(0xF5F5F5, if cfg!(windows) { 0.55 } else { 1.0 }),
            card_bg: hex(0xF9F9F9),
            tile_bg: hexa(0xFFFFFF, 0.70),
            tile_hover: hexa(0xF9F9F9, 0.50),
            border: hexa(0x000000, 0.07),
            divider: hexa(0x000000, 0.07),
            text: hexa(0x000000, 0.90),
            text_secondary: hexa(0x000000, 0.62),
            text_tertiary: hexa(0x000000, 0.45),
            accent: hex(accent),
            accent_text: hex(0xFFFFFF),
            hover: hexa(0x000000, 0.04),
            pressed: hexa(0x000000, 0.07),
            selection: hexa(0x000000, 0.06),
            danger: hex(0xC42B1C),
            success: hex(0x0F7B0F),
            warning: hex(0x9D5D00),
            button_bg: hexa(0xFFFFFF, 0.70),
            button_border: hexa(0x000000, 0.0578),
            input_bg: hexa(0xFFFFFF, 0.70),
            raised: hexa(0xFFFFFF, 0.85),
            icon_tint: hex(ORANGE),
        }
    }

    /// As chosen in Settings (Light by default), or as Windows is set.
    pub fn for_window(window: &Window) -> Self {
        if let Some(t) = forced() {
            return t;
        }
        match pref() {
            ThemePref::Light => return Self::light(),
            ThemePref::Dark => return Self::dark(),
            ThemePref::System => {}
        }
        match window.appearance() {
            WindowAppearance::Light | WindowAppearance::VibrantLight => Self::light(),
            _ => Self::dark(),
        }
    }

    pub fn for_app(cx: &App) -> Self {
        if let Some(t) = forced() {
            return t;
        }
        match pref() {
            ThemePref::Light => return Self::light(),
            ThemePref::Dark => return Self::dark(),
            ThemePref::System => {}
        }
        match cx.window_appearance() {
            WindowAppearance::Light | WindowAppearance::VibrantLight => Self::light(),
            _ => Self::dark(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ThemePref {
    Light,
    Dark,
    System,
}

static PREF: std::sync::RwLock<Option<ThemePref>> = std::sync::RwLock::new(None);

fn pref_file() -> std::path::PathBuf {
    crate::accounts::data_dir().join("theme.txt")
}

/// The theme chosen in Settings (saved in theme.txt; Light when unset).
pub fn pref() -> ThemePref {
    if let Some(p) = *PREF.read().unwrap_or_else(|e| e.into_inner()) {
        return p;
    }
    let p = match std::fs::read_to_string(pref_file()).unwrap_or_default().trim() {
        "dark" => ThemePref::Dark,
        "system" => ThemePref::System,
        _ => ThemePref::Light,
    };
    *PREF.write().unwrap_or_else(|e| e.into_inner()) = Some(p);
    p
}

pub fn set_pref(p: ThemePref, cx: &mut App) {
    *PREF.write().unwrap_or_else(|e| e.into_inner()) = Some(p);
    let _ = std::fs::create_dir_all(crate::accounts::data_dir());
    let _ = std::fs::write(
        pref_file(),
        match p {
            ThemePref::Light => "light",
            ThemePref::Dark => "dark",
            ThemePref::System => "system",
        },
    );
    apply(cx);
    cx.refresh_windows();
}

/// MULTIDRIVE_THEME=dark|light overrides everything (screenshots).
fn forced() -> Option<Palette> {
    match std::env::var("MULTIDRIVE_THEME").ok()?.as_str() {
        "dark" => Some(Palette::dark()),
        "light" => Some(Palette::light()),
        _ => None,
    }
}

/// Icon tint per file category (as rustyfiles' `kind_color`).
pub fn kind_color(kind: Kind, dark: bool) -> Hsla {
    let c = match kind {
        Kind::Folder => 0xF2B33D,
        Kind::Image => 0xAF52DE,
        Kind::Video => 0xFF375F,
        Kind::Audio => 0xFF9F0A,
        Kind::Archive => 0xA2845E,
        Kind::Code => 0x30B0C7,
        Kind::Document => 0x0A84FF,
        Kind::Spreadsheet => 0x30D158,
        Kind::Pdf => 0xFF453A,
        Kind::Executable => 0x5E5CE6,
        Kind::Text => 0x7D8FB3,
        Kind::Other => 0x8E8E93,
    };
    let mut h = hex(c);
    if !dark && kind == Kind::Folder {
        h.l *= 0.92;
    }
    h
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Folder,
    Image,
    Video,
    Audio,
    Archive,
    Code,
    Document,
    Spreadsheet,
    Pdf,
    Executable,
    Text,
    Other,
}

impl Kind {
    pub fn of(name: &str, is_dir: bool) -> Kind {
        if is_dir {
            return Kind::Folder;
        }
        let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
        match ext.as_str() {
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg" | "ico" | "heic" | "tif" | "tiff" | "psd" | "exr" => Kind::Image,
            "mp4" | "mkv" | "mov" | "avi" | "webm" | "wmv" | "m4v" => Kind::Video,
            "mp3" | "wav" | "flac" | "m4a" | "ogg" | "aac" | "opus" => Kind::Audio,
            "zip" | "rar" | "7z" | "tar" | "gz" | "xz" | "bz2" | "zst" => Kind::Archive,
            "rs" | "py" | "js" | "ts" | "tsx" | "jsx" | "go" | "c" | "cpp" | "h" | "java" | "kt" | "cs" | "html" | "css" | "json"
            | "toml" | "yaml" | "yml" | "xml" | "sh" | "ps1" | "bat" | "sql" | "dart" => Kind::Code,
            "doc" | "docx" | "odt" | "rtf" | "ppt" | "pptx" | "key" => Kind::Document,
            "xls" | "xlsx" | "xlsm" | "csv" | "ods" => Kind::Spreadsheet,
            "pdf" => Kind::Pdf,
            "exe" | "msi" | "apk" | "dll" | "appimage" | "dmg" => Kind::Executable,
            "txt" | "md" | "log" | "ini" | "cfg" => Kind::Text,
            _ => Kind::Other,
        }
    }

    pub fn icon(self) -> L {
        match self {
            Kind::Folder => L::Folder,
            Kind::Image => L::Image,
            Kind::Video => L::Film,
            Kind::Audio => L::FileMusic,
            Kind::Archive => L::FileArchive,
            Kind::Code => L::FileCode,
            Kind::Document => L::FileText,
            Kind::Spreadsheet => L::FileSpreadsheet,
            Kind::Pdf => L::FileText,
            Kind::Executable => L::AppWindow,
            Kind::Text => L::FileText,
            Kind::Other => L::File,
        }
    }

    /// "File folder", "PNG File" … as Explorer's Type column.
    pub fn type_label(name: &str, is_dir: bool) -> String {
        if is_dir {
            return "File folder".into();
        }
        match name.rsplit_once('.') {
            Some((_, e)) if !e.is_empty() && e.len() <= 8 => match e.to_ascii_lowercase().as_str() {
                "pdf" => "PDF Document".into(),
                "txt" => "Text Document".into(),
                _ => format!("{} File", e.to_ascii_uppercase()),
            },
            _ => "File".into(),
        }
    }
}

// ------------------------------------------------------------------ icons

/// Segoe Fluent Icons on Windows 11, Segoe MDL2 Assets on Windows 10.
#[cfg(windows)]
fn glyph_font() -> &'static str {
    static F: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();
    F.get_or_init(|| {
        let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
        if std::path::Path::new(&windir).join("Fonts").join("SegoeIcons.ttf").exists() {
            "Segoe Fluent Icons"
        } else {
            "Segoe MDL2 Assets"
        }
    })
}

/// The Windows glyph for a Lucide icon (the rustyfiles table, extended).
pub fn glyph(icon: &L) -> Option<char> {
    let path = icon.path();
    let name = path.strip_prefix("icons/")?.strip_suffix(".svg")?;
    let g = match name {
        "arrow-left" => 0xE72B,
        "arrow-right" => 0xE72A,
        "arrow-up" => 0xE74A,
        "arrow-down-up" | "arrow-up-down" => 0xE8CB,
        "chevron-down" => 0xE70D,
        "chevron-right" => 0xE76C,
        "circle-plus" | "plus" => 0xE710,
        "copy" => 0xE8C8,
        "ellipsis" => 0xE712,
        "folder-plus" => 0xE8F4,
        "house" => 0xE80F,
        "layout-grid" => 0xECA5,
        "list" => 0xE8FD,
        "list-filter" => 0xE71C,
        "panel-right" => 0xEA4C,
        "panel-left" => 0xE700,
        "share-2" => 0xE72D,
        "text-cursor-input" | "pencil" => 0xE8AC,
        "trash" | "trash-2" => 0xE74D,
        "rotate-cw" | "refresh-cw" => 0xE72C,
        "search" => 0xE721,
        "settings" => 0xE713,
        "upload" => 0xE898,
        "download" => 0xE896,
        "external-link" => 0xE8A7,
        "hard-drive" => 0xEDA2,
        "info" => 0xE946,
        "activity" => 0xE9D9,
        "play" => 0xE768,
        "pause" => 0xE769,
        "x" => 0xE711,
        "check" => 0xE73E,
        "circle-alert" => 0xE7BA,
        "cloud" => 0xE753,
        "folder-open" => 0xE838,
        "power" => 0xE7E8,
        "lock" => 0xE72E,
        _ => return None,
    };
    char::from_u32(g)
}

/// An icon of `size` px: the Windows glyph where one exists, else Lucide.
pub fn icon(name: L, size: f32, color: Hsla) -> AnyElement {
    #[cfg(windows)]
    if let Some(g) = glyph(&name) {
        return div()
            .size(px(size))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .font_family(glyph_font())
            .text_size(px(size))
            .line_height(px(size))
            .text_color(color)
            .child(g.to_string())
            .into_any_element();
    }
    Icon::new(name).size(px(size)).text_color(color).into_any_element()
}

/// Lucide only (file-type icons keep their colourful symbols).
pub fn lucide(name: L, size: f32, color: Hsla) -> AnyElement {
    Icon::new(name).size(px(size)).text_color(color).into_any_element()
}

/// Kit components (inputs, switches, spinners) in the same colours.
pub fn apply(cx: &mut App) {
    let p = Palette::for_app(cx);
    Theme::change(if p.dark { ThemeMode::Dark } else { ThemeMode::Light }, None, cx);
    let t = Theme::global_mut(cx);
    t.background = p.card_bg;
    t.foreground = p.text;
    t.border = p.border;
    t.input = p.button_border;
    t.muted = p.tile_bg;
    t.muted_foreground = p.text_secondary;
    t.primary = p.accent;
    t.primary_foreground = p.accent_text;
    t.primary_hover = p.accent.opacity(0.9);
    t.primary_active = p.accent.opacity(0.8);
    t.accent = p.hover;
    t.accent_foreground = p.text;
    t.popover = p.card_bg;
    t.popover_foreground = p.text;
    t.list_hover = p.hover;
    t.list_active = p.selection;
    t.ring = p.accent;
    t.selection = p.accent.opacity(0.35);
    t.secondary = p.button_bg;
    t.secondary_hover = p.tile_hover;
    t.success = p.success;
    t.warning = p.warning;
    t.danger = p.danger;
    t.info = p.accent;
    t.radius = RADIUS_XS;
    t.font_size = px(14.);
    t.switch = p.text_tertiary;
    t.switch_thumb = hex(0xFFFFFF);
    // Components read the token copies of these colours.
    t.tokens.primary = p.accent.into();
    t.tokens.primary_foreground = p.accent_text.into();
    t.tokens.primary_hover = p.accent.opacity(0.9).into();
    t.tokens.primary_active = p.accent.opacity(0.8).into();
    t.tokens.switch = p.text_tertiary.into();
    t.tokens.switch_thumb = hex(0xFFFFFF).into();
    t.tokens.ring = p.accent.into();
    t.tokens.input = p.button_border.into();
    t.tokens.border = p.border.into();
    t.tokens.background = p.card_bg.into();
    t.tokens.foreground = p.text.into();
    t.tokens.selection = p.accent.opacity(0.35).into();
}
