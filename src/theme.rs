use gtk4::gdk::DisplayManager;
use gtk4::CssProvider;
use std::sync::Once;

const STYLE_CSS: &str = include_str!("../resources/style.css");

static INIT_THEME: Once = Once::new();

/// Register the Desider base stylesheet with user color overrides,
/// and force the Adwaita theme so Desider apps aren't re-themed
/// by the desktop environment (e.g. KDE Breeze).
///
/// Loads `~/.config/desider/colors.conf` (creates defaults on first run).
///
/// Safe to call multiple times; runs exactly once.
pub fn init() {
    INIT_THEME.call_once(|| {
        if let Some(display) = DisplayManager::get().default_display() {
            gtk4::Settings::for_display(&display).set_gtk_theme_name(Some("Adwaita"));
        }

        // Load (or create) user colors
        let colors = crate::colors::load();
        let overlay_css = crate::colors::css_overrides(&colors);

        // Combine static stylesheet + dynamic colour overrides
        let full_css = format!("{STYLE_CSS}\n/* ── user colour overrides ── */\n{overlay_css}");

        let provider = CssProvider::new();
        provider.load_from_data(&full_css);

        if let Some(display) = DisplayManager::get().default_display() {
            gtk4::style_context_add_provider_for_display(
                &display,
                &provider,
                gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }
    });
}
