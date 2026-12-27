//! C ABI exports for C and C++ consumers.
//!
//! The Rust API stays unchanged: `libdesider` still builds an `rlib` for Rust
//! crates, while the `cdylib` exposes only the explicit C functions in this
//! module.  Every exported function is panic-guarded and converts errors into
//! an integer status plus the thread-local `desider_last_error()` message.

#![allow(improper_ctypes_definitions)]

mod ui;

use std::any::Any;
use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_double, c_int};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::ptr;
use std::sync::OnceLock;

use gtk4 as gtk;

use crate::auth::{AuthError, FaillockStatus, PamSession};

thread_local! {
    static LAST_ERROR: RefCell<CString> =
        RefCell::new(CString::new("").expect("empty CString"));
}

pub(super) fn set_last_error(message: &str) {
    let cleaned = message.replace('\0', " ");
    let value = CString::new(cleaned).unwrap_or_else(|_| CString::new("error").unwrap());
    LAST_ERROR.with(|slot| {
        *slot.borrow_mut() = value;
    });
}

fn panic_message(payload: Box<dyn Any + Send>) -> String {
    if let Some(message) = payload.downcast_ref::<&str>() {
        (*message).to_string()
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message.clone()
    } else {
        "unknown panic".to_string()
    }
}

pub(super) fn guard<T>(fallback: T, f: impl FnOnce() -> T) -> T {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(value) => value,
        Err(payload) => {
            set_last_error(&format!("internal panic: {}", panic_message(payload)));
            fallback
        }
    }
}

/// Make gtk-rs aware of GTK initialization performed by a C caller (or perform
/// it here when the caller has not initialized GTK yet).  gtk-rs keeps a
/// thread-local initialized flag that C `gtk_init`/`GtkApplication` does not
/// set, so UI entry points must synchronize it before touching GTK objects.
pub(super) fn ensure_gtk_initialized() -> bool {
    if gtk::is_initialized_main_thread() {
        return true;
    }
    if gtk::is_initialized() {
        set_last_error("GTK was initialized on a different thread");
        return false;
    }
    if unsafe { gtk::ffi::gtk_is_initialized() } != 0 {
        return match catch_unwind(AssertUnwindSafe(|| unsafe { gtk::set_initialized() })) {
            Ok(()) => true,
            Err(payload) => {
                set_last_error(&format!(
                    "could not adopt GTK initialization: {}",
                    panic_message(payload)
                ));
                false
            }
        };
    }
    match catch_unwind(AssertUnwindSafe(gtk::init)) {
        Ok(Ok(())) => true,
        Ok(Err(error)) => {
            set_last_error(&format!("could not initialize GTK: {error}"));
            false
        }
        Err(payload) => {
            set_last_error(&format!(
                "could not initialize GTK: {}",
                panic_message(payload)
            ));
            false
        }
    }
}

pub(super) unsafe fn arg_str<'a>(ptr: *const c_char, what: &str) -> Result<&'a str, String> {
    if ptr.is_null() {
        return Err(format!("{what} is NULL"));
    }
    CStr::from_ptr(ptr)
        .to_str()
        .map_err(|_| format!("{what} is not valid UTF-8"))
}

pub(super) fn leak_string(value: impl Into<String>) -> *mut c_char {
    let mut value = value.into();
    if value.as_bytes().contains(&0) {
        value = value.replace('\0', "\u{fffd}");
    }
    CString::new(value)
        .map(CString::into_raw)
        .unwrap_or(ptr::null_mut())
}

pub(super) fn leak_path(path: PathBuf) -> *mut c_char {
    leak_string(path.to_string_lossy().into_owned())
}

pub(super) unsafe fn free_string(ptr: *mut c_char) {
    if !ptr.is_null() {
        drop(CString::from_raw(ptr));
    }
}

pub(super) fn leak_slice<T>(values: Vec<T>) -> (*mut T, usize) {
    let len = values.len();
    if len == 0 {
        return (ptr::null_mut(), 0);
    }
    let boxed = values.into_boxed_slice();
    let ptr = boxed.as_ptr() as *mut T;
    std::mem::forget(boxed);
    (ptr, len)
}

pub(super) unsafe fn free_slice<T>(ptr: *mut T, len: usize) {
    if !ptr.is_null() && len > 0 {
        let slice = ptr::slice_from_raw_parts_mut(ptr, len);
        drop(Box::from_raw(slice));
    }
}

#[no_mangle]
pub extern "C" fn desider_version() -> *const c_char {
    concat!(env!("CARGO_PKG_VERSION"), "\0").as_ptr() as *const c_char
}

#[no_mangle]
pub extern "C" fn desider_c_api_version() -> u32 {
    1
}

#[no_mangle]
pub extern "C" fn desider_last_error() -> *const c_char {
    LAST_ERROR.with(|slot| slot.borrow().as_ptr())
}

#[no_mangle]
pub extern "C" fn desider_string_free(string: *mut c_char) {
    guard((), || unsafe { free_string(string) });
}

#[repr(C)]
pub struct DesiderStringList {
    pub strings: *mut *mut c_char,
    pub len: usize,
}

pub(super) fn string_list_from_vec(strings: Vec<String>) -> DesiderStringList {
    let values = strings.into_iter().map(leak_string).collect::<Vec<_>>();
    let (ptr, len) = leak_slice(values);
    DesiderStringList { strings: ptr, len }
}

pub(super) unsafe fn free_string_list(list: &mut DesiderStringList) {
    if !list.strings.is_null() && list.len > 0 {
        let values = std::slice::from_raw_parts_mut(list.strings, list.len);
        for value in values {
            free_string(*value);
        }
        free_slice(list.strings, list.len);
    }
    list.strings = ptr::null_mut();
    list.len = 0;
}

#[no_mangle]
pub extern "C" fn desider_string_list_free(list: *mut DesiderStringList) {
    guard((), || {
        if list.is_null() {
            return;
        }
        unsafe { free_string_list(&mut *list) };
    });
}

#[repr(C)]
pub struct DesiderU32List {
    pub values: *mut u32,
    pub len: usize,
}

#[no_mangle]
pub extern "C" fn desider_u32_list_free(list: *mut DesiderU32List) {
    guard((), || {
        if list.is_null() {
            return;
        }
        unsafe {
            free_slice((*list).values, (*list).len);
            (*list).values = ptr::null_mut();
            (*list).len = 0;
        }
    });
}

#[no_mangle]
pub extern "C" fn desider_config_dir() -> *mut c_char {
    guard(ptr::null_mut(), || leak_path(crate::config::config_dir()))
}

#[no_mangle]
pub extern "C" fn desider_data_dir() -> *mut c_char {
    guard(ptr::null_mut(), || leak_path(crate::config::data_dir()))
}

#[repr(C)]
pub struct DesiderColorEntry {
    pub key: *mut c_char,
    pub value: *mut c_char,
}

#[repr(C)]
pub struct DesiderColorMap {
    pub entries: *mut DesiderColorEntry,
    pub len: usize,
}

fn color_map_to_c(colors: &HashMap<String, String>) -> DesiderColorMap {
    let mut entries = Vec::new();
    for key in crate::colors::KEYS {
        if let Some(value) = colors.get(*key) {
            entries.push(DesiderColorEntry {
                key: leak_string(*key),
                value: leak_string(value.clone()),
            });
        }
    }
    let (entries, len) = leak_slice(entries);
    DesiderColorMap { entries, len }
}

#[no_mangle]
pub extern "C" fn desider_colors_load(out: *mut DesiderColorMap) -> c_int {
    guard(-1, || {
        if out.is_null() {
            set_last_error("colors map is NULL");
            return -1;
        }
        let colors = crate::colors::load();
        let map = color_map_to_c(&colors);
        unsafe { *out = map };
        0
    })
}

#[no_mangle]
pub extern "C" fn desider_colors_map_free(map: *mut DesiderColorMap) {
    guard((), || {
        if map.is_null() {
            return;
        }
        unsafe {
            let entries = &mut *map;
            if !entries.entries.is_null() && entries.len > 0 {
                for entry in std::slice::from_raw_parts_mut(entries.entries, entries.len) {
                    free_string(entry.key);
                    free_string(entry.value);
                }
                free_slice(entries.entries, entries.len);
            }
            entries.entries = ptr::null_mut();
            entries.len = 0;
        }
    });
}

fn save_colors(pairs: &[(&str, &str)]) -> c_int {
    if crate::colors::save(pairs) {
        0
    } else {
        set_last_error("could not write colors.conf");
        -1
    }
}

#[no_mangle]
pub extern "C" fn desider_colors_save(
    keys: *const *const c_char,
    values: *const *const c_char,
    len: usize,
) -> c_int {
    guard(-1, || {
        if len > 0 && (keys.is_null() || values.is_null()) {
            set_last_error("colors arrays are NULL");
            return -1;
        }
        let mut pairs = Vec::with_capacity(len);
        for index in 0..len {
            let key_ptr = unsafe { *keys.add(index) };
            let value_ptr = unsafe { *values.add(index) };
            let key = match unsafe { arg_str(key_ptr, "color key") } {
                Ok(value) => value,
                Err(message) => {
                    set_last_error(&message);
                    return -1;
                }
            };
            let value = match unsafe { arg_str(value_ptr, "color value") } {
                Ok(value) => value,
                Err(message) => {
                    set_last_error(&message);
                    return -1;
                }
            };
            pairs.push((key, value));
        }
        save_colors(&pairs)
    })
}

#[no_mangle]
pub extern "C" fn desider_colors_save_one(key: *const c_char, value: *const c_char) -> c_int {
    guard(-1, || {
        let (key, value) =
            match unsafe { (arg_str(key, "color key"), arg_str(value, "color value")) } {
                (Ok(key), Ok(value)) => (key, value),
                (Err(message), _) | (_, Err(message)) => {
                    set_last_error(&message);
                    return -1;
                }
            };
        save_colors(&[(key, value)])
    })
}

#[no_mangle]
pub extern "C" fn desider_colors_css_overrides() -> *mut c_char {
    guard(ptr::null_mut(), || {
        let colors = crate::colors::load();
        leak_string(crate::colors::css_overrides(&colors))
    })
}

#[repr(C)]
pub struct DesiderBattery {
    pub percent: u8,
    pub charging: u8,
    pub plugged: u8,
}

#[no_mangle]
pub extern "C" fn desider_battery_read(out: *mut DesiderBattery) -> c_int {
    guard(0, || {
        if out.is_null() {
            set_last_error("battery output is NULL");
            return 0;
        }
        match crate::battery::read() {
            Some(battery) => {
                unsafe {
                    *out = DesiderBattery {
                        percent: battery.percent,
                        charging: battery.charging as u8,
                        plugged: battery.plugged as u8,
                    };
                }
                1
            }
            None => 0,
        }
    })
}

#[no_mangle]
pub extern "C" fn desider_network_state() -> c_int {
    guard(3, || match crate::network::state() {
        crate::network::NetworkState::Wifi => 0,
        crate::network::NetworkState::Wired => 1,
        crate::network::NetworkState::Offline => 2,
        crate::network::NetworkState::Unknown => 3,
    })
}

#[no_mangle]
pub extern "C" fn desider_theme_init() {
    guard((), || {
        if ensure_gtk_initialized() {
            crate::theme::init();
        }
    });
}

#[no_mangle]
pub extern "C" fn desider_gtk_init() -> c_int {
    guard(-1, || if ensure_gtk_initialized() { 0 } else { -1 })
}

#[no_mangle]
pub extern "C" fn desider_cairo_rounded_rect(
    cr: *mut cairo::ffi::cairo_t,
    x: c_double,
    y: c_double,
    w: c_double,
    h: c_double,
    r: c_double,
) {
    guard((), || {
        if cr.is_null() {
            return;
        }
        use cairo::glib::translate::FromGlibPtrNone;
        let context: cairo::Context = unsafe { cairo::Context::from_glib_none(cr) };
        crate::cairo_utils::rounded_rect(&context, x, y, w, h, r);
    });
}

#[repr(C)]
pub struct DesiderUser {
    pub uid: u32,
    pub name: *mut c_char,
    pub real_name: *mut c_char,
    pub icon: *mut c_char,
    pub locked: u8,
}

#[repr(C)]
pub struct DesiderUserList {
    pub users: *mut DesiderUser,
    pub len: usize,
}

fn user_to_c(user: &crate::users::User) -> DesiderUser {
    DesiderUser {
        uid: user.uid,
        name: leak_string(user.name.clone()),
        real_name: leak_string(user.real_name.clone()),
        icon: user
            .icon
            .as_ref()
            .map(|path| leak_path(path.clone()))
            .unwrap_or(ptr::null_mut()),
        locked: user.locked as u8,
    }
}

unsafe fn free_user_fields(user: &mut DesiderUser) {
    free_string(user.name);
    free_string(user.real_name);
    free_string(user.icon);
    user.name = ptr::null_mut();
    user.real_name = ptr::null_mut();
    user.icon = ptr::null_mut();
}

pub(super) unsafe fn user_from_c(raw: *const DesiderUser) -> Result<crate::users::User, String> {
    if raw.is_null() {
        return Err("user is NULL".into());
    }
    let raw = &*raw;
    let name = arg_str(raw.name, "user name")?.to_string();
    let real_name = if raw.real_name.is_null() {
        name.clone()
    } else {
        arg_str(raw.real_name, "real name")?.to_string()
    };
    let icon = if raw.icon.is_null() {
        None
    } else {
        Some(PathBuf::from(arg_str(raw.icon, "icon path")?))
    };
    Ok(crate::users::User {
        uid: raw.uid,
        name,
        real_name,
        icon,
        locked: raw.locked != 0,
    })
}

#[no_mangle]
pub extern "C" fn desider_users_list(out: *mut DesiderUserList) -> c_int {
    guard(-1, || {
        if out.is_null() {
            set_last_error("user list output is NULL");
            return -1;
        }
        let users = crate::users::list();
        let values = users.iter().map(user_to_c).collect::<Vec<_>>();
        let (users, len) = leak_slice(values);
        unsafe {
            *out = DesiderUserList { users, len };
        }
        0
    })
}

#[no_mangle]
pub extern "C" fn desider_users_list_free(list: *mut DesiderUserList) {
    guard((), || {
        if list.is_null() {
            return;
        }
        unsafe {
            let list = &mut *list;
            if !list.users.is_null() && list.len > 0 {
                for user in std::slice::from_raw_parts_mut(list.users, list.len) {
                    free_user_fields(user);
                }
                free_slice(list.users, list.len);
            }
            list.users = ptr::null_mut();
            list.len = 0;
        }
    });
}

#[no_mangle]
pub extern "C" fn desider_users_accounts_locked(user: *const c_char, locked: *mut c_int) -> c_int {
    guard(0, || {
        let user = match unsafe { arg_str(user, "user name") } {
            Ok(user) => user,
            Err(message) => {
                set_last_error(&message);
                return 0;
            }
        };
        match crate::users::accounts_locked(user) {
            Some(value) => {
                if !locked.is_null() {
                    unsafe { *locked = value as c_int };
                }
                1
            }
            None => 0,
        }
    })
}

#[no_mangle]
pub extern "C" fn desider_users_avatar_path(user: *const c_char) -> *mut c_char {
    guard(ptr::null_mut(), || {
        let user = match unsafe { arg_str(user, "user name") } {
            Ok(user) => user,
            Err(message) => {
                set_last_error(&message);
                return ptr::null_mut();
            }
        };
        crate::users::avatar_path(user, None)
            .map(leak_path)
            .unwrap_or(ptr::null_mut())
    })
}

#[repr(C)]
pub struct DesiderPasswdInfo {
    pub uid: u32,
    pub gid: u32,
    pub home: *mut c_char,
    pub shell: *mut c_char,
}

#[no_mangle]
pub extern "C" fn desider_passwd_info(user: *const c_char, out: *mut DesiderPasswdInfo) -> c_int {
    guard(0, || {
        if out.is_null() {
            set_last_error("passwd info output is NULL");
            return 0;
        }
        let user = match unsafe { arg_str(user, "user name") } {
            Ok(user) => user,
            Err(message) => {
                set_last_error(&message);
                return 0;
            }
        };
        match crate::auth::passwd_info(user) {
            Some(info) => {
                unsafe {
                    *out = DesiderPasswdInfo {
                        uid: info.uid,
                        gid: info.gid,
                        home: leak_path(info.home),
                        shell: leak_string(info.shell),
                    };
                }
                1
            }
            None => 0,
        }
    })
}

#[no_mangle]
pub extern "C" fn desider_passwd_info_free(info: *mut DesiderPasswdInfo) {
    guard((), || {
        if info.is_null() {
            return;
        }
        unsafe {
            let info = &mut *info;
            free_string(info.home);
            free_string(info.shell);
            info.home = ptr::null_mut();
            info.shell = ptr::null_mut();
        }
    });
}

fn auth_code(error: &AuthError) -> c_int {
    match error {
        AuthError::Failed(_) => 1,
        AuthError::Account(_) => 2,
        AuthError::Service(_) => 3,
        AuthError::Internal(_) => 4,
    }
}

fn auth_result(result: Result<(), AuthError>) -> c_int {
    match result {
        Ok(()) => 0,
        Err(error) => {
            set_last_error(&error.to_string());
            auth_code(&error)
        }
    }
}

#[no_mangle]
pub extern "C" fn desider_auth_authenticate(user: *const c_char, password: *const c_char) -> c_int {
    guard(4, || {
        let (user, password) =
            match unsafe { (arg_str(user, "user name"), arg_str(password, "password")) } {
                (Ok(user), Ok(password)) => (user, password),
                (Err(message), _) | (_, Err(message)) => {
                    set_last_error(&message);
                    return 4;
                }
            };
        auth_result(crate::auth::authenticate(user, password))
    })
}

#[no_mangle]
pub extern "C" fn desider_auth_authenticate_with(
    service: *const c_char,
    user: *const c_char,
    password: *const c_char,
) -> c_int {
    guard(4, || {
        let values = unsafe {
            (
                arg_str(service, "service name"),
                arg_str(user, "user name"),
                arg_str(password, "password"),
            )
        };
        let (service, user, password) = match values {
            (Ok(service), Ok(user), Ok(password)) => (service, user, password),
            (Err(message), _, _) | (_, Err(message), _) | (_, _, Err(message)) => {
                set_last_error(&message);
                return 4;
            }
        };
        auth_result(crate::auth::authenticate_with(service, user, password))
    })
}

#[no_mangle]
pub extern "C" fn desider_auth_authenticate_in_dir(
    service: *const c_char,
    user: *const c_char,
    password: *const c_char,
    confdir: *const c_char,
) -> c_int {
    guard(4, || {
        let values = unsafe {
            (
                arg_str(service, "service name"),
                arg_str(user, "user name"),
                arg_str(password, "password"),
                arg_str(confdir, "PAM config directory"),
            )
        };
        let (service, user, password, confdir) = match values {
            (Ok(service), Ok(user), Ok(password), Ok(confdir)) => {
                (service, user, password, confdir)
            }
            (Err(message), _, _, _)
            | (_, Err(message), _, _)
            | (_, _, Err(message), _)
            | (_, _, _, Err(message)) => {
                set_last_error(&message);
                return 4;
            }
        };
        auth_result(crate::auth::authenticate_in_dir(
            service,
            user,
            password,
            std::path::Path::new(confdir),
        ))
    })
}

#[no_mangle]
pub extern "C" fn desider_auth_service() -> *const c_char {
    static SERVICE: OnceLock<CString> = OnceLock::new();
    SERVICE
        .get_or_init(|| {
            CString::new(crate::auth::service())
                .unwrap_or_else(|_| CString::new("login").expect("fallback service"))
        })
        .as_ptr()
}

#[no_mangle]
pub extern "C" fn desider_auth_account_locked(user: *const c_char) -> c_int {
    guard(-1, || {
        let user = match unsafe { arg_str(user, "user name") } {
            Ok(user) => user,
            Err(message) => {
                set_last_error(&message);
                return -1;
            }
        };
        match crate::auth::account_locked(user) {
            Some(true) => 1,
            Some(false) => 0,
            None => -1,
        }
    })
}

#[no_mangle]
pub extern "C" fn desider_auth_faillock_locked(user: *const c_char) -> c_int {
    guard(-1, || {
        let user = match unsafe { arg_str(user, "user name") } {
            Ok(user) => user,
            Err(message) => {
                set_last_error(&message);
                return -1;
            }
        };
        match crate::auth::faillock_locked(user) {
            Some(true) => 1,
            Some(false) => 0,
            None => -1,
        }
    })
}

#[no_mangle]
pub extern "C" fn desider_auth_faillock_status(
    user: *const c_char,
    remaining_secs: *mut u64,
) -> c_int {
    guard(-1, || {
        let user = match unsafe { arg_str(user, "user name") } {
            Ok(user) => user,
            Err(message) => {
                set_last_error(&message);
                return -1;
            }
        };
        match crate::auth::faillock_status(user) {
            Some(FaillockStatus {
                remaining_secs: remaining,
            }) => {
                if !remaining_secs.is_null() {
                    unsafe { *remaining_secs = remaining };
                }
                1
            }
            None => 0,
        }
    })
}

#[no_mangle]
pub extern "C" fn desider_auth_switch_user(user: *const c_char) -> c_int {
    guard(-1, || {
        let user = match unsafe { arg_str(user, "user name") } {
            Ok(user) => user,
            Err(message) => {
                set_last_error(&message);
                return -1;
            }
        };
        match crate::auth::switch_user(user) {
            Ok(()) => 0,
            Err(message) => {
                set_last_error(&message);
                -1
            }
        }
    })
}

pub struct DesiderPamSession {
    _inner: PamSession,
}

fn open_session_impl(
    service: &str,
    user: &str,
    tty: &str,
    password: Option<&str>,
    session_out: *mut *mut DesiderPamSession,
    env_out: *mut DesiderStringList,
) -> c_int {
    if session_out.is_null() || env_out.is_null() {
        set_last_error("PAM session output is NULL");
        return -1;
    }
    let result = if let Some(password) = password {
        crate::auth::open_session_with_password(service, user, tty, Some(password))
    } else {
        crate::auth::open_session(service, user, tty)
    };
    match result {
        Ok((session, environment)) => {
            let session = Box::into_raw(Box::new(DesiderPamSession { _inner: session }));
            let environment = string_list_from_vec(environment);
            unsafe {
                *session_out = session;
                *env_out = environment;
            }
            0
        }
        Err(error) => {
            set_last_error(&error.to_string());
            auth_code(&error)
        }
    }
}

#[no_mangle]
pub extern "C" fn desider_pam_open_session(
    service: *const c_char,
    user: *const c_char,
    tty: *const c_char,
    session_out: *mut *mut DesiderPamSession,
    env_out: *mut DesiderStringList,
) -> c_int {
    guard(4, || {
        let values = unsafe {
            (
                arg_str(service, "service name"),
                arg_str(user, "user name"),
                arg_str(tty, "tty"),
            )
        };
        let (service, user, tty) = match values {
            (Ok(service), Ok(user), Ok(tty)) => (service, user, tty),
            (Err(message), _, _) | (_, Err(message), _) | (_, _, Err(message)) => {
                set_last_error(&message);
                return 4;
            }
        };
        open_session_impl(service, user, tty, None, session_out, env_out)
    })
}

#[no_mangle]
pub extern "C" fn desider_pam_open_session_with_password(
    service: *const c_char,
    user: *const c_char,
    tty: *const c_char,
    password: *const c_char,
    session_out: *mut *mut DesiderPamSession,
    env_out: *mut DesiderStringList,
) -> c_int {
    guard(4, || {
        let values = unsafe {
            (
                arg_str(service, "service name"),
                arg_str(user, "user name"),
                arg_str(tty, "tty"),
                arg_str(password, "password"),
            )
        };
        let (service, user, tty, password) = match values {
            (Ok(service), Ok(user), Ok(tty), Ok(password)) => (service, user, tty, password),
            (Err(message), _, _, _)
            | (_, Err(message), _, _)
            | (_, _, Err(message), _)
            | (_, _, _, Err(message)) => {
                set_last_error(&message);
                return 4;
            }
        };
        open_session_impl(service, user, tty, Some(password), session_out, env_out)
    })
}

#[no_mangle]
pub extern "C" fn desider_pam_session_free(session: *mut DesiderPamSession) {
    guard((), || {
        if !session.is_null() {
            unsafe {
                drop(Box::from_raw(session));
            }
        }
    });
}

#[repr(C)]
pub struct DesiderDesktopSession {
    pub id: *mut c_char,
    pub name: *mut c_char,
    pub exec: *mut c_char,
    pub cleaned_exec: *mut c_char,
    pub current_desktop: *mut c_char,
    pub kind: c_int,
}

fn session_to_c(session: &crate::sessions::DesktopSession) -> DesiderDesktopSession {
    DesiderDesktopSession {
        id: leak_string(session.id.clone()),
        name: leak_string(session.name.clone()),
        exec: leak_string(session.exec.clone()),
        cleaned_exec: leak_string(session.cleaned_exec()),
        current_desktop: leak_string(session.current_desktop()),
        kind: match session.kind {
            crate::sessions::SessionKind::Wayland => 0,
            crate::sessions::SessionKind::X11 => 1,
        },
    }
}

unsafe fn free_session_fields(session: &mut DesiderDesktopSession) {
    free_string(session.id);
    free_string(session.name);
    free_string(session.exec);
    free_string(session.cleaned_exec);
    free_string(session.current_desktop);
    session.id = ptr::null_mut();
    session.name = ptr::null_mut();
    session.exec = ptr::null_mut();
    session.cleaned_exec = ptr::null_mut();
    session.current_desktop = ptr::null_mut();
}

#[repr(C)]
pub struct DesiderDesktopSessionList {
    pub sessions: *mut DesiderDesktopSession,
    pub len: usize,
}

fn session_kind_from_c(kind: c_int) -> Option<crate::sessions::SessionKind> {
    match kind {
        0 => Some(crate::sessions::SessionKind::Wayland),
        1 => Some(crate::sessions::SessionKind::X11),
        _ => None,
    }
}

#[no_mangle]
pub extern "C" fn desider_sessions_xdg_type(kind: c_int) -> *const c_char {
    match session_kind_from_c(kind) {
        Some(kind) => match kind.xdg_type() {
            "x11" => b"x11\0".as_ptr() as *const c_char,
            _ => b"wayland\0".as_ptr() as *const c_char,
        },
        None => ptr::null(),
    }
}

#[no_mangle]
pub extern "C" fn desider_sessions_pam_service(kind: c_int) -> *const c_char {
    match session_kind_from_c(kind) {
        Some(kind) => match kind.pam_service() {
            "desider-session-x11" => b"desider-session-x11\0".as_ptr() as *const c_char,
            _ => b"desider-session\0".as_ptr() as *const c_char,
        },
        None => ptr::null(),
    }
}

#[no_mangle]
pub extern "C" fn desider_sessions_scan(out: *mut DesiderDesktopSessionList) -> c_int {
    guard(-1, || {
        if out.is_null() {
            set_last_error("session list output is NULL");
            return -1;
        }
        let values = crate::sessions::scan()
            .iter()
            .map(session_to_c)
            .collect::<Vec<_>>();
        let (sessions, len) = leak_slice(values);
        unsafe {
            *out = DesiderDesktopSessionList { sessions, len };
        }
        0
    })
}

#[no_mangle]
pub extern "C" fn desider_sessions_list_free(list: *mut DesiderDesktopSessionList) {
    guard((), || {
        if list.is_null() {
            return;
        }
        unsafe {
            let list = &mut *list;
            if !list.sessions.is_null() && list.len > 0 {
                for session in std::slice::from_raw_parts_mut(list.sessions, list.len) {
                    free_session_fields(session);
                }
                free_slice(list.sessions, list.len);
            }
            list.sessions = ptr::null_mut();
            list.len = 0;
        }
    });
}

#[no_mangle]
pub extern "C" fn desider_desktop_session_free(session: *mut DesiderDesktopSession) {
    guard((), || {
        if session.is_null() {
            return;
        }
        unsafe { free_session_fields(&mut *session) };
    });
}

#[no_mangle]
pub extern "C" fn desider_sessions_find_by_exec(
    exec: *const c_char,
    out: *mut DesiderDesktopSession,
) -> c_int {
    guard(-1, || {
        if out.is_null() {
            set_last_error("session output is NULL");
            return -1;
        }
        let exec = match unsafe { arg_str(exec, "session exec") } {
            Ok(exec) => exec,
            Err(message) => {
                set_last_error(&message);
                return -1;
            }
        };
        match crate::sessions::find_by_exec(exec) {
            Some(session) => {
                unsafe { *out = session_to_c(&session) };
                1
            }
            None => 0,
        }
    })
}

#[no_mangle]
pub extern "C" fn desider_sessions_strip_desktop_codes(exec: *const c_char) -> *mut c_char {
    guard(ptr::null_mut(), || {
        let exec = match unsafe { arg_str(exec, "session exec") } {
            Ok(exec) => exec,
            Err(message) => {
                set_last_error(&message);
                return ptr::null_mut();
            }
        };
        leak_string(crate::sessions::strip_desktop_codes(exec))
    })
}

#[no_mangle]
pub extern "C" fn desider_sessions_parse_desktop(
    id: *const c_char,
    kind: c_int,
    text: *const c_char,
    out: *mut DesiderDesktopSession,
) -> c_int {
    guard(-1, || {
        if out.is_null() {
            set_last_error("session output is NULL");
            return -1;
        }
        let (id, text) = match unsafe { (arg_str(id, "session id"), arg_str(text, "desktop text")) }
        {
            (Ok(id), Ok(text)) => (id, text),
            (Err(message), _) | (_, Err(message)) => {
                set_last_error(&message);
                return -1;
            }
        };
        let Some(kind) = session_kind_from_c(kind) else {
            set_last_error("invalid session kind");
            return -1;
        };
        match crate::sessions::parse_desktop_session(id, kind, text) {
            Some(session) => {
                unsafe { *out = session_to_c(&session) };
                1
            }
            None => 0,
        }
    })
}

#[repr(C)]
pub struct DesiderLogindSession {
    pub id: *mut c_char,
    pub user: *mut c_char,
    pub tty: *mut c_char,
    pub vt_nr: u32,
    pub session_class: *mut c_char,
    pub service: *mut c_char,
}

fn logind_session_to_c(session: &crate::logind::Session) -> DesiderLogindSession {
    DesiderLogindSession {
        id: leak_string(session.id.clone()),
        user: leak_string(session.user.clone()),
        tty: leak_string(session.tty.clone()),
        vt_nr: session.vt_nr,
        session_class: leak_string(session.class.clone()),
        service: leak_string(session.service.clone()),
    }
}

unsafe fn free_logind_session_fields(session: &mut DesiderLogindSession) {
    free_string(session.id);
    free_string(session.user);
    free_string(session.tty);
    free_string(session.session_class);
    free_string(session.service);
    session.id = ptr::null_mut();
    session.user = ptr::null_mut();
    session.tty = ptr::null_mut();
    session.session_class = ptr::null_mut();
    session.service = ptr::null_mut();
}

#[repr(C)]
pub struct DesiderLogindSessionList {
    pub sessions: *mut DesiderLogindSession,
    pub len: usize,
}

fn logind_connection() -> Result<zbus::blocking::Connection, String> {
    crate::logind::connection().ok_or_else(|| "cannot connect to system D-Bus".to_string())
}

#[no_mangle]
pub extern "C" fn desider_logind_list_sessions(out: *mut DesiderLogindSessionList) -> c_int {
    guard(-1, || {
        if out.is_null() {
            set_last_error("logind session list output is NULL");
            return -1;
        }
        let connection = match logind_connection() {
            Ok(connection) => connection,
            Err(message) => {
                set_last_error(&message);
                return -1;
            }
        };
        let sessions = match crate::logind::list(&connection) {
            Some(sessions) => sessions,
            None => {
                set_last_error("cannot query logind sessions");
                return -1;
            }
        };
        let values = sessions.iter().map(logind_session_to_c).collect::<Vec<_>>();
        let (sessions, len) = leak_slice(values);
        unsafe {
            *out = DesiderLogindSessionList { sessions, len };
        }
        0
    })
}

#[no_mangle]
pub extern "C" fn desider_logind_session_list_free(list: *mut DesiderLogindSessionList) {
    guard((), || {
        if list.is_null() {
            return;
        }
        unsafe {
            let list = &mut *list;
            if !list.sessions.is_null() && list.len > 0 {
                for session in std::slice::from_raw_parts_mut(list.sessions, list.len) {
                    free_logind_session_fields(session);
                }
                free_slice(list.sessions, list.len);
            }
            list.sessions = ptr::null_mut();
            list.len = 0;
        }
    });
}

#[no_mangle]
pub extern "C" fn desider_logind_used_vts(out: *mut DesiderU32List) -> c_int {
    guard(-1, || {
        if out.is_null() {
            set_last_error("VT list output is NULL");
            return -1;
        }
        let connection = match logind_connection() {
            Ok(connection) => connection,
            Err(message) => {
                set_last_error(&message);
                return -1;
            }
        };
        let used = match crate::logind::used_vts(&connection) {
            Some(used) => used,
            None => {
                set_last_error("cannot query logind sessions");
                return -1;
            }
        };
        let (values, len) = leak_slice(used.into_iter().collect::<Vec<_>>());
        unsafe {
            *out = DesiderU32List { values, len };
        }
        0
    })
}

#[no_mangle]
pub extern "C" fn desider_logind_logged_in_users(out: *mut DesiderStringList) -> c_int {
    guard(-1, || {
        if out.is_null() {
            set_last_error("logged-in user list output is NULL");
            return -1;
        }
        let connection = match logind_connection() {
            Ok(connection) => connection,
            Err(message) => {
                set_last_error(&message);
                return -1;
            }
        };
        let users = match crate::logind::logged_in_users(&connection) {
            Some(users) => users,
            None => {
                set_last_error("cannot query logind sessions");
                return -1;
            }
        };
        unsafe {
            *out = string_list_from_vec(users);
        }
        0
    })
}

#[no_mangle]
pub extern "C" fn desider_logind_activate(session_id: *const c_char) -> c_int {
    guard(-1, || {
        let session_id = match unsafe { arg_str(session_id, "session id") } {
            Ok(session_id) => session_id,
            Err(message) => {
                set_last_error(&message);
                return -1;
            }
        };
        let connection = match logind_connection() {
            Ok(connection) => connection,
            Err(message) => {
                set_last_error(&message);
                return -1;
            }
        };
        crate::logind::activate(&connection, session_id) as c_int
    })
}
