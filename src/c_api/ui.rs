//! GTK/UI part of the C ABI.  The C caller owns GTK objects it creates or
//! receives with transfer-full semantics; borrowed widgets stay valid while
//! their owning window or handle is alive.

use std::ffi::c_char;
use std::os::raw::{c_int, c_void};
use std::ptr;

use gtk::glib::translate::{Borrowed, FromGlibPtrBorrow, IntoGlibPtr, ToGlibPtr};
use gtk::prelude::*;
use gtk4 as gtk;

use super::{arg_str, ensure_gtk_initialized, guard, set_last_error, user_from_c};

pub type DesiderVoidCallback = Option<extern "C" fn(*mut c_void)>;
pub type DesiderBoolCallback = Option<extern "C" fn(c_int, *mut c_void)>;
pub type DesiderIdCallback = Option<extern "C" fn(u64, *mut c_void)>;
pub type DesiderDoubleCallback = Option<extern "C" fn(f64, *mut c_void)>;
pub type DesiderStringCallback = Option<extern "C" fn(*const c_char, *mut c_void)>;

fn guard_ui<T>(fallback: T, f: impl FnOnce() -> T) -> T {
    if !ensure_gtk_initialized() {
        return fallback;
    }
    guard(fallback, f)
}

fn take_string(ptr: *const c_char, what: &str) -> Result<String, String> {
    unsafe { arg_str(ptr, what).map(str::to_owned) }
}

fn widget_ptr<W: IsA<gtk::Widget>>(widget: &W) -> *mut gtk::ffi::GtkWidget {
    widget.upcast_ref::<gtk::Widget>().to_glib_none().0
}

unsafe fn application_from_raw(
    ptr: *mut gtk::ffi::GtkApplication,
) -> Result<Borrowed<gtk::Application>, String> {
    if ptr.is_null() {
        Err("GtkApplication is NULL".into())
    } else {
        Ok(gtk::Application::from_glib_borrow(ptr))
    }
}

unsafe fn window_from_raw(
    ptr: *mut gtk::ffi::GtkApplicationWindow,
) -> Option<Borrowed<gtk::ApplicationWindow>> {
    if ptr.is_null() {
        None
    } else {
        Some(gtk::ApplicationWindow::from_glib_borrow(ptr))
    }
}

unsafe fn widget_from_raw(ptr: *mut gtk::ffi::GtkWidget) -> Option<Borrowed<gtk::Widget>> {
    if ptr.is_null() {
        None
    } else {
        Some(gtk::Widget::from_glib_borrow(ptr))
    }
}

/// Borrow a C-owned GdkTexture for the duration of one call.  Clone the
/// wrapper instead of using `from_glib_none`, which would sink a floating
/// reference owned by the C caller.
unsafe fn texture_from_raw(ptr: *mut gtk::gdk::ffi::GdkTexture) -> gtk::gdk::Texture {
    let borrowed = gtk::gdk::Texture::from_glib_borrow(ptr);
    (*borrowed).clone()
}

#[no_mangle]
pub extern "C" fn desider_make_window(
    app: *mut gtk::ffi::GtkApplication,
    title: *const c_char,
    content_out: *mut *mut gtk::ffi::GtkWidget,
) -> *mut gtk::ffi::GtkApplicationWindow {
    guard_ui(ptr::null_mut(), || {
        if !content_out.is_null() {
            unsafe { *content_out = ptr::null_mut() };
        }
        let title = match take_string(title, "title") {
            Ok(title) => title,
            Err(message) => {
                set_last_error(&message);
                return ptr::null_mut();
            }
        };
        let app = match unsafe { application_from_raw(app) } {
            Ok(app) => app,
            Err(message) => {
                set_last_error(&message);
                return ptr::null_mut();
            }
        };
        let (window, content) = crate::window::make_window(&app, &title);
        let content_widget = content.clone().upcast::<gtk::Widget>();
        let content_ptr = content_widget.to_glib_none().0;
        if !content_out.is_null() {
            unsafe { *content_out = content_ptr };
        }
        unsafe { window.into_glib_ptr() }
    })
}

#[no_mangle]
pub extern "C" fn desider_make_sidebar_window(
    app: *mut gtk::ffi::GtkApplication,
    title: *const c_char,
    sidebar_out: *mut *mut gtk::ffi::GtkWidget,
    content_out: *mut *mut gtk::ffi::GtkWidget,
) -> *mut gtk::ffi::GtkApplicationWindow {
    guard_ui(ptr::null_mut(), || {
        if !sidebar_out.is_null() {
            unsafe { *sidebar_out = ptr::null_mut() };
        }
        if !content_out.is_null() {
            unsafe { *content_out = ptr::null_mut() };
        }
        let title = match take_string(title, "title") {
            Ok(title) => title,
            Err(message) => {
                set_last_error(&message);
                return ptr::null_mut();
            }
        };
        let app = match unsafe { application_from_raw(app) } {
            Ok(app) => app,
            Err(message) => {
                set_last_error(&message);
                return ptr::null_mut();
            }
        };
        let (window, sidebar, content) = crate::window::make_sidebar_window(&app, &title);
        let sidebar_widget = sidebar.clone().upcast::<gtk::Widget>();
        let content_widget = content.clone().upcast::<gtk::Widget>();
        if !sidebar_out.is_null() {
            unsafe { *sidebar_out = sidebar_widget.to_glib_none().0 };
        }
        if !content_out.is_null() {
            unsafe { *content_out = content_widget.to_glib_none().0 };
        }
        unsafe { window.into_glib_ptr() }
    })
}

#[no_mangle]
pub extern "C" fn desider_extend_content_under_topbar(window: *mut gtk::ffi::GtkApplicationWindow) {
    guard_ui((), || {
        if let Some(window) = unsafe { window_from_raw(window) } {
            crate::window::extend_content_under_topbar(&window);
        }
    });
}

#[no_mangle]
pub extern "C" fn desider_set_minimize_enabled(
    window: *mut gtk::ffi::GtkApplicationWindow,
    enabled: c_int,
) {
    guard_ui((), || {
        if let Some(window) = unsafe { window_from_raw(window) } {
            crate::window::set_minimize_enabled(&window, enabled != 0);
        }
    });
}

#[no_mangle]
pub extern "C" fn desider_set_maximize_enabled(
    window: *mut gtk::ffi::GtkApplicationWindow,
    enabled: c_int,
) {
    guard_ui((), || {
        if let Some(window) = unsafe { window_from_raw(window) } {
            crate::window::set_maximize_enabled(&window, enabled != 0);
        }
    });
}

#[no_mangle]
pub extern "C" fn desider_set_topbar_start(
    window: *mut gtk::ffi::GtkApplicationWindow,
    widget: *mut gtk::ffi::GtkWidget,
) {
    guard_ui((), || {
        let Some(window) = (unsafe { window_from_raw(window) }) else {
            return;
        };
        let Some(widget) = (unsafe { widget_from_raw(widget) }) else {
            return;
        };
        crate::window::set_topbar_start(&window, &*widget);
    });
}

#[no_mangle]
pub extern "C" fn desider_set_topbar_title_visible(
    window: *mut gtk::ffi::GtkApplicationWindow,
    visible: c_int,
) {
    guard_ui((), || {
        if let Some(window) = unsafe { window_from_raw(window) } {
            crate::window::set_topbar_title_visible(&window, visible != 0);
        }
    });
}

pub struct DesiderTabBar {
    inner: crate::tabbar::TabBar,
}

#[no_mangle]
pub extern "C" fn desider_tabbar_new() -> *mut DesiderTabBar {
    guard_ui(ptr::null_mut(), || {
        Box::into_raw(Box::new(DesiderTabBar {
            inner: crate::tabbar::TabBar::new(),
        }))
    })
}

#[no_mangle]
pub extern "C" fn desider_tabbar_free(tabbar: *mut DesiderTabBar) {
    guard_ui((), || {
        if !tabbar.is_null() {
            unsafe { drop(Box::from_raw(tabbar)) };
        }
    });
}

#[no_mangle]
pub extern "C" fn desider_tabbar_widget(tabbar: *mut DesiderTabBar) -> *mut gtk::ffi::GtkWidget {
    guard_ui(ptr::null_mut(), || {
        if tabbar.is_null() {
            return ptr::null_mut();
        }
        let tabbar = unsafe { &*tabbar };
        widget_ptr(tabbar.inner.widget())
    })
}

#[no_mangle]
pub extern "C" fn desider_tabbar_tab_count(tabbar: *mut DesiderTabBar) -> usize {
    guard_ui(0, || {
        if tabbar.is_null() {
            return 0;
        }
        unsafe { (*tabbar).inner.tab_count() }
    })
}

#[no_mangle]
pub extern "C" fn desider_tabbar_active(tabbar: *mut DesiderTabBar) -> u64 {
    guard_ui(0, || {
        if tabbar.is_null() {
            return 0;
        }
        unsafe { (*tabbar).inner.active().unwrap_or(0) }
    })
}

#[no_mangle]
pub extern "C" fn desider_tabbar_add_tab(tabbar: *mut DesiderTabBar, title: *const c_char) -> u64 {
    guard_ui(0, || {
        if tabbar.is_null() {
            set_last_error("tabbar is NULL");
            return 0;
        }
        let title = match take_string(title, "tab title") {
            Ok(title) => title,
            Err(message) => {
                set_last_error(&message);
                return 0;
            }
        };
        unsafe { (*tabbar).inner.add_tab(&title) }
    })
}

#[no_mangle]
pub extern "C" fn desider_tabbar_set_title(
    tabbar: *mut DesiderTabBar,
    id: u64,
    title: *const c_char,
) {
    guard_ui((), || {
        if tabbar.is_null() {
            return;
        }
        let title = match take_string(title, "tab title") {
            Ok(title) => title,
            Err(message) => {
                set_last_error(&message);
                return;
            }
        };
        unsafe { (*tabbar).inner.set_title(id, &title) };
    });
}

#[no_mangle]
pub extern "C" fn desider_tabbar_set_active(tabbar: *mut DesiderTabBar, id: u64, has_id: c_int) {
    guard_ui((), || {
        if tabbar.is_null() {
            return;
        }
        unsafe {
            (*tabbar)
                .inner
                .set_active(if has_id != 0 { Some(id) } else { None })
        };
    });
}

#[no_mangle]
pub extern "C" fn desider_tabbar_remove_tab(tabbar: *mut DesiderTabBar, id: u64) {
    guard_ui((), || {
        if !tabbar.is_null() {
            unsafe { (*tabbar).inner.remove_tab(id) };
        }
    });
}

#[no_mangle]
pub extern "C" fn desider_tabbar_connect_add(
    tabbar: *mut DesiderTabBar,
    callback: DesiderVoidCallback,
    user_data: *mut c_void,
) {
    guard_ui((), || {
        if tabbar.is_null() {
            return;
        }
        unsafe {
            (*tabbar).inner.connect_add(move || {
                if let Some(callback) = callback {
                    callback(user_data);
                }
            });
        }
    });
}

#[no_mangle]
pub extern "C" fn desider_tabbar_connect_switch(
    tabbar: *mut DesiderTabBar,
    callback: DesiderIdCallback,
    user_data: *mut c_void,
) {
    guard_ui((), || {
        if tabbar.is_null() {
            return;
        }
        unsafe {
            (*tabbar).inner.connect_switch(move |id| {
                if let Some(callback) = callback {
                    callback(id, user_data);
                }
            });
        }
    });
}

#[no_mangle]
pub extern "C" fn desider_tabbar_connect_close(
    tabbar: *mut DesiderTabBar,
    callback: DesiderIdCallback,
    user_data: *mut c_void,
) {
    guard_ui((), || {
        if tabbar.is_null() {
            return;
        }
        unsafe {
            (*tabbar).inner.connect_close(move |id| {
                if let Some(callback) = callback {
                    callback(id, user_data);
                }
            });
        }
    });
}

pub struct DesiderSidebarRow {
    inner: crate::widgets::SidebarRow,
}

#[no_mangle]
pub extern "C" fn desider_sidebar_row_new(
    icon_name: *const c_char,
    title: *const c_char,
) -> *mut DesiderSidebarRow {
    guard_ui(ptr::null_mut(), || {
        let icon_name = match take_string(icon_name, "icon name") {
            Ok(value) => value,
            Err(message) => {
                set_last_error(&message);
                return ptr::null_mut();
            }
        };
        let title = match take_string(title, "title") {
            Ok(value) => value,
            Err(message) => {
                set_last_error(&message);
                return ptr::null_mut();
            }
        };
        Box::into_raw(Box::new(DesiderSidebarRow {
            inner: crate::widgets::SidebarRow::new(&icon_name, &title),
        }))
    })
}

#[no_mangle]
pub extern "C" fn desider_sidebar_row_free(row: *mut DesiderSidebarRow) {
    guard_ui((), || {
        if !row.is_null() {
            unsafe { drop(Box::from_raw(row)) };
        }
    });
}

#[no_mangle]
pub extern "C" fn desider_sidebar_row_widget(
    row: *mut DesiderSidebarRow,
) -> *mut gtk::ffi::GtkWidget {
    guard_ui(ptr::null_mut(), || {
        if row.is_null() {
            return ptr::null_mut();
        }
        widget_ptr(unsafe { (*row).inner.widget() })
    })
}

#[no_mangle]
pub extern "C" fn desider_sidebar_row_set_selected(row: *mut DesiderSidebarRow, selected: c_int) {
    guard_ui((), || {
        if !row.is_null() {
            unsafe { (*row).inner.set_selected(selected != 0) };
        }
    });
}

#[no_mangle]
pub extern "C" fn desider_sidebar_row_is_selected(row: *mut DesiderSidebarRow) -> c_int {
    guard_ui(0, || {
        if row.is_null() {
            return 0;
        }
        unsafe { (*row).inner.is_selected() as c_int }
    })
}

#[no_mangle]
pub extern "C" fn desider_sidebar_row_connect_clicked(
    row: *mut DesiderSidebarRow,
    callback: DesiderVoidCallback,
    user_data: *mut c_void,
) {
    guard_ui((), || {
        if row.is_null() {
            return;
        }
        unsafe {
            (*row).inner.connect_clicked(move || {
                if let Some(callback) = callback {
                    callback(user_data);
                }
            });
        }
    });
}

pub struct DesiderSwitch {
    inner: crate::widgets::DesiderSwitch,
}

#[no_mangle]
pub extern "C" fn desider_switch_new() -> *mut DesiderSwitch {
    guard_ui(ptr::null_mut(), || {
        Box::into_raw(Box::new(DesiderSwitch {
            inner: crate::widgets::DesiderSwitch::new(),
        }))
    })
}

#[no_mangle]
pub extern "C" fn desider_switch_free(switch: *mut DesiderSwitch) {
    guard_ui((), || {
        if !switch.is_null() {
            unsafe { drop(Box::from_raw(switch)) };
        }
    });
}

#[no_mangle]
pub extern "C" fn desider_switch_widget(switch: *mut DesiderSwitch) -> *mut gtk::ffi::GtkWidget {
    guard_ui(ptr::null_mut(), || {
        if switch.is_null() {
            return ptr::null_mut();
        }
        widget_ptr(&unsafe { &*switch }.inner.widget)
    })
}

#[no_mangle]
pub extern "C" fn desider_switch_set_active(switch: *mut DesiderSwitch, active: c_int) {
    guard_ui((), || {
        if !switch.is_null() {
            unsafe { (*switch).inner.set_active(active != 0) };
        }
    });
}

#[no_mangle]
pub extern "C" fn desider_switch_is_active(switch: *mut DesiderSwitch) -> c_int {
    guard_ui(0, || {
        if switch.is_null() {
            return 0;
        }
        unsafe { (*switch).inner.is_active() as c_int }
    })
}

#[no_mangle]
pub extern "C" fn desider_switch_connect_toggled(
    switch: *mut DesiderSwitch,
    callback: DesiderBoolCallback,
    user_data: *mut c_void,
) {
    guard_ui((), || {
        if switch.is_null() {
            return;
        }
        unsafe {
            (*switch).inner.connect_toggled(move |active| {
                if let Some(callback) = callback {
                    callback(active as c_int, user_data);
                }
            });
        }
    });
}

pub struct DesiderCheckbox {
    inner: crate::widgets::DesiderCheckbox,
}

#[no_mangle]
pub extern "C" fn desider_checkbox_new() -> *mut DesiderCheckbox {
    guard_ui(ptr::null_mut(), || {
        Box::into_raw(Box::new(DesiderCheckbox {
            inner: crate::widgets::DesiderCheckbox::new(),
        }))
    })
}

#[no_mangle]
pub extern "C" fn desider_checkbox_free(checkbox: *mut DesiderCheckbox) {
    guard_ui((), || {
        if !checkbox.is_null() {
            unsafe { drop(Box::from_raw(checkbox)) };
        }
    });
}

#[no_mangle]
pub extern "C" fn desider_checkbox_widget(
    checkbox: *mut DesiderCheckbox,
) -> *mut gtk::ffi::GtkWidget {
    guard_ui(ptr::null_mut(), || {
        if checkbox.is_null() {
            return ptr::null_mut();
        }
        widget_ptr(&unsafe { &*checkbox }.inner.widget)
    })
}

#[no_mangle]
pub extern "C" fn desider_checkbox_set_active(checkbox: *mut DesiderCheckbox, active: c_int) {
    guard_ui((), || {
        if !checkbox.is_null() {
            unsafe { (*checkbox).inner.set_active(active != 0) };
        }
    });
}

#[no_mangle]
pub extern "C" fn desider_checkbox_is_active(checkbox: *mut DesiderCheckbox) -> c_int {
    guard_ui(0, || {
        if checkbox.is_null() {
            return 0;
        }
        unsafe { (*checkbox).inner.is_active() as c_int }
    })
}

#[no_mangle]
pub extern "C" fn desider_checkbox_connect_toggled(
    checkbox: *mut DesiderCheckbox,
    callback: DesiderBoolCallback,
    user_data: *mut c_void,
) {
    guard_ui((), || {
        if checkbox.is_null() {
            return;
        }
        unsafe {
            (*checkbox).inner.connect_toggled(move |active| {
                if let Some(callback) = callback {
                    callback(active as c_int, user_data);
                }
            });
        }
    });
}

pub struct DesiderSlider {
    inner: crate::widgets::DesiderSlider,
}

#[no_mangle]
pub extern "C" fn desider_slider_new() -> *mut DesiderSlider {
    guard_ui(ptr::null_mut(), || {
        Box::into_raw(Box::new(DesiderSlider {
            inner: crate::widgets::DesiderSlider::new(),
        }))
    })
}

#[no_mangle]
pub extern "C" fn desider_slider_free(slider: *mut DesiderSlider) {
    guard_ui((), || {
        if !slider.is_null() {
            unsafe { drop(Box::from_raw(slider)) };
        }
    });
}

#[no_mangle]
pub extern "C" fn desider_slider_widget(slider: *mut DesiderSlider) -> *mut gtk::ffi::GtkWidget {
    guard_ui(ptr::null_mut(), || {
        if slider.is_null() {
            return ptr::null_mut();
        }
        widget_ptr(&unsafe { &*slider }.inner.widget)
    })
}

#[no_mangle]
pub extern "C" fn desider_slider_set_range(slider: *mut DesiderSlider, min: f64, max: f64) {
    guard_ui((), || {
        if !slider.is_null() {
            unsafe { (*slider).inner.set_range(min, max) };
        }
    });
}

#[no_mangle]
pub extern "C" fn desider_slider_set_value(slider: *mut DesiderSlider, value: f64) {
    guard_ui((), || {
        if !slider.is_null() {
            unsafe { (*slider).inner.set_value(value) };
        }
    });
}

#[no_mangle]
pub extern "C" fn desider_slider_value(slider: *mut DesiderSlider) -> f64 {
    guard_ui(0.0, || {
        if slider.is_null() {
            return 0.0;
        }
        unsafe { (*slider).inner.value() }
    })
}

#[no_mangle]
pub extern "C" fn desider_slider_connect_value_changed(
    slider: *mut DesiderSlider,
    callback: DesiderDoubleCallback,
    user_data: *mut c_void,
) {
    guard_ui((), || {
        if slider.is_null() {
            return;
        }
        unsafe {
            (*slider).inner.connect_value_changed(move |value| {
                if let Some(callback) = callback {
                    callback(value, user_data);
                }
            });
        }
    });
}

pub struct DesiderEntry {
    inner: crate::widgets::DesiderEntry,
}

#[no_mangle]
pub extern "C" fn desider_entry_new(placeholder: *const c_char) -> *mut DesiderEntry {
    guard_ui(ptr::null_mut(), || {
        let placeholder = if placeholder.is_null() {
            String::new()
        } else {
            match take_string(placeholder, "entry placeholder") {
                Ok(value) => value,
                Err(message) => {
                    set_last_error(&message);
                    return ptr::null_mut();
                }
            }
        };
        Box::into_raw(Box::new(DesiderEntry {
            inner: crate::widgets::DesiderEntry::new(&placeholder),
        }))
    })
}

#[no_mangle]
pub extern "C" fn desider_entry_free(entry: *mut DesiderEntry) {
    guard_ui((), || {
        if !entry.is_null() {
            unsafe { drop(Box::from_raw(entry)) };
        }
    });
}

#[no_mangle]
pub extern "C" fn desider_entry_widget(entry: *mut DesiderEntry) -> *mut gtk::ffi::GtkWidget {
    guard_ui(ptr::null_mut(), || {
        if entry.is_null() {
            return ptr::null_mut();
        }
        widget_ptr(&unsafe { &*entry }.inner.widget)
    })
}

#[no_mangle]
pub extern "C" fn desider_entry_set_text(entry: *mut DesiderEntry, text: *const c_char) {
    guard_ui((), || {
        if entry.is_null() {
            return;
        }
        match take_string(text, "entry text") {
            Ok(value) => unsafe { (*entry).inner.set_text(&value) },
            Err(message) => set_last_error(&message),
        }
    });
}

#[no_mangle]
pub extern "C" fn desider_entry_set_placeholder(
    entry: *mut DesiderEntry,
    text: *const c_char,
) {
    guard_ui((), || {
        if entry.is_null() {
            return;
        }
        match take_string(text, "entry placeholder") {
            Ok(value) => unsafe { (*entry).inner.set_placeholder(&value) },
            Err(message) => set_last_error(&message),
        }
    });
}

#[no_mangle]
pub extern "C" fn desider_entry_connect_changed(
    entry: *mut DesiderEntry,
    callback: DesiderStringCallback,
    user_data: *mut c_void,
) {
    guard_ui((), || {
        if entry.is_null() {
            return;
        }
        unsafe {
            (*entry).inner.connect_changed(move |text| {
                if let Some(callback) = callback {
                    let text = text.replace('\0', " ");
                    if let Ok(text) = std::ffi::CString::new(text) {
                        callback(text.as_ptr(), user_data);
                    }
                }
            });
        }
    });
}

pub struct DesiderSpinner {
    inner: crate::widgets::LoadingSpinner,
}

#[no_mangle]
pub extern "C" fn desider_spinner_new(text: *const c_char) -> *mut DesiderSpinner {
    guard_ui(ptr::null_mut(), || {
        let text = match take_string(text, "spinner text") {
            Ok(value) => value,
            Err(message) => {
                set_last_error(&message);
                return ptr::null_mut();
            }
        };
        Box::into_raw(Box::new(DesiderSpinner {
            inner: crate::widgets::LoadingSpinner::new(&text),
        }))
    })
}

#[no_mangle]
pub extern "C" fn desider_spinner_free(spinner: *mut DesiderSpinner) {
    guard_ui((), || {
        if !spinner.is_null() {
            unsafe { drop(Box::from_raw(spinner)) };
        }
    });
}

#[no_mangle]
pub extern "C" fn desider_spinner_widget(spinner: *mut DesiderSpinner) -> *mut gtk::ffi::GtkWidget {
    guard_ui(ptr::null_mut(), || {
        if spinner.is_null() {
            return ptr::null_mut();
        }
        widget_ptr(&unsafe { &*spinner }.inner.widget)
    })
}

pub struct DesiderConfirmDialog {
    inner: crate::dialog::ConfirmDialog,
}

#[no_mangle]
pub extern "C" fn desider_confirm_dialog_new() -> *mut DesiderConfirmDialog {
    guard_ui(ptr::null_mut(), || {
        Box::into_raw(Box::new(DesiderConfirmDialog {
            inner: crate::dialog::ConfirmDialog::new(),
        }))
    })
}

#[no_mangle]
pub extern "C" fn desider_confirm_dialog_free(dialog: *mut DesiderConfirmDialog) {
    guard_ui((), || {
        if !dialog.is_null() {
            unsafe { drop(Box::from_raw(dialog)) };
        }
    });
}

#[no_mangle]
pub extern "C" fn desider_confirm_dialog_widget(
    dialog: *mut DesiderConfirmDialog,
) -> *mut gtk::ffi::GtkWidget {
    guard_ui(ptr::null_mut(), || {
        if dialog.is_null() {
            return ptr::null_mut();
        }
        widget_ptr(unsafe { (*dialog).inner.widget() })
    })
}

#[no_mangle]
pub extern "C" fn desider_confirm_dialog_set_text(
    dialog: *mut DesiderConfirmDialog,
    text: *const c_char,
) {
    guard_ui((), || {
        if dialog.is_null() {
            return;
        }
        let text = match take_string(text, "dialog text") {
            Ok(value) => value,
            Err(message) => {
                set_last_error(&message);
                return;
            }
        };
        unsafe { (*dialog).inner.set_text(&text) };
    });
}

#[no_mangle]
pub extern "C" fn desider_confirm_dialog_set_content(
    dialog: *mut DesiderConfirmDialog,
    widget: *mut gtk::ffi::GtkWidget,
) {
    guard_ui((), || {
        if dialog.is_null() {
            return;
        }
        if let Some(widget) = unsafe { widget_from_raw(widget) } {
            unsafe { (*dialog).inner.set_content(&*widget) };
        }
    });
}

#[no_mangle]
pub extern "C" fn desider_confirm_dialog_set_cancel_label(
    dialog: *mut DesiderConfirmDialog,
    label: *const c_char,
) {
    guard_ui((), || {
        if dialog.is_null() {
            return;
        }
        let label = match take_string(label, "cancel label") {
            Ok(value) => value,
            Err(message) => {
                set_last_error(&message);
                return;
            }
        };
        unsafe { (*dialog).inner.set_cancel_label(&label) };
    });
}

#[no_mangle]
pub extern "C" fn desider_confirm_dialog_set_confirm_label(
    dialog: *mut DesiderConfirmDialog,
    label: *const c_char,
) {
    guard_ui((), || {
        if dialog.is_null() {
            return;
        }
        let label = match take_string(label, "confirm label") {
            Ok(value) => value,
            Err(message) => {
                set_last_error(&message);
                return;
            }
        };
        unsafe { (*dialog).inner.set_confirm_label(&label) };
    });
}

#[no_mangle]
pub extern "C" fn desider_confirm_dialog_set_confirm_danger(
    dialog: *mut DesiderConfirmDialog,
    danger: c_int,
) {
    guard_ui((), || {
        if !dialog.is_null() {
            unsafe { (*dialog).inner.set_confirm_danger(danger != 0) };
        }
    });
}

#[no_mangle]
pub extern "C" fn desider_confirm_dialog_set_cancel_visible(
    dialog: *mut DesiderConfirmDialog,
    visible: c_int,
) {
    guard_ui((), || {
        if !dialog.is_null() {
            unsafe { (*dialog).inner.set_cancel_visible(visible != 0) };
        }
    });
}

#[no_mangle]
pub extern "C" fn desider_confirm_dialog_set_confirm_visible(
    dialog: *mut DesiderConfirmDialog,
    visible: c_int,
) {
    guard_ui((), || {
        if !dialog.is_null() {
            unsafe { (*dialog).inner.set_confirm_visible(visible != 0) };
        }
    });
}

#[no_mangle]
pub extern "C" fn desider_confirm_dialog_show(
    dialog: *mut DesiderConfirmDialog,
    text: *const c_char,
) {
    guard_ui((), || {
        if dialog.is_null() {
            return;
        }
        let text = match take_string(text, "dialog text") {
            Ok(value) => value,
            Err(message) => {
                set_last_error(&message);
                return;
            }
        };
        unsafe { (*dialog).inner.show(&text) };
    });
}

#[no_mangle]
pub extern "C" fn desider_confirm_dialog_hide(dialog: *mut DesiderConfirmDialog) {
    guard_ui((), || {
        if !dialog.is_null() {
            unsafe { (*dialog).inner.hide() };
        }
    });
}

#[no_mangle]
pub extern "C" fn desider_confirm_dialog_cancel(dialog: *mut DesiderConfirmDialog) {
    guard_ui((), || {
        if !dialog.is_null() {
            unsafe { (*dialog).inner.cancel() };
        }
    });
}

#[no_mangle]
pub extern "C" fn desider_confirm_dialog_is_open(dialog: *mut DesiderConfirmDialog) -> c_int {
    guard_ui(0, || {
        if dialog.is_null() {
            return 0;
        }
        unsafe { (*dialog).inner.is_open() as c_int }
    })
}

#[no_mangle]
pub extern "C" fn desider_confirm_dialog_connect_confirmed(
    dialog: *mut DesiderConfirmDialog,
    callback: DesiderVoidCallback,
    user_data: *mut c_void,
) {
    guard_ui((), || {
        if dialog.is_null() {
            return;
        }
        unsafe {
            (*dialog).inner.connect_confirmed(move || {
                if let Some(callback) = callback {
                    callback(user_data);
                }
            });
        }
    });
}

#[no_mangle]
pub extern "C" fn desider_confirm_dialog_connect_cancelled(
    dialog: *mut DesiderConfirmDialog,
    callback: DesiderVoidCallback,
    user_data: *mut c_void,
) {
    guard_ui((), || {
        if dialog.is_null() {
            return;
        }
        unsafe {
            (*dialog).inner.connect_cancelled(move || {
                if let Some(callback) = callback {
                    callback(user_data);
                }
            });
        }
    });
}

#[no_mangle]
pub extern "C" fn desider_dialog_show_modal(revealer: *mut gtk::ffi::GtkRevealer) {
    guard_ui((), || {
        if revealer.is_null() {
            return;
        }
        let revealer = unsafe { gtk::Revealer::from_glib_borrow(revealer) };
        crate::dialog::show_modal(&revealer);
    });
}

#[no_mangle]
pub extern "C" fn desider_dialog_hide_modal(revealer: *mut gtk::ffi::GtkRevealer) {
    guard_ui((), || {
        if revealer.is_null() {
            return;
        }
        let revealer = unsafe { gtk::Revealer::from_glib_borrow(revealer) };
        crate::dialog::hide_modal(&revealer);
    });
}

#[no_mangle]
pub extern "C" fn desider_dialog_conceal_when_hidden(revealer: *mut gtk::ffi::GtkRevealer) {
    guard_ui((), || {
        if revealer.is_null() {
            return;
        }
        let revealer = unsafe { gtk::Revealer::from_glib_borrow(revealer) };
        crate::dialog::conceal_when_hidden(&revealer);
    });
}

#[no_mangle]
pub extern "C" fn desider_avatar_circle_new(
    texture: *mut gtk::gdk::ffi::GdkTexture,
) -> *mut gtk::ffi::GtkWidget {
    guard_ui(ptr::null_mut(), || {
        if texture.is_null() {
            set_last_error("texture is NULL");
            return ptr::null_mut();
        }
        let texture = unsafe { texture_from_raw(texture) };
        let circle = crate::avatar::AvatarCircle::new(texture);
        let widget: gtk::Widget = circle.upcast();
        unsafe { widget.into_glib_ptr() }
    })
}

#[no_mangle]
pub extern "C" fn desider_avatar_load(
    user: *const super::DesiderUser,
) -> *mut gtk::gdk::ffi::GdkTexture {
    guard_ui(ptr::null_mut(), || {
        let user = match unsafe { user_from_c(user) } {
            Ok(user) => user,
            Err(message) => {
                set_last_error(&message);
                return ptr::null_mut();
            }
        };
        match crate::avatar::load_avatar(&user) {
            Some(texture) => unsafe { texture.into_glib_ptr() },
            None => ptr::null_mut(),
        }
    })
}

#[no_mangle]
pub extern "C" fn desider_avatar_widget(
    user: *const super::DesiderUser,
    size: i32,
    css_class: *const c_char,
) -> *mut gtk::ffi::GtkWidget {
    guard_ui(ptr::null_mut(), || {
        let user = match unsafe { user_from_c(user) } {
            Ok(user) => user,
            Err(message) => {
                set_last_error(&message);
                return ptr::null_mut();
            }
        };
        let css_class = match take_string(css_class, "css class") {
            Ok(value) => value,
            Err(message) => {
                set_last_error(&message);
                return ptr::null_mut();
            }
        };
        let widget = crate::avatar::avatar_widget(&user, size, &css_class);
        let widget: gtk::Widget = widget.upcast();
        unsafe { widget.into_glib_ptr() }
    })
}

#[no_mangle]
pub extern "C" fn desider_avatar_fill(
    container: *mut gtk::ffi::GtkBox,
    user: *const super::DesiderUser,
) {
    guard_ui((), || {
        if container.is_null() {
            return;
        }
        let user = match unsafe { user_from_c(user) } {
            Ok(user) => user,
            Err(message) => {
                set_last_error(&message);
                return;
            }
        };
        let container = unsafe { gtk::Box::from_glib_borrow(container) };
        crate::avatar::fill_avatar(&*container, &user);
    });
}

pub struct DesiderBlurredBackdrop {
    inner: crate::backdrop::BlurredBackdrop,
}

#[no_mangle]
pub extern "C" fn desider_blurred_backdrop_new() -> *mut DesiderBlurredBackdrop {
    guard_ui(ptr::null_mut(), || {
        Box::into_raw(Box::new(DesiderBlurredBackdrop {
            inner: crate::backdrop::BlurredBackdrop::new(),
        }))
    })
}

#[no_mangle]
pub extern "C" fn desider_blurred_backdrop_free(backdrop: *mut DesiderBlurredBackdrop) {
    guard_ui((), || {
        if !backdrop.is_null() {
            unsafe { drop(Box::from_raw(backdrop)) };
        }
    });
}

#[no_mangle]
pub extern "C" fn desider_blurred_backdrop_widget(
    backdrop: *mut DesiderBlurredBackdrop,
) -> *mut gtk::ffi::GtkWidget {
    guard_ui(ptr::null_mut(), || {
        if backdrop.is_null() {
            return ptr::null_mut();
        }
        widget_ptr(&unsafe { &*backdrop }.inner)
    })
}

#[no_mangle]
pub extern "C" fn desider_blurred_backdrop_set_texture(
    backdrop: *mut DesiderBlurredBackdrop,
    texture: *mut gtk::gdk::ffi::GdkTexture,
) {
    guard_ui((), || {
        if backdrop.is_null() || texture.is_null() {
            return;
        }
        let texture = unsafe { texture_from_raw(texture) };
        unsafe { (*backdrop).inner.set_texture(texture) };
    });
}

#[no_mangle]
pub extern "C" fn desider_blurred_backdrop_bake_blur(
    backdrop: *mut DesiderBlurredBackdrop,
    window: *mut gtk::ffi::GtkApplicationWindow,
) -> c_int {
    guard_ui(0, || {
        let Some(window) = (unsafe { window_from_raw(window) }) else {
            return 0;
        };
        if backdrop.is_null() {
            return 0;
        }
        unsafe { (*backdrop).inner.bake_blur(&window) as c_int }
    })
}
