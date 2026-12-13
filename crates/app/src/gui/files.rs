//! File browser for mounted drives: list / grid, search, preview, upload,
//! download, new folder, rename and delete. It works on the real drive
//! letter, so everything it does is exactly what File Explorer would do.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{h_flex, v_flex, Disableable as _, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::model::Model;
use super::theme;
use super::widgets::*;
use crate::status::human;

#[derive(Clone, Debug)]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
    pub size: u64,
    pub modified: Option<SystemTime>,
}

#[derive(Clone, Copy, PartialEq)]
enum View {
    List,
    Grid,
}

#[derive(Clone, PartialEq)]
enum Edit {
    None,
    NewFolder,
    Rename(PathBuf),
    ConfirmDelete(PathBuf),
}

pub struct FileBrowser {
    model: Entity<Model>,
    account: Option<String>,
    cwd: PathBuf,
    entries: Vec<Entry>,
    selected: Option<PathBuf>,
    view: View,
    loading: bool,
    working: Option<String>,
    message: Option<(String, bool)>,
    preview: Option<(PathBuf, String)>,
    search: Entity<InputState>,
    name_input: Entity<InputState>,
    edit: Edit,
    load_seq: u64,
    _subs: Vec<Subscription>,
}

const IMAGE_EXT: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "bmp", "svg"];
const TEXT_EXT: &[&str] = &["txt", "md", "csv", "json", "log", "py", "rs", "js", "ts", "html", "css", "xml", "yaml", "yml", "toml", "ini", "bat", "ps1", "sh"];

fn ext(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

fn file_icon(e: &Entry) -> (IconName, Hsla) {
    if e.is_dir {
        return (IconName::Folder, theme::sky());
    }
    let x = ext(&e.path);
    match x.as_str() {
        x if IMAGE_EXT.contains(&x) => (IconName::Image, theme::violet()),
        "mp4" | "mkv" | "mov" | "avi" | "webm" => (IconName::Film, theme::red()),
        "mp3" | "wav" | "flac" | "m4a" | "ogg" => (IconName::FileMusic, theme::amber()),
        "zip" | "rar" | "7z" | "tar" | "gz" => (IconName::FileArchive, theme::amber()),
        "xlsx" | "xls" | "csv" => (IconName::FileSpreadsheet, theme::green()),
        x if TEXT_EXT.contains(&x) => (IconName::FileText, theme::muted()),
        _ => (IconName::File, theme::muted()),
    }
}

fn when_text(t: Option<SystemTime>) -> String {
    let Some(t) = t else { return String::new() };
    let Ok(age) = SystemTime::now().duration_since(t) else { return "just now".into() };
    let s = age.as_secs();
    match s {
        0..=59 => "just now".into(),
        60..=3599 => format!("{} min ago", s / 60),
        3600..=86_399 => format!("{} h ago", s / 3600),
        86_400..=2_592_000 => format!("{} days ago", s / 86_400),
        _ => format!("{} months ago", s / 2_592_000),
    }
}

/// Reads a folder; folders first, then by name.
fn list_dir(dir: &Path) -> Result<Vec<Entry>, String> {
    let mut out = Vec::new();
    for item in std::fs::read_dir(dir).map_err(|e| format!("Cannot open {}: {e}", dir.display()))? {
        let Ok(item) = item else { continue };
        let name = item.file_name().to_string_lossy().to_string();
        if name == "$RECYCLE.BIN" || name == "System Volume Information" || name == "desktop.ini" {
            continue;
        }
        let meta = item.metadata().ok();
        out.push(Entry {
            path: item.path(),
            is_dir: meta.as_ref().map(|m| m.is_dir()).unwrap_or(false),
            size: meta.as_ref().map(|m| m.len()).unwrap_or(0),
            modified: meta.and_then(|m| m.modified().ok()),
            name,
        });
    }
    out.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    Ok(out)
}

/// Copies a file or a whole folder into `dest_dir`; returns bytes copied.
fn copy_into(src: &Path, dest_dir: &Path) -> Result<u64, String> {
    let name = src.file_name().ok_or("bad path")?;
    let dest = unique_path(&dest_dir.join(name));
    if src.is_dir() {
        std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
        let mut total = 0;
        for item in std::fs::read_dir(src).map_err(|e| e.to_string())? {
            let item = item.map_err(|e| e.to_string())?;
            total += copy_into(&item.path(), &dest)?;
        }
        Ok(total)
    } else {
        std::fs::copy(src, &dest).map_err(|e| format!("{}: {e}", src.display()))
    }
}

/// "a.txt" -> "a (2).txt" when it exists.
fn unique_path(p: &Path) -> PathBuf {
    if !p.exists() {
        return p.to_path_buf();
    }
    let stem = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let ext = p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let parent = p.parent().map(Path::to_path_buf).unwrap_or_default();
    (2..)
        .map(|n| parent.join(format!("{stem} ({n}){ext}")))
        .find(|c| !c.exists())
        .unwrap_or_else(|| p.to_path_buf())
}

impl FileBrowser {
    pub fn new(model: Entity<Model>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search this folder"));
        let name_input = cx.new(|cx| InputState::new(window, cx));
        let subs = vec![
            cx.subscribe(&search, |_, _, _: &InputEvent, cx| cx.notify()),
            cx.subscribe_in(&name_input, window, |this: &mut Self, _, ev: &InputEvent, _, cx| {
                if matches!(ev, InputEvent::PressEnter { .. }) {
                    this.commit_edit(cx);
                }
            }),
        ];
        FileBrowser {
            model,
            account: None,
            cwd: PathBuf::new(),
            entries: Vec::new(),
            selected: None,
            view: View::List,
            loading: false,
            working: None,
            message: None,
            preview: None,
            search,
            name_input,
            edit: Edit::None,
            load_seq: 0,
            _subs: subs,
        }
    }

    fn root(&self, cx: &App) -> Option<PathBuf> {
        let id = self.account.as_ref()?;
        let acc = self.model.read(cx).account(id)?;
        Some(PathBuf::from(format!("{}\\", acc.drive())))
    }

    /// Shows an account's drive (or keeps the current one / picks the first).
    pub fn open_account(&mut self, id: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let _ = window;
        let accounts = self.model.read(cx).accounts.clone();
        let id = id
            .or_else(|| self.account.clone().filter(|a| accounts.iter().any(|x| &x.id == a)))
            .or_else(|| accounts.iter().find(|a| a.enabled).map(|a| a.id.clone()));
        if id.is_some() && id == self.account && !self.cwd.as_os_str().is_empty() {
            self.reload(cx);
            return;
        }
        self.account = id;
        if let Some(root) = self.root(cx) {
            self.navigate(root, cx);
        } else {
            self.entries.clear();
            cx.notify();
        }
    }

    fn navigate(&mut self, dir: PathBuf, cx: &mut Context<Self>) {
        self.cwd = dir;
        self.selected = None;
        self.preview = None;
        self.edit = Edit::None;
        self.reload(cx);
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        self.loading = true;
        self.load_seq += 1;
        let seq = self.load_seq;
        let dir = self.cwd.clone();
        cx.notify();
        let task = cx.background_executor().spawn(async move { list_dir(&dir) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if this.load_seq != seq {
                    return;
                }
                this.loading = false;
                match result {
                    Ok(e) => this.entries = e,
                    Err(e) => {
                        this.entries.clear();
                        this.message = Some((e, true));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn go_up(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.root(cx) else { return };
        if self.cwd == root {
            return;
        }
        if let Some(parent) = self.cwd.parent() {
            self.navigate(parent.to_path_buf(), cx);
        }
    }

    fn open_entry(&mut self, e: &Entry, cx: &mut Context<Self>) {
        if e.is_dir {
            self.navigate(e.path.clone(), cx);
        } else {
            super::reveal(&e.path.to_string_lossy());
        }
    }

    fn select(&mut self, e: &Entry, cx: &mut Context<Self>) {
        self.selected = Some(e.path.clone());
        self.preview = None;
        if !e.is_dir && TEXT_EXT.contains(&ext(&e.path).as_str()) && e.size < 50_000_000 {
            let path = e.path.clone();
            let task = cx.background_executor().spawn(async move {
                use std::io::Read;
                let mut buf = vec![0u8; 8192];
                let n = std::fs::File::open(&path).and_then(|mut f| f.read(&mut buf)).unwrap_or(0);
                buf.truncate(n);
                String::from_utf8_lossy(&buf).to_string()
            });
            let path = e.path.clone();
            cx.spawn(async move |this, cx| {
                let text = task.await;
                let _ = this.update(cx, |this, cx| {
                    if this.selected.as_ref() == Some(&path) {
                        this.preview = Some((path, text));
                        cx.notify();
                    }
                });
            })
            .detach();
        }
        cx.notify();
    }

    /// Runs a file operation in the background, then reloads the folder.
    fn op(&mut self, what: &str, done: &str, cx: &mut Context<Self>, f: impl FnOnce() -> Result<(), String> + Send + 'static) {
        self.working = Some(what.to_string());
        self.message = None;
        cx.notify();
        let done = done.to_string();
        let task = cx.background_executor().spawn(async move { f() });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                this.working = None;
                this.message = Some(match result {
                    Ok(()) => (done, false),
                    Err(e) => (e, true),
                });
                this.reload(cx);
            });
        })
        .detach();
    }

    fn upload(&mut self, folders: bool, cx: &mut Context<Self>) {
        let dest = self.cwd.clone();
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: !folders,
            directories: folders,
            multiple: true,
            prompt: Some("Upload".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else { return };
            let _ = this.update(cx, |this, cx| {
                let n = paths.len();
                this.op(&format!("Copying {n} item(s) to the drive…"), "Copied. Uploads continue in the background.", cx, move || {
                    let mut bytes = 0;
                    for p in &paths {
                        bytes += copy_into(p, &dest)?;
                    }
                    let _ = bytes;
                    Ok(())
                });
            });
        })
        .detach();
    }

    fn download(&mut self, cx: &mut Context<Self>) {
        let Some(src) = self.selected.clone() else { return };
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Download here".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else { return };
            let Some(dest) = paths.into_iter().next() else { return };
            let _ = this.update(cx, |this, cx| {
                let done = format!("Saved to {}", dest.display());
                this.op("Downloading…", &done, cx, move || copy_into(&src, &dest).map(|_| ()));
            });
        })
        .detach();
    }

    fn start_edit(&mut self, edit: Edit, window: &mut Window, cx: &mut Context<Self>) {
        let value = match &edit {
            Edit::Rename(p) => p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
            Edit::NewFolder => "New folder".to_string(),
            _ => String::new(),
        };
        self.name_input.update(cx, |s, cx| {
            s.set_value(value, window, cx);
            s.focus(window, cx);
        });
        self.edit = edit;
        cx.notify();
    }

    fn commit_edit(&mut self, cx: &mut Context<Self>) {
        let name = self.name_input.read(cx).value().trim().to_string();
        let edit = std::mem::replace(&mut self.edit, Edit::None);
        if name.is_empty() || name.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|']) {
            if !matches!(edit, Edit::None) {
                self.message = Some(("Names cannot contain \\ / : * ? \" < > |".into(), true));
            }
            cx.notify();
            return;
        }
        match edit {
            Edit::NewFolder => {
                let p = self.cwd.join(&name);
                self.op("Creating folder…", "Folder created.", cx, move || std::fs::create_dir(&p).map_err(|e| e.to_string()));
            }
            Edit::Rename(old) => {
                let new = old.with_file_name(&name);
                self.op("Renaming…", "Renamed.", cx, move || std::fs::rename(&old, &new).map_err(|e| e.to_string()));
            }
            _ => cx.notify(),
        }
    }

    fn delete(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.edit = Edit::None;
        self.selected = None;
        self.preview = None;
        self.op("Deleting…", "Deleted from the drive (and from the cloud).", cx, move || {
            if path.is_dir() {
                std::fs::remove_dir_all(&path)
            } else {
                std::fs::remove_file(&path)
            }
            .map_err(|e| e.to_string())
        });
    }

    fn visible(&self, cx: &App) -> Vec<Entry> {
        let q = self.search.read(cx).value().to_lowercase();
        self.entries.iter().filter(|e| q.is_empty() || e.name.to_lowercase().contains(&q)).cloned().collect()
    }

    fn breadcrumbs(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut row = h_flex().gap_1().items_center().min_w_0().overflow_hidden();
        let Some(root) = self.root(cx) else { return row };
        let label_text = self
            .account
            .as_ref()
            .and_then(|id| self.model.read(cx).account(id))
            .map(|a| format!("{} ({})", a.label, a.drive()))
            .unwrap_or_default();
        let mut acc_path = root.clone();
        row = row.child(self.crumb("crumb-root".into(), label_text, root.clone(), cx));
        if let Ok(rel) = self.cwd.strip_prefix(&root) {
            for (i, part) in rel.components().enumerate() {
                acc_path = acc_path.join(part);
                row = row
                    .child(icon(IconName::ChevronRight, theme::faint()).xsmall())
                    .child(self.crumb(format!("crumb-{i}").into(), part.as_os_str().to_string_lossy().to_string(), acc_path.clone(), cx));
            }
        }
        row
    }

    fn crumb(&self, id: SharedString, text: String, path: PathBuf, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id(id)
            .px_1p5()
            .py_0p5()
            .rounded_md()
            .text_sm()
            .text_color(theme::text())
            .cursor_pointer()
            .hover(|d| d.bg(theme::card()))
            .child(text)
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.navigate(path.clone(), cx)))
    }

    fn row(&self, ix: usize, e: &Entry, cx: &mut Context<Self>) -> impl IntoElement {
        let selected = self.selected.as_ref() == Some(&e.path);
        let (ic, color) = file_icon(e);
        let entry = e.clone();
        h_flex()
            .id(("file-row", ix))
            .px_3()
            .py_2()
            .gap_3()
            .rounded_md()
            .cursor_pointer()
            .when(selected, |d| d.bg(theme::sky().opacity(0.12)))
            .when(!selected, |d| d.hover(|d| d.bg(theme::card())))
            .child(icon(ic, color).small())
            .child(div().flex_1().min_w_0().truncate().text_sm().child(e.name.clone()))
            .child(div().w(px(110.)).text_xs().text_color(theme::muted()).child(when_text(e.modified)))
            .child(
                div()
                    .w(px(90.))
                    .text_xs()
                    .text_right()
                    .text_color(theme::muted())
                    .child(if e.is_dir { "Folder".to_string() } else { human(e.size) }),
            )
            .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                if ev.click_count() >= 2 {
                    this.open_entry(&entry, cx);
                } else {
                    this.select(&entry, cx);
                }
            }))
    }

    fn tile(&self, ix: usize, e: &Entry, cx: &mut Context<Self>) -> impl IntoElement {
        let selected = self.selected.as_ref() == Some(&e.path);
        let (ic, color) = file_icon(e);
        let entry = e.clone();
        let is_image = !e.is_dir && IMAGE_EXT.contains(&ext(&e.path).as_str()) && e.size < 20_000_000;
        v_flex()
            .id(("file-tile", ix))
            .w(px(132.))
            .p_2()
            .gap_2()
            .rounded_lg()
            .items_center()
            .cursor_pointer()
            .border_1()
            .border_color(if selected { theme::sky().opacity(0.6) } else { theme::border() })
            .bg(if selected { theme::sky().opacity(0.08) } else { theme::card() })
            .hover(|d| d.bg(theme::card_hover()))
            .child(
                div()
                    .size(px(96.))
                    .rounded_md()
                    .overflow_hidden()
                    .bg(theme::bg())
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(if is_image {
                        img(e.path.clone()).size_full().object_fit(ObjectFit::Cover).into_any_element()
                    } else {
                        icon(ic, color).large().into_any_element()
                    }),
            )
            .child(div().w_full().text_xs().text_center().truncate().child(e.name.clone()))
            .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                if ev.click_count() >= 2 {
                    this.open_entry(&entry, cx);
                } else {
                    this.select(&entry, cx);
                }
            }))
    }

    fn details(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(sel) = self.selected.clone() else {
            return v_flex()
                .p_4()
                .gap_2()
                .child(label("DETAILS"))
                .child(subtle("Select a file to see it here. Double-click opens it."))
                .into_any_element();
        };
        let Some(e) = self.entries.iter().find(|e| e.path == sel).cloned() else { return div().into_any_element() };
        let (ic, color) = file_icon(&e);
        let x = ext(&e.path);
        let busy = self.working.is_some();
        let confirming = self.edit == Edit::ConfirmDelete(e.path.clone());
        v_flex()
            .p_4()
            .gap_3()
            .child(
                div()
                    .w_full()
                    .h(px(180.))
                    .rounded_lg()
                    .overflow_hidden()
                    .bg(theme::bg())
                    .border_1()
                    .border_color(theme::border())
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(if !e.is_dir && IMAGE_EXT.contains(&x.as_str()) {
                        img(e.path.clone()).size_full().object_fit(ObjectFit::Contain).into_any_element()
                    } else if let Some((_, text)) = self.preview.as_ref().filter(|(p, _)| p == &e.path) {
                        div()
                            .id("text-preview")
                            .size_full()
                            .p_2()
                            .overflow_y_scroll()
                            .font_family("Cascadia Code")
                            .text_xs()
                            .text_color(theme::muted())
                            .child(text.clone())
                            .into_any_element()
                    } else {
                        icon(ic, color).large().into_any_element()
                    }),
            )
            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(e.name.clone()))
            .child(stat("SIZE", if e.is_dir { "Folder".to_string() } else { human(e.size) }))
            .child(stat("MODIFIED", when_text(e.modified)))
            .child(
                v_flex()
                    .gap_2()
                    .pt_2()
                    .child(
                        Button::new("d-open")
                            .icon(IconName::ExternalLink)
                            .label(if e.is_dir { "Open folder" } else { "Open" })
                            .outline()
                            .w_full()
                            .on_click(cx.listener({
                                let e = e.clone();
                                move |this, _, _, cx| this.open_entry(&e, cx)
                            })),
                    )
                    .child(
                        Button::new("d-download")
                            .icon(IconName::Download)
                            .label("Download to…")
                            .outline()
                            .w_full()
                            .disabled(busy)
                            .on_click(cx.listener(|this, _, _, cx| this.download(cx))),
                    )
                    .child(
                        Button::new("d-rename")
                            .icon(IconName::Pencil)
                            .label("Rename")
                            .outline()
                            .w_full()
                            .disabled(busy)
                            .on_click(cx.listener({
                                let p = e.path.clone();
                                move |this, _, window, cx| this.start_edit(Edit::Rename(p.clone()), window, cx)
                            })),
                    )
                    .child(
                        Button::new("d-delete")
                            .icon(IconName::Trash)
                            .label(if confirming { "Click again to delete" } else { "Delete" })
                            .when(confirming, |b| b.danger())
                            .when(!confirming, |b| b.outline())
                            .w_full()
                            .disabled(busy)
                            .on_click(cx.listener({
                                let p = e.path.clone();
                                move |this, _, _, cx| {
                                    if this.edit == Edit::ConfirmDelete(p.clone()) {
                                        this.delete(p.clone(), cx);
                                    } else {
                                        this.edit = Edit::ConfirmDelete(p.clone());
                                        cx.notify();
                                    }
                                }
                            })),
                    )
                    .when(confirming, |d| d.child(div().text_xs().text_color(theme::amber()).child("Deleting here also deletes it from the bucket / channel."))),
            )
            .into_any_element()
    }
}

impl Render for FileBrowser {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let accounts = self.model.read(cx).accounts.clone();
        if self.account.is_none() || accounts.is_empty() {
            return v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .gap_3()
                .child(icon(IconName::FolderOpen, theme::faint()).large())
                .child(subtle(if accounts.is_empty() { "Add a drive first." } else { "Turn on a drive to browse it." }))
                .into_any_element();
        }
        let busy = self.working.is_some();
        let visible = self.visible(cx);
        let count = visible.len();

        // Drive tabs.
        let tabs = h_flex().gap_2().flex_wrap().children(accounts.iter().filter(|a| a.enabled).map(|a| {
            let on = self.account.as_deref() == Some(a.id.as_str());
            let id = a.id.clone();
            h_flex()
                .id(SharedString::from(format!("tab-{}", a.id)))
                .gap_2()
                .px_3()
                .py_1p5()
                .rounded_lg()
                .cursor_pointer()
                .border_1()
                .border_color(if on { kind_color(a).opacity(0.6) } else { theme::border() })
                .bg(if on { kind_color(a).opacity(0.1) } else { theme::card() })
                .child(div().text_xs().font_weight(FontWeight::BOLD).text_color(kind_color(a)).child(a.drive()))
                .child(div().text_sm().child(a.label.clone()))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.open_account(Some(id.clone()), window, cx)))
        }));

        let toolbar = h_flex()
            .gap_2()
            .child(Button::new("up").icon(IconName::ArrowUp).tooltip("Up one folder").ghost().on_click(cx.listener(|this, _, _, cx| this.go_up(cx))))
            .child(Button::new("refresh").icon(IconName::RefreshCw).tooltip("Refresh").ghost().on_click(cx.listener(|this, _, _, cx| this.reload(cx))))
            .child(div().flex_1().min_w_0().child(self.breadcrumbs(cx)))
            .child(div().w(px(220.)).child(Input::new(&self.search).cleanable(true).prefix(icon(IconName::Search, theme::faint()).small())))
            .child(
                Button::new("view")
                    .icon(if self.view == View::List { IconName::LayoutGrid } else { IconName::List })
                    .tooltip("Change view")
                    .ghost()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.view = if this.view == View::List { View::Grid } else { View::List };
                        cx.notify();
                    })),
            )
            .child(Button::new("new-folder").icon(IconName::FolderPlus).tooltip("New folder").outline().disabled(busy).on_click(cx.listener(|this, _, window, cx| this.start_edit(Edit::NewFolder, window, cx))))
            .child(Button::new("upload-folder").icon(IconName::Folder).label("Folder").outline().disabled(busy).on_click(cx.listener(|this, _, _, cx| this.upload(true, cx))))
            .child(Button::new("upload").icon(IconName::Upload).label("Upload").primary().disabled(busy).on_click(cx.listener(|this, _, _, cx| this.upload(false, cx))));

        let edit_bar = match &self.edit {
            Edit::NewFolder | Edit::Rename(_) => Some(
                h_flex()
                    .gap_2()
                    .p_2()
                    .rounded_lg()
                    .bg(theme::card())
                    .child(div().text_sm().text_color(theme::muted()).child(if self.edit == Edit::NewFolder { "New folder name" } else { "New name" }))
                    .child(div().flex_1().child(Input::new(&self.name_input)))
                    .child(Button::new("edit-ok").label("OK").primary().small().on_click(cx.listener(|this, _, _, cx| this.commit_edit(cx))))
                    .child(Button::new("edit-cancel").label("Cancel").ghost().small().on_click(cx.listener(|this, _, _, cx| {
                        this.edit = Edit::None;
                        cx.notify();
                    }))),
            ),
            _ => None,
        };

        let listing: AnyElement = if self.loading && self.entries.is_empty() {
            v_flex().size_full().items_center().justify_center().child(Spinner::new().color(theme::sky())).into_any_element()
        } else if count == 0 {
            v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .gap_2()
                .child(icon(IconName::FolderOpen, theme::faint()).large())
                .child(subtle("This folder is empty. Upload files or drop them on the drive in Explorer."))
                .into_any_element()
        } else if self.view == View::List {
            let rows = visible.clone();
            let view = cx.entity();
            uniform_list("file-list", count, move |range, _window, cx| {
                view.update(cx, |this, cx| range.map(|ix| this.row(ix, &rows[ix], cx).into_any_element()).collect::<Vec<_>>())
            })
            .size_full()
            .into_any_element()
        } else {
            div()
                .id("file-grid")
                .size_full()
                .overflow_y_scroll()
                .child(div().flex().flex_wrap().gap_3().p_1().children(visible.iter().enumerate().map(|(ix, e)| self.tile(ix, e, cx))))
                .into_any_element()
        };

        v_flex()
            .size_full()
            .gap_3()
            .child(h_flex().justify_between().child(heading("Files")).child(tabs))
            .child(toolbar)
            .when_some(edit_bar, |d, b| d.child(b))
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .gap_3()
                    .child(
                        card()
                            .flex_1()
                            .h_full()
                            .min_w_0()
                            .p_2()
                            .flex()
                            .flex_col()
                            .when(self.view == View::List, |d| {
                                d.child(
                                    h_flex()
                                        .px_3()
                                        .pb_2()
                                        .gap_3()
                                        .text_xs()
                                        .text_color(theme::faint())
                                        .child(div().w(px(16.)))
                                        .child(div().flex_1().child("NAME"))
                                        .child(div().w(px(110.)).child("MODIFIED"))
                                        .child(div().w(px(90.)).text_right().child("SIZE")),
                                )
                            })
                            .child(div().flex_1().min_h_0().child(listing)),
                    )
                    .child(card().w(px(260.)).h_full().flex_none().child(self.details(cx))),
            )
            .child(
                h_flex()
                    .gap_2()
                    .text_xs()
                    .text_color(theme::muted())
                    .when_some(self.working.clone(), |d, w| d.child(Spinner::new().xsmall().color(theme::sky())).child(w))
                    .when(self.working.is_none(), |d| {
                        d.child(format!("{count} item{}", if count == 1 { "" } else { "s" }))
                            .when_some(self.message.clone(), |d, (m, err)| {
                                d.child("·").child(div().text_color(if err { theme::red() } else { theme::green() }).child(m))
                            })
                    }),
            )
            .into_any_element()
    }
}
