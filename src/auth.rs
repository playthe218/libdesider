//! PAM authentication for Desider applications.
//!
//! Uses the system PAM stack directly (no helper process).  The greeter asks
//! PAM to authenticate a user with a password it already collected, so the
//! conversation callback answers both username and password prompts from
//! memory.

use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_int, c_void};
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::OnceLock;

use zeroize::Zeroizing;

/// Authentication failure reasons.
#[derive(Debug, Clone)]
pub enum AuthError {
    /// PAM could not even start (missing service, internal error).
    Service(String),
    /// The password / credentials were rejected.
    Failed(String),
    /// The account is not allowed to log in right now.
    Account(String),
    /// Anything else, including bad input.
    Internal(String),
}

impl std::fmt::Display for AuthError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AuthError::Service(message)
            | AuthError::Failed(message)
            | AuthError::Account(message)
            | AuthError::Internal(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for AuthError {}

/// PAM service used when the Desider greeter's own service file is missing.
const FALLBACK_SERVICE: &str = "login";

const PAM_SUCCESS: c_int = 0;
const PAM_PROMPT_ECHO_OFF: c_int = 1;
const PAM_PROMPT_ECHO_ON: c_int = 2;
const PAM_ERROR_MSG: c_int = 3;
const PAM_TEXT_INFO: c_int = 4;
const PAM_CONV_ERR: c_int = 19;
const PAM_TTY: c_int = 3;
const PAM_ESTABLISH_CRED: c_int = 2;
const PAM_DELETE_CRED: c_int = 4;

#[repr(C)]
struct PamMessage {
    msg_style: c_int,
    msg: *const c_char,
}

#[repr(C)]
struct PamResponse {
    resp: *mut c_char,
    resp_retcode: c_int,
}

type ConvFn = unsafe extern "C" fn(c_int, *mut *mut PamMessage, *mut *mut PamResponse, *mut c_void) -> c_int;

#[repr(C)]
struct PamConv {
    conv: Option<ConvFn>,
    appdata_ptr: *mut c_void,
}

#[link(name = "pam")]
extern "C" {
    fn pam_start(
        service: *const c_char,
        user: *const c_char,
        conv: *const PamConv,
        handle: *mut *mut c_void,
    ) -> c_int;
    #[cfg(target_os = "linux")]
    fn pam_start_confdir(
        service: *const c_char,
        user: *const c_char,
        conv: *const PamConv,
        confdir: *const c_char,
        handle: *mut *mut c_void,
    ) -> c_int;
    fn pam_end(handle: *mut c_void, status: c_int) -> c_int;
    fn pam_authenticate(handle: *mut c_void, flags: c_int) -> c_int;
    fn pam_acct_mgmt(handle: *mut c_void, flags: c_int) -> c_int;
    fn pam_setcred(handle: *mut c_void, flags: c_int) -> c_int;
    fn pam_open_session(handle: *mut c_void, flags: c_int) -> c_int;
    fn pam_close_session(handle: *mut c_void, flags: c_int) -> c_int;
    fn pam_set_item(handle: *mut c_void, item_type: c_int, item: *const c_void) -> c_int;
    fn pam_getenvlist(handle: *mut c_void) -> *mut *mut c_char;
    fn pam_strerror(handle: *mut c_void, errnum: c_int) -> *const c_char;
}

struct ConvData {
    user: CString,
    password: Zeroizing<CString>,
}

impl ConvData {
    /// Replace the password with an empty string, zeroizing the old buffer.
    /// The conversation callback may still run during `pam_close_session`.
    fn clear_password(&mut self) {
        self.password = Zeroizing::new(CString::new("").expect("empty CString"));
    }
}

/// An open PAM session.
///
/// The caller must keep this handle open for as long as the session lives,
/// then close it (or drop it) so `pam_close_session` and
/// `pam_setcred(PAM_DELETE_CRED)` run.  This is what triggers session
/// cleanup in modules such as `pam_systemd`, `pam_mount` and
/// `systemd-homed`.
pub struct PamSession {
    handle: *mut c_void,
    /// Keeps the conversation data alive for the lifetime of the PAM handle:
    /// modules may run a conversation during close_session/delete_cred.
    /// Freed only after `pam_end`.
    conv_data: Option<Box<ConvData>>,
}

impl PamSession {
    fn close_inner(&mut self) {
        if self.handle.is_null() {
            return;
        }
        let handle = self.handle;
        self.handle = ptr::null_mut();
        unsafe {
            let closed = pam_close_session(handle, 0);
            if closed != PAM_SUCCESS {
                eprintln!(
                    "pam_close_session failed: {}",
                    pam_message(handle, closed)
                );
            }
            // Credentials must be deleted after the session has been closed.
            let cred = pam_setcred(handle, PAM_DELETE_CRED);
            if cred != PAM_SUCCESS {
                eprintln!(
                    "pam_setcred(PAM_DELETE_CRED) failed: {}",
                    pam_message(handle, cred)
                );
            }
            pam_end(handle, PAM_SUCCESS);
        }
        // The PAM handle is gone; only now release the conversation data.
        self.conv_data = None;
    }
}

impl Drop for PamSession {
    fn drop(&mut self) {
        self.close_inner();
    }
}

/// The PAM service DDM should use: its own service file when installed,
/// otherwise the distro's `login` stack.
pub fn service() -> &'static str {
    static SERVICE: OnceLock<&'static str> = OnceLock::new();
    SERVICE.get_or_init(|| {
        if Path::new("/etc/pam.d/desider-display-manager").is_file() {
            "desider-display-manager"
        } else {
            FALLBACK_SERVICE
        }
    })
}

/// Open a PAM session (used by the privileged backend for the greeter and
/// user sessions), returning the session's environment variables.
pub fn open_session(
    service: &str,
    user: &str,
    tty: &str,
) -> Result<(PamSession, Vec<String>), AuthError> {
    open_session_with_password(service, user, tty, None)
}

pub fn open_session_with_password(
    service: &str,
    user: &str,
    tty: &str,
    password: Option<&str>,
) -> Result<(PamSession, Vec<String>), AuthError> {
    let service_c =
        CString::new(service).map_err(|_| AuthError::Internal("invalid service name".into()))?;
    let user_c =
        CString::new(user).map_err(|_| AuthError::Internal("invalid user name".into()))?;
    let tty_c = CString::new(tty).map_err(|_| AuthError::Internal("invalid tty".into()))?;
    let password_c = CString::new(password.unwrap_or(""))
        .map_err(|_| AuthError::Internal("invalid password".into()))?;

    let mut conv_data = Box::new(ConvData {
        user: user_c.clone(),
        password: Zeroizing::new(password_c),
    });
    let conv = PamConv {
        conv: Some(conversation),
        appdata_ptr: &mut *conv_data as *mut ConvData as *mut c_void,
    };

    let mut handle: *mut c_void = ptr::null_mut();
    let start = unsafe { pam_start(service_c.as_ptr(), user_c.as_ptr(), &conv, &mut handle) };
    if start != PAM_SUCCESS {
        let message = pam_message(handle, start);
        if !handle.is_null() {
            unsafe {
                pam_end(handle, start);
            }
        }
        return Err(AuthError::Service(message));
    }

    let set_tty = unsafe {
        pam_set_item(handle, PAM_TTY, tty_c.as_ptr() as *const c_void)
    };
    if set_tty != PAM_SUCCESS {
        let message = pam_message(handle, set_tty);
        unsafe {
            pam_end(handle, set_tty);
        }
        return Err(AuthError::Service(message));
    }

    if password.is_some() {
        // Run the session service's auth stack.  `pam_unix` (in the PAM
        // config) authenticates the password and stores it as PAM_AUTHTOK;
        // pam_gnome_keyring / pam_kwallet then pick it up for the session
        // phase.  Linux-PAM rejects an application-side
        // `pam_set_item(PAM_AUTHTOK)` with PAM_BAD_ITEM, so the token has to
        // come from a PAM module.
        let auth = unsafe { pam_authenticate(handle, 0) };
        if auth != PAM_SUCCESS {
            let message = pam_message(handle, auth);
            unsafe {
                pam_end(handle, auth);
            }
            return Err(AuthError::Failed(message));
        }
    }

    // The session service's account stack is the only account check for an
    // autologin session (the daemon's Authenticate method is skipped), so it
    // must run for every session: expired accounts fail via pam_unix,
    // faillock-locked accounts via pam_faillock.
    let account = unsafe { pam_acct_mgmt(handle, 0) };
    if account != PAM_SUCCESS {
        let message = pam_message(handle, account);
        unsafe {
            pam_end(handle, account);
        }
        return Err(AuthError::Account(message));
    }

    let cred = unsafe { pam_setcred(handle, PAM_ESTABLISH_CRED) };
    if cred != PAM_SUCCESS {
        let message = pam_message(handle, cred);
        unsafe {
            pam_end(handle, cred);
        }
        return Err(AuthError::Service(message));
    }

    let opened = unsafe { pam_open_session(handle, 0) };
    if opened != PAM_SUCCESS {
        let message = pam_message(handle, opened);
        unsafe {
            pam_end(handle, opened);
        }
        return Err(AuthError::Service(message));
    }
    // The session is open; later close_session/delete_cred callbacks must
    // never see the plaintext password.
    conv_data.clear_password();

    let mut environment = Vec::new();
    let list = unsafe { pam_getenvlist(handle) };
    if !list.is_null() {
        let mut index = 0isize;
        loop {
            let entry = unsafe { *list.offset(index) };
            if entry.is_null() {
                break;
            }
            let value = unsafe { CStr::from_ptr(entry) }
                .to_string_lossy()
                .into_owned();
            environment.push(value);
            unsafe {
                libc::free(entry as *mut c_void);
            }
            index += 1;
        }
        unsafe {
            libc::free(list as *mut c_void);
        }
    }

    Ok((
        PamSession {
            handle,
            conv_data: Some(conv_data),
        },
        environment,
    ))
}

/// A passwd entry resolved through NSS.
#[derive(Debug, Clone)]
pub struct PasswdInfo {
    pub uid: u32,
    pub gid: u32,
    pub home: PathBuf,
    pub shell: String,
}

/// Look up a user through the system name service (`getpwnam_r`), so
/// LDAP/SSSD/AccountsService users are found as well as `/etc/passwd` ones.
pub fn passwd_info(user: &str) -> Option<PasswdInfo> {
    let user_c = CString::new(user).ok()?;
    let configured = unsafe { libc::sysconf(libc::_SC_GETPW_R_SIZE_MAX) };
    let mut buf_size = if configured > 0 {
        configured as usize
    } else {
        16 * 1024
    };

    loop {
        let mut buf = vec![0u8; buf_size];
        let mut pwd: libc::passwd = unsafe { std::mem::zeroed() };
        let mut result: *mut libc::passwd = ptr::null_mut();
        let rc = unsafe {
            libc::getpwnam_r(
                user_c.as_ptr(),
                &mut pwd,
                buf.as_mut_ptr() as *mut c_char,
                buf.len(),
                &mut result,
            )
        };
        if rc == libc::ERANGE {
            if buf_size >= 1024 * 1024 {
                return None;
            }
            buf_size *= 2;
            continue;
        }
        if rc != 0 || result.is_null() {
            return None;
        }

        let field = |ptr: *const c_char| -> String {
            if ptr.is_null() {
                String::new()
            } else {
                unsafe { CStr::from_ptr(ptr) }
                    .to_string_lossy()
                    .into_owned()
            }
        };
        return Some(PasswdInfo {
            uid: pwd.pw_uid,
            gid: pwd.pw_gid,
            home: PathBuf::from(field(pwd.pw_dir)),
            shell: field(pwd.pw_shell),
        });
    }
}

/// Drop root privileges to `user` (set groups, gid and uid), then chdir home.
pub fn switch_user(user: &str) -> Result<(), String> {
    let info = passwd_info(user).ok_or_else(|| format!("unknown user {user}"))?;
    if info.uid == 0 || info.gid == 0 {
        return Err("refusing to switch to a privileged account".into());
    }
    let user_c = CString::new(user).map_err(|_| "invalid user name".to_string())?;
    unsafe {
        if libc::initgroups(user_c.as_ptr(), info.gid as libc::gid_t) != 0 {
            return Err("initgroups failed".into());
        }
        if libc::setgid(info.gid) != 0 {
            return Err("setgid failed".into());
        }
        if libc::setuid(info.uid) != 0 {
            return Err("setuid failed".into());
        }
        libc::umask(0o022);
    }

    // Do not leak the root helper's environment into the session.  Callers
    // re-apply the PAM/session environment after switch_user returns.
    let keys: Vec<_> = std::env::vars_os().map(|(key, _)| key).collect();
    for key in keys {
        std::env::remove_var(key);
    }
    std::env::set_var("HOME", &info.home);
    std::env::set_var("USER", user);
    std::env::set_var("LOGNAME", user);
    std::env::set_var("SHELL", &info.shell);
    let _ = std::env::set_current_dir(&info.home);
    Ok(())
}

/// Whether the account is locked according to `/etc/shadow` (`!` or `*`
/// password prefixes), falling back to AccountsService for NSS users.
/// Returns `None` when neither source can determine the state.
pub fn account_locked(user: &str) -> Option<bool> {
    let local = std::fs::read_to_string("/etc/shadow").ok().and_then(|shadow| {
        shadow.lines().find_map(|line| {
            let mut fields = line.split(':');
            if fields.next() != Some(user) {
                return None;
            }
            let password = fields.next()?;
            Some(is_locked(password))
        })
    });
    local.or_else(|| crate::users::accounts_locked(user))
}

fn is_locked(password_hash: &str) -> bool {
    password_hash.starts_with('!') || password_hash.starts_with('*')
}

/// pam_faillock tally record size and timestamp offset (glibc Linux-PAM).
const TALLY_RECORD_SIZE: usize = 64;
const TALLY_TIMESTAMP_OFFSET: usize = 56;

struct FaillockPolicy {
    deny: usize,
    fail_interval: i64,
    unlock_time: i64,
}

impl Default for FaillockPolicy {
    fn default() -> Self {
        // Linux-PAM built-in defaults.
        Self {
            deny: 3,
            fail_interval: 900,
            unlock_time: 600,
        }
    }
}

/// Remaining faillock lockout duration.
#[derive(Debug, Clone, Copy)]
pub struct FaillockStatus {
    /// Seconds until the lockout expires (0 = until an administrator unlocks).
    pub remaining_secs: u64,
}

/// Whether pam_faillock currently has the account locked out.
///
/// Reads `/var/run/faillock/<user>` (or `/run/faillock/<user>`) and applies
/// the limits from `/etc/security/faillock.conf` where available.
pub fn faillock_locked(user: &str) -> Option<bool> {
    Some(faillock_status(user).is_some())
}

/// Lockout status with remaining time, if pam_faillock has locked the user.
pub fn faillock_status(user: &str) -> Option<FaillockStatus> {
    let path = tally_path(user)?;
    let bytes = std::fs::read(&path).ok()?;
    let policy = faillock_policy();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs() as i64;

    let (locked, remaining) = tally_lock_info(
        &bytes,
        now,
        policy.deny,
        policy.fail_interval,
        policy.unlock_time,
    );
    if locked {
        Some(FaillockStatus { remaining_secs: remaining })
    } else {
        None
    }
}

fn tally_lock_info(
    bytes: &[u8],
    now: i64,
    deny: usize,
    fail_interval: i64,
    unlock_time: i64,
) -> (bool, u64) {
    let mut failures = 0usize;
    let mut latest = 0i64;

    for record in bytes.chunks_exact(TALLY_RECORD_SIZE) {
        let Ok(raw) = record[TALLY_TIMESTAMP_OFFSET..TALLY_TIMESTAMP_OFFSET + 8].try_into() else {
            continue;
        };
        let timestamp = i64::from_le_bytes(raw);
        if timestamp <= 0 || now - timestamp > fail_interval {
            continue;
        }
        failures += 1;
        latest = latest.max(timestamp);
    }

    if failures < deny {
        return (false, 0);
    }
    if unlock_time == 0 {
        return (true, 0);
    }

    let elapsed = now - latest;
    if elapsed >= unlock_time {
        (false, 0)
    } else {
        (true, (unlock_time - elapsed).max(0) as u64)
    }
}

#[cfg(test)]
fn tally_locked(
    bytes: &[u8],
    now: i64,
    deny: usize,
    fail_interval: i64,
    unlock_time: i64,
) -> bool {
    tally_lock_info(bytes, now, deny, fail_interval, unlock_time).0
}

fn tally_path(user: &str) -> Option<PathBuf> {
    if user.is_empty()
        || user.contains('/')
        || user.contains('\\')
        || user == "."
        || user == ".."
    {
        return None;
    }
    ["/var/run/faillock", "/run/faillock"]
        .iter()
        .map(|dir| Path::new(dir).join(user))
        .find(|path| path.is_file())
}

fn faillock_policy() -> FaillockPolicy {
    let mut policy = FaillockPolicy::default();
    let Ok(text) = std::fs::read_to_string("/etc/security/faillock.conf") else {
        return policy;
    };

    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim();
        match key.trim() {
            "deny" => {
                if let Ok(parsed) = value.parse::<usize>() {
                    policy.deny = parsed.max(1);
                }
            }
            "fail_interval" => {
                if let Ok(parsed) = value.parse::<i64>() {
                    policy.fail_interval = parsed;
                }
            }
            "unlock_time" => {
                if let Ok(parsed) = value.parse::<i64>() {
                    policy.unlock_time = parsed;
                }
            }
            _ => {}
        }
    }

    policy
}


/// Authenticate `user` with `password` against the selected PAM service.
pub fn authenticate(user: &str, password: &str) -> Result<(), AuthError> {
    authenticate_with(service(), user, password)
}

/// Authenticate against an explicit PAM service.
pub fn authenticate_with(service: &str, user: &str, password: &str) -> Result<(), AuthError> {
    run(service, user, password, None)
}

/// Authenticate using a custom PAM configuration directory
/// (`pam_start_confdir`, Linux-PAM 1.4+).
pub fn authenticate_in_dir(
    service: &str,
    user: &str,
    password: &str,
    confdir: &Path,
) -> Result<(), AuthError> {
    #[cfg(target_os = "linux")]
    {
        run(service, user, password, Some(confdir))
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = confdir;
        Err(AuthError::Internal(
            "custom PAM config directories need Linux-PAM".into(),
        ))
    }
}

fn run(
    service: &str,
    user: &str,
    password: &str,
    confdir: Option<&Path>,
) -> Result<(), AuthError> {
    if user.is_empty() {
        return Err(AuthError::Internal("empty user name".into()));
    }

    let service_c =
        CString::new(service).map_err(|_| AuthError::Internal("invalid service name".into()))?;
    let user_c =
        CString::new(user).map_err(|_| AuthError::Internal("invalid user name".into()))?;
    let password_c =
        CString::new(password).map_err(|_| AuthError::Internal("invalid password".into()))?;

    let conv_data = ConvData {
        user: user_c.clone(),
        password: Zeroizing::new(password_c),
    };
    let conv = PamConv {
        conv: Some(conversation),
        appdata_ptr: &conv_data as *const ConvData as *mut c_void,
    };

    let confdir_c = match confdir {
        Some(dir) => Some(
            CString::new(dir.to_string_lossy().into_owned())
                .map_err(|_| AuthError::Internal("invalid confdir".into()))?,
        ),
        None => None,
    };

    let mut handle: *mut c_void = ptr::null_mut();
    let start = unsafe {
        match &confdir_c {
            Some(dir) => pam_start_confdir(
                service_c.as_ptr(),
                user_c.as_ptr(),
                &conv,
                dir.as_ptr(),
                &mut handle,
            ),
            None => pam_start(service_c.as_ptr(), user_c.as_ptr(), &conv, &mut handle),
        }
    };
    if start != PAM_SUCCESS {
        let message = pam_message(handle, start);
        if !handle.is_null() {
            unsafe {
                pam_end(handle, start);
            }
        }
        return Err(AuthError::Service(message));
    }

    let auth = unsafe { pam_authenticate(handle, 0) };
    if auth != PAM_SUCCESS {
        let message = pam_message(handle, auth);
        unsafe {
            pam_end(handle, auth);
        }
        return Err(AuthError::Failed(message));
    }

    let account = unsafe { pam_acct_mgmt(handle, 0) };
    let message = pam_message(handle, account);
    unsafe {
        pam_end(handle, account);
    }

    if account != PAM_SUCCESS {
        return Err(AuthError::Account(message));
    }

    Ok(())
}

fn pam_message(handle: *mut c_void, code: c_int) -> String {
    if handle.is_null() {
        return format!("PAM error {code}");
    }
    let message = unsafe { pam_strerror(handle, code) };
    if message.is_null() {
        return format!("PAM error {code}");
    }
    unsafe { CStr::from_ptr(message) }.to_string_lossy().into_owned()
}

unsafe fn free_responses(out: *mut PamResponse, count: isize) {
    for previous in 0..count {
        let resp = (*out.offset(previous)).resp;
        if !resp.is_null() {
            libc::free(resp as *mut c_void);
        }
    }
    libc::free(out as *mut c_void);
}

unsafe extern "C" fn conversation(
    num_msg: c_int,
    messages: *mut *mut PamMessage,
    responses: *mut *mut PamResponse,
    appdata: *mut c_void,
) -> c_int {
    if num_msg <= 0 || messages.is_null() || responses.is_null() || appdata.is_null() {
        return PAM_CONV_ERR;
    }

    let data = &*(appdata as *const ConvData);
    let response_size = std::mem::size_of::<PamResponse>();
    let out = libc::calloc(num_msg as usize, response_size) as *mut PamResponse;
    if out.is_null() {
        return PAM_CONV_ERR;
    }

    for index in 0..num_msg as isize {
        let message = *messages.offset(index);
        if message.is_null() {
            free_responses(out, index);
            return PAM_CONV_ERR;
        }

        let answer = match (*message).msg_style {
            PAM_PROMPT_ECHO_OFF => data.password.as_ptr(),
            PAM_PROMPT_ECHO_ON => data.user.as_ptr(),
            PAM_ERROR_MSG | PAM_TEXT_INFO => ptr::null(),
            _ => {
                free_responses(out, index);
                return PAM_CONV_ERR;
            }
        };

        if !answer.is_null() {
            let reply = libc::strdup(answer);
            if reply.is_null() {
                free_responses(out, index);
                return PAM_CONV_ERR;
            }
            (*out.offset(index)).resp = reply;
        }
        (*out.offset(index)).resp_retcode = 0;
    }

    *responses = out;
    PAM_SUCCESS
}

#[cfg(test)]
mod tests {
    use super::{is_locked, passwd_info, switch_user};

    #[test]
    fn passwd_info_uses_nss() {
        let root = passwd_info("root").expect("root account");
        assert_eq!(root.uid, 0);
        assert!(root.home.is_absolute());
        assert!(passwd_info("desider-no-such-user-xyz").is_none());
    }

    #[test]
    fn switch_user_rejects_root() {
        assert!(switch_user("root").is_err());
    }

    #[test]
    fn faillock_tally() {
        let now = 1_800_000_000i64;
        let record = |timestamp: i64| {
            let mut record = [0u8; super::TALLY_RECORD_SIZE];
            record[..5].copy_from_slice(b"login");
            record[super::TALLY_TIMESTAMP_OFFSET..super::TALLY_TIMESTAMP_OFFSET + 8]
                .copy_from_slice(&timestamp.to_le_bytes());
            record
        };

        let recent = [record(now - 10), record(now - 5), record(now - 1)].concat();
        assert!(super::tally_locked(&recent, now, 3, 900, 600));

        let only_two = [record(now - 10), record(now - 5)].concat();
        assert!(!super::tally_locked(&only_two, now, 3, 900, 600));

        let expired = [record(now - 2000), record(now - 1900), record(now - 1800)].concat();
        assert!(!super::tally_locked(&expired, now, 3, 900, 600));

        let unlocked = [record(now - 700), record(now - 650), record(now - 620)].concat();
        assert!(!super::tally_locked(&unlocked, now, 3, 900, 600));

        let recent = [record(now - 10), record(now - 5), record(now - 1)].concat();
        let (locked, remaining) = super::tally_lock_info(&recent, now, 3, 900, 600);
        assert!(locked);
        assert_eq!(remaining, 599);
    }

    #[test]
    fn shadow_lock_prefixes() {
        assert!(is_locked("!"));
        assert!(is_locked("!$6$abc"));
        assert!(is_locked("*"));
        assert!(!is_locked("$6$abc"));
        assert!(!is_locked(""));
    }
}
