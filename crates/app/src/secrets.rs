//! Per-account secrets (HF token, Telegram API hash), encrypted with Windows
//! DPAPI for the current user: only this Windows account on this PC can read them.

use std::fs;
use std::path::PathBuf;

use crate::accounts::Account;

fn secret_path(acc: &Account) -> PathBuf {
    acc.dir().join("secret.bin")
}

#[cfg(windows)]
fn protect(data: &[u8]) -> Result<Vec<u8>, String> {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{CryptProtectData, CRYPT_INTEGER_BLOB};
    unsafe {
        let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
        let mut output = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
        let desc = crate::sys::wide("MultiDrive");
        if CryptProtectData(&input, desc.as_ptr(), std::ptr::null(), std::ptr::null(), std::ptr::null(), 0, &mut output) == 0 {
            return Err("DPAPI encryption failed".into());
        }
        let out = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(output.pbData as _);
        Ok(out)
    }
}

#[cfg(windows)]
fn unprotect(data: &[u8]) -> Result<Vec<u8>, String> {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{CryptUnprotectData, CRYPT_INTEGER_BLOB};
    unsafe {
        let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
        let mut output = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
        if CryptUnprotectData(&input, std::ptr::null_mut(), std::ptr::null(), std::ptr::null(), std::ptr::null(), 0, &mut output)
            == 0
        {
            return Err("DPAPI decryption failed (secret saved by another Windows user or PC?)".into());
        }
        let out = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(output.pbData as _);
        Ok(out)
    }
}

#[cfg(not(windows))]
fn protect(data: &[u8]) -> Result<Vec<u8>, String> {
    Ok(data.to_vec())
}

#[cfg(not(windows))]
fn unprotect(data: &[u8]) -> Result<Vec<u8>, String> {
    Ok(data.to_vec())
}

pub fn save(acc: &Account, secret: &str) -> Result<(), String> {
    fs::create_dir_all(acc.dir()).map_err(|e| e.to_string())?;
    let enc = protect(secret.as_bytes())?;
    fs::write(secret_path(acc), enc).map_err(|e| e.to_string())
}

pub fn load(acc: &Account) -> Result<String, String> {
    let enc = fs::read(secret_path(acc)).map_err(|_| format!("No saved secret for account {}", acc.id))?;
    let dec = unprotect(&enc)?;
    String::from_utf8(dec).map_err(|_| "secret is not valid text".into())
}

pub fn exists(acc: &Account) -> bool {
    secret_path(acc).exists()
}
