//! Desider application windows.
//!
//! A Desider window is a floating frosted card: the window background is the
//! rounded translucent card and the content sits below a custom titlebar with
//! the minimize / maximize / close controls.

use gtk4 as gtk;
use gtk4::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

/// Unwrap the (possibly nested) value returned by the portal Settings API.
fn variant_u32(value: &zbus::zvariant::Value<'_>) -> Option<u32> {
    match value {
        zbus::zvariant::Value::U32(v) => Some(*v),
        zbus::zvariant::Value::Value(inner) => variant_u32(inner),
        _ => None,
    }
}

fn portal_prefers_dark() -> bool {
    // Bound the portal query: window creation must not freeze when the
    // portal is slow or absent.
    let Some(conn) = zbus::blocking::connection::Builder::session()
        .ok()
        .and_then(|builder| {
            builder
                .method_timeout(Duration::from_millis(500))
                .build()
                .ok()
        })
    else {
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
        .and_then(|v| variant_u32(&v))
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
        let w = window.downgrade();
        let sync_cb = sync.clone();
        settings.connect_notify_local(Some("gtk-theme-name"), move |s, _| {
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
                    let Some(scheme) = variant_u32(&val) else {
                        continue;
                    };
                    let dark = scheme == 1;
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

/// Drop the floating-card corner radius while the window is maximized so a
/// maximized window reaches the screen edges cleanly.  Mirrors the
/// `desider-window` class used by the base stylesheet.
fn bind_maximized_shape(window: &gtk::ApplicationWindow) {
    fn apply(window: &gtk::ApplicationWindow) {
        if window.is_maximized() {
            window.add_css_class("desider-maximized");
        } else {
            window.remove_css_class("desider-maximized");
        }
    }
    apply(window);
    window.connect_notify_local(Some("maximized"), |window, _| apply(window));
}

/// Width of the Type-1 sidebar in normal (navigation) mode, in logical pixels.
const SIDEBAR_WIDTH: i32 = 250;
/// Duration of the normal <-> explanation sidebar width transition.
const EXPLANATION_ANIM_MS: u32 = 360;

struct ExplanationState {
    root: gtk::Box,
    sidebar_card: gtk::Box,
    sidebar_stack: gtk::Stack,
    right_stack: gtk::Stack,
    media_slot: gtk::Box,
    title: gtk::Label,
    description: gtk::Label,
    active: Cell<bool>,
    exited: RefCell<Vec<Rc<dyn Fn()>>>,
}

/// Controller for a Type-1 sidebar window's explanation mode.
///
/// In explanation mode the sidebar smoothly widens to take half of the window
/// and shows a media widget (an image, video, or any other `GtkWidget`).  The
/// right half shows a title, a description and a built-in button that leaves
/// explanation mode again.  Outside explanation mode the window is the regular
/// Type-1 layout: a 250px navigation sidebar and the page content on the right.
///
/// Cloning the controller is cheap and refers to the same window mode.
#[derive(Clone)]
pub struct ExplanationMode {
    inner: Rc<ExplanationState>,
}

impl std::fmt::Debug for ExplanationMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ExplanationMode")
            .field("active", &self.inner.active.get())
            .finish()
    }
}

impl ExplanationMode {
    fn new(
        root: gtk::Box,
        sidebar_card: gtk::Box,
        sidebar_stack: gtk::Stack,
        right_stack: gtk::Stack,
        media_slot: gtk::Box,
        title: gtk::Label,
        description: gtk::Label,
        exit_button: gtk::Button,
    ) -> Self {
        let state = Rc::new(ExplanationState {
            root,
            sidebar_card,
            sidebar_stack,
            right_stack,
            media_slot,
            title,
            description,
            active: Cell::new(false),
            exited: RefCell::new(Vec::new()),
        });

        // The button lives inside the window; hold only a weak controller
        // reference so the widgets do not form a reference cycle.
        let weak = Rc::downgrade(&state);
        exit_button.connect_clicked(move |_| {
            if let Some(state) = weak.upgrade() {
                exit_explanation(&state);
            }
        });

        Self { inner: state }
    }

    /// Whether the window is currently in explanation mode (including while
    /// the sidebar is still animating in or out).
    pub fn is_active(&self) -> bool {
        self.inner.active.get()
    }

    /// Set the widget shown in the expanded sidebar while in explanation mode.
    ///
    /// Any previous media widget is removed.  Images (`gtk::Picture`), videos
    /// (`gtk::Video`) and arbitrary widgets are accepted; the widget is made
    /// expand to fill the media area.
    pub fn set_media<W: IsA<gtk::Widget>>(&self, media: &W) {
        let slot = &self.inner.media_slot;
        while let Some(child) = slot.first_child() {
            slot.remove(&child);
        }
        let media_widget = media.as_ref();
        media_widget.set_hexpand(true);
        media_widget.set_vexpand(true);
        if let Some(picture) = media_widget.downcast_ref::<gtk::Picture>() {
            picture.set_can_shrink(true);
        }

        // A picture or video reports its full intrinsic size as natural width
        // (a 4K wallpaper asks for 3840px).  In a non-homogeneous GtkBox that
        // would let the sidebar jump to its natural width during the width
        // animation and snap back at the end.  A non-propagating scrolled
        // window keeps the media's huge natural size from leaking into the
        // sidebar's measure while still filling the whole media area.
        let frame = gtk::ScrolledWindow::new();
        frame.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Never);
        frame.set_propagate_natural_width(false);
        frame.set_propagate_natural_height(false);
        frame.set_hexpand(true);
        frame.set_vexpand(true);
        frame.add_css_class("desider-explanation-media-frame");
        frame.set_child(Some(media_widget));
        slot.append(&frame);
    }

    /// Set the title shown on the right side in explanation mode.
    pub fn set_title(&self, title: &str) {
        self.inner.title.set_label(title);
    }

    /// Set the information text shown below the title in explanation mode.
    pub fn set_description(&self, description: &str) {
        self.inner.description.set_label(description);
    }

    /// Enter explanation mode, widening the sidebar to half the window.
    pub fn enter(&self) {
        enter_explanation(&self.inner);
    }

    /// Leave explanation mode, returning the sidebar to its normal width.
    ///
    /// The built-in exit button calls this automatically.
    pub fn exit(&self) {
        exit_explanation(&self.inner);
    }

    /// Run `f` whenever explanation mode is left (via the exit button or
    /// [`ExplanationMode::exit`]).
    pub fn connect_exited<F: Fn() + 'static>(&self, f: F) {
        self.inner.exited.borrow_mut().push(Rc::new(f));
    }
}

/// Target sidebar width for explanation mode: exactly half of the root row,
/// minus half of the gap between the two cards.
fn explanation_width(root: &gtk::Box) -> i32 {
    let width = if root.width() > 0 { root.width() } else { 760 - 12 };
    ((width - root.spacing().max(0)) / 2).max(SIDEBAR_WIDTH)
}

/// Current outer width of the sidebar, whether the fixed width request is set
/// (normal mode / mid-animation) or the parent is splitting space evenly
/// (expanded explanation mode).
fn current_sidebar_width(state: &ExplanationState) -> i32 {
    let requested = state.sidebar_card.size_request().0;
    if requested > 0 {
        requested
    } else {
        explanation_width(&state.root)
    }
}

fn enter_explanation(state: &Rc<ExplanationState>) {
    if state.active.get() {
        return;
    }
    state.active.set(true);
    // Fade the old stack pages out before switching.  The sidebar media
    // fades straight in; the right panel fades in while sliding up.  Without
    // libdesider-animation the stacks switch instantly.
    crate::animation::fade_through(&state.sidebar_stack, "explanation");
    crate::animation::slide_up_fade(&state.right_stack, "explanation");

    // Start from the currently allocated width and animate nonlinearly to a
    // 50/50 split.  Without libdesider-animation this applies instantly.
    state.root.set_homogeneous(false);
    let from = current_sidebar_width(state);
    state.sidebar_card.set_size_request(from, -1);
    let target = explanation_width(&state.root);
    crate::animation::animate_sidebar_width(
        &state.root,
        &state.sidebar_card,
        from,
        target,
        EXPLANATION_ANIM_MS,
        true,
    );
}

fn exit_explanation(state: &Rc<ExplanationState>) {
    if !state.active.get() {
        return;
    }
    state.active.set(false);

    // Start from the half-width layout and animate back to the fixed sidebar.
    let from = current_sidebar_width(state);
    state.root.set_homogeneous(false);
    state.sidebar_card.set_size_request(from, -1);
    crate::animation::fade_through(&state.sidebar_stack, "navigation");
    crate::animation::slide_up_fade(&state.right_stack, "content");
    crate::animation::animate_sidebar_width(
        &state.root,
        &state.sidebar_card,
        from,
        SIDEBAR_WIDTH,
        EXPLANATION_ANIM_MS,
        false,
    );

    let callbacks: Vec<Rc<dyn Fn()>> = state.exited.borrow().clone();
    for callback in callbacks {
        callback();
    }
}

/// How a sidebar and the window's topbar share the window.
///
/// The names mirror the two window types being combined: Type 1 is the
/// sidebar window and Type 2 is the topbar window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SidebarLayout {
    /// Type 1+2: the sidebar occupies the full window height first; the topbar
    /// then occupies the remaining width to the right of the sidebar.
    Type1Plus2,
    /// Type 2+1: the topbar occupies the full window width first; the sidebar
    /// then occupies the remaining height below the topbar.
    Type2Plus1,
}

impl Default for SidebarLayout {
    fn default() -> Self {
        Self::Type1Plus2
    }
}

/// Build a Type-1 Desider window with a floating left sidebar and a content area.
///
/// Returns `(window, sidebar, content)` where `sidebar` is a vertical `gtk::Box`
/// for navigation items (such as `SidebarRow`) and `content` is the main right-hand area.
///
/// For windows that also support explanation mode, use
/// [`make_sidebar_window_with_explanation`]; this function is the regular
/// Type-1 constructor and keeps the original three-value signature.
pub fn make_sidebar_window(
    app: &gtk::Application,
    title: &str,
) -> (gtk::ApplicationWindow, gtk::Box, gtk::Box) {
    make_sidebar_window_with_layout(app, title, SidebarLayout::Type1Plus2)
}

/// Build a sidebar window using an explicit [`SidebarLayout`].
///
/// This is [`make_sidebar_window`] with control over whether the sidebar or the
/// topbar claims the full dimension first (Type 1+2 or Type 2+1).
pub fn make_sidebar_window_with_layout(
    app: &gtk::Application,
    title: &str,
    layout: SidebarLayout,
) -> (gtk::ApplicationWindow, gtk::Box, gtk::Box) {
    let (window, sidebar, content, _explanation) =
        make_sidebar_window_with_explanation_layout(app, title, layout);
    (window, sidebar, content)
}

/// Build a Type-1 Desider window that supports explanation mode.
///
/// Returns `(window, sidebar, content, explanation)` where `sidebar` and
/// `content` are the usual navigation and page containers.  Configure the
/// [`ExplanationMode`] with its media, title and description, then call
/// [`ExplanationMode::enter`] to let the sidebar widen to half the window and
/// show the explanation layout.  Calling [`ExplanationMode::exit`] (or pressing
/// the built-in exit button) restores the normal Type-1 layout.
pub fn make_sidebar_window_with_explanation(
    app: &gtk::Application,
    title: &str,
) -> (
    gtk::ApplicationWindow,
    gtk::Box,
    gtk::Box,
    ExplanationMode,
) {
    make_sidebar_window_with_explanation_layout(app, title, SidebarLayout::Type1Plus2)
}

/// Build a sidebar window that supports explanation mode with an explicit
/// [`SidebarLayout`] (Type 1+2 or Type 2+1).
///
/// Explanation mode keeps working in both layouts: the sidebar animation and
/// overlay pages operate on the sidebar/content row only, so the topbar stays
/// put whether it shares the row (Type 1+2) or spans the full width above it
/// (Type 2+1).
pub fn make_sidebar_window_with_explanation_layout(
    app: &gtk::Application,
    title: &str,
    layout: SidebarLayout,
) -> (
    gtk::ApplicationWindow,
    gtk::Box,
    gtk::Box,
    ExplanationMode,
) {
    let window = gtk::ApplicationWindow::new(app);
    window.set_title(Some(title));
    window.set_default_size(760, 520);
    window.add_css_class("desider-window");
    bind_dark_mode(&window);
    bind_maximized_shape(&window);
    crate::background_blur::enable_background_blur(&window);

    let spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    spacer.add_css_class("desider-titlebar-spacer");
    spacer.set_size_request(-1, 0);
    window.set_titlebar(Some(&spacer));

    // In Type 1+2 the gap between sidebar and topbar/content matches the
    // outer window inset (6px) so the topbar lines up with the sidebar card.
    let root_spacing = match layout {
        SidebarLayout::Type1Plus2 => 6,
        SidebarLayout::Type2Plus1 => 8,
    };
    let root = gtk::Box::new(gtk::Orientation::Horizontal, root_spacing);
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
    sidebar_card.set_size_request(SIDEBAR_WIDTH, -1);
    sidebar_card.set_hexpand(false);
    sidebar_card.set_vexpand(true);
    sidebar_card.set_overflow(gtk::Overflow::Hidden);

    let navigation_page = gtk::Box::new(gtk::Orientation::Vertical, 6);
    navigation_page.add_css_class("desider-sidebar-navigation");
    navigation_page.set_hexpand(true);
    navigation_page.set_vexpand(true);

    let sidebar_title = gtk::Label::new(Some(title));
    sidebar_title.add_css_class("sidebar-header-title");
    sidebar_title.set_halign(gtk::Align::Center);
    sidebar_title.set_margin_top(6);
    sidebar_title.set_margin_bottom(0);
    sidebar_title.set_ellipsize(gtk::pango::EllipsizeMode::End);
    let sidebar_title_handle = gtk::WindowHandle::new();
    sidebar_title_handle.set_hexpand(true);
    sidebar_title_handle.set_child(Some(&sidebar_title));
    // Type 2+1 puts the full-width topbar above the sidebar, so the title
    // lives in the topbar instead of the sidebar.
    sidebar_title_handle.set_visible(layout == SidebarLayout::Type1Plus2);
    navigation_page.append(&sidebar_title_handle);

    let sidebar_body = gtk::Box::new(gtk::Orientation::Vertical, 2);
    sidebar_body.set_vexpand(true);
    navigation_page.append(&sidebar_body);

    // Expanded-sidebar media area.  The whole card can still drag the window
    // while it is showing the image/video.
    let media_slot = gtk::Box::new(gtk::Orientation::Vertical, 0);
    media_slot.set_hexpand(true);
    media_slot.set_vexpand(true);
    let media_handle = gtk::WindowHandle::new();
    media_handle.add_css_class("desider-explanation-media");
    media_handle.set_hexpand(true);
    media_handle.set_vexpand(true);
    media_handle.set_overflow(gtk::Overflow::Hidden);
    media_handle.set_child(Some(&media_slot));

    let sidebar_stack = gtk::Stack::new();
    sidebar_stack.set_hexpand(true);
    sidebar_stack.set_vexpand(true);
    // Hidden pages must not contribute to the sidebar's natural width: the
    // media page may contain a full-resolution image or video.
    sidebar_stack.set_hhomogeneous(false);
    sidebar_stack.set_vhomogeneous(false);
    sidebar_stack.add_named(&navigation_page, Some("navigation"));
    sidebar_stack.add_named(&media_handle, Some("explanation"));
    sidebar_stack.set_visible_child_name("navigation");
    sidebar_card.append(&sidebar_stack);

    let right_overlay = gtk::Overlay::new();
    right_overlay.set_hexpand(true);
    right_overlay.set_vexpand(true);

    let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
    content.set_hexpand(true);
    content.set_vexpand(true);

    let explanation_panel = gtk::Box::new(gtk::Orientation::Vertical, 14);
    explanation_panel.add_css_class("desider-explanation-panel");
    explanation_panel.set_hexpand(true);
    explanation_panel.set_vexpand(true);
    explanation_panel.set_valign(gtk::Align::Fill);
    // Match the normal Type-1 page margins so the title starts at the same
    // vertical position as the page title in navigation mode.
    explanation_panel.set_margin_top(56);
    explanation_panel.set_margin_bottom(24);
    explanation_panel.set_margin_start(24);
    explanation_panel.set_margin_end(24);

    let explanation_title = gtk::Label::new(None);
    explanation_title.add_css_class("desider-explanation-title");
    explanation_title.set_halign(gtk::Align::Start);
    explanation_title.set_xalign(0.0);
    explanation_title.set_wrap(true);
    explanation_title.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    explanation_title.set_justify(gtk::Justification::Left);
    explanation_title.set_max_width_chars(36);
    explanation_title.set_natural_wrap_mode(gtk::NaturalWrapMode::Word);

    let explanation_description = gtk::Label::new(None);
    explanation_description.add_css_class("desider-explanation-info");
    explanation_description.set_halign(gtk::Align::Start);
    explanation_description.set_xalign(0.0);
    explanation_description.set_wrap(true);
    explanation_description.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    explanation_description.set_justify(gtk::Justification::Left);
    explanation_description.set_max_width_chars(44);
    explanation_description.set_natural_wrap_mode(gtk::NaturalWrapMode::Word);

    let exit_button = gtk::Button::with_label("退出说明模式");
    exit_button.add_css_class("desider-explanation-exit");
    exit_button.set_halign(gtk::Align::End);
    exit_button.set_valign(gtk::Align::End);

    // Pushes the exit button into the bottom-right corner while the title and
    // description stay at the top.
    let spacer = gtk::Box::new(gtk::Orientation::Vertical, 0);
    spacer.set_vexpand(true);

    explanation_panel.append(&explanation_title);
    explanation_panel.append(&explanation_description);
    explanation_panel.append(&spacer);
    explanation_panel.append(&exit_button);

    let right_stack = gtk::Stack::new();
    right_stack.set_hexpand(true);
    right_stack.set_vexpand(true);
    right_stack.set_hhomogeneous(false);
    right_stack.set_vhomogeneous(false);
    right_stack.add_named(&content, Some("content"));
    right_stack.add_named(&explanation_panel, Some("explanation"));
    right_stack.set_visible_child_name("content");
    right_overlay.set_child(Some(&right_stack));

    // Reuse the Type-2 capsule topbar so the sidebar layouts keep the same
    // frosted background, controls and drag behaviour.
    let topbar = make_titlebar(&window, title);
    topbar.handle.set_hexpand(true);
    topbar.handle.set_halign(gtk::Align::Fill);
    topbar.handle.set_valign(gtk::Align::Start);
    // Type 1+2 already has the sidebar title, so the topbar carries no title
    // there; Type 2+1 shows the title in the full-width topbar.
    topbar
        .title
        .set_visible(layout == SidebarLayout::Type2Plus1);
    if layout == SidebarLayout::Type1Plus2 {
        // Align the capsule's top and sides with the sidebar card: the root
        // margin and spacing already provide the 6px insets.
        topbar.bar.set_margin_start(0);
        topbar.bar.set_margin_end(0);
        topbar.bar.set_margin_top(0);
        topbar.bar.set_margin_bottom(0);
    }

    root.append(&sidebar_card);
    root.append(&right_overlay);

    match layout {
        SidebarLayout::Type1Plus2 => {
            // Sidebar takes the full height; the topbar lives inside the right
            // column, so it only occupies the remaining width.
            right_overlay.add_overlay(&topbar.handle);
            window.set_child(Some(&root));
        }
        SidebarLayout::Type2Plus1 => {
            // Topbar takes the full width first; the sidebar/content row fills
            // the remaining height below it.
            root.set_margin_top(0);
            let outer = gtk::Box::new(gtk::Orientation::Vertical, 0);
            outer.set_hexpand(true);
            outer.set_vexpand(true);
            outer.append(&topbar.handle);
            outer.append(&root);
            window.set_child(Some(&outer));
        }
    }

    let explanation = ExplanationMode::new(
        root,
        sidebar_card,
        sidebar_stack,
        right_stack,
        media_slot,
        explanation_title,
        explanation_description,
        exit_button,
    );

    (window, sidebar_body, content, explanation)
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
    bind_maximized_shape(&window);
    crate::background_blur::enable_background_blur(&window);

    let titlebar = make_titlebar(&window, title);
    window.set_titlebar(Some(&titlebar.handle));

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

/// The reusable capsule topbar: the drag handle mounted in the window, its
/// frosted surface (used to adjust the inset) and the centered title label
/// (which sidebar layouts may hide).
struct Titlebar {
    handle: gtk::WindowHandle,
    bar: gtk::Overlay,
    title: gtk::Label,
}

fn make_titlebar(window: &gtk::ApplicationWindow, title: &str) -> Titlebar {
    let bar = gtk::Overlay::new();
    bar.add_css_class("desider-topbar");
    bar.set_hexpand(true);
    // Keep this inset identical to the sidebar window's outer 6px margin so
    // every topbar (Type 2, Type 1+2, Type 2+1) has the same edge spacing.
    bar.set_margin_start(6);
    bar.set_margin_end(6);
    bar.set_margin_top(6);
    bar.set_margin_bottom(6);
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
    Titlebar {
        handle,
        bar,
        title: label,
    }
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
