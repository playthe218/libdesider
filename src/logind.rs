//! systemd-logind session queries.
//!
//! Every decision about "who is logged in" and "which VTs are taken" is based
//! on logind's own view, so it keeps working no matter which session
//! implementation is running.

use std::collections::BTreeSet;
use std::time::Duration;

use zbus::blocking::Connection;
use zbus::proxy;

#[proxy(
    interface = "org.freedesktop.login1.Manager",
    default_service = "org.freedesktop.login1",
    default_path = "/org/freedesktop/login1"
)]
trait LoginManager {
    fn list_sessions(
        &self,
    ) -> zbus::Result<Vec<(String, u32, String, String, zbus::zvariant::OwnedObjectPath)>>;
}

#[proxy(
    interface = "org.freedesktop.login1.Session",
    default_service = "org.freedesktop.login1"
)]
trait LoginSession {
    // logind spells these properties in all caps.  Using `Tty` here silently
    // fails and makes every session look like it has no terminal.
    #[zbus(property, name = "TTY")]
    fn tty(&self) -> zbus::Result<String>;

    /// Virtual terminal number; 0 for sessions without a VT.
    #[zbus(property, name = "VTNr")]
    fn vt_nr(&self) -> zbus::Result<u32>;

    #[zbus(property)]
    fn class(&self) -> zbus::Result<String>;

    #[zbus(property)]
    fn service(&self) -> zbus::Result<String>;

    #[zbus(name = "Activate")]
    fn activate(&self) -> zbus::Result<()>;
}

/// One logind session.
#[derive(Debug, Clone)]
pub struct Session {
    pub id: String,
    pub user: String,
    /// `tty2`, or empty when the session has no terminal.
    pub tty: String,
    /// Virtual terminal number as logind records it (0 when unknown).
    pub vt_nr: u32,
    /// `user`, `greeter`, `manager`, …
    pub class: String,
    /// PAM service that opened the session, e.g. `gdm-password`.
    pub service: String,
}

/// A fresh system-bus connection, if the bus is reachable.
pub fn connection() -> Option<Connection> {
    zbus::blocking::connection::Builder::system()
        .ok()?
        .method_timeout(Duration::from_secs(5))
        .build()
        .ok()
}

/// All sessions logind currently knows about.
pub fn list(connection: &Connection) -> Option<Vec<Session>> {
    let manager = LoginManagerProxyBlocking::new(connection).ok()?;
    let sessions = manager.list_sessions().ok()?;

    let mut out = Vec::with_capacity(sessions.len());
    for (id, _uid, user, _seat, path) in sessions {
        let proxy = LoginSessionProxyBlocking::builder(connection)
            .path(path)
            .ok()
            .and_then(|builder| builder.build().ok());

        let (tty, vt_nr, class, service) = match proxy {
            Some(proxy) => (
                proxy.tty().unwrap_or_default(),
                proxy.vt_nr().unwrap_or(0),
                proxy.class().unwrap_or_default(),
                proxy.service().unwrap_or_default(),
            ),
            None => (String::new(), 0, String::new(), String::new()),
        };

        out.push(Session {
            id,
            user,
            tty,
            vt_nr,
            class,
            service,
        });
    }
    Some(out)
}

/// VTs that logind has a session on.
pub fn used_vts(connection: &Connection) -> Option<BTreeSet<u32>> {
    let sessions = list(connection)?;
    let mut used = BTreeSet::new();
    for session in &sessions {
        if let Some(number) = tty_number(&session.tty) {
            used.insert(number);
        } else if session.vt_nr > 0 {
            used.insert(session.vt_nr);
        }
    }
    Some(used)
}

/// Names of accounts with a real (non-greeter) login session.
pub fn logged_in_users(connection: &Connection) -> Option<Vec<String>> {
    let sessions = list(connection)?;
    let mut users: Vec<String> = sessions
        .iter()
        .filter(|session| session.class == "user" && !session.user.is_empty())
        .map(|session| session.user.clone())
        .collect();
    users.sort();
    users.dedup();
    Some(users)
}

/// Ask logind to activate one of its sessions.
pub fn activate(connection: &Connection, id: &str) -> bool {
    LoginSessionProxyBlocking::builder(connection)
        .path(format!("/org/freedesktop/login1/session/{id}"))
        .ok()
        .and_then(|builder| builder.build().ok())
        .map(|proxy| proxy.activate().is_ok())
        .unwrap_or(false)
}

/// Parse a virtual terminal number out of `tty3` or `/dev/tty3`.
fn tty_number(tty: &str) -> Option<u32> {
    tty.trim_start_matches("/dev/")
        .strip_prefix("tty")
        .and_then(|number| number.parse().ok())
}
