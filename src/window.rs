//! Desider application windows.
//!
//! A Desider window is a floating frosted card: the window background is the
//! rounded translucent card and the content sits below a custom titlebar with
//! the minimize / maximize / close controls.

use gtk4 as gtk;
use gtk4::prelude::*;

fn portal_prefers_dark() -> bool {
    let Ok(conn) = zbus::blocking::Connection::session() else {
        return false;
    };
    let Ok(reply) = conn.call_method(
        Some("org.freedesktop.portal.Desktop"),
        "/org/freedesktop/portal/desktop",
        Some("org.freedesktop.portal.Settings"),
        "Read",
        &("org.freedesktop.appearance", "color-scheme"),
    ) else {
        return false;
    };
    reply
        .body()
        .deserialize::<zbus::zvariant::OwnedValue>()
        .ok()
        .and_then(|v| v.downcast_ref::<u32>().ok())
        == Some(1)
}

fn bind_dark_mode(window: &gtk::ApplicationWindow) {
    let portal_dark = std::rc::Rc::new(std::cell::Cell::new(portal_prefers_dark()));
    let apply = |w: &gtk::ApplicationWindow, dark: bool| {
        if dark {
            w.add_css_class("dark");
        } else {
            w.remove_css_class("dark");
        }
    };

    if let Some(settings) = gtk::Settings::default() {
        let sync = {
            let portal_dark = portal_dark.clone();
            move |w: &gtk::ApplicationWindow, s: &gtk::Settings| {
                let theme_dark = s
                    .gtk_theme_name()
                    .map(|t| t.to_lowercase().contains("dark"))
                    .unwrap_or(false);
                apply(w, portal_dark.get() || s.is_gtk_application_prefer_dark_theme() || theme_dark);
            }
        };
        sync(window, &settings);
        let w = window.downgrade();
        let sync_cb = sync.clone();
        settings.connect_notify_local(Some("gtk-application-prefer-dark-theme"), move |s, _| {
            if let Some(w) = w.upgrade() {
                sync_cb(&w, s);
            }
        });
    } else {
        apply(window, portal_dark.get());
    }

    // Listen for runtime xdg-desktop-portal color-scheme changes.
    let w = window.downgrade();
    let (tx, rx) = std::sync::mpsc::channel::<bool>();
    std::thread::spawn(move || {
        let Ok(conn) = zbus::blocking::Connection::session() else {
            return;
        };
        let Ok(proxy) = zbus::blocking::Proxy::new(
            &conn,
            "org.freedesktop.portal.Desktop",
            "/org/freedesktop/portal/desktop",
            "org.freedesktop.portal.Settings",
        ) else {
            return;
        };
        let Ok(signals) = proxy.receive_signal("SettingChanged") else {
            return;
        };
        for msg in signals {
            if let Ok((ns, key, val)) = msg.body().deserialize::<(String, String, zbus::zvariant::OwnedValue)>() {
                if ns == "org.freedesktop.appearance" && key == "color-scheme" {
                    let dark = val.downcast_ref::<u32>().ok() == Some(1);
                    if tx.send(dark).is_err() {
                        break;
                    }
                }
            }
        }
    });
    gtk::glib::timeout_add_local(std::time::Duration::from_millis(200), move || {
        let Some(win) = w.upgrade() else {
            return gtk::glib::ControlFlow::Break;
        };
        while let Ok(dark) = rx.try_recv() {
            portal_dark.set(dark);
            apply(&win, dark);
        }
        gtk::glib::ControlFlow::Continue
    });
}

/// Build a Type-1 Desider window with a floating left sidebar and a content area.
///
/// Returns `(window, sidebar, content)` where `sidebar` is a vertical `gtk::Box`
/// for navigation items (such as `SidebarRow`) and `content` is the main right-hand area.
pub fn make_sidebar_window(
    app: &gtk::Application,
    title: &str,
) -> (gtk::ApplicationWindow, gtk::Box, gtk::Box) {
    let window = gtk::ApplicationWindow::new(app);
    window.set_title(Some(title));
    window.set_default_size(760, 520);
    window.add_css_class("desider-window");
    bind_dark_mode(&window);

    let spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    spacer.add_css_class("desider-titlebar-spacer");
    spacer.set_size_request(-1, 0);
    window.set_titlebar(Some(&spacer));

    let root = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    root.set_hexpand(true);
    root.set_vexpand(true);
    root.set_margin_top(6);
    root.set_margin_bottom(6);
    root.set_margin_start(6);
    root.set_margin_end(6);

    let sidebar_card = gtk::Box::new(gtk::Orientation::Vertical, 6);
    sidebar_card.add_css_class("desider-sidebar");
    // Fixed pixel width in normal Type-1 mode; it must not take a share of
    // the window width when the window is resized.
    sidebar_card.set_size_request(250, -1);
    sidebar_card.set_hexpand(false);
    sidebar_card.set_vexpand(true);

    let sidebar_title = gtk::Label::new(Some(title));
    sidebar_title.add_css_class("sidebar-header-title");
    sidebar_title.set_halign(gtk::Align::Center);
    sidebar_title.set_margin_top(6);
    sidebar_title.set_margin_bottom(0);
    sidebar_title.set_ellipsize(gtk::pango::EllipsizeMode::End);
    let sidebar_title_handle = gtk::WindowHandle::new();
    sidebar_title_handle.set_hexpand(true);
    sidebar_title_handle.set_child(Some(&sidebar_title));
    sidebar_card.append(&sidebar_title_handle);

    let sidebar_body = gtk::Box::new(gtk::Orientation::Vertical, 2);
    sidebar_body.set_vexpand(true);
    sidebar_card.append(&sidebar_body);

    let right_overlay = gtk::Overlay::new();
    right_overlay.set_hexpand(true);
    right_overlay.set_vexpand(true);

    let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
    content.set_hexpand(true);
    content.set_vexpand(true);
    right_overlay.set_child(Some(&content));

    let top_row = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    top_row.set_hexpand(true);
    top_row.set_valign(gtk::Align::Start);
    top_row.set_margin_top(4);
    top_row.set_margin_end(3);
    let spacer_top = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    spacer_top.set_hexpand(true);
    top_row.append(&spacer_top);

    let controls = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    controls.add_css_class("desider-window-controls");
    controls.set_valign(gtk::Align::Center);
    let (minimize, _) = icon_button("window-minimize-symbolic", "最小化");
    let (maximize, maximize_icon) = icon_button("window-maximize-symbolic", "最大化");
    let (close, _) = icon_button("window-close-symbolic", "关闭");
    close.add_css_class("close");
    minimize.set_widget_name("desider-minimize");
    maximize.set_widget_name("desider-maximize");
    close.set_widget_name("desider-close");
    controls.append(&minimize);
    controls.append(&maximize);
    controls.append(&close);
    {
        let w = window.clone();
        minimize.connect_clicked(move |_| w.minimize());
    }
    {
        let w = window.clone();
        maximize.connect_clicked(move |_| {
            if w.is_maximized() {
                w.unmaximize();
            } else {
                w.maximize();
            }
        });
    }
    {
        let w = window.clone();
        close.connect_clicked(move |_| w.close());
    }
    {
        let maximize_button = maximize.clone();
        let maximize_icon = maximize_icon.clone();
        window.connect_notify_local(Some("maximized"), move |w, _| {
            if w.is_maximized() {
                maximize_icon.set_icon_name(Some("window-restore-symbolic"));
                maximize_button.set_tooltip_text(Some("还原"));
            } else {
                maximize_icon.set_icon_name(Some("window-maximize-symbolic"));
                maximize_button.set_tooltip_text(Some("最大化"));
            }
        });
    }
    top_row.append(&controls);

    let top_handle = gtk::WindowHandle::new();
    top_handle.set_hexpand(true);
    top_handle.set_valign(gtk::Align::Start);
    top_handle.set_child(Some(&top_row));
    right_overlay.add_overlay(&top_handle);

    root.append(&sidebar_card);
    root.append(&right_overlay);
    window.set_child(Some(&root));

    (window, sidebar_body, content)
}

/// Create the standard Desider window for `app`.
///
/// Returns the window and an empty content box that fills the area below the
/// titlebar.  The caller sets the size and appends its UI to the content box.
pub fn make_window(app: &gtk::Application, title: &str) -> (gtk::ApplicationWindow, gtk::Box) {
    let window = gtk::ApplicationWindow::new(app);
    window.set_title(Some(title));
    window.set_default_size(400, 280);
    window.set_resizable(true);
    window.add_css_class("desider-window");
    bind_dark_mode(&window);

    let titlebar = make_titlebar(&window, title);
    window.set_titlebar(Some(&titlebar));

    let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
    content.add_css_class("desider-window-content");
    content.set_hexpand(true);
    content.set_vexpand(true);
    window.set_child(Some(&content));

    (window, content)
}

/// Let the window content fill the whole card, including the area behind the
/// floating topbar. Used by apps that want content visible through the bar.
pub fn extend_content_under_topbar(window: &gtk::ApplicationWindow) {
    let Some(titlebar) = window.titlebar() else {
        return;
    };
    let Some(content) = window.child() else {
        return;
    };

    // GTK falls back to a default decorated titlebar when none is set, which
    // would push the content down. Keep an empty zero-height titlebar in the
    // window slot and move the real floating topbar into the content overlay.
    window.set_titlebar(None::<&gtk::Widget>);
    let spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    spacer.add_css_class("desider-titlebar-spacer");
    spacer.set_size_request(-1, 0);
    window.set_titlebar(Some(&spacer));

    window.set_child(None::<&gtk::Widget>);
    let overlay = gtk::Overlay::new();
    overlay.add_css_class("desider-window-overlay");
    content.set_hexpand(true);
    content.set_vexpand(true);
    let blur = crate::topbar_blur::TopbarBlur::new(content.upcast());
    overlay.set_child(Some(&blur));

    titlebar.set_halign(gtk::Align::Fill);
    titlebar.set_valign(gtk::Align::Start);
    titlebar.set_hexpand(true);
    titlebar.set_vexpand(false);
    overlay.add_overlay(&titlebar);

    window.set_child(Some(&overlay));
}

/// Show or hide the minimize control.
///
/// GTK has no window property to forbid minimizing (the compositor still
/// decides), so hiding the control is the most the application can do.
pub fn set_minimize_enabled(window: &gtk::ApplicationWindow, enabled: bool) {
    if let Some(button) = find_control(window, "desider-minimize") {
        button.set_visible(enabled);
    }
}

/// Show or hide the maximize control.
///
/// Disabling also makes the window non-resizable, which prevents the window
/// manager and titlebar double-click from maximizing it.
pub fn set_maximize_enabled(window: &gtk::ApplicationWindow, enabled: bool) {
    window.set_resizable(enabled);
    if let Some(button) = find_control(window, "desider-maximize") {
        button.set_visible(enabled);
    }
}

/// Append `widget` to the start (left) side of the floating topbar.
pub fn set_topbar_start(window: &gtk::ApplicationWindow, widget: &impl IsA<gtk::Widget>) {
    let Some(container) = find_control(window, "desider-topbar-start") else {
        return;
    };
    if let Ok(container) = container.downcast::<gtk::Box>() {
        container.append(widget);
    }
}

/// Show or hide the centered window title on the floating topbar.
///
/// Applications with a tab strip hide it once tabs take over the bar.
pub fn set_topbar_title_visible(window: &gtk::ApplicationWindow, visible: bool) {
    if let Some(title) = find_control(window, "desider-window-title") {
        title.set_visible(visible);
    }
}

fn find_control(window: &gtk::ApplicationWindow, name: &str) -> Option<gtk::Widget> {
    if let Some(titlebar) = window.titlebar() {
        if let Some(found) = find_named(&titlebar, name) {
            return Some(found);
        }
    }
    // `extend_content_under_topbar` moves the real topbar into the content
    // overlay and leaves an empty spacer as the window titlebar.
    window.child().and_then(|child| find_named(&child, name))
}

fn find_named(widget: &gtk::Widget, name: &str) -> Option<gtk::Widget> {
    if widget.widget_name() == name {
        return Some(widget.clone());
    }
    let mut child = widget.first_child();
    while let Some(current) = child {
        if let Some(found) = find_named(&current, name) {
            return Some(found);
        }
        child = current.next_sibling();
    }
    None
}

fn make_titlebar(window: &gtk::ApplicationWindow, title: &str) -> gtk::WindowHandle {
    let bar = gtk::Overlay::new();
    bar.add_css_class("desider-topbar");
    bar.set_hexpand(true);
    bar.set_margin_start(8);
    bar.set_margin_end(8);
    bar.set_margin_top(8);
    bar.set_margin_bottom(8);
    bar.set_overflow(gtk::Overflow::Hidden);

    // The start area expands so widgets such as the tab strip can use all the
    // space left of the window controls.
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    row.set_hexpand(true);

    let start = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    start.set_widget_name("desider-topbar-start");
    start.set_hexpand(true);
    start.set_valign(gtk::Align::Center);
    row.append(&start);

    let controls = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    controls.add_css_class("desider-window-controls");
    controls.set_valign(gtk::Align::Center);
    controls.set_margin_end(3);
    row.append(&controls);
    bar.set_child(Some(&row));

    let label = gtk::Label::new(Some(title));
    label.add_css_class("desider-window-title");
    label.set_widget_name("desider-window-title");
    label.set_halign(gtk::Align::Center);
    label.set_valign(gtk::Align::Center);
    bar.add_overlay(&label);

    let (minimize, _) = icon_button("window-minimize-symbolic", "最小化");
    let (maximize, maximize_icon) = icon_button("window-maximize-symbolic", "最大化");
    let (close, _) = icon_button("window-close-symbolic", "关闭");
    close.add_css_class("close");
    minimize.set_widget_name("desider-minimize");
    maximize.set_widget_name("desider-maximize");
    close.set_widget_name("desider-close");

    controls.append(&minimize);
    controls.append(&maximize);
    controls.append(&close);

    {
        let window = window.downgrade();
        minimize.connect_clicked(move |_| {
            if let Some(window) = window.upgrade() {
                window.minimize();
            }
        });
    }
    {
        let window = window.downgrade();
        maximize.connect_clicked(move |_| {
            if let Some(window) = window.upgrade() {
                if window.is_maximized() {
                    window.unmaximize();
                } else {
                    window.maximize();
                }
            }
        });
    }
    {
        let window = window.downgrade();
        close.connect_clicked(move |_| {
            if let Some(window) = window.upgrade() {
                window.close();
            }
        });
    }
    {
        // Keep the maximize button in sync with the window state.
        let maximize_button = maximize.clone();
        let maximize_icon = maximize_icon.clone();
        window.connect_notify_local(Some("maximized"), move |window, _| {
            if window.is_maximized() {
                maximize_icon.set_icon_name(Some("window-restore-symbolic"));
                maximize_button.set_tooltip_text(Some("还原"));
            } else {
                maximize_icon.set_icon_name(Some("window-maximize-symbolic"));
                maximize_button.set_tooltip_text(Some("最大化"));
            }
        });
    }

    let handle = gtk::WindowHandle::new();
    handle.set_hexpand(true);
    handle.set_child(Some(&bar));
    handle
}

fn icon_button(icon_name: &str, tooltip: &str) -> (gtk::Button, gtk::Image) {
    let image = gtk::Image::from_icon_name(icon_name);
    image.set_pixel_size(14);

    let button = gtk::Button::new();
    button.set_child(Some(&image));
    button.add_css_class("desider-titlebutton");
    button.set_tooltip_text(Some(tooltip));
    button.set_focus_on_click(false);
    // Square hit area, independent of the titlebar height or icon size.
    button.set_halign(gtk::Align::Center);
    button.set_valign(gtk::Align::Center);
    button.set_size_request(26, 26);
    (button, image)
}
