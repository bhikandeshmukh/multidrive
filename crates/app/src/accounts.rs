//! Accounts: each one is a Hugging Face bucket or a Telegram channel mounted
//! on its own drive letter. Stored in %LOCALAPPDATA%\MultiDrive\accounts.json;
//! secrets are encrypted per Windows user with DPAPI (see secrets.rs).

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

pub fn data_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("C:\\MultiDrive"));
    base.join("MultiDrive")
}

pub fn accounts_file() -> PathBuf {
    data_dir().join("accounts.json")
}

pub fn log_dir() -> PathBuf {
    data_dir().join("logs")
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Kind {
    /// Hugging Face Storage Bucket `owner/bucket[/subfolder]`.
    Hf { bucket: String },
    /// Telegram private channel (created on login if missing).
    Tg { channel: String, api_id: i32 },
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Account {
    /// Stable slug, also the folder name under data_dir()/accounts.
    pub id: String,
    pub kind: Kind,
    /// Drive letter, 'D'..='Z'.
    pub letter: char,
    /// Name shown in Explorer and the app.
    pub label: String,
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default = "ten")]
    pub cache_gb: u64,
    #[serde(default)]
    pub read_only: bool,
    /// Optional quota override for HF accounts (GB); None = auto.
    #[serde(default)]
    pub quota_gb: Option<u64>,
}

fn yes() -> bool {
    true
}
fn ten() -> u64 {
    10
}

impl Account {
    pub fn drive(&self) -> String {
        format!("{}:", self.letter)
    }

    pub fn dir(&self) -> PathBuf {
        data_dir().join("accounts").join(&self.id)
    }

    pub fn cache_dir(&self) -> PathBuf {
        self.dir().join("cache")
    }

    pub fn status_file(&self) -> PathBuf {
        self.dir().join("status.json")
    }

    pub fn stop_file(&self) -> PathBuf {
        self.dir().join("stop-mount.flag")
    }

    pub fn log_file(&self) -> PathBuf {
        self.dir().join("mount.log")
    }

    pub fn session_file(&self) -> PathBuf {
        self.dir().join("telegram.session")
    }

    pub fn kind_name(&self) -> &'static str {
        match self.kind {
            Kind::Hf { .. } => "Hugging Face",
            Kind::Tg { .. } => "Telegram",
        }
    }

    pub fn target(&self) -> String {
        match &self.kind {
            Kind::Hf { bucket } => bucket.clone(),
            Kind::Tg { channel, .. } => format!("channel \"{channel}\""),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Accounts {
    pub accounts: Vec<Account>,
}

impl Accounts {
    pub fn load() -> Accounts {
        fs::read(accounts_file())
            .ok()
            .and_then(|d| serde_json::from_slice(&d).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> Result<(), String> {
        fs::create_dir_all(data_dir()).map_err(|e| e.to_string())?;
        let json = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        let tmp = accounts_file().with_extension("tmp");
        fs::write(&tmp, json).map_err(|e| e.to_string())?;
        fs::rename(&tmp, accounts_file()).map_err(|e| e.to_string())
    }

    pub fn get(&self, id: &str) -> Option<&Account> {
        self.accounts.iter().find(|a| a.id == id)
    }

    /// Letters already used by our accounts.
    pub fn used_letters(&self) -> Vec<char> {
        self.accounts.iter().map(|a| a.letter).collect()
    }

    /// Makes a unique id from a label ("Work HF" -> "work-hf", "work-hf-2").
    pub fn new_id(&self, label: &str) -> String {
        let base: String = label
            .to_lowercase()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect::<String>()
            .split('-')
            .filter(|p| !p.is_empty())
            .collect::<Vec<_>>()
            .join("-");
        let base = if base.is_empty() { "drive".to_string() } else { base };
        let mut id = base.clone();
        let mut n = 2;
        while self.get(&id).is_some() {
            id = format!("{base}-{n}");
            n += 1;
        }
        id
    }

    /// First free letter from `preferred` onwards (skips ours and existing drives).
    pub fn free_letter(&self, preferred: char) -> Option<char> {
        let used = self.used_letters();
        let order: Vec<char> = (preferred..='Z').chain('D'..preferred).collect();
        order.into_iter().find(|c| !used.contains(c) && !crate::sys::drive_reachable(&format!("{c}:")))
    }

    pub fn validate(&self, acc: &Account) -> Result<(), String> {
        if !('D'..='Z').contains(&acc.letter) {
            return Err("Drive letter must be between D and Z.".into());
        }
        if self.accounts.iter().any(|a| a.id != acc.id && a.letter == acc.letter) {
            return Err(format!("Drive {}: is already used by another account.", acc.letter));
        }
        if let Kind::Hf { bucket } = &acc.kind {
            if bucket.split('/').filter(|p| !p.is_empty()).count() < 2 {
                return Err("Bucket must look like owner/bucket.".into());
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_unique_slugs() {
        let mut a = Accounts::default();
        let id = a.new_id("Work HF #1");
        assert_eq!(id, "work-hf-1");
        a.accounts.push(Account {
            id: id.clone(),
            kind: Kind::Hf { bucket: "a/b".into() },
            letter: 'U',
            label: "x".into(),
            enabled: true,
            cache_gb: 10,
            read_only: false,
            quota_gb: None,
        });
        assert_eq!(a.new_id("Work HF 1"), "work-hf-1-2");
        let json = serde_json::to_string(&a).unwrap();
        assert!(json.contains("\"type\":\"hf\""));
    }
}
