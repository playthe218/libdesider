//! Installed desktop sessions (`wayland-sessions` / `xsessions`).
//!
//! A session picker and the process that later starts the chosen session can
//! share this module so both always see the same set of sessions.  The
//! session's desktop identity (`XDG_SESSION_DESKTOP`, `XDG_CURRENT_DESKTOP`)
//! and type (wayland/x11) come from the `.desktop` file rather than being
//! hard-coded to Desider.

use std::fs;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionKind {
    Wayland,
    X11,
}

impl SessionKind {
    /// Value for `XDG_SESSION_TYPE`.
    pub fn xdg_type(self) -> &'static str {
        match self {
            SessionKind::Wayland => "wayland",
            SessionKind::X11 => "x11",
        }
    }

    /// PAM service used to open the session (the two differ only in the
    /// `type=` passed to `pam_systemd`).
    pub fn pam_service(self) -> &'static str {
        match self {
            SessionKind::Wayland => "desider-session",
            SessionKind::X11 => "desider-session-x11",
        }
    }
}

#[derive(Debug, Clone)]
pub struct DesktopSession {
    /// Desktop file ID (file stem), e.g. `gnome`.
    pub id: String,
    /// Human readable `Name=`.
    pub name: String,
    /// Raw `Exec=` value; pass this to `StartSession`.
    pub exec: String,
    /// `DesktopNames=` entries.
    pub desktop_names: Vec<String>,
    pub kind: SessionKind,
}

impl DesktopSession {
    /// `Exec=` with desktop entry field codes such as `%U` removed.
    pub fn cleaned_exec(&self) -> String {
        strip_desktop_codes(&self.exec)
    }

    /// Value for `XDG_CURRENT_DESKTOP`: `DesktopNames` joined by `:`, or the
    /// desktop file ID when the entry has no `DesktopNames`.
    pub fn current_desktop(&self) -> String {
        if self.desktop_names.is_empty() {
            self.id.clone()
        } else {
            self.desktop_names.join(":")
        }
    }
}

const SESSION_DIRS: &[(&str, SessionKind)] = &[
    ("/usr/share/wayland-sessions", SessionKind::Wayland),
    ("/usr/local/share/wayland-sessions", SessionKind::Wayland),
    ("/usr/share/xsessions", SessionKind::X11),
    ("/usr/local/share/xsessions", SessionKind::X11),
];

/// Remove `.desktop` field codes such as `%U` from an `Exec=` line.
pub fn strip_desktop_codes(exec: &str) -> String {
    let mut out = String::with_capacity(exec.len());
    let mut chars = exec.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '%' {
            // `%%` is a literal percent sign; every other `%x` is a field
            // code and is removed.
            if chars.next() == Some('%') {
                out.push('%');
            }
        } else {
            out.push(ch);
        }
    }
    out.trim().to_string()
}

/// Parse the `[Desktop Entry]` section of one session file.
pub fn parse_desktop_session(
    id: &str,
    kind: SessionKind,
    text: &str,
) -> Option<DesktopSession> {
    let mut name: Option<String> = None;
    let mut exec: Option<String> = None;
    let mut desktop_names: Vec<String> = Vec::new();
    let mut hidden = false;
    let mut in_entry = false;

    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry {
            continue;
        }
        if let Some(value) = line.strip_prefix("Name=") {
            name = Some(value.trim().to_string());
        } else if let Some(value) = line.strip_prefix("Exec=") {
            exec = Some(value.trim().to_string());
        } else if let Some(value) = line.strip_prefix("DesktopNames=") {
            desktop_names = value
                .split(';')
                .map(str::trim)
                .filter(|part| !part.is_empty())
                .map(str::to_string)
                .collect();
        } else if line == "Hidden=true" || line == "NoDisplay=true" {
            hidden = true;
        }
    }

    if hidden {
        return None;
    }
    let (name, exec) = (name?, exec?);
    if name.is_empty() || exec.is_empty() {
        return None;
    }
    let session = DesktopSession {
        id: id.to_string(),
        name,
        exec,
        desktop_names,
        kind,
    };
    if session.cleaned_exec().is_empty() {
        return None;
    }
    Some(session)
}

/// Installed, selectable sessions, sorted by display name.
pub fn scan() -> Vec<DesktopSession> {
    let mut sessions: Vec<DesktopSession> = Vec::new();
    for (dir, kind) in SESSION_DIRS {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("desktop") {
                continue;
            }
            let Some(id) = path.file_stem().and_then(|stem| stem.to_str()) else {
                continue;
            };
            let Ok(text) = fs::read_to_string(&path) else {
                continue;
            };
            let Some(session) = parse_desktop_session(id, *kind, &text) else {
                continue;
            };
            if !sessions.iter().any(|known| known.name == session.name) {
                sessions.push(session);
            }
        }
    }
    sessions.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    sessions
}

/// Find the installed session whose cleaned `Exec=` is `exec`.
///
/// `exec` is the raw `Exec=` value sent by the greeter (or an already
/// cleaned command, which is identical when it has no field codes).
pub fn find_by_exec(exec: &str) -> Option<DesktopSession> {
    let wanted = strip_desktop_codes(exec);
    if wanted.is_empty() {
        return None;
    }
    scan()
        .into_iter()
        .find(|session| session.cleaned_exec() == wanted)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_desktop_names_and_id() {
        let gnome = parse_desktop_session(
            "gnome",
            SessionKind::Wayland,
            "[Desktop Entry]\nName=GNOME\nExec=/usr/bin/gnome-session\nDesktopNames=GNOME;\n",
        )
        .unwrap();
        assert_eq!(gnome.id, "gnome");
        assert_eq!(gnome.name, "GNOME");
        assert_eq!(gnome.exec, "/usr/bin/gnome-session");
        assert_eq!(gnome.current_desktop(), "GNOME");
        assert_eq!(gnome.cleaned_exec(), "/usr/bin/gnome-session");
        assert_eq!(gnome.kind.xdg_type(), "wayland");
        assert_eq!(gnome.kind.pam_service(), "desider-session");

        let weston = parse_desktop_session(
            "weston",
            SessionKind::Wayland,
            "[Desktop Entry]\nName=Weston\nExec=weston\n",
        )
        .unwrap();
        assert_eq!(weston.current_desktop(), "weston");
    }

    #[test]
    fn multi_desktop_names_use_colons() {
        let session = parse_desktop_session(
            "ubuntu",
            SessionKind::Wayland,
            "[Desktop Entry]\nName=Ubuntu\nExec=gnome-session\nDesktopNames=ubuntu;GNOME;\n",
        )
        .unwrap();
        assert_eq!(session.current_desktop(), "ubuntu:GNOME");
    }

    #[test]
    fn strips_field_codes() {
        assert_eq!(strip_desktop_codes("firefox %U"), "firefox");
        assert_eq!(strip_desktop_codes("  /usr/bin/app --x %f  "), "/usr/bin/app --x");
        assert_eq!(
            strip_desktop_codes("/usr/bin/app --discount=100%% %U"),
            "/usr/bin/app --discount=100%"
        );
        let session = parse_desktop_session(
            "kde",
            SessionKind::X11,
            "[Desktop Entry]\nName=Plasma (X11)\nExec=startplasma-x11\n[Hidden]\n",
        )
        .unwrap();
        assert_eq!(session.kind.xdg_type(), "x11");
        assert_eq!(session.kind.pam_service(), "desider-session-x11");
    }

    #[test]
    fn skips_hidden_and_other_sections() {
        assert!(parse_desktop_session(
            "hidden",
            SessionKind::Wayland,
            "[Desktop Entry]\nName=Hidden\nExec=foo\nHidden=true\n",
        )
        .is_none());
        let session = parse_desktop_session(
            "other",
            SessionKind::Wayland,
            "[Desktop Entry]\nName=App\n[Desktop Action New]\nExec=wrong\n",
        );
        assert!(session.is_none());
    }
}
