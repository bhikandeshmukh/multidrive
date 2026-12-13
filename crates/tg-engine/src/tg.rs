//! Telegram side: login, the storage channel, document upload/download and
//! the index document.

use std::collections::HashMap;
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};

use grammers_client::media::{Media, Uploaded};
use grammers_client::message::InputMessage;
use grammers_client::peer::Peer;
use grammers_client::session::storages::SqliteSession;
use grammers_client::session::types::PeerRef;
use grammers_client::{tl, Client, InvocationError, SenderPool, SignInError};
use grammers_client::client::{LoginToken, PasswordToken};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncSeekExt, ReadBuf};
use tracing::{info, warn};

/// Telegram download chunk size (max allowed by the API).
pub const CHUNK: u64 = 512 * 1024;
/// Size of one stored piece of a file. Non-Premium accounts allow 2 GB per
/// document; 512 MB keeps retries cheap and reads well distributed.
pub const PART_SIZE: u64 = 512 * 1024 * 1024;
pub const INDEX_TAG: &str = "#tgdrive_index";

#[derive(Serialize, Deserialize, Clone)]
pub struct ChannelInfo {
    pub title: String,
    pub peer: PeerRef,
    #[serde(default)]
    pub index_msg: i32,
}

pub fn channel_file(session: &Path) -> PathBuf {
    session.with_extension("channel.json")
}

pub fn load_channel(session: &Path) -> Result<ChannelInfo, String> {
    let text = std::fs::read_to_string(channel_file(session)).map_err(|_| "Not logged in (no channel file). Run login.".to_string())?;
    serde_json::from_str(&text).map_err(|e| format!("channel file: {e}"))
}

pub fn save_channel(session: &Path, info: &ChannelInfo) -> Result<(), String> {
    let text = serde_json::to_string_pretty(info).map_err(|e| e.to_string())?;
    std::fs::write(channel_file(session), text).map_err(|e| e.to_string())
}

pub async fn connect(session_path: &Path, api_id: i32) -> Result<Client, String> {
    let session = Arc::new(
        SqliteSession::open(session_path)
            .await
            .map_err(|e| format!("cannot open session {}: {e}", session_path.display()))?,
    );
    let SenderPool { runner, handle, .. } = SenderPool::new(Arc::clone(&session), api_id);
    let client = Client::new(handle);
    tokio::spawn(runner.run());
    Ok(client)
}

fn prompt(message: &str) -> String {
    print!("{message}");
    let _ = io::stdout().flush();
    let mut line = String::new();
    let _ = io::stdin().lock().read_line(&mut line);
    line.trim().to_string()
}

/// Removes spaces, dashes and brackets; turns a leading 00 into +; offers +91
/// for a bare 10-digit Indian mobile number.
fn normalize_phone(input: &str) -> String {
    let mut p: String = input.chars().filter(|c| c.is_ascii_digit() || *c == '+').collect();
    if let Some(rest) = p.strip_prefix("00") {
        p = format!("+{rest}");
    }
    if !p.starts_with('+') {
        if p.len() == 10 && p.starts_with(['6', '7', '8', '9']) {
            let answer = prompt(&format!("No country code. Use +91{p}? (Y/N): "));
            if answer.eq_ignore_ascii_case("y") || answer.is_empty() {
                return format!("+91{p}");
            }
            println!("Type the number with its country code, e.g. +44XXXXXXXXXX.");
            return String::new();
        }
        p = format!("+{p}");
    }
    p
}

/// Reads a line without echoing it (for the 2FA password).
fn prompt_hidden(message: &str) -> String {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::System::Console::{
            GetConsoleMode, GetStdHandle, SetConsoleMode, CONSOLE_MODE, ENABLE_ECHO_INPUT, STD_INPUT_HANDLE,
        };
        if let Ok(h) = GetStdHandle(STD_INPUT_HANDLE) {
            let mut mode = CONSOLE_MODE(0);
            if GetConsoleMode(h, &mut mode).is_ok() {
                let _ = SetConsoleMode(h, CONSOLE_MODE(mode.0 & !ENABLE_ECHO_INPUT.0));
                let value = prompt(message);
                let _ = SetConsoleMode(h, mode);
                println!();
                return value;
            }
        }
    }
    prompt(message)
}

/// Interactive login and storage channel setup.
pub async fn login(session_path: &Path, api_id: i32, api_hash: &str, channel_title: &str) -> Result<(), String> {
    let client = connect(session_path, api_id).await?;
    if !client.is_authorized().await.map_err(|e| e.to_string())? {
        println!();
        println!("Telegram login (use the storage account, not your main account).");
        let mut attempt = 0;
        let token = loop {
            attempt += 1;
            let phone = normalize_phone(&prompt("Phone number with country code (e.g. +91XXXXXXXXXX): "));
            if phone.is_empty() {
                continue;
            }
            match client.request_login_code(&phone, api_hash).await {
                Ok(token) => break token,
                Err(e) if e.to_string().contains("PHONE_NUMBER_INVALID") && attempt < 5 => {
                    println!("Telegram says {phone} is not a valid number. Include the country code, e.g. +91XXXXXXXXXX.");
                }
                Err(e) if e.to_string().contains("PHONE_NUMBER_BANNED") => {
                    return Err("This phone number is banned by Telegram.".into());
                }
                Err(e) => return Err(format!("could not request the login code: {e}")),
            }
        };
        println!("Code sent. It arrives in the Telegram app of that account (or by SMS).");
        let mut code_attempt = 0;
        let signed = loop {
            code_attempt += 1;
            let code: String = prompt("Code sent by Telegram: ").chars().filter(|c| c.is_ascii_digit()).collect();
            match client.sign_in(&token, &code).await {
                Err(SignInError::InvalidCode) if code_attempt < 3 => {
                    println!("Wrong code, try again.");
                }
                other => break other,
            }
        };
        match signed {
            Ok(_) => {}
            Err(SignInError::PasswordRequired(password_token)) => {
                let hint = password_token.hint().unwrap_or("none").to_string();
                let password = prompt_hidden(&format!("Two-step verification password (hint: {hint}): "));
                client
                    .check_password(password_token, password.trim())
                    .await
                    .map_err(|e| format!("password rejected: {e}"))?;
            }
            Err(e) => return Err(format!("sign-in failed: {e}")),
        }
    }
    let me = client.get_me().await.map_err(|e| e.to_string())?;
    println!("Logged in as {}.", me.full_name());

    let peer = match find_channel(&client, channel_title).await? {
        Some(p) => {
            println!("Using existing private channel \"{channel_title}\".");
            p
        }
        None => {
            println!("Creating private channel \"{channel_title}\"...");
            client
                .invoke(&tl::functions::channels::CreateChannel {
                    broadcast: true,
                    megagroup: false,
                    for_import: false,
                    forum: false,
                    title: channel_title.to_string(),
                    about: "TG Drive storage. Do not delete or edit messages here.".to_string(),
                    geo_point: None,
                    address: None,
                    ttl_period: None,
                })
                .await
                .map_err(|e| format!("could not create the channel: {e}"))?;
            find_channel(&client, channel_title)
                .await?
                .ok_or("channel was created but could not be found")?
        }
    };
    let mut info = ChannelInfo { title: channel_title.to_string(), peer, index_msg: 0 };
    if let Ok(old) = load_channel(session_path) {
        if old.peer.id == info.peer.id {
            info.index_msg = old.index_msg;
        }
    }
    save_channel(session_path, &info)?;
    println!("Ready.");
    Ok(())
}

/// Step-by-step login for a GUI: phone -> code -> (password) -> channel.
pub struct LoginFlow {
    client: Client,
    session: PathBuf,
    api_hash: String,
    login_token: Option<LoginToken>,
    password_token: Option<PasswordToken>,
}

/// What the GUI should ask next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoginStep {
    Code,
    Password { hint: String },
    Done { name: String },
}

impl LoginFlow {
    pub async fn new(session: &Path, api_id: i32, api_hash: &str) -> Result<LoginFlow, String> {
        let client = connect(session, api_id).await?;
        Ok(LoginFlow {
            client,
            session: session.to_path_buf(),
            api_hash: api_hash.to_string(),
            login_token: None,
            password_token: None,
        })
    }

    /// Already logged in (saved session)?
    pub async fn is_authorized(&self) -> bool {
        self.client.is_authorized().await.unwrap_or(false)
    }

    pub async fn send_code(&mut self, phone: &str) -> Result<LoginStep, String> {
        let phone: String = phone.chars().filter(|c| c.is_ascii_digit() || *c == '+').collect();
        if !phone.starts_with('+') {
            return Err("Enter the number with its country code, e.g. +91XXXXXXXXXX.".into());
        }
        let token = self.client.request_login_code(&phone, &self.api_hash).await.map_err(|e| {
            let s = e.to_string();
            if s.contains("PHONE_NUMBER_INVALID") {
                "Telegram says this phone number is invalid.".to_string()
            } else {
                format!("Could not send the code: {s}")
            }
        })?;
        self.login_token = Some(token);
        Ok(LoginStep::Code)
    }

    pub async fn submit_code(&mut self, code: &str) -> Result<LoginStep, String> {
        let token = self.login_token.as_ref().ok_or("Request a code first.")?;
        let code: String = code.chars().filter(|c| c.is_ascii_digit()).collect();
        match self.client.sign_in(token, &code).await {
            Ok(user) => Ok(LoginStep::Done { name: user.full_name() }),
            Err(SignInError::PasswordRequired(pt)) => {
                let hint = pt.hint().unwrap_or("").to_string();
                self.password_token = Some(pt);
                Ok(LoginStep::Password { hint })
            }
            Err(SignInError::InvalidCode) => Err("Wrong code. Try again.".into()),
            Err(e) => Err(format!("Sign-in failed: {e}")),
        }
    }

    pub async fn submit_password(&mut self, password: &str) -> Result<LoginStep, String> {
        let pt = self.password_token.take().ok_or("No password requested.")?;
        match self.client.check_password(pt, password).await {
            Ok(user) => Ok(LoginStep::Done { name: user.full_name() }),
            Err(e) => Err(format!("Password rejected: {e}")),
        }
    }

    /// Finds or creates the storage channel and saves its details.
    pub async fn finish(&self, channel_title: &str) -> Result<(), String> {
        let peer = ensure_channel(&self.client, channel_title).await?;
        let mut info = ChannelInfo { title: channel_title.to_string(), peer, index_msg: 0 };
        if let Ok(old) = load_channel(&self.session) {
            if old.peer.id == info.peer.id {
                info.index_msg = old.index_msg;
            }
        }
        save_channel(&self.session, &info)
    }
}

async fn ensure_channel(client: &Client, title: &str) -> Result<PeerRef, String> {
    if let Some(p) = find_channel(client, title).await? {
        return Ok(p);
    }
    client
        .invoke(&tl::functions::channels::CreateChannel {
            broadcast: true,
            megagroup: false,
            for_import: false,
            forum: false,
            title: title.to_string(),
            about: "MultiDrive storage. Do not delete or edit messages here.".to_string(),
            geo_point: None,
            address: None,
            ttl_period: None,
        })
        .await
        .map_err(|e| format!("could not create the channel: {e}"))?;
    find_channel(client, title)
        .await?
        .ok_or_else(|| "channel was created but could not be found".to_string())
}

async fn find_channel(client: &Client, title: &str) -> Result<Option<PeerRef>, String> {
    let mut dialogs = client.iter_dialogs();
    while let Some(d) = dialogs.next().await.map_err(|e| e.to_string())? {
        if let Peer::Channel(c) = d.peer() {
            if c.title() == title {
                return Ok(Some(d.peer_ref()));
            }
        }
    }
    Ok(None)
}

/// Counts bytes read from an upload source (live upload progress).
struct CountingReader<R> {
    inner: R,
    counter: Arc<AtomicU64>,
}

impl<R: AsyncRead + Unpin> AsyncRead for CountingReader<R> {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
        let before = buf.filled().len();
        let res = Pin::new(&mut self.inner).poll_read(cx, buf);
        let n = buf.filled().len() - before;
        if n > 0 {
            self.counter.fetch_add(n as u64, Ordering::Relaxed);
        }
        res
    }
}

/// What the store needs from the remote side (Telegram, or a fake in tests).
#[async_trait::async_trait]
pub trait Remote: Send + Sync {
    async fn load_index(&self) -> Result<Option<(i32, Vec<u8>)>, String>;
    async fn save_index(&self, data: Vec<u8>) -> Result<i32, String>;
    async fn upload_range(
        &self,
        path: &Path,
        offset: u64,
        len: u64,
        name: &str,
        caption: &str,
        counter: Arc<AtomicU64>,
    ) -> Result<i32, String>;
    async fn download_chunks(&self, msg: i32, first: u64, last: u64) -> Result<Vec<Vec<u8>>, String>;
    async fn delete(&self, ids: &[i32]) -> Result<(), String>;
}

#[async_trait::async_trait]
impl Remote for Tg {
    async fn load_index(&self) -> Result<Option<(i32, Vec<u8>)>, String> {
        Tg::load_index(self).await
    }
    async fn save_index(&self, data: Vec<u8>) -> Result<i32, String> {
        Tg::save_index(self, data).await
    }
    async fn upload_range(
        &self,
        path: &Path,
        offset: u64,
        len: u64,
        name: &str,
        caption: &str,
        counter: Arc<AtomicU64>,
    ) -> Result<i32, String> {
        Tg::upload_range(self, path, offset, len, name, caption, counter).await
    }
    async fn download_chunks(&self, msg: i32, first: u64, last: u64) -> Result<Vec<Vec<u8>>, String> {
        Tg::download_chunks(self, msg, first, last).await
    }
    async fn delete(&self, ids: &[i32]) -> Result<(), String> {
        Tg::delete(self, ids).await
    }
}

pub struct Tg {
    pub client: Client,
    pub channel: Mutex<ChannelInfo>,
    session_path: PathBuf,
    media: Mutex<HashMap<i32, Media>>,
}

fn is_file_ref_error(e: &InvocationError) -> bool {
    e.is("FILE_REFERENCE_*")
}

impl Tg {
    pub async fn open(session_path: &Path, api_id: i32) -> Result<Tg, String> {
        let channel = load_channel(session_path)?;
        let client = connect(session_path, api_id).await?;
        if !client.is_authorized().await.map_err(|e| format!("Telegram connection failed: {e}"))? {
            return Err("Telegram session is not authorized. Run login again.".into());
        }
        Ok(Tg {
            client,
            channel: Mutex::new(channel),
            session_path: session_path.to_path_buf(),
            media: Mutex::new(HashMap::new()),
        })
    }

    pub fn peer(&self) -> PeerRef {
        self.channel.lock().map(|c| c.peer).expect("channel lock")
    }

    /// Uploads `len` bytes of `path` starting at `offset` as a document; returns the message id.
    pub async fn upload_range(
        &self,
        path: &Path,
        offset: u64,
        len: u64,
        name: &str,
        caption: &str,
        counter: Arc<AtomicU64>,
    ) -> Result<i32, String> {
        let mut file = tokio::fs::File::open(path).await.map_err(|e| format!("open {}: {e}", path.display()))?;
        file.seek(std::io::SeekFrom::Start(offset)).await.map_err(|e| e.to_string())?;
        let mut reader = CountingReader { inner: file.take(len), counter };
        let uploaded = self
            .client
            .upload_stream(&mut reader, len as usize, name.to_string())
            .await
            .map_err(|e| format!("upload failed: {e}"))?;
        self.send_document(uploaded, name, caption).await
    }

    pub async fn upload_bytes(&self, data: Vec<u8>, name: &str, caption: &str) -> Result<i32, String> {
        let len = data.len();
        let mut cursor = std::io::Cursor::new(data);
        let uploaded = self
            .client
            .upload_stream(&mut cursor, len, name.to_string())
            .await
            .map_err(|e| format!("upload failed: {e}"))?;
        self.send_document(uploaded, name, caption).await
    }

    fn document_media(uploaded: Uploaded, name: &str) -> tl::enums::InputMedia {
        tl::types::InputMediaUploadedDocument {
            nosound_video: false,
            force_file: true,
            spoiler: false,
            file: uploaded.raw,
            thumb: None,
            mime_type: "application/octet-stream".to_string(),
            attributes: vec![tl::types::DocumentAttributeFilename { file_name: name.to_string() }.into()],
            stickers: None,
            ttl_seconds: None,
            video_cover: None,
            video_timestamp: None,
        }
        .into()
    }

    async fn send_document(&self, uploaded: Uploaded, name: &str, caption: &str) -> Result<i32, String> {
        let msg = InputMessage::new().text(caption).media(Self::document_media(uploaded, name)).silent(true);
        let sent = self
            .client
            .send_message(self.peer(), msg)
            .await
            .map_err(|e| format!("send failed: {e}"))?;
        Ok(sent.id())
    }

    pub async fn delete(&self, ids: &[i32]) -> Result<(), String> {
        for chunk in ids.chunks(100) {
            self.client
                .delete_messages(self.peer(), chunk)
                .await
                .map_err(|e| format!("delete failed: {e}"))?;
        }
        if let Ok(mut m) = self.media.lock() {
            for id in ids {
                m.remove(id);
            }
        }
        Ok(())
    }

    async fn fetch_media(&self, msg: i32) -> Result<Media, String> {
        let found = self
            .client
            .get_messages_by_id(self.peer(), &[msg])
            .await
            .map_err(|e| format!("cannot load message {msg}: {e}"))?;
        let media = found
            .into_iter()
            .next()
            .flatten()
            .and_then(|m| m.media())
            .ok_or_else(|| format!("message {msg} has no file (deleted in Telegram?)"))?;
        if let Ok(mut m) = self.media.lock() {
            m.insert(msg, media.clone());
        }
        Ok(media)
    }

    async fn media_for(&self, msg: i32) -> Result<Media, String> {
        let cached = self.media.lock().ok().and_then(|m| m.get(&msg).cloned());
        match cached {
            Some(m) => Ok(m),
            None => self.fetch_media(msg).await,
        }
    }

    /// Downloads chunks `first..=last` (CHUNK-sized) of a document.
    pub async fn download_chunks(&self, msg: i32, first: u64, last: u64) -> Result<Vec<Vec<u8>>, String> {
        for attempt in 0..2 {
            let media = if attempt == 0 { self.media_for(msg).await? } else { self.fetch_media(msg).await? };
            let mut iter = self
                .client
                .iter_download(&media)
                .chunk_size(CHUNK as i32)
                .skip_chunks(first as i32);
            let mut out = Vec::new();
            let mut failed_ref = false;
            for _ in first..=last {
                match iter.next().await {
                    Ok(Some(data)) => out.push(data),
                    Ok(None) => break,
                    Err(e) if is_file_ref_error(&e) && attempt == 0 => {
                        failed_ref = true;
                        break;
                    }
                    Err(e) => return Err(format!("download failed: {e}")),
                }
            }
            if !failed_ref {
                return Ok(out);
            }
            info!("file reference expired for message {msg}; refreshing");
        }
        Err("download failed: file reference expired".into())
    }

    /// Loads the index document, finding it by tag if its id is unknown.
    pub async fn load_index(&self) -> Result<Option<(i32, Vec<u8>)>, String> {
        let mut msg_id = self.channel.lock().map(|c| c.index_msg).unwrap_or(0);
        if msg_id == 0 {
            let mut search = self.client.search_messages(self.peer()).query(INDEX_TAG);
            if let Some(m) = search.next().await.map_err(|e| e.to_string())? {
                msg_id = m.id();
            }
        }
        if msg_id == 0 {
            return Ok(None);
        }
        let media = match self.fetch_media(msg_id).await {
            Ok(m) => m,
            Err(e) => {
                warn!("index message {msg_id} unavailable: {e}");
                return Ok(None);
            }
        };
        let mut data = Vec::new();
        let mut iter = self.client.iter_download(&media).chunk_size(CHUNK as i32);
        while let Some(chunk) = iter.next().await.map_err(|e| format!("index download: {e}"))? {
            data.extend_from_slice(&chunk);
        }
        self.set_index_msg(msg_id);
        Ok(Some((msg_id, data)))
    }

    /// Saves the index: edits the index message in place (no new messages, no
    /// pin notifications); creates and pins it the first time.
    pub async fn save_index(&self, data: Vec<u8>) -> Result<i32, String> {
        let name = "tgdrive-index.json.gz";
        let caption = format!("{INDEX_TAG} - TG Drive folder index. Do not delete.");
        let msg_id = self.channel.lock().map(|c| c.index_msg).unwrap_or(0);
        let len = data.len();
        let mut cursor = std::io::Cursor::new(data.clone());
        let uploaded = self
            .client
            .upload_stream(&mut cursor, len, name.to_string())
            .await
            .map_err(|e| format!("index upload failed: {e}"))?;
        if msg_id != 0 {
            let edit = InputMessage::new().text(&caption).media(Self::document_media(uploaded, name));
            match self.client.edit_message(self.peer(), msg_id, edit).await {
                Ok(()) => {
                    if let Ok(mut m) = self.media.lock() {
                        m.remove(&msg_id);
                    }
                    return Ok(msg_id);
                }
                Err(e) => warn!("index edit failed ({e}); creating a new index message"),
            }
        }
        let new_id = self.upload_bytes(data, name, &caption).await?;
        let _ = self.client.pin_message(self.peer(), new_id).await;
        self.set_index_msg(new_id);
        Ok(new_id)
    }

    fn set_index_msg(&self, id: i32) {
        if let Ok(mut c) = self.channel.lock() {
            if c.index_msg != id {
                c.index_msg = id;
                let _ = save_channel(&self.session_path, &c);
            }
        }
    }
}
