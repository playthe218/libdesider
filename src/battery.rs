//! Battery state read from `/sys/class/power_supply`.
//!
//! The kernel's sysfs interface is cheap and works without D-Bus or UPower, so
//! this is safe to poll from a status area.

use std::fs;

/// A laptop battery's current charge and power state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Battery {
    /// Charge percentage (0–100).
    pub percent: u8,
    /// True while the battery is charging.
    pub charging: bool,
    /// True when external power is connected (charging, full or not charging).
    pub plugged: bool,
}

/// Read the first battery reported under `/sys/class/power_supply`.
pub fn read() -> Option<Battery> {
    let entries = fs::read_dir("/sys/class/power_supply").ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        if !name.starts_with("BAT") {
            continue;
        }

        let Some(percent) = fs::read_to_string(path.join("capacity"))
            .ok()
            .and_then(|text| text.trim().parse::<u8>().ok())
        else {
            continue;
        };

        let status = fs::read_to_string(path.join("status")).unwrap_or_default();
        let status = status.trim();
        let charging = status == "Charging";
        let plugged = charging || status == "Full" || status == "Not charging";
        return Some(Battery {
            percent: percent.min(100),
            charging,
            plugged,
        });
    }
    None
}
