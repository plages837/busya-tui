//! Win32 DPAPI encrypted session storage and JSON preferences.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Prefs {
    pub theme: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct StoredSession {
    pub token: String,
}

pub fn default_storage_dir() -> PathBuf {
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        return PathBuf::from(local).join("BusyaTUI");
    }
    if let Ok(home) = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")) {
        return PathBuf::from(home).join(".config").join("busya-tui");
    }
    PathBuf::from(".busya-tui")
}

fn session_path(base_dir: &Path) -> PathBuf {
    base_dir.join("session_rs.dpapi")
}

fn prefs_path(base_dir: &Path) -> PathBuf {
    base_dir.join("prefs_rs.json")
}

#[cfg(windows)]
fn dpapi_protect(data: &[u8]) -> Result<Vec<u8>, String> {
    use std::ptr;
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{CryptProtectData, CRYPT_INTEGER_BLOB};

    let mut in_blob = CRYPT_INTEGER_BLOB {
        cbData: data.len() as u32,
        pbData: data.as_ptr() as *mut u8,
    };
    let mut out_blob = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: ptr::null_mut(),
    };
    let ok = unsafe {
        CryptProtectData(
            &mut in_blob,
            ptr::null(),
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            0,
            &mut out_blob,
        )
    };
    if ok == 0 || out_blob.pbData.is_null() {
        return Err("CryptProtectData failed".to_string());
    }
    let slice = unsafe { std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize) };
    let out = slice.to_vec();
    unsafe { LocalFree(out_blob.pbData as *mut _) };
    Ok(out)
}

#[cfg(windows)]
fn dpapi_unprotect(data: &[u8]) -> Result<Vec<u8>, String> {
    use std::ptr;
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{CryptUnprotectData, CRYPT_INTEGER_BLOB};

    let mut in_blob = CRYPT_INTEGER_BLOB {
        cbData: data.len() as u32,
        pbData: data.as_ptr() as *mut u8,
    };
    let mut out_blob = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: ptr::null_mut(),
    };
    let ok = unsafe {
        CryptUnprotectData(
            &mut in_blob,
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            0,
            &mut out_blob,
        )
    };
    if ok == 0 || out_blob.pbData.is_null() {
        return Err("CryptUnprotectData failed".to_string());
    }
    let slice = unsafe { std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize) };
    let out = slice.to_vec();
    unsafe { LocalFree(out_blob.pbData as *mut _) };
    Ok(out)
}

#[cfg(not(windows))]
fn dpapi_protect(data: &[u8]) -> Result<Vec<u8>, String> {
    Ok(data.to_vec())
}

#[cfg(not(windows))]
fn dpapi_unprotect(data: &[u8]) -> Result<Vec<u8>, String> {
    Ok(data.to_vec())
}

pub fn save_session_at(base_dir: &Path, token: &str) -> Result<(), String> {
    fs::create_dir_all(base_dir).map_err(|e| e.to_string())?;
    let raw = serde_json::to_vec(&StoredSession {
        token: token.to_string(),
    })
    .map_err(|e| e.to_string())?;
    let encrypted = dpapi_protect(&raw)?;
    fs::write(session_path(base_dir), encrypted).map_err(|e| e.to_string())
}

pub fn load_session_at(base_dir: &Path) -> Option<String> {
    let data = fs::read(session_path(base_dir)).ok()?;
    let raw = dpapi_unprotect(&data).ok()?;
    let stored: StoredSession = serde_json::from_slice(&raw).ok()?;
    if stored.token.is_empty() {
        None
    } else {
        Some(stored.token)
    }
}

pub fn clear_session_at(base_dir: &Path) {
    let _ = fs::remove_file(session_path(base_dir));
}

pub fn save_session(token: &str) -> Result<(), String> {
    save_session_at(&default_storage_dir(), token)
}

pub fn load_session() -> Option<String> {
    load_session_at(&default_storage_dir())
}

pub fn clear_session() {
    clear_session_at(&default_storage_dir());
}

pub fn load_prefs() -> Prefs {
    let path = prefs_path(&default_storage_dir());
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_prefs(prefs: &Prefs) {
    let dir = default_storage_dir();
    if fs::create_dir_all(&dir).is_ok() {
        if let Ok(json) = serde_json::to_string_pretty(prefs) {
            let _ = fs::write(prefs_path(&dir), json);
        }
    }
}
