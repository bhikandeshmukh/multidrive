//! hf-mount with the WinFsp backend: a native Windows drive that works on
//! every Windows edition (Home included). Requires WinFsp to be installed.
//!
//! Extra environment variables:
//!   HF_MOUNT_LABEL       volume label shown in Explorer (default "HF Drive")
//!   HF_MOUNT_STOP_FILE   create this file to unmount cleanly
//!   HF_MOUNT_STATUS_FILE live status JSON (see live_status.rs)

use tracing::{error, info};

use hf_mount::setup::setup;

fn main() {
    let s = setup(false);
    let label = std::env::var("HF_MOUNT_LABEL").unwrap_or_else(|_| "HF Drive".to_string());
    let mount_point = s.mount_point.to_string_lossy().to_string();

    if let Err(e) = hf_mount::winfsp_fs::mount_winfsp(
        s.virtual_fs.clone(),
        s.runtime.clone(),
        &mount_point,
        s.read_only,
        &label,
    ) {
        error!("{}", e);
        std::process::exit(1);
    }

    info!("Unmounted cleanly");
}
