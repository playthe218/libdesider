//! Full-window wallpaper, blurred once and then painted as a plain texture.
//!
//! Blurring a full-screen wallpaper every frame is expensive — and the
//! entrance reveal repaints the whole window for ~2.5 s, so the live blur used
//! to make the animation stutter on slower GPUs.  Instead the wallpaper is
//! blurred once (at half resolution, which is plenty for a blur) as soon as
//! the window is mapped, and the widget then only draws the cached texture.
//!
//! If the one-shot render fails for any reason the widget keeps the live
//! blur path as a fallback.

use gtk4 as gtk;
use gtk4::glib;
use gtk4::graphene;
use gtk4::prelude::*;
use gtk4::subclass::prelude::*;
use std::cell::{Cell, RefCell};

/// Blur radius in device pixels (before the half-resolution bake).
const BLUR_RADIUS: f64 = 32.0;

/// Extra wallpaper drawn beyond every edge, as a factor of the widget size.
const OVERSCAN: f64 = 1.25;

/// The baked texture is rendered at this fraction of the window size.
const BAKE_SCALE: f64 = 0.5;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct BlurredBackdrop {
        pub texture: RefCell<Option<gtk::gdk::Texture>>,
        /// True until a pre-blurred texture has been installed.
        pub live_blur: Cell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for BlurredBackdrop {
        const NAME: &'static str = "DesiderBlurredBackdrop";
        type Type = super::BlurredBackdrop;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for BlurredBackdrop {}

    impl WidgetImpl for BlurredBackdrop {
        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let widget = self.obj();
            let width = widget.width() as f64;
            let height = widget.height() as f64;
            if width <= 0.0 || height <= 0.0 {
                return;
            }

            let Some(texture) = self.texture.borrow().clone() else {
                return;
            };
            let tex_w = texture.width() as f64;
            let tex_h = texture.height() as f64;
            if tex_w <= 0.0 || tex_h <= 0.0 {
                return;
            }

            if !self.live_blur.get() {
                // Already blurred: one cheap texture draw per frame.
                snapshot.append_texture(
                    &texture,
                    &graphene::Rect::new(0.0, 0.0, width as f32, height as f32),
                );
                return;
            }

            // Cover the widget and overscan, keeping the image centred.
            let scale = (width / tex_w).max(height / tex_h) * OVERSCAN;
            let draw_w = tex_w * scale;
            let draw_h = tex_h * scale;
            let x = (width - draw_w) / 2.0;
            let y = (height - draw_h) / 2.0;

            snapshot.push_clip(&graphene::Rect::new(0.0, 0.0, width as f32, height as f32));
            snapshot.push_blur(BLUR_RADIUS);
            snapshot.append_texture(
                &texture,
                &graphene::Rect::new(x as f32, y as f32, draw_w as f32, draw_h as f32),
            );
            snapshot.pop();
            snapshot.pop();
        }
    }
}

glib::wrapper! {
    /// Wallpaper widget: blurred once, then painted as a cached texture.
    pub struct BlurredBackdrop(ObjectSubclass<imp::BlurredBackdrop>) @extends gtk::Widget;
}

impl BlurredBackdrop {
    pub fn new() -> Self {
        let backdrop: Self = glib::Object::new();
        backdrop.imp().live_blur.set(true);
        backdrop.set_hexpand(true);
        backdrop.set_vexpand(true);
        backdrop
    }

    /// Set the (unblurred) wallpaper texture.
    pub fn set_texture(&self, texture: gtk::gdk::Texture) {
        self.imp().texture.replace(Some(texture));
        // A new wallpaper has not been baked yet: draw it with the live blur
        // (and allow bake_blur to run again) instead of treating the new,
        // unblurred texture as a cached blurred result.
        self.imp().live_blur.set(true);
        self.queue_draw();
    }

    /// Render the wallpaper through the blur once and cache the result.
    ///
    /// Must be called after the window is mapped so its renderer exists.
    /// Returns `false` if the bake could not be done; the widget then keeps
    /// using the live blur.
    pub fn bake_blur(&self, window: &gtk::ApplicationWindow) -> bool {
        if !self.imp().live_blur.get() {
            return true;
        }

        let width = window.width() as f64;
        let height = window.height() as f64;
        if width <= 1.0 || height <= 1.0 {
            return false;
        }

        let Some(source) = self.imp().texture.borrow().clone() else {
            return false;
        };
        let tex_w = source.width() as f64;
        let tex_h = source.height() as f64;
        if tex_w <= 0.0 || tex_h <= 0.0 {
            return false;
        }

        let Some(native) = window.native() else {
            return false;
        };
        let Some(renderer) = native.renderer() else {
            return false;
        };

        let target_w = (width * BAKE_SCALE).max(1.0);
        let target_h = (height * BAKE_SCALE).max(1.0);

        let scale = (target_w / tex_w).max(target_h / tex_h) * OVERSCAN;
        let draw_w = tex_w * scale;
        let draw_h = tex_h * scale;
        let x = (target_w - draw_w) / 2.0;
        let y = (target_h - draw_h) / 2.0;

        let target = graphene::Rect::new(0.0, 0.0, target_w as f32, target_h as f32);
        let snapshot = gtk::Snapshot::new();
        snapshot.push_clip(&target);
        snapshot.push_blur(BLUR_RADIUS * BAKE_SCALE);
        snapshot.append_texture(
            &source,
            &graphene::Rect::new(x as f32, y as f32, draw_w as f32, draw_h as f32),
        );
        snapshot.pop();
        snapshot.pop();

        let Some(node) = snapshot.to_node() else {
            return false;
        };

        let baked = renderer.render_texture(&node, Some(&target));
        self.imp().texture.replace(Some(baked));
        self.imp().live_blur.set(false);
        self.queue_draw();
        true
    }
}

impl Default for BlurredBackdrop {
    fn default() -> Self {
        Self::new()
    }
}
