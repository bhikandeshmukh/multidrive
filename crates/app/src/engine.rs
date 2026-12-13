//! Runs one account's drive in this process (`multidrive mount <id>`).
//! The supervisor starts one such process per enabled account, so a problem
//! in one account never takes the others down.

use crate::accounts::{Account, Accounts, Kind};
use crate::secrets;

pub fn run(id: &str) -> Result<(), String> {
    let accounts = Accounts::load();
    let acc = accounts.get(id).cloned().ok_or_else(|| format!("unknown account {id}"))?;
    std::fs::create_dir_all(acc.cache_dir()).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(acc.stop_file());
    match &acc.kind {
        Kind::Hf { bucket } => run_hf(&acc, bucket),
        Kind::Tg { api_id, .. } => run_tg(&acc, *api_id),
    }
}

fn run_hf(acc: &Account, bucket: &str) -> Result<(), String> {
    let token = secrets::load(acc)?;
    // hf-mount reads these from the environment of this (child) process.
    std::env::set_var("HF_TOKEN", token);
    std::env::set_var("HF_MOUNT_LABEL", &acc.label);
    std::env::set_var("HF_MOUNT_STATUS_FILE", acc.status_file());
    std::env::set_var("HF_MOUNT_STOP_FILE", acc.stop_file());
    match acc.quota_gb {
        Some(gb) => std::env::set_var("HF_MOUNT_QUOTA_BYTES", (gb * 1_000_000_000).to_string()),
        None => std::env::remove_var("HF_MOUNT_QUOTA_BYTES"),
    }
    let mut args: Vec<String> = vec![
        "hf-mount".into(),
        "--advanced-writes".into(),
        "--cache-dir".into(),
        acc.cache_dir().to_string_lossy().to_string(),
        "--cache-size".into(),
        (acc.cache_gb * 1_000_000_000).to_string(),
    ];
    if acc.read_only {
        args.push("--read-only".into());
    }
    args.extend(["bucket".to_string(), bucket.to_string(), acc.drive()]);

    let s = hf_mount::setup::setup_from(args, false);
    #[cfg(windows)]
    return hf_mount::winfsp_fs::mount_winfsp(s.virtual_fs.clone(), s.runtime.clone(), &acc.drive(), s.read_only, &acc.label);
    #[cfg(not(windows))]
    {
        drop(s);
        Err("Drives can only be mounted on Windows.".into())
    }
}

fn run_tg(acc: &Account, api_id: i32) -> Result<(), String> {
    init_tracing();
    tg_engine::run_mount(tg_engine::MountConfig {
        api_id,
        session: acc.session_file(),
        drive: acc.drive(),
        label: acc.label.clone(),
        cache_dir: acc.cache_dir(),
        cache_size: acc.cache_gb * 1_000_000_000,
        read_only: acc.read_only,
        status_file: Some(acc.status_file()),
        stop_file: Some(acc.stop_file()),
    })
}

fn init_tracing() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info,grammers=warn")),
        )
        .with_ansi(false)
        .try_init();
}
