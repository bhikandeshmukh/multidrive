//! File list of a mounted drive in the rustyfiles / File Explorer layout:
//! command bar, sortable details view (or grid), details pane and status bar.
//! It works on the real drive letter, so every action is what Explorer does.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use gpui_kit::assets::IconName as L;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{h_flex, v_flex, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::model::Model;
use super::theme::{icon, kind_color, lucide, Kind, Palette, RADIUS, RADIUS_SM, ROW_H};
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
    Details,
    Grid,
}

#[derive(Clone, Copy, PartialEq)]
enum Sort {
    Name,
    Modified,
    Type,
    Size,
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
    back: Vec<PathBuf>,
    forward: Vec<PathBuf>,
    entries: Vec<Entry>,
    selected: Option<PathBuf>,
    view: View,
    sort: Sort,
    sort_desc: bool,
    details_pane: bool,
    loading: bool,
    working: Option<String>,
    message: Option<(String, bool)>,
    preview: Option<(PathBuf, String)>,
    pub search: Entity<InputState>,
    name_input: Entity<InputState>,
    edit: Edit,
    load_seq: u64,
    _subs: Vec<Subscription>,
}

const IMAGE_EXT: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "bmp", "svg"];
const TEXT_EXT: &[&str] = &[
    "txt", "md", "csv", "json", "log", "py", "rs", "js", "ts", "html", "css", "xml", "yaml", "yml", "toml", "ini", "bat", "ps1", "sh",
];

fn ext(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// "2 h ago", "5 d ago", then a date, as rustyfiles shows Date modified.
fn when_text(t: Option<SystemTime>) -> String {
    let Some(t) = t else { return String::new() };
    let Ok(age) = SystemTime::now().duration_since(t) else { return "just now".into() };
    let s = age.as_secs();
    match s {
        0..=59 => "just now".into(),
        60..=3599 => format!("{} min ago", s / 60),
        3600..=86_399 => format!("{} h ago", s / 3600),
        86_400..=604_799 => format!("{} d ago", s / 86_400),
        _ => {
            let days = t.duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_secs() / 86_400).unwrap_or(0) as i64;
            let (y, m, d) = civil_from_days(days);
            format!("{d:02}.{m:02}.{y}")
        }
    }
}

/// Days since 1970-01-01 to (year, month, day).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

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
    Ok(out)
}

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

fn unique_path(p: &Path) -> PathBuf {
    if !p.exists() {
        return p.to_path_buf();
    }
    let stem = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let ext = p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let parent = p.parent().map(Path::to_path_buf).unwrap_or_default();
    (2..).map(|n| parent.join(format!("{stem} ({n}){ext}"))).find(|c| !c.exists()).unwrap_or_else(|| p.to_path_buf())
}

impl FileBrowser {
    pub fn new(model: Entity<Model>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search"));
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
            back: Vec::new(),
            forward: Vec::new(),
            entries: Vec::new(),
            selected: None,
            view: View::Details,
            sort: Sort::Name,
            sort_desc: false,
            details_pane: true,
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

    pub fn account_id(&self) -> Option<&str> {
        self.account.as_deref()
    }

    fn root(&self, cx: &App) -> Option<PathBuf> {
        let id = self.account.as_ref()?;
        let acc = self.model.read(cx).account(id)?;
        if let Some(demo) = std::env::var_os("MULTIDRIVE_DEMO_ROOT") {
            return Some(PathBuf::from(demo));
        }
        Some(PathBuf::from(format!("{}\\", acc.drive())))
    }

    /// Shows an account's drive (or keeps the current one / picks the first).
    pub fn open_account(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        let accounts = self.model.read(cx).accounts.clone();
        let id = id
            .or_else(|| self.account.clone().filter(|a| accounts.iter().any(|x| &x.id == a)))
            .or_else(|| accounts.iter().find(|a| a.enabled).map(|a| a.id.clone()));
        if id.is_some() && id == self.account && !self.cwd.as_os_str().is_empty() {
            self.reload(cx);
            return;
        }
        self.account = id;
        self.back.clear();
        self.forward.clear();
        if let Some(root) = self.root(cx) {
            self.set_dir(root, cx);
        } else {
            self.entries.clear();
            cx.notify();
        }
    }

    fn set_dir(&mut self, dir: PathBuf, cx: &mut Context<Self>) {
        self.cwd = dir;
        self.selected = None;
        self.preview = None;
        self.edit = Edit::None;
        self.search.update(cx, |_, cx| cx.notify());
        self.reload(cx);
    }

    pub fn navigate(&mut self, dir: PathBuf, cx: &mut Context<Self>) {
        if dir == self.cwd {
            return;
        }
        if !self.cwd.as_os_str().is_empty() {
            self.back.push(self.cwd.clone());
        }
        self.forward.clear();
        self.set_dir(dir, cx);
    }

    pub fn can_back(&self) -> bool {
        !self.back.is_empty()
    }

    pub fn can_forward(&self) -> bool {
        !self.forward.is_empty()
    }

    pub fn go_back(&mut self, cx: &mut Context<Self>) {
        if let Some(d) = self.back.pop() {
            self.forward.push(self.cwd.clone());
            self.set_dir(d, cx);
        }
    }

    pub fn go_forward(&mut self, cx: &mut Context<Self>) {
        if let Some(d) = self.forward.pop() {
            self.back.push(self.cwd.clone());
            self.set_dir(d, cx);
        }
    }

    /// False at the drive root.
    pub fn can_up(&self, cx: &App) -> bool {
        self.root(cx).is_some_and(|r| r != self.cwd)
    }

    pub fn go_up(&mut self, cx: &mut Context<Self>) {
        if !self.can_up(cx) {
            return;
        }
        if let Some(parent) = self.cwd.parent() {
            self.navigate(parent.to_path_buf(), cx);
        }
    }

    pub fn reload(&mut self, cx: &mut Context<Self>) {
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

    /// (label, path) from the drive root to the current folder.
    pub fn crumbs(&self, cx: &App) -> Vec<(String, PathBuf)> {
        let Some(root) = self.root(cx) else { return Vec::new() };
        let label = self
            .account
            .as_ref()
            .and_then(|id| self.model.read(cx).account(id))
            .map(drive_name)
            .unwrap_or_default();
        let mut out = vec![(label, root.clone())];
        let mut p = root.clone();
        if let Ok(rel) = self.cwd.strip_prefix(&root) {
            for c in rel.components() {
                p = p.join(c);
                out.push((c.as_os_str().to_string_lossy().to_string(), p.clone()));
            }
        }
        out
    }

    pub fn location_name(&self, cx: &App) -> String {
        self.crumbs(cx).last().map(|(l, _)| l.clone()).unwrap_or_else(|| "Files".into())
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
                this.op(&format!("Copying {n} item(s) to the drive"), "Copied. Uploads continue in the background.", cx, move || {
                    for p in &paths {
                        copy_into(p, &dest)?;
                    }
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
                this.op("Downloading", &done, cx, move || copy_into(&src, &dest).map(|_| ()));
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
                self.op("Creating folder", "Folder created.", cx, move || std::fs::create_dir(&p).map_err(|e| e.to_string()));
            }
            Edit::Rename(old) => {
                let new = old.with_file_name(&name);
                self.op("Renaming", "Renamed.", cx, move || std::fs::rename(&old, &new).map_err(|e| e.to_string()));
            }
            _ => cx.notify(),
        }
    }

    fn delete(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.edit = Edit::None;
        self.selected = None;
        self.preview = None;
        self.op("Deleting", "Deleted from the drive and the cloud.", cx, move || {
            if path.is_dir() { std::fs::remove_dir_all(&path) } else { std::fs::remove_file(&path) }.map_err(|e| e.to_string())
        });
    }

    fn set_sort(&mut self, s: Sort, cx: &mut Context<Self>) {
        if self.sort == s {
            self.sort_desc = !self.sort_desc;
        } else {
            self.sort = s;
            self.sort_desc = false;
        }
        cx.notify();
    }

    fn visible(&self, cx: &App) -> Vec<Entry> {
        let q = self.search.read(cx).value().to_lowercase();
        let mut v: Vec<Entry> = self.entries.iter().filter(|e| q.is_empty() || e.name.to_lowercase().contains(&q)).cloned().collect();
        let desc = self.sort_desc;
        let sort = self.sort;
        v.sort_by(|a, b| {
            // folders first, as Explorer
            let dirs = b.is_dir.cmp(&a.is_dir);
            if dirs != std::cmp::Ordering::Equal {
                return dirs;
            }
            let o = match sort {
                Sort::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                Sort::Modified => a.modified.cmp(&b.modified),
                Sort::Type => Kind::type_label(&a.name, a.is_dir).cmp(&Kind::type_label(&b.name, b.is_dir)),
                Sort::Size => a.size.cmp(&b.size),
            };
            if desc { o.reverse() } else { o }
        });
        v
    }

    // ------------------------------------------------------------- render parts

    fn command_bar(&self, p: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = self.working.is_some();
        let sel = self.selected.clone();
        let has_sel = sel.is_some();
        let dis = |d: Stateful<Div>, on: bool| disabled(d, on);
        h_flex()
            .h(px(48.))
            .px_2()
            .gap_0p5()
            .items_center()
            .child(dis(command("cb-new", L::CirclePlus, Some("New"), p).child(icon(L::ChevronDown, 10., p.text_secondary)), busy).on_click(cx.listener(|this, _, w, cx| {
                if this.working.is_none() {
                    this.start_edit(Edit::NewFolder, w, cx)
                }
            })))
            .child(dis(command("cb-upload", L::Upload, Some("Upload"), p), busy).on_click(cx.listener(|this, _, _, cx| {
                if this.working.is_none() {
                    this.upload(false, cx)
                }
            })))
            .child(dis(command("cb-upload-dir", L::FolderPlus, Some("Upload folder"), p), busy).on_click(cx.listener(|this, _, _, cx| {
                if this.working.is_none() {
                    this.upload(true, cx)
                }
            })))
            .child(vsep(p))
            .child(dis(command("cb-download", L::Download, None, p), busy || !has_sel).on_click(cx.listener(|this, _, _, cx| {
                if this.working.is_none() {
                    this.download(cx)
                }
            })))
            .child(dis(command("cb-rename", L::TextCursorInput, None, p), busy || !has_sel).on_click(cx.listener({
                let sel = sel.clone();
                move |this, _, w, cx| {
                    if let (Some(s), None) = (sel.clone(), &this.working) {
                        this.start_edit(Edit::Rename(s), w, cx)
                    }
                }
            })))
            .child(dis(command("cb-delete", L::Trash, None, p), busy || !has_sel).on_click(cx.listener({
                let sel = sel.clone();
                move |this, _, _, cx| {
                    if let (Some(s), None) = (sel.clone(), &this.working) {
                        this.edit = Edit::ConfirmDelete(s);
                        this.details_pane = true;
                        cx.notify();
                    }
                }
            })))
            .child(dis(command("cb-open", L::ExternalLink, None, p), !has_sel).on_click(cx.listener({
                let sel = sel.clone();
                move |_, _, _, _| {
                    if let Some(s) = &sel {
                        super::reveal(&s.to_string_lossy());
                    }
                }
            })))
            .child(div().flex_1())
            .child(command("cb-sort", L::ArrowUpDown, None, p).on_click(cx.listener(|this, _, _, cx| {
                let next = match this.sort {
                    Sort::Name => Sort::Modified,
                    Sort::Modified => Sort::Type,
                    Sort::Type => Sort::Size,
                    Sort::Size => Sort::Name,
                };
                this.sort = next;
                this.sort_desc = matches!(next, Sort::Modified | Sort::Size);
                cx.notify();
            })))
            .child(command("cb-view", if self.view == View::Details { L::LayoutGrid } else { L::List }, None, p).on_click(cx.listener(
                |this, _, _, cx| {
                    this.view = if this.view == View::Details { View::Grid } else { View::Details };
                    cx.notify();
                },
            )))
            .child(vsep(p))
            .child(command("cb-pane", L::PanelRight, None, p).on_click(cx.listener(|this, _, _, cx| {
                this.details_pane = !this.details_pane;
                cx.notify();
            })))
    }

    fn header(&self, p: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let col = |id: &'static str, label: &'static str, s: Sort, this: &Self, cx: &mut Context<Self>| {
            let on = this.sort == s;
            let hover = p.hover;
            h_flex()
                .id(id)
                .h_full()
                .px_2()
                .gap_1()
                .items_center()
                .rounded(px(4.))
                .cursor_pointer()
                .hover(move |d| d.bg(hover))
                .child(label)
                .when(on, |d| d.child(icon(if this.sort_desc { L::ChevronDown } else { L::ChevronUp }, 10., p.text_secondary)))
                .on_click(cx.listener(move |this, _, _, cx| this.set_sort(s, cx)))
        };
        h_flex()
            .h(px(32.))
            .mx_2()
            .border_b_1()
            .border_color(p.divider)
            .text_xs()
            .text_color(p.text_secondary)
            .child(div().flex_1().min_w_0().h_full().pl(px(14.)).child(col("h-name", "Name", Sort::Name, self, cx)))
            .child(div().w(px(150.)).h_full().child(col("h-mod", "Date modified", Sort::Modified, self, cx)))
            .child(div().w(px(130.)).h_full().child(col("h-type", "Type", Sort::Type, self, cx)))
            .child(div().w(px(96.)).h_full().flex().justify_end().pr_3().child(col("h-size", "Size", Sort::Size, self, cx)))
    }

    fn row(&self, ix: usize, e: &Entry, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let selected = self.selected.as_ref() == Some(&e.path);
        let kind = Kind::of(&e.name, e.is_dir);
        let entry = e.clone();
        let hover = p.hover;
        let row = h_flex()
            .id(("file-row", ix))
            .relative()
            .w_full()
            .h(ROW_H)
            .items_center()
            .rounded(RADIUS_SM)
            .text_sm()
            .text_color(p.text)
            .cursor_default()
            .when(selected, |d| d.bg(p.selection).child(selection_pill(p).top(px(7.)).bottom(px(7.))))
            .when(!selected, move |d| d.hover(move |s| s.bg(hover)))
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .pl(px(14.))
                    .pr_2()
                    .gap_2p5()
                    .items_center()
                    .child(file_glyph(kind, 16., p))
                    .child(div().min_w_0().truncate().child(e.name.clone())),
            )
            .child(div().w(px(150.)).px_2().text_color(p.text_secondary).truncate().child(when_text(e.modified)))
            .child(div().w(px(130.)).px_2().text_color(p.text_secondary).truncate().child(Kind::type_label(&e.name, e.is_dir)))
            .child(
                div()
                    .w(px(96.))
                    .pr_3()
                    .text_right()
                    .text_color(if e.is_dir { p.text_tertiary } else { p.text_secondary })
                    .child(if e.is_dir { String::new() } else { human(e.size) }),
            )
            .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                if ev.click_count() >= 2 {
                    this.open_entry(&entry, cx);
                } else {
                    this.select(&entry, cx);
                }
            }));
        div().w_full().px_2().child(row).into_any_element()
    }

    fn tile(&self, ix: usize, e: &Entry, p: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let selected = self.selected.as_ref() == Some(&e.path);
        let kind = Kind::of(&e.name, e.is_dir);
        let entry = e.clone();
        let is_image = !e.is_dir && IMAGE_EXT.contains(&ext(&e.path).as_str()) && e.size < 20_000_000;
        let hover = p.hover;
        v_flex()
            .id(("file-tile", ix))
            .w(px(120.))
            .p_2()
            .gap_1p5()
            .rounded(RADIUS_SM)
            .items_center()
            .when(selected, |d| d.bg(p.selection))
            .when(!selected, move |d| d.hover(move |s| s.bg(hover)))
            .child(
                div()
                    .size(px(88.))
                    .rounded(RADIUS_SM)
                    .overflow_hidden()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(if is_image {
                        img(e.path.clone()).size_full().object_fit(ObjectFit::Cover).into_any_element()
                    } else {
                        file_glyph(kind, 52., p)
                    }),
            )
            .child(div().w_full().text_xs().text_center().text_color(p.text).truncate().child(e.name.clone()))
            .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                if ev.click_count() >= 2 {
                    this.open_entry(&entry, cx);
                } else {
                    this.select(&entry, cx);
                }
            }))
    }

    fn details(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let base = v_flex().w(px(280.)).flex_none().h_full().border_l_1().border_color(p.divider).p_4().gap_3();
        let Some(sel) = self.selected.clone() else {
            return base
                .items_center()
                .justify_center()
                .child(icon(L::Info, 32., p.text_tertiary))
                .child(div().text_sm().text_color(p.text_secondary).text_center().child("Select a file to see its details."))
                .into_any_element();
        };
        let Some(e) = self.entries.iter().find(|e| e.path == sel).cloned() else { return base.into_any_element() };
        let kind = Kind::of(&e.name, e.is_dir);
        let x = ext(&e.path);
        let busy = self.working.is_some();
        let confirming = self.edit == Edit::ConfirmDelete(e.path.clone());
        let row = |k: &str, v: String| {
            v_flex()
                .gap_0p5()
                .child(div().text_xs().text_color(p.text_tertiary).child(k.to_string()))
                .child(div().text_sm().text_color(p.text).child(v))
        };
        base.child(
            div()
                .w_full()
                .h(px(170.))
                .rounded(RADIUS)
                .overflow_hidden()
                .bg(p.tile_bg)
                .flex()
                .items_center()
                .justify_center()
                .child(if !e.is_dir && IMAGE_EXT.contains(&x.as_str()) {
                    img(e.path.clone()).size_full().object_fit(ObjectFit::Contain).into_any_element()
                } else if let Some((_, text)) = self.preview.as_ref().filter(|(pp, _)| pp == &e.path) {
                    div()
                        .id("text-preview")
                        .size_full()
                        .p_2()
                        .overflow_y_scroll()
                        .font_family("Cascadia Mono")
                        .text_xs()
                        .text_color(p.text_secondary)
                        .child(text.clone())
                        .into_any_element()
                } else {
                    lucide(kind.icon(), 64., kind_color(kind, p.dark))
                }),
        )
        .child(div().text_base().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(e.name.clone()))
        .child(row("Type", Kind::type_label(&e.name, e.is_dir)))
        .when(!e.is_dir, |d| d.child(row("Size", human(e.size))))
        .child(row("Date modified", when_text(e.modified)))
        .child(div().flex_1())
        .when(confirming, |d| {
            d.child(info_bar(p, Severity::Warning, "Deleting here also deletes it from the bucket / channel."))
                .child(
                    h_flex()
                        .gap_2()
                        .child(
                            accent_button("d-confirm", "Delete", Some(L::Trash), p).flex_1().on_click(cx.listener({
                                let path = e.path.clone();
                                move |this, _, _, cx| this.delete(path.clone(), cx)
                            })),
                        )
                        .child(button("d-cancel", "Cancel", None, p).flex_1().on_click(cx.listener(|this, _, _, cx| {
                            this.edit = Edit::None;
                            cx.notify();
                        }))),
                )
        })
        .when(!confirming, |d| {
            d.child(
                h_flex()
                    .gap_2()
                    .child(button("d-open", if e.is_dir { "Open" } else { "Open" }, Some(L::ExternalLink), p).flex_1().on_click(cx.listener({
                        let e = e.clone();
                        move |this, _, _, cx| this.open_entry(&e, cx)
                    })))
                    .child(disabled(button("d-download", "Download", Some(L::Download), p), busy).flex_1().on_click(cx.listener(|this, _, _, cx| {
                        if this.working.is_none() {
                            this.download(cx)
                        }
                    }))),
            )
        })
        .into_any_element()
    }
}

impl Render for FileBrowser {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_window(window);
        let accounts = self.model.read(cx).accounts.clone();
        if self.account.is_none() || accounts.is_empty() || self.root(cx).is_none() {
            return v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .gap_3()
                .child(icon(L::HardDrive, 40., p.text_tertiary))
                .child(div().text_sm().text_color(p.text_secondary).child(if accounts.is_empty() {
                    "Add a drive first."
                } else {
                    "Pick a drive in the sidebar. Paused drives cannot be browsed."
                }))
                .into_any_element();
        }
        let visible = self.visible(cx);
        let count = visible.len();
        let sel_size = self.selected.as_ref().and_then(|s| visible.iter().find(|e| &e.path == s)).map(|e| (e.is_dir, e.size));

        let edit_bar = match &self.edit {
            Edit::NewFolder | Edit::Rename(_) => Some(
                h_flex()
                    .mx_3()
                    .mb_2()
                    .p_2()
                    .gap_2()
                    .items_center()
                    .rounded(RADIUS_SM)
                    .bg(p.tile_bg)
                    .border_1()
                    .border_color(p.border)
                    .child(div().pl_1().text_sm().text_color(p.text_secondary).child(if self.edit == Edit::NewFolder {
                        "New folder name"
                    } else {
                        "New name"
                    }))
                    .child(div().flex_1().child(Input::new(&self.name_input)))
                    .child(accent_button("edit-ok", "Save", None, &p).on_click(cx.listener(|this, _, _, cx| this.commit_edit(cx))))
                    .child(button("edit-cancel", "Cancel", None, &p).on_click(cx.listener(|this, _, _, cx| {
                        this.edit = Edit::None;
                        cx.notify();
                    }))),
            ),
            _ => None,
        };

        let listing: AnyElement = if self.loading && self.entries.is_empty() {
            v_flex().size_full().items_center().justify_center().child(Spinner::new().color(p.accent)).into_any_element()
        } else if count == 0 {
            v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .gap_2()
                .child(div().text_sm().text_color(p.text_secondary).child("This folder is empty."))
                .into_any_element()
        } else if self.view == View::Details {
            let rows = visible.clone();
            let view = cx.entity();
            uniform_list("file-list", count, move |range, window, cx| {
                let p = Palette::for_window(window);
                view.update(cx, |this, cx| range.map(|ix| this.row(ix, &rows[ix], &p, cx)).collect::<Vec<_>>())
            })
            .size_full()
            .into_any_element()
        } else {
            div()
                .id("file-grid")
                .size_full()
                .overflow_y_scroll()
                .child(div().flex().flex_wrap().gap_1().p_2().children(visible.iter().enumerate().map(|(ix, e)| self.tile(ix, e, &p, cx))))
                .into_any_element()
        };

        let status_right: AnyElement = match &self.working {
            Some(w) => h_flex().gap_2().child(Spinner::new().xsmall().color(p.accent)).child(w.clone()).into_any_element(),
            None => match &self.message {
                Some((m, err)) => div().text_color(if *err { p.danger } else { p.text_secondary }).child(m.clone()).into_any_element(),
                None => div().into_any_element(),
            },
        };

        v_flex()
            .size_full()
            .child(self.command_bar(&p, cx))
            .when_some(edit_bar, |d, b| d.child(b))
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .when(self.view == View::Details, |d| d.child(self.header(&p, cx)))
                            .child(div().flex_1().min_h_0().pt_1().child(listing)),
                    )
                    .when(self.details_pane, |d| d.child(self.details(&p, cx))),
            )
            .child(
                h_flex()
                    .h(px(36.))
                    .px_4()
                    .gap_3()
                    .items_center()
                    .border_t_1()
                    .border_color(p.divider)
                    .text_xs()
                    .text_color(p.text_secondary)
                    .child(format!("{count} item{}", if count == 1 { "" } else { "s" }))
                    .when_some(sel_size, |d, (dir, size)| d.child(if dir { "1 item selected".to_string() } else { format!("1 item selected  {}", human(size)) }))
                    .child(div().flex_1())
                    .child(status_right),
            )
            .into_any_element()
    }
}

/// Explorer's filled yellow folder, drawn (tab + body); other kinds keep
/// their coloured symbol.
pub fn file_glyph(kind: Kind, size: f32, p: &Palette) -> AnyElement {
    if kind != Kind::Folder {
        return lucide(kind.icon(), size, kind_color(kind, p.dark));
    }
    let back = super::theme::hex(0xE8A93A);
    let front = super::theme::hex(0xF8C850);
    let w = size;
    let h = size * 0.8;
    div()
        .size(px(size))
        .flex_none()
        .relative()
        .child(div().absolute().left(px(0.)).top(px(size * 0.12)).w(px(w * 0.45)).h(px(h * 0.3)).rounded_t(px(size * 0.1)).bg(back))
        .child(div().absolute().left(px(0.)).top(px(size * 0.2)).w(px(w)).h(px(h * 0.85)).rounded(px(size * 0.1)).bg(back))
        .child(div().absolute().left(px(0.)).top(px(size * 0.32)).w(px(w)).h(px(h * 0.72)).rounded(px(size * 0.1)).bg(front))
        .into_any_element()
}
