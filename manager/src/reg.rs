//! The registry: where the launchers put the game, and the manager's own install entries (HKCU).

use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::ERROR_SUCCESS;
pub use windows_sys::Win32::System::Registry::{HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, RegSetValueExW, KEY_READ, KEY_WRITE, REG_DWORD,
    REG_OPTION_NON_VOLATILE, REG_SZ, RRF_RT_REG_SZ,
};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// A REG_SZ value (None if missing or empty).
pub fn string(root: HKEY, key: &str, name: &str) -> Option<String> {
    let (k, v) = (wide(key), wide(name));
    let mut buf = vec![0u16; 2048];
    let mut len = (buf.len() * 2) as u32;
    let r = unsafe { RegGetValueW(root, k.as_ptr(), v.as_ptr(), RRF_RT_REG_SZ, null_mut(), buf.as_mut_ptr().cast(), &mut len) };
    let n = buf.iter().position(|&c| c == 0).unwrap_or(0);
    (r == ERROR_SUCCESS && n > 0).then(|| String::from_utf16_lossy(&buf[..n]))
}

/// Names of a key's subkeys.
pub fn subkeys(root: HKEY, key: &str) -> Vec<String> {
    let k = wide(key);
    let mut h: HKEY = null_mut();
    if unsafe { RegOpenKeyExW(root, k.as_ptr(), 0, KEY_READ, &mut h) } != ERROR_SUCCESS {
        return Vec::new();
    }
    let mut out = Vec::new();
    for i in 0..1024 {
        let mut buf = [0u16; 256];
        let mut len = buf.len() as u32;
        let r = unsafe { RegEnumKeyExW(h, i, buf.as_mut_ptr(), &mut len, null(), null_mut(), null_mut(), null_mut()) };
        if r != ERROR_SUCCESS {
            break;
        }
        out.push(String::from_utf16_lossy(&buf[..len as usize]));
    }
    unsafe { RegCloseKey(h) };
    out
}

/// A value to write with `set`.
pub enum Value<'a> {
    Str(&'a str),
    Dword(u32),
}

/// Creates `key` (and its parents) and writes `values` into it. An empty name = the default value.
pub fn set(root: HKEY, key: &str, values: &[(&str, Value)]) -> std::io::Result<()> {
    let k = wide(key);
    let mut h: HKEY = null_mut();
    let r = unsafe { RegCreateKeyExW(root, k.as_ptr(), 0, null(), REG_OPTION_NON_VOLATILE, KEY_WRITE, null(), &mut h, null_mut()) };
    if r != ERROR_SUCCESS {
        return Err(std::io::Error::from_raw_os_error(r as i32));
    }
    let mut out = Ok(());
    for (name, value) in values {
        let n = wide(name);
        let r = match value {
            Value::Str(s) => {
                let w = wide(s);
                unsafe { RegSetValueExW(h, n.as_ptr(), 0, REG_SZ, w.as_ptr().cast(), (w.len() * 2) as u32) }
            }
            Value::Dword(d) => unsafe { RegSetValueExW(h, n.as_ptr(), 0, REG_DWORD, (d as *const u32).cast(), 4) },
        };
        if r != ERROR_SUCCESS {
            out = Err(std::io::Error::from_raw_os_error(r as i32));
            break;
        }
    }
    unsafe { RegCloseKey(h) };
    out
}

/// Deletes `key` and everything under it. A key that isn't there is fine.
pub fn delete_tree(root: HKEY, key: &str) -> std::io::Result<()> {
    const ERROR_FILE_NOT_FOUND: u32 = 2;
    let k = wide(key);
    match unsafe { RegDeleteTreeW(root, k.as_ptr()) } {
        ERROR_SUCCESS | ERROR_FILE_NOT_FOUND => {
            let r = unsafe { windows_sys::Win32::System::Registry::RegDeleteKeyW(root, k.as_ptr()) };
            if r == ERROR_SUCCESS || r == ERROR_FILE_NOT_FOUND { Ok(()) } else { Err(std::io::Error::from_raw_os_error(r as i32)) }
        }
        r => Err(std::io::Error::from_raw_os_error(r as i32)),
    }
}
