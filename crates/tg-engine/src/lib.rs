//! MultiDrive Telegram engine: a private Telegram channel as a Windows drive.
//!
//! - `login` / `login_steps`: Telegram login and storage channel setup
//! - `check`: is the saved session logged in
//! - `run_mount`: mount a drive letter and block until stopped

pub mod index;
pub mod store;
pub mod tg;

#[cfg(windows)]
pub mod fs;

use std::path::PathBuf;
use std::sync::Arc;

/// Everything a mount needs.
#[derive(Clone, Debug)]
pub struct MountConfig {
    pub api_id: i32,
    pub session: PathBuf,
    pub drive: String,
    pub label: String,
    pub cache_dir: PathBuf,
    pub cache_size: u64,
    pub read_only: bool,
    pub status_file: Option<PathBuf>,
    pub stop_file: Option<PathBuf>,
}

/// Interactive console login (used by the CLI).
pub async fn login(session: &std::path::Path, api_id: i32, api_hash: &str, channel_title: &str) -> Result<(), String> {
    tg::login(session, api_id, api_hash, channel_title).await
}

pub async fn check(session: &std::path::Path, api_id: i32) -> Result<(), String> {
    tg::load_channel(session)?;
    let client = tg::connect(session, api_id).await?;
    if client.is_authorized().await.map_err(|e| e.to_string())? {
        Ok(())
    } else {
        Err("not logged in".into())
    }
}

/// Mounts the drive and blocks until the stop file appears or the console
/// asks to stop. Must be called outside a tokio runtime.
#[cfg(windows)]
pub fn run_mount(cfg: MountConfig) -> Result<(), String> {
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().map_err(|e| e.to_string())?;
    let store = rt.block_on(async {
        let tg: Arc<dyn tg::Remote> = Arc::new(tg::Tg::open(&cfg.session, cfg.api_id).await?);
        store::Store::open(tg, &cfg.cache_dir, cfg.cache_size, cfg.read_only).await
    })?;
    {
        let _guard = rt.enter();
        store.spawn_background(cfg.status_file.clone());
    }
    fs::mount(store, &cfg.drive, &cfg.label, cfg.stop_file.clone())
}

#[cfg(not(windows))]
pub fn run_mount(_cfg: MountConfig) -> Result<(), String> {
    let _ = Arc::new(());
    Err("mounting is only supported on Windows".into())
}
