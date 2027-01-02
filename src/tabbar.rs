//! Tab strip for Desider type‑2 windows.
//!
//! The strip lives on the start (left) side of the floating topbar.  It always
//! shows the add button; tab capsules only become visible once there are at
//! least two tabs.  Tabs shrink their title before the strip starts scrolling.

use gtk4 as gtk;
use gtk4::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// Opaque identifier for a tab, unique within a [`TabBar`].
pub type TabId = u64;

const TAB_MIN_CHARS: i32 = 5;
const TAB_MAX_CHARS: i32 = 14;
/// Fixed horizontal overhead of one tab capsule around its title (paddings,
/// close button, borders), in pixels.
const TAB_CHROME_W: f64 = 42.0;
const ADD_BUTTON_W: f64 = 26.0;
const TAB_SPACING: f64 = 4.0;
const APPROX_CHAR_W: f64 = 8.0;

struct TabEntry {
    id: TabId,
    container: gtk::Box,
    button: gtk::Button,
    label: gtk::Label,
}

type VoidCallback = RefCell<Option<Rc<dyn Fn()>>>;
type IdCallback = RefCell<Option<Rc<dyn Fn(TabId)>>>;

struct Inner {
    root: gtk::ScrolledWindow,
    tabs_scroll: gtk::ScrolledWindow,
    tabs_box: gtk::Box,
    add_button: gtk::Button,
    tabs: RefCell<Vec<TabEntry>>,
    active: Cell<Option<TabId>>,
    next_id: Cell<TabId>,
    fit_tick_running: Cell<bool>,
    on_add: VoidCallback,
    on_switch: IdCallback,
    on_close: IdCallback,
}

impl Inner {
    fn refresh_visibility(&self) {
        // A single tab is the normal type‑2 state: only `+` and the centered
        // window title are shown.  Two or more tabs switch to capsule mode.
        let show = self.tabs.borrow().len() >= 2;
        // Both states start flush with the topbar's left edge: the first
        // capsule in tab mode, and the add button in normal mode.  Without a
        // tab, inset the hover circle so it is concentric with the topbar's
        // rounded left end (3px inset all around a 26px circle in 32px bar).
        self.root.set_margin_start(0);
        self.add_button.set_margin_start(if show { 0 } else { 3 });
        self.tabs_scroll.set_visible(show);
        for entry in self.tabs.borrow().iter() {
            entry.container.set_visible(show);
        }
        let width = self.root.width();
        if width > 0 {
            self.update_scroll_limit(width);
            self.fit_titles(width);
        }
    }

    fn update_scroll_limit(&self, width: i32) {
        // Keep the add button outside the scrollable tab viewport, directly
        // to the left of the window controls.  The tab viewport may use at
        // most the remaining width; when the tabs fit they keep their natural
        // width so `+` still follows the last capsule.
        let limit = (width - ADD_BUTTON_W as i32 - TAB_SPACING as i32).max(0);
        if self.tabs_scroll.max_content_width() != limit {
            self.tabs_scroll.set_max_content_width(limit);
        }
    }

    fn set_active_classes(&self) {
        let active = self.active.get();
        for entry in self.tabs.borrow().iter() {
            if Some(entry.id) == active {
                entry.container.add_css_class("active");
            } else {
                entry.container.remove_css_class("active");
            }
        }
    }

    /// Refit once the root has a real allocation.  A short-lived tick
    /// callback avoids polling forever while still running after the frame
    /// that produced the new width.
    fn ensure_fit(self: &Rc<Self>) {
        if self.fit_tick_running.replace(true) {
            return;
        }
        let weak = Rc::downgrade(self);
        self.root.add_tick_callback(move |_, _| {
            let Some(inner) = weak.upgrade() else {
                return gtk::glib::ControlFlow::Break;
            };
            let width = inner.root.width();
            if width > 0 {
                inner.update_scroll_limit(width);
                inner.fit_titles(width);
                inner.fit_tick_running.set(false);
                gtk::glib::ControlFlow::Break
            } else {
                gtk::glib::ControlFlow::Continue
            }
        });
    }

    fn ensure_visible(self: &Rc<Self>, id: TabId) {
        let Some(container) = self
            .tabs
            .borrow()
            .iter()
            .find(|entry| entry.id == id)
            .map(|entry| entry.container.clone())
        else {
            return;
        };
        let inner = Rc::downgrade(self);
        gtk::glib::idle_add_local_once(move || {
            let Some(inner) = inner.upgrade() else {
                return;
            };
            let Some(bounds) = container.compute_bounds(&inner.tabs_box) else {
                return;
            };
            let adjustment = inner.tabs_scroll.hadjustment();
            let is_last = inner
                .tabs
                .borrow()
                .last()
                .map(|entry| entry.id == id)
                .unwrap_or(false);
            if is_last {
                // Keep the add button after the last tab in view too.
                adjustment.set_value((adjustment.upper() - adjustment.page_size()).max(0.0));
                return;
            }
            let visible_left = adjustment.value();
            let visible_right = visible_left + adjustment.page_size();
            let tab_left = bounds.x() as f64;
            let tab_right = tab_left + bounds.width() as f64;
            if tab_left < visible_left {
                adjustment.set_value(tab_left);
            } else if tab_right > visible_right {
                adjustment.set_value((tab_right - adjustment.page_size()).max(0.0));
            }
        });
    }

    fn fit_titles(&self, width: i32) {
        let tabs = self.tabs.borrow();
        let count = tabs.len();
        if count == 0 || width <= 0 {
            return;
        }
        let available = (width as f64 - ADD_BUTTON_W - TAB_SPACING).max(0.0);
        let gaps = TAB_SPACING * count.saturating_sub(1) as f64;
        let per_tab = ((available - gaps) / count as f64).max(1.0);
        let chars = ((per_tab - TAB_CHROME_W) / APPROX_CHAR_W).floor() as i32;
        let chars = chars.clamp(TAB_MIN_CHARS, TAB_MAX_CHARS);
        for entry in tabs.iter() {
            entry.label.set_max_width_chars(chars);
        }
    }
}

/// A horizontal tab strip with add, switch, close and middle-click-close
/// support.  Attach it to the start side of a type‑2 topbar with
/// [`crate::window::set_topbar_start`].
#[derive(Clone)]
pub struct TabBar {
    inner: Rc<Inner>,
}

impl TabBar {
    pub fn new() -> Self {
        let tabs_box = gtk::Box::new(gtk::Orientation::Horizontal, TAB_SPACING as i32);
        tabs_box.add_css_class("desider-tabbar-items");
        tabs_box.set_valign(gtk::Align::Center);

        let add_image = gtk::Image::from_icon_name("list-add-symbolic");
        add_image.set_pixel_size(14);
        let add_button = gtk::Button::new();
        add_button.add_css_class("desider-tab-add");
        add_button.set_has_frame(false);
        add_button.set_child(Some(&add_image));
        add_button.set_tooltip_text(Some("新建标签"));
        add_button.set_focus_on_click(false);
        add_button.set_valign(gtk::Align::Center);
        add_button.set_size_request(ADD_BUTTON_W as i32, 26);

        // The tabs scroll independently; the add button is a sibling outside
        // the scrollable viewport so crowding can never push it away or make
        // it overlap the window controls.
        let tabs_scroll = gtk::ScrolledWindow::new();
        tabs_scroll.add_css_class("desider-tabbar");
        tabs_scroll.set_policy(gtk::PolicyType::External, gtk::PolicyType::Never);
        tabs_scroll.set_propagate_natural_width(true);
        tabs_scroll.set_propagate_natural_height(true);
        tabs_scroll.set_min_content_width(0);
        tabs_scroll.set_max_content_width(0);
        tabs_scroll.set_hexpand(false);
        tabs_scroll.set_valign(gtk::Align::Center);
        tabs_scroll.set_child(Some(&tabs_box));
        tabs_scroll.set_visible(false);

        let layout = gtk::Box::new(gtk::Orientation::Horizontal, TAB_SPACING as i32);
        layout.set_valign(gtk::Align::Center);
        layout.append(&tabs_scroll);
        layout.append(&add_button);

        let root = gtk::ScrolledWindow::new();
        root.add_css_class("desider-tabbar");
        root.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Never);
        root.set_propagate_natural_width(false);
        root.set_propagate_natural_height(true);
        root.set_min_content_width(0);
        root.set_hexpand(true);
        root.set_valign(gtk::Align::Center);
        root.set_child(Some(&layout));

        let inner = Rc::new(Inner {
            root,
            tabs_scroll,
            tabs_box,
            add_button,
            tabs: RefCell::new(Vec::new()),
            active: Cell::new(None),
            next_id: Cell::new(1),
            fit_tick_running: Cell::new(false),
            on_add: RefCell::new(None),
            on_switch: RefCell::new(None),
            on_close: RefCell::new(None),
        });

        {
            let weak = Rc::downgrade(&inner);
            inner.add_button.connect_clicked(move |_| {
                let Some(inner) = weak.upgrade() else {
                    return;
                };
                let callback = inner.on_add.borrow().clone();
                if let Some(callback) = callback {
                    callback();
                }
            });
        }

        watch_root_width(&inner);

        Self { inner }
    }

    /// The widget to attach to the topbar.
    pub fn widget(&self) -> &gtk::ScrolledWindow {
        &self.inner.root
    }

    pub fn tab_count(&self) -> usize {
        self.inner.tabs.borrow().len()
    }

    pub fn active(&self) -> Option<TabId> {
        self.inner.active.get()
    }

    /// Add a tab capsule and return its id.  It does not become active; call
    /// [`TabBar::set_active`] for that.
    pub fn add_tab(&self, title: &str) -> TabId {
        let id = self.inner.next_id.get();
        self.inner.next_id.set(id + 1);

        let container = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        container.add_css_class("desider-tab");
        container.set_valign(gtk::Align::Center);
        container.set_size_request(
            (TAB_MIN_CHARS as f64 * APPROX_CHAR_W + TAB_CHROME_W) as i32,
            -1,
        );
        container.set_visible(false);

        let label = gtk::Label::new(Some(title));
        label.set_ellipsize(gtk::pango::EllipsizeMode::End);
        label.set_width_chars(TAB_MIN_CHARS);
        label.set_max_width_chars(TAB_MAX_CHARS);
        label.set_xalign(0.0);
        label.set_single_line_mode(true);

        let button = gtk::Button::new();
        button.add_css_class("desider-tab-title");
        button.set_has_frame(false);
        button.set_focus_on_click(false);
        button.set_child(Some(&label));
        button.set_tooltip_text(Some(title));

        let close_image = gtk::Image::from_icon_name("window-close-symbolic");
        close_image.set_pixel_size(10);
        let close = gtk::Button::new();
        close.add_css_class("desider-tab-close");
        close.set_has_frame(false);
        close.set_focus_on_click(false);
        close.set_child(Some(&close_image));
        close.set_tooltip_text(Some("关闭标签"));
        close.set_valign(gtk::Align::Center);
        close.set_size_request(18, 18);

        container.append(&button);
        container.append(&close);

        // Left click switches to the tab.
        {
            let weak = Rc::downgrade(&self.inner);
            button.connect_clicked(move |_| {
                let Some(inner) = weak.upgrade() else {
                    return;
                };
                inner.active.set(Some(id));
                inner.set_active_classes();
                inner.ensure_visible(id);
                let callback = inner.on_switch.borrow().clone();
                if let Some(callback) = callback {
                    callback(id);
                }
            });
        }

        // Close button.
        {
            let weak = Rc::downgrade(&self.inner);
            close.connect_clicked(move |_| {
                let Some(inner) = weak.upgrade() else {
                    return;
                };
                let callback = inner.on_close.borrow().clone();
                if let Some(callback) = callback {
                    callback(id);
                }
            });
        }

        // Middle click closes the tab.
        {
            let weak = Rc::downgrade(&self.inner);
            let middle = gtk::GestureClick::new();
            middle.set_button(2);
            middle.connect_pressed(move |_, _, _, _| {
                let Some(inner) = weak.upgrade() else {
                    return;
                };
                let callback = inner.on_close.borrow().clone();
                if let Some(callback) = callback {
                    callback(id);
                }
            });
            container.add_controller(middle);
        }

        // Tabs live in the scrollable strip; `+` sits right after that
        // viewport in the outer layout, so appending here keeps tabs in order.
        self.inner.tabs_box.append(&container);
        self.inner.tabs.borrow_mut().push(TabEntry {
            id,
            container,
            button,
            label,
        });
        self.inner.refresh_visibility();
        if self.inner.active.get() == Some(id) {
            self.inner.set_active_classes();
            self.inner.ensure_visible(id);
        }
        id
    }

    pub fn set_title(&self, id: TabId, title: &str) {
        let tabs = self.inner.tabs.borrow();
        if let Some(entry) = tabs.iter().find(|entry| entry.id == id) {
            entry.label.set_text(title);
            entry.button.set_tooltip_text(Some(title));
        }
    }

    /// Mark a tab active without firing the switch callback.
    pub fn set_active(&self, id: Option<TabId>) {
        self.inner.active.set(id);
        self.inner.set_active_classes();
        if let Some(id) = id {
            self.inner.ensure_visible(id);
        }
    }

    pub fn remove_tab(&self, id: TabId) {
        let removed = {
            let mut tabs = self.inner.tabs.borrow_mut();
            if let Some(pos) = tabs.iter().position(|entry| entry.id == id) {
                Some(tabs.remove(pos))
            } else {
                None
            }
        };
        if let Some(entry) = removed {
            self.inner.tabs_box.remove(&entry.container);
        }
        if self.inner.active.get() == Some(id) {
            self.inner.active.set(None);
        }
        self.inner.refresh_visibility();
        self.inner.set_active_classes();
    }

    pub fn connect_add<F: Fn() + 'static>(&self, f: F) {
        *self.inner.on_add.borrow_mut() = Some(Rc::new(f));
    }

    pub fn connect_switch<F: Fn(TabId) + 'static>(&self, f: F) {
        *self.inner.on_switch.borrow_mut() = Some(Rc::new(f));
    }

    pub fn connect_close<F: Fn(TabId) + 'static>(&self, f: F) {
        *self.inner.on_close.borrow_mut() = Some(Rc::new(f));
    }
}

impl Default for TabBar {
    fn default() -> Self {
        Self::new()
    }
}

/// Refit the strip when the toplevel surface is resized or first mapped.
///
/// GtkWidget has no width property to notify on, but GdkSurface does; the
/// one-shot tick in `ensure_fit` then runs after GTK has allocated the new
/// width.  Tab-count changes are handled by refresh_visibility().
fn watch_root_width(inner: &Rc<Inner>) {
    {
        let weak = Rc::downgrade(inner);
        inner.root.connect_realize(move |root| {
            let Some(surface) = root.native().and_then(|native| native.surface()) else {
                return;
            };
            let weak = weak.clone();
            surface.connect_notify_local(Some("width"), move |_, _| {
                if let Some(inner) = weak.upgrade() {
                    inner.ensure_fit();
                }
            });
        });
    }
    {
        let weak = Rc::downgrade(inner);
        inner.root.connect_map(move |_| {
            if let Some(inner) = weak.upgrade() {
                inner.ensure_fit();
            }
        });
    }
}
