//! User accounts and avatar discovery for greeter-style applications.
//!
//! Accounts come from AccountsService (`org.freedesktop.Accounts`) when it is
//! available, with a `/etc/passwd` fallback.  Avatars are looked up from the
//! AccountsService icon file, then `~/.face` / `~/.face.icon`.

use std::fs;
use std::path::{Path, PathBuf};

use zbus::blocking::Connection;
use zbus::proxy;

#[proxy(
    interface = "org.freedesktop.Accounts",
    default_service = "org.freedesktop.Accounts",
    default_path = "/org/freedesktop/Accounts"
)]
trait Accounts {
    fn list_cached_users(&self) -> zbus::Result<Vec<zbus::zvariant::OwnedObjectPath>>;
    fn find_user_by_name(&self, name: &str) -> zbus::Result<zbus::zvariant::OwnedObjectPath>;
}

#[proxy(
    interface = "org.freedesktop.Accounts.User",
    default_service = "org.freedesktop.Accounts"
)]
trait AccountUser {
    #[zbus(property)]
    fn uid(&self) -> zbus::Result<u64>;
    #[zbus(property)]
    fn user_name(&self) -> zbus::Result<String>;
    #[zbus(property)]
    fn real_name(&self) -> zbus::Result<String>;
    #[zbus(property)]
    fn icon_file(&self) -> zbus::Result<String>;
    #[zbus(property)]
    fn system_account(&self) -> zbus::Result<bool>;
    #[zbus(property)]
    fn locked(&self) -> zbus::Result<bool>;
}

/// A human login account.
#[derive(Debug, Clone)]
pub struct User {
    /// Numeric user id (accounts are ordered by this).
    pub uid: u32,
    /// Login name (what PAM expects).
    pub name: String,
    /// Pretty name shown by greeters.
    pub real_name: String,
    /// Avatar image path, if one was found.
    pub icon: Option<PathBuf>,
    /// Whether AccountsService considers the account locked.
    pub locked: bool,
}

/// List human accounts (uid >= 1000), AccountsService first, `/etc/passwd`
/// fallback.  Avatars are resolved for every entry.
pub fn list() -> Vec<User> {
    let mut users = accounts_service_users().unwrap_or_default();
    if users.is_empty() {
        users = passwd_users();
    }

    for user in &mut users {
        if user.icon.is_none() {
            user.icon = find_icon(&user.name);
        }
    }

    users.sort_by_key(|user| user.uid);
    users
}

/// Best-effort avatar path: an AccountsService hint first, then the usual
/// `~/.face` style locations.
pub fn avatar_path(name: &str, hinted: Option<&Path>) -> Option<PathBuf> {
    if let Some(path) = hinted {
        if path.is_file() {
            return Some(path.to_path_buf());
        }
    }
    find_icon(name)
}

/// Whether AccountsService reports the account as locked.
///
/// This works without root, so greeters can grey out a locked account
/// before the user even tries to log in.
pub fn accounts_locked(name: &str) -> Option<bool> {
    let conn = Connection::system().ok()?;
    let accounts = AccountsProxyBlocking::new(&conn).ok()?;
    let path = accounts.find_user_by_name(name).ok()?;
    let proxy = AccountUserProxyBlocking::builder(&conn)
        .path(path)
        .ok()?
        .build()
        .ok()?;
    proxy.locked().ok()
}

/// Ask AccountsService for cached user accounts.
fn accounts_service_users() -> Option<Vec<User>> {
    let conn = Connection::system().ok()?;
    let accounts = AccountsProxyBlocking::new(&conn).ok()?;
    let paths = accounts.list_cached_users().ok()?;

    let mut users = Vec::new();
    for path in paths {
        let proxy = match AccountUserProxyBlocking::builder(&conn).path(path) {
            Ok(builder) => match builder.build() {
                Ok(proxy) => proxy,
                Err(_) => continue,
            },
            Err(_) => continue,
        };

        if proxy.system_account().unwrap_or(false) {
            continue;
        }

        let uid = proxy.uid().unwrap_or(0) as u32;
        let Ok(name) = proxy.user_name() else {
            continue;
        };
        let real_name = proxy.real_name().unwrap_or_default();
        let real_name = if real_name.trim().is_empty() {
            name.clone()
        } else {
            real_name
        };

        let icon = proxy
            .icon_file()
            .ok()
            .filter(|path| !path.trim().is_empty())
            .map(PathBuf::from);

        users.push(User {
            uid,
            name,
            real_name,
            icon,
            locked: proxy.locked().unwrap_or(false),
        });
    }

    Some(users)
}

/// `/etc/passwd` fallback for systems without AccountsService.
fn passwd_users() -> Vec<User> {
    let mut users = Vec::new();
    let Ok(text) = fs::read_to_string("/etc/passwd") else {
        return users;
    };

    for line in text.lines() {
        let mut fields = line.split(':');
        let Some(name) = fields.next() else { continue };
        let _ = fields.next(); // password
        let Some(uid) = fields.next() else { continue };
        let _ = fields.next(); // gid
        let gecos = fields.next().unwrap_or("");
        let _ = fields.next(); // home
        let shell = fields.next().unwrap_or("");

        let Ok(uid) = uid.parse::<u32>() else { continue };
        if uid < 1000 {
            continue;
        }
        let shell_name = Path::new(shell)
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("");
        if shell.trim().is_empty() || matches!(shell_name, "nologin" | "false") {
            continue;
        }

        let real_name = gecos.split(',').next().unwrap_or("").trim();
        users.push(User {
            uid,
            name: name.to_string(),
            real_name: if real_name.is_empty() {
                name.to_string()
            } else {
                real_name.to_string()
            },
            icon: None,
            locked: false,
        });
    }

    users
}

/// Look for the standard avatar files.
fn find_icon(name: &str) -> Option<PathBuf> {
    let candidates = [
        PathBuf::from("/var/lib/AccountsService/icons").join(name),
        home_dir(name).join(".face"),
        home_dir(name).join(".face.icon"),
    ];
    candidates.into_iter().find(|path| path.is_file())
}

/// Resolve a user's home directory from `/etc/passwd`.
fn home_dir(name: &str) -> PathBuf {
    if let Ok(text) = fs::read_to_string("/etc/passwd") {
        for line in text.lines() {
            let mut fields = line.split(':');
            if fields.next() != Some(name) {
                continue;
            }
            let _ = fields.next(); // password
            let _ = fields.next(); // uid
            let _ = fields.next(); // gid
            let _ = fields.next(); // gecos
            if let Some(home) = fields.next() {
                return PathBuf::from(home);
            }
        }
    }
    PathBuf::from("/nonexistent")
}
