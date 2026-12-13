//! Add / edit account forms, including the step-by-step Telegram login.

use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{h_flex, v_flex, Disableable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tokio::sync::Mutex;

use super::model::Model;
use super::widgets::*;
use super::{runtime, theme};
use crate::accounts::{Account, Kind};
use crate::ops;
use tg_engine::tg::{LoginFlow, LoginStep};

/// Emitted when the form is finished or cancelled.
pub struct FormDone;

#[derive(Clone, PartialEq)]
enum Mode {
    NewHf,
    NewTg,
    Edit(Account),
}

#[derive(Clone, PartialEq)]
enum TgStep {
    Details,
    Code,
    Password(String),
}

pub struct AccountForm {
    model: Entity<Model>,
    mode: Mode,
    label: Entity<InputState>,
    letter: Entity<InputState>,
    cache: Entity<InputState>,
    // Hugging Face
    bucket: Entity<InputState>,
    token: Entity<InputState>,
    // Telegram
    api_id: Entity<InputState>,
    api_hash: Entity<InputState>,
    channel: Entity<InputState>,
    phone: Entity<InputState>,
    code: Entity<InputState>,
    password: Entity<InputState>,
    read_only: bool,
    tg_step: TgStep,
    /// Telegram account being logged in (not saved until login succeeds).
    tg_account: Option<Account>,
    flow: Arc<Mutex<Option<LoginFlow>>>,
    working: Option<String>,
    error: Option<String>,
}

impl EventEmitter<FormDone> for AccountForm {}

fn input(window: &mut Window, cx: &mut App, placeholder: &str, value: &str) -> Entity<InputState> {
    let (p, v) = (placeholder.to_string(), value.to_string());
    cx.new(|cx| InputState::new(window, cx).placeholder(p).default_value(v))
}

fn secret_input(window: &mut Window, cx: &mut App, placeholder: &str) -> Entity<InputState> {
    let p = placeholder.to_string();
    cx.new(|cx| InputState::new(window, cx).placeholder(p).masked(true))
}

impl AccountForm {
    fn base(model: Entity<Model>, mode: Mode, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (label, letter, cache, read_only) = match &mode {
            Mode::Edit(a) => (a.label.clone(), a.letter.to_string(), a.cache_gb.to_string(), a.read_only),
            Mode::NewHf => (String::new(), ops::suggest_letter('U').to_string(), "10".into(), false),
            Mode::NewTg => (String::new(), ops::suggest_letter('T').to_string(), "10".into(), false),
        };
        let bucket = match &mode {
            Mode::Edit(Account { kind: Kind::Hf { bucket }, .. }) => bucket.clone(),
            _ => String::new(),
        };
        AccountForm {
            label: input(window, cx, "Name shown in Explorer", &label),
            letter: input(window, cx, "U", &letter),
            cache: input(window, cx, "10", &cache),
            bucket: input(window, cx, "owner/bucket", &bucket),
            token: secret_input(
                window,
                cx,
                if matches!(mode, Mode::Edit(_)) { "Leave empty to keep the saved token" } else { "hf_..." },
            ),
            api_id: input(window, cx, "1234567", ""),
            api_hash: secret_input(window, cx, "32 characters"),
            channel: input(window, cx, "MultiDrive", "MultiDrive"),
            phone: input(window, cx, "+91XXXXXXXXXX", "+91"),
            code: input(window, cx, "12345", ""),
            password: secret_input(window, cx, "Two-step verification password"),
            model,
            mode,
            read_only,
            tg_step: TgStep::Details,
            tg_account: None,
            flow: Arc::new(Mutex::new(None)),
            working: None,
            error: None,
        }
    }

    pub fn new_hf(model: Entity<Model>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::base(model, Mode::NewHf, window, cx)
    }

    pub fn new_tg(model: Entity<Model>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::base(model, Mode::NewTg, window, cx)
    }

    pub fn edit(model: Entity<Model>, acc: Account, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::base(model, Mode::Edit(acc), window, cx)
    }

    fn val(&self, e: &Entity<InputState>, cx: &App) -> String {
        e.read(cx).value().trim().to_string()
    }

    fn letter_value(&self, cx: &App) -> Result<char, String> {
        let l = self.val(&self.letter, cx).trim_end_matches(':').to_ascii_uppercase();
        match l.chars().next() {
            Some(c) if l.len() == 1 && ('D'..='Z').contains(&c) => Ok(c),
            _ => Err("Drive letter must be one letter between D and Z.".into()),
        }
    }

    fn cache_value(&self, cx: &App) -> Result<u64, String> {
        match self.val(&self.cache, cx).parse::<u64>() {
            Ok(v) if (1..=2000).contains(&v) => Ok(v),
            _ => Err("Cache size must be a number of GB between 1 and 2000.".into()),
        }
    }

    /// Runs `fut` on the tokio runtime and hands the result back on the UI thread.
    fn work<T: Send + 'static>(
        &mut self,
        what: &str,
        cx: &mut Context<Self>,
        fut: impl std::future::Future<Output = Result<T, String>> + Send + 'static,
        then: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
    ) {
        self.working = Some(what.to_string());
        self.error = None;
        cx.notify();
        let handle = runtime().spawn(fut);
        cx.spawn(async move |this, cx| {
            let result = handle.await.unwrap_or_else(|e| Err(format!("internal error: {e}")));
            let _ = this.update(cx, |this, cx| {
                this.working = None;
                match result {
                    Ok(v) => then(this, v, cx),
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn finish(&mut self, message: String, cx: &mut Context<Self>) {
        self.model.update(cx, |m, cx| {
            m.notify_ok(message);
            m.refresh();
            cx.notify();
        });
        cx.emit(FormDone);
    }

    // ------------------------------------------------------------- submit

    fn submit_hf(&mut self, cx: &mut Context<Self>) {
        let (label, bucket, token) = (self.val(&self.label, cx), self.val(&self.bucket, cx), self.val(&self.token, cx));
        let letter = match self.letter_value(cx) {
            Ok(l) => l,
            Err(e) => return self.fail(e, cx),
        };
        let cache = match self.cache_value(cx) {
            Ok(c) => c,
            Err(e) => return self.fail(e, cx),
        };
        let read_only = self.read_only;
        self.work(
            "Checking the token and bucket…",
            cx,
            async move {
                tokio::task::spawn_blocking(move || {
                    let who = ops::check_hf(&token, &bucket)?;
                    let mut acc = ops::new_account(&label, Kind::Hf { bucket: bucket.clone() }, letter);
                    acc.cache_gb = cache;
                    acc.read_only = read_only;
                    let drive = acc.drive();
                    ops::add_account(acc, Some(&token))?;
                    Ok(format!("Signed in as {who}. {bucket} is mounting on {drive}."))
                })
                .await
                .map_err(|e| e.to_string())?
            },
            |this, msg, cx| this.finish(msg, cx),
        );
    }

    fn submit_edit(&mut self, cx: &mut Context<Self>) {
        let Mode::Edit(old) = self.mode.clone() else { return };
        let letter = match self.letter_value(cx) {
            Ok(l) => l,
            Err(e) => return self.fail(e, cx),
        };
        let cache = match self.cache_value(cx) {
            Ok(c) => c,
            Err(e) => return self.fail(e, cx),
        };
        let mut acc = old.clone();
        let label = self.val(&self.label, cx);
        if !label.is_empty() {
            acc.label = label;
        }
        acc.letter = letter;
        acc.cache_gb = cache;
        acc.read_only = self.read_only;
        if let Kind::Hf { bucket } = &mut acc.kind {
            let b = self.val(&self.bucket, cx);
            if !b.is_empty() {
                *bucket = b;
            }
        }
        let token = self.val(&self.token, cx);
        if !token.is_empty() && matches!(acc.kind, Kind::Hf { .. }) && !token.starts_with("hf_") {
            return self.fail("That does not look like a Hugging Face token (hf_...).".into(), cx);
        }
        self.work(
            "Saving…",
            cx,
            async move {
                tokio::task::spawn_blocking(move || ops::update_account(acc, Some(&token)))
                    .await
                    .map_err(|e| e.to_string())?
            },
            |this, _, cx| this.finish("Saved. The drive restarts with the new settings.".into(), cx),
        );
    }

    fn tg_send_code(&mut self, cx: &mut Context<Self>) {
        let api_id: i32 = match self.val(&self.api_id, cx).parse() {
            Ok(v) => v,
            Err(_) => return self.fail("API ID must be a number (from my.telegram.org).".into(), cx),
        };
        let api_hash = self.val(&self.api_hash, cx);
        if api_hash.len() != 32 {
            return self.fail("API hash must be 32 characters (from my.telegram.org).".into(), cx);
        }
        let letter = match self.letter_value(cx) {
            Ok(l) => l,
            Err(e) => return self.fail(e, cx),
        };
        let cache = match self.cache_value(cx) {
            Ok(c) => c,
            Err(e) => return self.fail(e, cx),
        };
        let channel = {
            let c = self.val(&self.channel, cx);
            if c.is_empty() { "MultiDrive".to_string() } else { c }
        };
        let phone = normalize_phone(&self.val(&self.phone, cx));
        let mut acc = self.tg_account.clone().unwrap_or_else(|| {
            ops::new_account(&self.val(&self.label, cx), Kind::Tg { channel: channel.clone(), api_id }, letter)
        });
        acc.kind = Kind::Tg { channel: channel.clone(), api_id };
        acc.letter = letter;
        acc.cache_gb = cache;
        acc.read_only = self.read_only;
        if let Err(e) = crate::accounts::Accounts::load().validate(&acc) {
            return self.fail(e, cx);
        }
        self.tg_account = Some(acc.clone());
        let flow = self.flow.clone();
        self.work(
            "Connecting to Telegram…",
            cx,
            async move {
                std::fs::create_dir_all(acc.dir()).map_err(|e| e.to_string())?;
                let mut guard = flow.lock().await;
                if guard.is_none() {
                    *guard = Some(LoginFlow::new(&acc.session_file(), api_id, &api_hash).await?);
                }
                let f = guard.as_mut().ok_or("login not started")?;
                if f.is_authorized().await {
                    return Ok(LoginStep::Done { name: String::new() });
                }
                f.send_code(&phone).await
            },
            |this, step, cx| this.tg_next(step, cx),
        );
    }

    fn tg_submit_code(&mut self, cx: &mut Context<Self>) {
        let code = self.val(&self.code, cx);
        let flow = self.flow.clone();
        self.work(
            "Checking the code…",
            cx,
            async move { flow.lock().await.as_mut().ok_or("Send the code again.")?.submit_code(&code).await },
            |this, step, cx| this.tg_next(step, cx),
        );
    }

    fn tg_submit_password(&mut self, cx: &mut Context<Self>) {
        let pw = self.password.read(cx).value().to_string();
        let flow = self.flow.clone();
        self.work(
            "Checking the password…",
            cx,
            async move { flow.lock().await.as_mut().ok_or("Start again.")?.submit_password(&pw).await },
            |this, step, cx| this.tg_next(step, cx),
        );
    }

    fn tg_next(&mut self, step: LoginStep, cx: &mut Context<Self>) {
        match step {
            LoginStep::Code => self.tg_step = TgStep::Code,
            LoginStep::Password { hint } => self.tg_step = TgStep::Password(hint),
            LoginStep::Done { name } => self.tg_complete(name, cx),
        }
        cx.notify();
    }

    /// Logged in: create the channel, save the account and mount it.
    fn tg_complete(&mut self, name: String, cx: &mut Context<Self>) {
        let Some(acc) = self.tg_account.clone() else { return };
        let Kind::Tg { channel, .. } = acc.kind.clone() else { return };
        let api_hash = self.val(&self.api_hash, cx);
        let flow = self.flow.clone();
        self.work(
            "Preparing the storage channel…",
            cx,
            async move {
                if let Some(f) = flow.lock().await.as_ref() {
                    f.finish(&channel).await?;
                }
                // Release the session file before the mount opens it.
                flow.lock().await.take();
                let drive = acc.drive();
                tokio::task::spawn_blocking(move || {
                    crate::sys::lock_to_current_user(&acc.session_file());
                    ops::add_account(acc, Some(&api_hash))
                })
                .await
                .map_err(|e| e.to_string())??;
                Ok(drive)
            },
            move |this, drive, cx| {
                let who = if name.is_empty() { String::new() } else { format!("Logged in as {name}. ") };
                this.finish(format!("{who}Telegram drive is mounting on {drive}."), cx)
            },
        );
    }

    fn fail(&mut self, e: String, cx: &mut Context<Self>) {
        self.error = Some(e);
        cx.notify();
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        // A half-finished Telegram login leaves only a session file behind.
        if let (Some(acc), true) = (&self.tg_account, self.mode == Mode::NewTg) {
            if crate::accounts::Accounts::load().get(&acc.id).is_none() {
                let flow = self.flow.clone();
                let dir = acc.dir();
                runtime().spawn(async move {
                    flow.lock().await.take();
                    let _ = std::fs::remove_dir_all(dir);
                });
            }
        }
        cx.emit(FormDone);
    }

    // ------------------------------------------------------------- render

    fn field(&self, name: &str, hint: &str, state: &Entity<InputState>, disabled: bool) -> Div {
        v_flex()
            .gap_1p5()
            .child(label(name.to_string()))
            .child(Input::new(state).disabled(disabled))
            .when(!hint.is_empty(), |d| d.child(div().text_xs().text_color(theme::faint()).child(hint.to_string())))
    }
}

/// "8600525401" -> "+918600525401"; keeps numbers that already have +.
fn normalize_phone(p: &str) -> String {
    let digits: String = p.chars().filter(|c| c.is_ascii_digit() || *c == '+').collect();
    if digits.starts_with('+') {
        digits
    } else if digits.len() == 10 {
        format!("+91{digits}")
    } else {
        format!("+{digits}")
    }
}

impl Render for AccountForm {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let working = self.working.is_some();
        let (title, subtitle, color, icon_name) = match &self.mode {
            Mode::NewHf => (
                "Add a Hugging Face bucket".to_string(),
                "Your bucket becomes a drive letter. Files download only when opened.".to_string(),
                theme::hf(),
                IconName::Bot,
            ),
            Mode::NewTg => (
                "Add a Telegram channel".to_string(),
                "A private channel becomes a drive. Use a separate Telegram account for storage.".to_string(),
                theme::tg(),
                IconName::Send,
            ),
            Mode::Edit(a) => (format!("Edit {}", a.label), format!("{} · {}", a.kind_name(), a.target()), kind_color(a), kind_icon(a)),
        };

        let common = |this: &Self, locked: bool| {
            h_flex()
                .gap_4()
                .child(this.field("NAME", "", &this.label, locked).flex_1())
                .child(this.field("DRIVE LETTER", "", &this.letter, locked).w(px(110.)))
                .child(this.field("CACHE (GB)", "", &this.cache, locked).w(px(110.)))
        };
        let read_only_row = |this: &Self, cx: &mut Context<Self>| {
            h_flex()
                .gap_3()
                .child(Switch::new("read-only").checked(this.read_only).on_click(cx.listener(|this, on: &bool, _, cx| {
                    this.read_only = *on;
                    cx.notify();
                })))
                .child(v_flex().child(div().text_sm().child("Read-only")).child(subtle("Browse and open files, but never change the remote side.")))
        };

        let mut body = v_flex().gap_5();
        let mut actions = h_flex().gap_2().child(
            Button::new("cancel").label("Cancel").ghost().disabled(working).on_click(cx.listener(|this, _, _, cx| this.cancel(cx))),
        );

        match self.mode.clone() {
            Mode::NewHf => {
                body = body
                    .child(common(self, working))
                    .child(self.field("BUCKET", "From huggingface.co/buckets/<owner>/<bucket> — e.g. bhikandeshmukh/ultron", &self.bucket, working))
                    .child(self.field("ACCESS TOKEN", "A token with write access: huggingface.co/settings/tokens. Stored encrypted for your Windows user.", &self.token, working))
                    .child(read_only_row(self, cx));
                actions = actions.child(
                    Button::new("save-hf").label("Add drive").primary().loading(working).disabled(working).on_click(cx.listener(|this, _, _, cx| this.submit_hf(cx))),
                );
            }
            Mode::Edit(acc) => {
                body = body.child(common(self, working));
                if let Kind::Hf { .. } = acc.kind {
                    body = body
                        .child(self.field("BUCKET", "", &self.bucket, working))
                        .child(self.field("NEW ACCESS TOKEN", "Optional.", &self.token, working));
                }
                body = body.child(read_only_row(self, cx));
                actions = actions.child(
                    Button::new("save-edit").label("Save").primary().loading(working).disabled(working).on_click(cx.listener(|this, _, _, cx| this.submit_edit(cx))),
                );
            }
            Mode::NewTg => {
                let step_no = match self.tg_step {
                    TgStep::Details => 1,
                    TgStep::Code => 2,
                    TgStep::Password(_) => 3,
                };
                let steps = h_flex().gap_2().children(["Details", "Code", "Password"].iter().enumerate().map(|(i, s)| {
                    let n = i + 1;
                    let on = n <= step_no;
                    h_flex()
                        .gap_2()
                        .child(
                            div()
                                .size_6()
                                .rounded_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_xs()
                                .bg(if on { theme::tg() } else { theme::border() })
                                .text_color(if on { theme::bg() } else { theme::muted() })
                                .child(n.to_string()),
                        )
                        .child(div().text_sm().text_color(if on { theme::text() } else { theme::faint() }).child(s.to_string()))
                        .when(n < 3, |d| d.child(div().w_8().h(px(1.)).bg(theme::border())))
                }));
                body = body.child(steps);
                match self.tg_step.clone() {
                    TgStep::Details => {
                        body = body
                            .child(common(self, working))
                            .child(
                                h_flex()
                                    .gap_4()
                                    .child(self.field("API ID", "", &self.api_id, working).w(px(180.)))
                                    .child(self.field("API HASH", "", &self.api_hash, working).flex_1()),
                            )
                            .child(
                                h_flex()
                                    .gap_2()
                                    .text_xs()
                                    .text_color(theme::faint())
                                    .child("Get both at")
                                    .child(
                                        div()
                                            .id("tg-link")
                                            .text_color(theme::sky())
                                            .cursor_pointer()
                                            .child("my.telegram.org → API development tools")
                                            .on_click(|_, _, cx| cx.open_url("https://my.telegram.org/apps")),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .gap_4()
                                    .child(self.field("PHONE NUMBER", "With country code. Telegram sends a login code.", &self.phone, working).flex_1())
                                    .child(self.field("CHANNEL NAME", "Created if it does not exist.", &self.channel, working).flex_1()),
                            )
                            .child(read_only_row(self, cx));
                        actions = actions.child(
                            Button::new("tg-send").label("Send code").primary().loading(working).disabled(working).on_click(cx.listener(|this, _, _, cx| this.tg_send_code(cx))),
                        );
                    }
                    TgStep::Code => {
                        body = body.child(self.field("LOGIN CODE", "Telegram sent it to your Telegram app (or by SMS).", &self.code, working));
                        actions = actions
                            .child(Button::new("tg-back").label("Back").outline().disabled(working).on_click(cx.listener(|this, _, _, cx| {
                                // Start a fresh login so a changed phone / API key is used.
                                let old = std::mem::replace(&mut this.flow, Arc::new(Mutex::new(None)));
                                runtime().spawn(async move {
                                    old.lock().await.take();
                                });
                                this.tg_step = TgStep::Details;
                                cx.notify();
                            })))
                            .child(Button::new("tg-code").label("Log in").primary().loading(working).disabled(working).on_click(cx.listener(|this, _, _, cx| this.tg_submit_code(cx))));
                    }
                    TgStep::Password(hint) => {
                        let hint = if hint.is_empty() { "Two-step verification is on for this account.".to_string() } else { format!("Hint: {hint}") };
                        body = body.child(self.field("PASSWORD", &hint, &self.password, working));
                        actions = actions.child(
                            Button::new("tg-pw").label("Log in").primary().loading(working).disabled(working).on_click(cx.listener(|this, _, _, cx| this.tg_submit_password(cx))),
                        );
                    }
                }
            }
        }

        v_flex()
            .gap_6()
            .max_w(px(720.))
            .child(
                h_flex()
                    .gap_4()
                    .child(
                        div()
                            .size_12()
                            .rounded_xl()
                            .bg(color.opacity(0.14))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon(icon_name, color)),
                    )
                    .child(v_flex().gap_1().child(heading(title)).child(subtle(subtitle))),
            )
            .child(card().p_6().child(body))
            .when_some(self.error.clone(), |d, e| {
                d.child(
                    h_flex()
                        .gap_2()
                        .p_3()
                        .rounded_lg()
                        .bg(theme::red().opacity(0.1))
                        .border_1()
                        .border_color(theme::red().opacity(0.4))
                        .child(icon(IconName::CircleAlert, theme::red()))
                        .child(div().text_sm().text_color(theme::text()).child(e)),
                )
            })
            .when_some(self.working.clone(), |d, w| d.child(subtle(w)))
            .child(actions)
    }
}
