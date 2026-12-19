use std::path::PathBuf;

/// Resolve the user's home directory without falling back to a shared
/// world-writable location such as `/tmp` when `HOME` is unset.
fn home_dir() -> PathBuf {
    if let Ok(home) = std::env::var("HOME") {
        if !home.is_empty() {
            return PathBuf::from(home);
        }
    }

    let uid = unsafe { libc::geteuid() };
    let mut pwd: libc::passwd = unsafe { std::mem::zeroed() };
    let mut buf = [0u8; 4096];
    let mut result: *mut libc::passwd = std::ptr::null_mut();
    let rc = unsafe {
        libc::getpwuid_r(
            uid,
            &mut pwd,
            buf.as_mut_ptr() as *mut libc::c_char,
            buf.len(),
            &mut result,
        )
    };
    if rc == 0 && !result.is_null() && !pwd.pw_dir.is_null() {
        let dir = unsafe { std::ffi::CStr::from_ptr(pwd.pw_dir) };
        if let Ok(dir) = dir.to_str() {
            if !dir.is_empty() {
                return PathBuf::from(dir);
            }
        }
    }

    PathBuf::from("/nonexistent")
}

/// XDG config directory for the Desider ecosystem (`~/.config/desider`).
pub fn config_dir() -> PathBuf {
    let base = std::env::var("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            home_dir().join(".config")
        });
    base.join("desider")
}

/// XDG data directory for the Desider ecosystem (`~/.local/share/desider`).
pub fn data_dir() -> PathBuf {
    let base = std::env::var("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            home_dir().join(".local").join("share")
        });
    base.join("desider")
}
