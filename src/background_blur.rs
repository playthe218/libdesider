//! Client side of `ext-background-effect-v1`.
//!
//! GTK 4.23+ implements CSS `backdrop-filter` on Wayland itself through
//! `ext-background-effect-v1`, creating the single background-effect resource
//! allowed per surface. On older GTK releases this module asks the compositor
//! to blur what is behind translucent Desider surfaces using the same
//! protocol as a fallback.
//!
//! The fallback's protocol objects are created on a private Wayland event
//! queue so they never interfere with GDK's own queue. The feature is
//! best-effort: on X11, older compositors, newer GTK, or when the global is
//! missing, this module does nothing.

use std::{
    cell::{Cell, RefCell},
    ffi::{c_char, c_int, c_uint, c_void, CStr},
    ptr,
    rc::Rc,
};

use gtk::prelude::*;
use gtk4 as gtk;

#[repr(C)]
struct WlInterface {
    name: *const c_char,
    version: c_int,
    method_count: c_int,
    methods: *const WlMessage,
    event_count: c_int,
    events: *const WlMessage,
}

#[repr(C)]
struct WlMessage {
    name: *const c_char,
    signature: *const c_char,
    types: *const *const WlInterface,
}

#[repr(C)]
struct WlProxy {
    _private: [u8; 0],
}

#[repr(C)]
struct WlEventQueue {
    _private: [u8; 0],
}

#[link(name = "wayland-client")]
extern "C" {
    fn wl_display_create_queue(display: *mut WlProxy) -> *mut WlEventQueue;
    fn wl_display_roundtrip_queue(display: *mut WlProxy, queue: *mut WlEventQueue) -> c_int;
    fn wl_display_flush(display: *mut WlProxy) -> c_int;
    fn wl_event_queue_destroy(queue: *mut WlEventQueue);
    fn wl_proxy_marshal_flags(
        proxy: *mut WlProxy,
        opcode: u32,
        interface: *const WlInterface,
        version: u32,
        flags: u32,
        ...
    ) -> *mut WlProxy;
    fn wl_proxy_add_listener(
        proxy: *mut WlProxy,
        implementation: *const c_void,
        data: *mut c_void,
    ) -> c_int;
    fn wl_proxy_set_queue(proxy: *mut WlProxy, queue: *mut WlEventQueue);
    fn wl_proxy_get_version(proxy: *mut WlProxy) -> u32;

    static wl_surface_interface: WlInterface;
    static wl_region_interface: WlInterface;
    static wl_registry_interface: WlInterface;
    static wl_compositor_interface: WlInterface;
}

#[link(name = "gtk-4")]
extern "C" {
    fn gdk_wayland_display_get_wl_display(display: *mut c_void) -> *mut WlProxy;
    fn gdk_wayland_surface_get_wl_surface(surface: *mut c_void) -> *mut WlProxy;
}

#[repr(C)]
struct WlRegistryListener {
    global: extern "C" fn(*mut c_void, *mut WlProxy, c_uint, *const c_char, c_uint),
    global_remove: extern "C" fn(*mut c_void, *mut WlProxy, c_uint),
}

#[repr(C)]
struct WlBackgroundEffectManagerListener {
    capabilities: extern "C" fn(*mut c_void, *mut WlProxy, c_uint),
}

static REGISTRY_LISTENER: WlRegistryListener = WlRegistryListener {
    global: registry_global,
    global_remove: registry_global_remove,
};

static MANAGER_LISTENER: WlBackgroundEffectManagerListener = WlBackgroundEffectManagerListener {
    capabilities: manager_capabilities,
};

struct ClientState {
    queue: *mut WlEventQueue,
    manager: *mut WlProxy,
    compositor: *mut WlProxy,
    blur_supported: bool,
    manager_interface: &'static WlInterface,
    effect_interface: &'static WlInterface,
}

struct Connection {
    display: *mut WlProxy,
    state: *mut ClientState,
}

thread_local! {
    static CONNECTION: RefCell<Option<Connection>> = const { RefCell::new(None) };
    static INITIALIZED: Cell<bool> = const { Cell::new(false) };
}

fn leak_types(types: Vec<*const WlInterface>) -> *const *const WlInterface {
    Box::leak(types.into_boxed_slice()).as_ptr()
}

fn leak_messages(messages: Vec<WlMessage>) -> &'static [WlMessage] {
    Box::leak(messages.into_boxed_slice())
}

fn build_interfaces() -> (&'static WlInterface, &'static WlInterface) {
    let surface_methods = leak_messages(vec![
        WlMessage {
            name: c"destroy".as_ptr(),
            signature: c"".as_ptr(),
            types: ptr::null(),
        },
        WlMessage {
            name: c"set_blur_region".as_ptr(),
            signature: c"?o".as_ptr(),
            types: leak_types(vec![unsafe { &wl_region_interface as *const _ }]),
        },
    ]);
    let effect_interface: &'static WlInterface = Box::leak(Box::new(WlInterface {
        name: c"ext_background_effect_surface_v1".as_ptr(),
        version: 1,
        method_count: surface_methods.len() as c_int,
        methods: surface_methods.as_ptr(),
        event_count: 0,
        events: ptr::null(),
    }));

    let manager_methods = leak_messages(vec![
        WlMessage {
            name: c"destroy".as_ptr(),
            signature: c"".as_ptr(),
            types: ptr::null(),
        },
        WlMessage {
            name: c"get_background_effect".as_ptr(),
            signature: c"no".as_ptr(),
            types: leak_types(vec![
                effect_interface as *const _,
                unsafe { &wl_surface_interface as *const _ },
            ]),
        },
    ]);
    let manager_events = leak_messages(vec![WlMessage {
        name: c"capabilities".as_ptr(),
        signature: c"u".as_ptr(),
        types: ptr::null(),
    }]);
    let manager_interface: &'static WlInterface = Box::leak(Box::new(WlInterface {
        name: c"ext_background_effect_manager_v1".as_ptr(),
        version: 1,
        method_count: manager_methods.len() as c_int,
        methods: manager_methods.as_ptr(),
        event_count: manager_events.len() as c_int,
        events: manager_events.as_ptr(),
    }));

    (manager_interface, effect_interface)
}

extern "C" fn registry_global(
    data: *mut c_void,
    registry: *mut WlProxy,
    name: c_uint,
    interface: *const c_char,
    version: c_uint,
) {
    if data.is_null() || registry.is_null() || interface.is_null() {
        return;
    }
    unsafe {
        let state = &mut *(data as *mut ClientState);
        let interface_name = CStr::from_ptr(interface).to_bytes();
        if interface_name == b"ext_background_effect_manager_v1" {
            if !state.manager.is_null() {
                return;
            }
            let version = version.min(1);
            let manager = wl_proxy_marshal_flags(
                registry,
                0, // wl_registry.bind
                state.manager_interface as *const _,
                version,
                0,
                name,
                interface,
                version,
                ptr::null_mut::<c_void>(),
            );
            if !manager.is_null() {
                wl_proxy_set_queue(manager, state.queue);
                wl_proxy_add_listener(
                    manager,
                    &MANAGER_LISTENER as *const _ as *const c_void,
                    data,
                );
                state.manager = manager;
            }
        } else if interface_name == b"wl_compositor" {
            if !state.compositor.is_null() {
                return;
            }
            let version = version.min(4);
            let compositor = wl_proxy_marshal_flags(
                registry,
                0, // wl_registry.bind
                &wl_compositor_interface as *const _,
                version,
                0,
                name,
                interface,
                version,
                ptr::null_mut::<c_void>(),
            );
            if !compositor.is_null() {
                wl_proxy_set_queue(compositor, state.queue);
                state.compositor = compositor;
            }
        }
    }
}

extern "C" fn registry_global_remove(
    _data: *mut c_void,
    _registry: *mut WlProxy,
    _name: c_uint,
) {
}

extern "C" fn manager_capabilities(
    data: *mut c_void,
    _manager: *mut WlProxy,
    flags: c_uint,
) {
    if data.is_null() {
        return;
    }
    unsafe {
        let state = &mut *(data as *mut ClientState);
        state.blur_supported = flags & 1 != 0;
    }
}

fn try_init_connection() -> Option<Connection> {
    let gdk_display = gtk::gdk::Display::default()?;
    if !gdk_display.backend().is_wayland() {
        return None;
    }
    let display_ptr = gtk::glib::object::ObjectType::as_ptr(&gdk_display) as *mut c_void;
    let wl_display = unsafe { gdk_wayland_display_get_wl_display(display_ptr) };
    if wl_display.is_null() {
        return None;
    }

    let queue = unsafe { wl_display_create_queue(wl_display) };
    if queue.is_null() {
        return None;
    }
    let registry = unsafe {
        wl_proxy_marshal_flags(
            wl_display,
            1, // wl_display.get_registry
            &wl_registry_interface as *const _,
            wl_proxy_get_version(wl_display),
            0,
            ptr::null_mut::<c_void>(),
        )
    };
    if registry.is_null() {
        unsafe { wl_event_queue_destroy(queue) };
        return None;
    }
    unsafe { wl_proxy_set_queue(registry, queue) };

    let (manager_interface, effect_interface) = build_interfaces();
    let state = Box::new(ClientState {
        queue,
        manager: ptr::null_mut(),
        compositor: ptr::null_mut(),
        blur_supported: false,
        manager_interface,
        effect_interface,
    });
    let state_ptr = Box::into_raw(state);

    unsafe {
        wl_proxy_add_listener(
            registry,
            &REGISTRY_LISTENER as *const _ as *const c_void,
            state_ptr as *mut c_void,
        );
    }

    // First roundtrip collects globals and binds the manager/compositor;
    // the second waits for the manager's initial capabilities event.
    let first = unsafe { wl_display_roundtrip_queue(wl_display, queue) };
    let second = unsafe { wl_display_roundtrip_queue(wl_display, queue) };
    if first < 0 || second < 0 {
        return None;
    }

    unsafe {
        let state = &*state_ptr;
        if state.manager.is_null() || state.compositor.is_null() || !state.blur_supported {
            return None;
        }
    }
    Some(Connection {
        display: wl_display,
        state: state_ptr,
    })
}

fn ensure_connection() {
    let already_tried = INITIALIZED.with(|initialized| {
        if initialized.get() {
            true
        } else {
            initialized.set(true);
            false
        }
    });
    if already_tried {
        return;
    }
    CONNECTION.with(|cell| {
        let mut slot = cell.borrow_mut();
        *slot = try_init_connection();
    });
}

/// One `ext_background_effect_surface_v1` resource per `wl_surface`.
///
/// The protocol allows only a single background-effect object per surface;
/// subsequent updates must reuse it and call `set_blur_region` again.
struct EffectEntry {
    wl_surface: *mut WlProxy,
    effect: *mut WlProxy,
}

struct BlurContext {
    radius: i32,
    effect: RefCell<Option<EffectEntry>>,
}

fn request_for_wl_surface(
    surface: *mut WlProxy,
    rects: &[(i32, i32, i32, i32)],
    cache: &RefCell<Option<EffectEntry>>,
) {
    if surface.is_null() || rects.is_empty() {
        return;
    }
    CONNECTION.with(|cell| {
        let slot = cell.borrow();
        let Some(connection) = slot.as_ref() else {
            return;
        };
        unsafe {
            let state = &*connection.state;
            if state.manager.is_null() || state.compositor.is_null() {
                return;
            }
            let mut cached = cache.borrow_mut();
            let effect = match cached.as_ref() {
                Some(entry) if entry.wl_surface == surface => entry.effect,
                _ => {
                    let effect = wl_proxy_marshal_flags(
                        state.manager,
                        1, // ext_background_effect_manager_v1.get_background_effect
                        state.effect_interface as *const _,
                        1,
                        0,
                        ptr::null_mut::<c_void>(),
                        surface,
                    );
                    if effect.is_null() {
                        *cached = None;
                        return;
                    }
                    *cached = Some(EffectEntry {
                        wl_surface: surface,
                        effect,
                    });
                    effect
                }
            };
            let compositor_version = wl_proxy_get_version(state.compositor);
            let region = wl_proxy_marshal_flags(
                state.compositor,
                1, // wl_compositor.create_region
                &wl_region_interface as *const _,
                compositor_version,
                0,
                ptr::null_mut::<c_void>(),
            );
            if region.is_null() {
                return;
            }
            for &(x, y, w, h) in rects {
                if w <= 0 || h <= 0 {
                    continue;
                }
                wl_proxy_marshal_flags(
                    region,
                    1, // wl_region.add
                    ptr::null(),
                    compositor_version,
                    0,
                    x,
                    y,
                    w,
                    h,
                );
            }
            wl_proxy_marshal_flags(
                effect,
                1, // ext_background_effect_surface_v1.set_blur_region
                ptr::null(),
                1,
                0,
                region,
            );
            wl_proxy_marshal_flags(
                region,
                0, // wl_region.destroy
                ptr::null(),
                compositor_version,
                1, // WL_MARSHAL_FLAG_DESTROY
            );
            let _ = wl_display_flush(connection.display);
        }
    });
}

/// Approximate a rounded rectangle with disjoint wl_region rectangles.
///
/// The protocol region only supports axis-aligned rectangles, so the four
/// rounded corners are built from narrow horizontal bands and the middle is a
/// single rectangle.
fn rounded_rect_rects(
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    radius: i32,
) -> Vec<(i32, i32, i32, i32)> {
    if w <= 0 || h <= 0 {
        return Vec::new();
    }
    let r = radius.max(0).min(w / 2).min(h / 2);
    if r == 0 {
        return vec![(x, y, w, h)];
    }

    let mut rects = Vec::new();
    let center_h = h - 2 * r;
    if center_h > 0 {
        rects.push((x, y + r, w, center_h));
    }

    const BAND: i32 = 2;
    let mut offset = 0;
    while offset < r {
        let next = (offset + BAND).min(r);
        let mid = (offset + next) as f64 * 0.5;
        let dy = r as f64 - mid;
        let half_width = (r as f64 * r as f64 - dy * dy).max(0.0).sqrt();
        let inset = (r as f64 - half_width).ceil() as i32;
        let band_w = w - 2 * inset;
        let band_h = next - offset;
        if band_w > 0 && band_h > 0 {
            rects.push((x + inset, y + offset, band_w, band_h));
            rects.push((x + inset, y + h - next, band_w, band_h));
        }
        offset = next;
    }
    rects
}

fn window_card_rects(
    window: &gtk::ApplicationWindow,
    radius: i32,
) -> Vec<(i32, i32, i32, i32)> {
    if !window.is_realized() {
        return Vec::new();
    }
    let w = window.width();
    let h = window.height();
    if w <= 0 || h <= 0 {
        return Vec::new();
    }
    let (tx, ty) = window.surface_transform();
    rounded_rect_rects(tx.round() as i32, ty.round() as i32, w, h, radius)
}

fn request_window_blur(window: &gtk::ApplicationWindow, ctx: &BlurContext) {
    let Some(surface) = window.surface() else {
        return;
    };
    let rects = window_card_rects(window, ctx.radius);
    if rects.is_empty() {
        return;
    }
    let surface_ptr = gtk::glib::object::ObjectType::as_ptr(&surface) as *mut c_void;
    let wl_surface = unsafe { gdk_wayland_surface_get_wl_surface(surface_ptr) };
    if wl_surface.is_null() {
        return;
    }
    request_for_wl_surface(wl_surface, &rects, &ctx.effect);
}

fn attach_surface_signals(window: &gtk::ApplicationWindow, ctx: &Rc<BlurContext>) {
    let Some(surface) = window.surface() else {
        return;
    };
    // Keep the blur region in sync when the card is resized.
    let pending = Rc::new(Cell::new(false));
    for prop in ["width", "height"] {
        let weak = window.downgrade();
        let pending = pending.clone();
        let ctx = ctx.clone();
        surface.connect_notify_local(Some(prop), move |_, _| {
            if pending.replace(true) {
                return;
            }
            let weak = weak.clone();
            let pending = pending.clone();
            let ctx = ctx.clone();
            gtk::glib::idle_add_local_once(move || {
                pending.set(false);
                if let Some(window) = weak.upgrade() {
                    request_window_blur(&window, &ctx);
                }
            });
        });
    }
}

fn attach_blur(window: &gtk::ApplicationWindow, ctx: &Rc<BlurContext>) {
    if window.surface().is_none() {
        return;
    }
    request_window_blur(window, ctx);
    attach_surface_signals(window, ctx);
}

fn gtk_has_native_backdrop_blur() -> bool {
    let major = gtk::major_version();
    let minor = gtk::minor_version();
    major > 4 || (major == 4 && minor >= 23)
}

fn enable_background_blur_with_radius(window: &gtk::ApplicationWindow, radius: i32) {
    if gtk_has_native_backdrop_blur() {
        // GTK already owns the surface's background-effect object and derives
        // its blur region from the CSS `backdrop-filter` rule.
        return;
    }
    ensure_connection();
    let enabled = CONNECTION.with(|cell| cell.borrow().is_some());
    if !enabled {
        return;
    }
    let ctx = Rc::new(BlurContext {
        radius,
        effect: RefCell::new(None),
    });

    let pending = Rc::new(Cell::new(false));
    for prop in ["default-width", "default-height"] {
        let weak = window.downgrade();
        let pending = pending.clone();
        let ctx = ctx.clone();
        window.connect_notify_local(Some(prop), move |_, _| {
            if pending.replace(true) {
                return;
            }
            let weak = weak.clone();
            let pending = pending.clone();
            let ctx = ctx.clone();
            gtk::glib::idle_add_local_once(move || {
                pending.set(false);
                if let Some(window) = weak.upgrade() {
                    request_window_blur(&window, &ctx);
                }
            });
        });
    }

    // Realize can happen before the first allocation; retry on map.
    let map_ctx = ctx.clone();
    window.connect_map(move |window| {
        request_window_blur(window, &map_ctx);
    });
    let unrealize_ctx = ctx.clone();
    window.connect_unrealize(move |_| {
        // The GdkSurface (and therefore its wl_surface) is going away; forget
        // the cached protocol object so a re-realized surface gets a new one.
        *unrealize_ctx.effect.borrow_mut() = None;
    });

    if window.is_realized() {
        attach_blur(window, &ctx);
    } else {
        window.connect_realize(move |window| {
            attach_blur(window, &ctx);
        });
    }
}

/// Ask `desider-compositor` to blur the backdrop behind `window`.
///
/// The blur region is clipped to the visible rounded card (excluding the
/// transparent drop-shadow margin of the window surface), so the window keeps
/// its transparent outline while the card itself gets a frosted backdrop.
///
/// Safe to call before the window is presented. Calls are ignored on
/// non-Wayland displays and on compositors without `ext-background-effect-v1`.
pub fn enable_background_blur(window: &gtk::ApplicationWindow) {
    enable_background_blur_with_radius(window, 20);
}

/// Like [`enable_background_blur`], but for a rectangular surface without
/// rounded corners (for example the shell taskbar).
pub fn enable_background_blur_rect(window: &gtk::ApplicationWindow) {
    enable_background_blur_with_radius(window, 0);
}
