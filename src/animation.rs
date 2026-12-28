//! Optional animated transitions.
//!
//! Animations live in the separate `libdesider-animation` library, which is
//! loaded at runtime when installed.  Applications never link against it, so
//! they keep working when it is absent: calls here fall back to an instant
//! page switch or layout change.

use std::ffi::{c_char, c_int, c_void, CString};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

use gtk4 as gtk;
use gtk::glib::translate::ToGlibPtr;
use gtk::prelude::*;

type SlideUpFadeFn = unsafe extern "C" fn(*mut gtk::ffi::GtkStack, *const c_char) -> c_int;
type FadeThroughFn = unsafe extern "C" fn(*mut gtk::ffi::GtkStack, *const c_char) -> c_int;
type SidebarWidthFn =
    unsafe extern "C" fn(*mut gtk::ffi::GtkBox, *mut gtk::ffi::GtkBox, c_int, c_int, c_int, c_int) -> c_int;

static SLIDE_UP_FADE: OnceLock<Option<SlideUpFadeFn>> = OnceLock::new();
static FADE_THROUGH: OnceLock<Option<FadeThroughFn>> = OnceLock::new();
static SIDEBAR_WIDTH: OnceLock<Option<SidebarWidthFn>> = OnceLock::new();
/// Global switch: when false, all animations behave as if the library were
/// missing (instant page switches and layout changes).
static ENABLED: AtomicBool = AtomicBool::new(true);

/// Enable or disable all optional animations at runtime.
///
/// Disabling makes every animation call fall back to the instant transition,
/// even when `libdesider-animation` is installed.  Intended for command-line
/// flags such as `--disable-animation`.
pub fn set_enabled(enabled: bool) {
    ENABLED.store(enabled, Ordering::Relaxed);
}

/// Whether optional animations are currently enabled.
pub fn is_enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

/// Resolve `symbol` from `libdesider_animation.so`.
///
/// Look next to the running executable first so an uninstalled development
/// build in `target/` wins over an older system copy, then fall back to the
/// normal dynamic-linker search path (`/usr/lib`, `LD_LIBRARY_PATH`, ...).  A
/// library that lacks the symbol (for example an older installed version) is
/// skipped and the remaining candidates are tried.
fn lookup_symbol<T: Copy>(symbol: &[u8]) -> Option<T> {
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let local = dir.join("libdesider_animation.so");
            if let Ok(path) = CString::new(local.to_string_lossy().as_bytes()) {
                candidates.push(path);
            }
        }
    }
    if let Ok(system) = CString::new("libdesider_animation.so") {
        candidates.push(system);
    }

    for path in candidates {
        let handle = unsafe { libc::dlopen(path.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
        if handle.is_null() {
            continue;
        }
        let ptr = unsafe { libc::dlsym(handle, symbol.as_ptr().cast::<c_char>()) };
        if ptr.is_null() {
            // An older or unrelated library without this entry point; keep
            // looking rather than giving up on the remaining candidates.
            unsafe { libc::dlclose(handle) };
            continue;
        }
        // The handle is intentionally kept open for the lifetime of the
        // process: animations retain GTK tick callbacks after this returns.
        return Some(unsafe { std::mem::transmute_copy::<*mut c_void, T>(&ptr) });
    }
    None
}

fn slide_up_fade_fn() -> Option<SlideUpFadeFn> {
    if !is_enabled() {
        return None;
    }
    *SLIDE_UP_FADE.get_or_init(|| lookup_symbol(b"desider_animation_slide_up_fade\0"))
}

fn fade_through_fn() -> Option<FadeThroughFn> {
    if !is_enabled() {
        return None;
    }
    *FADE_THROUGH.get_or_init(|| lookup_symbol(b"desider_animation_fade_through\0"))
}

fn sidebar_width_fn() -> Option<SidebarWidthFn> {
    if !is_enabled() {
        return None;
    }
    *SIDEBAR_WIDTH.get_or_init(|| lookup_symbol(b"desider_animation_sidebar_width\0"))
}

/// Fade the current `GtkStack` page out, switch to `page_name`, then fade the
/// new page in while it rises from below.
///
/// When `libdesider-animation` is not installed, the page switches immediately
/// with no fade or movement.
pub fn slide_up_fade(stack: &gtk::Stack, page_name: &str) {
    let Some(slide_up_fade) = slide_up_fade_fn() else {
        stack.set_visible_child_name(page_name);
        return;
    };
    let Ok(name) = CString::new(page_name) else {
        stack.set_visible_child_name(page_name);
        return;
    };
    let started = unsafe { slide_up_fade(stack.to_glib_none().0, name.as_ptr()) };
    if started == 0 {
        stack.set_visible_child_name(page_name);
    }
}

/// Fade the current `GtkStack` page out, switch to `page_name`, then fade the
/// new page in (without sliding it).
///
/// When `libdesider-animation` is not installed, or an older copy of the
/// library does not export this transition, the page switches immediately.
pub fn fade_through(stack: &gtk::Stack, page_name: &str) {
    let Some(fade_through) = fade_through_fn() else {
        stack.set_opacity(1.0);
        stack.set_visible_child_name(page_name);
        return;
    };
    let Ok(name) = CString::new(page_name) else {
        stack.set_opacity(1.0);
        stack.set_visible_child_name(page_name);
        return;
    };
    let started = unsafe { fade_through(stack.to_glib_none().0, name.as_ptr()) };
    if started == 0 {
        stack.set_opacity(1.0);
        stack.set_visible_child_name(page_name);
    }
}

/// Apply the final layout for a sidebar width transition without animating.
fn finish_sidebar_width(root: &gtk::Box, sidebar: &gtk::Box, to: i32, finish_homogeneous: bool) {
    if finish_homogeneous {
        sidebar.set_size_request(-1, -1);
        root.set_homogeneous(true);
    } else {
        root.set_homogeneous(false);
        sidebar.set_size_request(to, -1);
    }
}

/// Animate a sidebar's width with a nonlinear ease over `duration_ms`.
///
/// `finish_homogeneous` makes the sidebar's parent split space evenly once the
/// animation completes (used when expanding to half the window); otherwise the
/// sidebar settles at the fixed width `to` (used when collapsing back).
///
/// When `libdesider-animation` is not installed, or an older copy of the
/// library does not export this animation, the final layout is applied
/// immediately.
pub fn animate_sidebar_width(
    root: &gtk::Box,
    sidebar: &gtk::Box,
    from: i32,
    to: i32,
    duration_ms: u32,
    finish_homogeneous: bool,
) {
    let Some(animate) = sidebar_width_fn() else {
        finish_sidebar_width(root, sidebar, to, finish_homogeneous);
        return;
    };
    let started = unsafe {
        animate(
            root.to_glib_none().0,
            sidebar.to_glib_none().0,
            from,
            to,
            duration_ms as c_int,
            finish_homogeneous as c_int,
        )
    };
    if started == 0 {
        finish_sidebar_width(root, sidebar, to, finish_homogeneous);
    }
}

/// Whether the optional `libdesider-animation` library is loaded and provides
/// the animated transitions.
pub fn available() -> bool {
    is_enabled() && slide_up_fade_fn().is_some()
}
