//! Reports the real Hugging Face storage quota as the mount's size.
//!
//! The NFS FSSTAT reply (what Windows Explorer and `df` show) used to be a
//! hardcoded 1 TiB. This module polls the Hub every 10 minutes and publishes
//! `total = quota` and `free = quota - used` through `live_status::set_volume_size`.
//! Between polls, bytes uploaded by this mount are added to `used` locally.
//!
//! - used:  sum of `storage` of the namespace's private repos and buckets from
//!          `/api/settings/repositories` (or the org variant). Falls back to
//!          the bucket's own `size` from `/api/buckets/{id}`.
//! - quota: `HF_MOUNT_QUOTA_BYTES` if set, otherwise 1 TB for PRO users and
//!          100 GB for free users (from `/api/whoami-v2`).

#![cfg(any(feature = "nfs", feature = "winfsp"))]

use std::time::Duration;

use serde_json::Value;
use tracing::{info, warn};

const REFRESH_INTERVAL: Duration = Duration::from_secs(600);
const LOCAL_TICK: Duration = Duration::from_secs(5);
const FREE_QUOTA: u64 = 100 * 1000 * 1000 * 1000;
const PRO_QUOTA: u64 = 1000 * 1000 * 1000 * 1000;

#[derive(Clone)]
pub struct StorageStatsConfig {
    pub endpoint: String,
    pub token: Option<String>,
    /// `owner/bucket` (any subfolder already stripped).
    pub bucket_id: String,
}

/// Spawns the background refresher on the given runtime.
pub fn spawn(runtime: &tokio::runtime::Handle, config: StorageStatsConfig) {
    runtime.spawn(async move {
        let client = match reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .user_agent(concat!("hf-mount/", env!("CARGO_PKG_VERSION"), " storage-stats"))
            .build()
        {
            Ok(c) => c,
            Err(e) => {
                warn!("storage stats disabled: cannot build HTTP client: {e}");
                return;
            }
        };
        let env_quota = std::env::var("HF_MOUNT_QUOTA_BYTES")
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
            .filter(|v| *v > 0);

        use std::sync::atomic::Ordering;
        let mut base: Option<(u64, u64, u64)> = None; // (quota, used, uploaded_total at refresh)
        loop {
            match refresh(&client, &config, env_quota).await {
                Ok((quota, used)) => {
                    let free = quota.saturating_sub(used);
                    crate::live_status::set_volume_size(quota, free);
                    base = Some((quota, used, crate::live_status::UPLOADED_BYTES_TOTAL.load(Ordering::Relaxed)));
                    info!(
                        "Storage stats: {} used of {} ({} free)",
                        human(used),
                        human(quota),
                        human(free)
                    );
                }
                Err(e) => warn!("Storage stats refresh failed: {e}"),
            }
            // One Hub call per REFRESH_INTERVAL. In between, count our own
            // uploads locally so Explorer reflects them right away.
            let ticks = REFRESH_INTERVAL.as_secs() / LOCAL_TICK.as_secs();
            for _ in 0..ticks {
                tokio::time::sleep(LOCAL_TICK).await;
                if let Some((quota, used, uploaded_at_refresh)) = base {
                    let since = crate::live_status::UPLOADED_BYTES_TOTAL
                        .load(Ordering::Relaxed)
                        .saturating_sub(uploaded_at_refresh);
                    crate::live_status::set_volume_size(quota, quota.saturating_sub(used.saturating_add(since)));
                }
            }
        }
    });
}

async fn refresh(
    client: &reqwest::Client,
    config: &StorageStatsConfig,
    env_quota: Option<u64>,
) -> Result<(u64, u64), String> {
    let namespace = config
        .bucket_id
        .split('/')
        .next()
        .ok_or("invalid bucket id")?
        .to_string();

    let whoami = get_json(client, config, &format!("{}/api/whoami-v2", config.endpoint))
        .await
        .ok();
    let user_name = whoami
        .as_ref()
        .and_then(|w| w.get("name"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let is_pro = whoami
        .as_ref()
        .and_then(|w| w.get("isPro"))
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let is_own_namespace = user_name.as_deref() == Some(namespace.as_str());
    let quota = env_quota.unwrap_or(if is_own_namespace && is_pro { PRO_QUOTA } else { FREE_QUOTA });

    let list_url = if is_own_namespace || user_name.is_none() {
        format!("{}/api/settings/repositories", config.endpoint)
    } else {
        format!("{}/api/organizations/{}/settings/repositories", config.endpoint, namespace)
    };

    let used = match private_usage(client, config, &list_url).await {
        Ok(used) => used,
        Err(e) => {
            warn!("Storage stats: repository list unavailable ({e}), using bucket size only");
            bucket_size(client, config).await?
        }
    };
    Ok((quota, used))
}

/// Sums `storage` over private repos/buckets, following `Link: <...>; rel="next"`.
async fn private_usage(client: &reqwest::Client, config: &StorageStatsConfig, first_url: &str) -> Result<u64, String> {
    let mut url = Some(first_url.to_string());
    let mut total: u64 = 0;
    let mut pages = 0;
    while let Some(current) = url.take() {
        pages += 1;
        if pages > 100 {
            break;
        }
        let resp = authed(client.get(&current), config)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if !resp.status().is_success() {
            return Err(format!("HTTP {}", resp.status()));
        }
        url = next_link(resp.headers());
        let body: Value = resp.json().await.map_err(|e| e.to_string())?;
        let items = body.as_array().ok_or("unexpected response")?;
        for item in items {
            let private = item.get("visibility").and_then(Value::as_str) == Some("private");
            if private {
                total = total.saturating_add(item.get("storage").and_then(Value::as_u64).unwrap_or(0));
            }
        }
    }
    Ok(total)
}

async fn bucket_size(client: &reqwest::Client, config: &StorageStatsConfig) -> Result<u64, String> {
    let info = get_json(client, config, &format!("{}/api/buckets/{}", config.endpoint, config.bucket_id)).await?;
    info.get("size")
        .and_then(Value::as_u64)
        .ok_or_else(|| "bucket info has no size".to_string())
}

async fn get_json(client: &reqwest::Client, config: &StorageStatsConfig, url: &str) -> Result<Value, String> {
    let resp = authed(client.get(url), config)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {} for {url}", resp.status()));
    }
    resp.json().await.map_err(|e| e.to_string())
}

fn authed(req: reqwest::RequestBuilder, config: &StorageStatsConfig) -> reqwest::RequestBuilder {
    match &config.token {
        Some(token) => req.bearer_auth(token),
        None => req,
    }
}

fn next_link(headers: &reqwest::header::HeaderMap) -> Option<String> {
    let link = headers.get(reqwest::header::LINK)?.to_str().ok()?;
    for part in link.split(',') {
        let mut pieces = part.split(';');
        let target = pieces.next()?.trim();
        if pieces.any(|p| p.trim() == "rel=\"next\"") {
            return Some(target.trim_start_matches('<').trim_end_matches('>').to_string());
        }
    }
    None
}

fn human(bytes: u64) -> String {
    let b = bytes as f64;
    if b >= 1e12 {
        format!("{:.2} TB", b / 1e12)
    } else if b >= 1e9 {
        format!("{:.2} GB", b / 1e9)
    } else if b >= 1e6 {
        format!("{:.1} MB", b / 1e6)
    } else {
        format!("{bytes} B")
    }
}
