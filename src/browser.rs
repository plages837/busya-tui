//! Direct Windows default browser launcher and clipboard helper.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

#[cfg(windows)]
const DETACHED_PROCESS: u32 = 0x0000_0008;
#[cfg(windows)]
const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;

/// Parse a Windows shell command line respecting quoted tokens without stripping backslashes.
fn split_windows_cmd(cmd: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    for ch in cmd.chars() {
        match ch {
            '"' => in_quotes = !in_quotes,
            ' ' | '\t' if !in_quotes => {
                if !cur.is_empty() {
                    parts.push(std::mem::take(&mut cur));
                }
            }
            _ => cur.push(ch),
        }
    }
    if !cur.is_empty() {
        parts.push(cur);
    }
    parts
}

#[cfg(windows)]
fn read_reg_string(root: windows_sys::Win32::System::Registry::HKEY, subkey: &str, value_name: &str) -> Option<String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, KEY_READ,
    };

    let sub_w: Vec<u16> = OsStr::new(subkey).encode_wide().chain(Some(0)).collect();
    let val_w: Vec<u16> = OsStr::new(value_name).encode_wide().chain(Some(0)).collect();
    let mut hkey: HKEY = ptr::null_mut();
    let open_res = unsafe { RegOpenKeyExW(root, sub_w.as_ptr(), 0, KEY_READ, &mut hkey) };
    if open_res != 0 {
        return None;
    }

    let mut buf_len: u32 = 0;
    let mut val_type: u32 = 0;
    let query1 = unsafe {
        RegQueryValueExW(
            hkey,
            if value_name.is_empty() {
                ptr::null()
            } else {
                val_w.as_ptr()
            },
            ptr::null_mut(),
            &mut val_type,
            ptr::null_mut(),
            &mut buf_len,
        )
    };
    if query1 != 0 || buf_len == 0 {
        unsafe { RegCloseKey(hkey) };
        return None;
    }

    let mut buf = vec![0u16; (buf_len as usize).div_ceil(2)];
    let query2 = unsafe {
        RegQueryValueExW(
            hkey,
            if value_name.is_empty() {
                ptr::null()
            } else {
                val_w.as_ptr()
            },
            ptr::null_mut(),
            &mut val_type,
            buf.as_mut_ptr() as *mut u8,
            &mut buf_len,
        )
    };
    unsafe { RegCloseKey(hkey) };
    if query2 != 0 {
        return None;
    }
    let words = (buf_len as usize) / 2;
    let slice = &buf[..words.min(buf.len())];
    let trimmed_len = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    Some(String::from_utf16_lossy(&slice[..trimmed_len]))
}

#[cfg(windows)]
pub fn resolve_windows_browser_argv(url: &str) -> Option<Vec<String>> {
    use windows_sys::Win32::System::Registry::{HKEY_CLASSES_ROOT, HKEY_CURRENT_USER};

    let prog_id = read_reg_string(
        HKEY_CURRENT_USER,
        r"Software\Microsoft\Windows\Shell\Associations\UrlAssociations\https\UserChoice",
        "ProgId",
    )?;
    let prog_id = prog_id.trim();
    if prog_id.is_empty() {
        return None;
    }
    let cmd_key = format!(r"{prog_id}\shell\open\command");
    let cmd = read_reg_string(HKEY_CURRENT_USER, &cmd_key, "")
        .or_else(|| read_reg_string(HKEY_CLASSES_ROOT, &cmd_key, ""))?;
    let parts = split_windows_cmd(cmd.trim());
    let exe = parts.first()?;
    if !Path::new(exe).is_file() {
        return None;
    }
    let mut argv = Vec::with_capacity(parts.len() + 1);
    let mut replaced = false;
    for part in parts {
        if part.contains("%1") {
            argv.push(part.replace("%1", url));
            replaced = true;
        } else {
            argv.push(part);
        }
    }
    if !replaced {
        argv.push(url.to_string());
    }
    Some(argv)
}

#[cfg(not(windows))]
pub fn resolve_windows_browser_argv(_url: &str) -> Option<Vec<String>> {
    None
}

pub fn open_url_in_browser(url: &str) -> Result<String, String> {
    let clean = url.trim();
    if !clean.starts_with("https://") && !clean.starts_with("http://") {
        return Err("Недопустимая ссылка".to_string());
    }

    let mut errors = Vec::new();

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;

        if let Some(argv) = resolve_windows_browser_argv(clean) {
            let exe = &argv[0];
            let label = Path::new(exe)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("browser")
                .to_string();
            match Command::new(exe)
                .args(&argv[1..])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP)
                .spawn()
            {
                Ok(_) => return Ok(label),
                Err(e) => errors.push(format!("{label}: {e}")),
            }
        }

        match Command::new("explorer.exe")
            .arg(clean)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP)
            .spawn()
        {
            Ok(_) => return Ok("explorer.exe".to_string()),
            Err(e) => errors.push(format!("explorer: {e}")),
        }

        match Command::new("cmd")
            .args(["/C", "start", "", clean])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP)
            .spawn()
        {
            Ok(_) => return Ok("cmd start".to_string()),
            Err(e) => errors.push(format!("cmd: {e}")),
        }
    }

    #[cfg(not(windows))]
    {
        if Command::new("xdg-open").arg(clean).spawn().is_ok() {
            return Ok("xdg-open".to_string());
        }
    }

    Err(if errors.is_empty() {
        "браузер не найден".to_string()
    } else {
        errors.join("; ")
    })
}

pub fn copy_to_clipboard(text: &str) -> bool {
    if text.is_empty() {
        return false;
    }
    #[cfg(windows)]
    {
        let mut child = match Command::new("clip.exe")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(c) => c,
            Err(_) => return false,
        };
        if let Some(mut stdin) = child.stdin.take() {
            let mut bytes = vec![0xFFu8, 0xFEu8];
            for code_unit in text.encode_utf16() {
                bytes.extend_from_slice(&code_unit.to_le_bytes());
            }
            if stdin.write_all(&bytes).is_err() {
                return false;
            }
        }
        child.wait().map(|s| s.success()).unwrap_or(false)
    }
    #[cfg(not(windows))]
    {
        false
    }
}
