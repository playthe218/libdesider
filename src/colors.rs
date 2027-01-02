// ---------------------------------------------------------------------------
// Desider color configuration — loaded from ~/.config/desider/colors.conf.
// Format: simple `key = value` lines.
// ---------------------------------------------------------------------------

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

/// Path to the user's color config file.
fn colors_path() -> PathBuf {
    crate::config::config_dir().join("colors.conf")
}

/// Default color scheme (matched to Adwaita theme).
fn defaults() -> HashMap<&'static str, String> {
    let mut m = HashMap::new();
    m.insert("bg",          "#f5f5f5".into());
    m.insert("fg",          "#2e3436".into());
    m.insert("selected_bg", "#3584e4".into());
    m.insert("selected_fg", "#ffffff".into());
    m.insert("borders",     "#cdd0d5".into());
    m.insert("accent",      "#0080ff".into());
    m.insert("titlebar_bg", "#e8e8e8".into());
    m.insert("base",        "#ffffff".into());
    m.insert("text_primary","#2e3436".into());
    m.insert("text_secondary","#77767b".into());
    m
}

/// Available color keys (for validation).
pub const KEYS: &[&str] = &["bg", "fg", "selected_bg", "selected_fg", "borders",
    "accent", "titlebar_bg", "base", "text_primary", "text_secondary"];

/// Load colors from `colors.conf`.  Creates the file with defaults
/// on first call.
pub fn load() -> HashMap<String, String> {
    let def = defaults();
    let mut out: HashMap<String, String> = def.iter().map(|(k, v)| ((*k).to_owned(), v.clone())).collect();

    let path = colors_path();
    if !path.exists() {
        // First run — write defaults
        let dir = crate::config::config_dir();
        let _ = fs::create_dir_all(&dir);
        let mut content = String::new();
        for k in KEYS {
            if let Some(v) = def.get(k) {
                content.push_str(&format!("{k} = {v}\n"));
            }
        }
        let _ = fs::write(&path, content);
        return out;
    }

    let content = match fs::read_to_string(&path) {
        Ok(c) => c,
        Err(_) => return out,
    };

    for line in content.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') { continue; }
        if let Some(eq) = line.find('=') {
            let key = line[..eq].trim();
            let val = line[eq+1..].trim().to_owned();
            if KEYS.contains(&key) {
                out.insert(key.to_owned(), val);
            }
        }
    }
    out
}

/// Write a new `colors.conf` (preserves keys that aren't being updated).
pub fn save(updates: &[(&str, &str)]) -> bool {
    let dir = crate::config::config_dir();
    let _ = fs::create_dir_all(&dir);

    let mut colors = load();
    for (k, v) in updates {
        // Unknown keys are never written, so reporting success would silently
        // discard the caller's update.
        if !KEYS.contains(k) {
            return false;
        }
        colors.insert(k.to_string(), (*v).to_owned());
    }

    let path = colors_path();
    let mut content = String::new();
    // Write in canonical key order
    for k in KEYS {
        if let Some(v) = colors.get(*k) {
            content.push_str(&format!("{k} = {v}\n"));
        }
    }
    fs::write(&path, content).is_ok()
}

/// Generate CSS custom-property-like overrides from a loaded color map.
pub fn css_overrides(_colors: &HashMap<String, String>) -> String {
    String::new()
}
