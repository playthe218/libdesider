//! Desider application windows.
//!
//! A Desider window is a floating frosted card: the window background is the
//! rounded translucent card and the content sits below a custom titlebar with
//! the minimize / maximize / close controls.

use gtk4 as gtk;
use gtk4::prelude::*;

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
