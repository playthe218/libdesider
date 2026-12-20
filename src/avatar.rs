//! Circular avatar image painted with a rounded GSK clip.

use gtk4 as gtk;
use gtk4::glib;
use gtk4::graphene;
use gtk4::gsk;
use gtk4::prelude::*;
use gtk4::subclass::prelude::*;
use std::cell::RefCell;

/// Upper bound for an avatar image file.  The greeter runs as a less
/// privileged user but a huge avatar must not be able to crash the login
/// screen, so oversized files fall back to the initial letter.
const MAX_AVATAR_BYTES: u64 = 8 * 1024 * 1024;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct AvatarCircle {
        pub texture: RefCell<Option<gtk::gdk::Texture>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for AvatarCircle {
        const NAME: &'static str = "DesiderAvatarCircle";
        type Type = super::AvatarCircle;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for AvatarCircle {}

    impl WidgetImpl for AvatarCircle {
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

            let radius = (width.min(height) / 2.0) as f32;
            let bounds = graphene::Rect::new(0.0, 0.0, width as f32, height as f32);
            snapshot.push_rounded_clip(&gsk::RoundedRect::from_rect(bounds, radius));

            let scale = (width / tex_w).max(height / tex_h);
            let draw_w = tex_w * scale;
            let draw_h = tex_h * scale;
            let x = (width - draw_w) / 2.0;
            let y = (height - draw_h) / 2.0;

            snapshot.append_texture(
                &texture,
                &graphene::Rect::new(x as f32, y as f32, draw_w as f32, draw_h as f32),
            );
            snapshot.pop();
        }
    }

}

glib::wrapper! {
    /// Circular avatar image.
    pub struct AvatarCircle(ObjectSubclass<imp::AvatarCircle>) @extends gtk::Widget;
}

impl AvatarCircle {
    pub fn new(texture: gtk::gdk::Texture) -> Self {
        let circle: Self = glib::Object::new();
        circle.imp().texture.replace(Some(texture));
        circle.set_hexpand(true);
        circle.set_vexpand(true);
        circle
    }
}

/// Load a user's avatar texture from the best available source.
pub fn load_avatar(user: &crate::users::User) -> Option<gtk::gdk::Texture> {
    use std::io::Read;

    let path = crate::users::avatar_path(&user.name, user.icon.as_deref())?;
    // Open once and read from the same descriptor: a metadata check followed
    // by a second path open is a TOCTOU race.
    let file = std::fs::File::open(&path).ok()?;
    let metadata = file.metadata().ok()?;
    if !metadata.is_file() || metadata.len() > MAX_AVATAR_BYTES {
        return None;
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take(MAX_AVATAR_BYTES + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > MAX_AVATAR_BYTES {
        return None;
    }
    gtk::gdk::Texture::from_bytes(&gtk::glib::Bytes::from(&bytes)).ok()
}

/// Fill `container` with a circular avatar image, or the initial letter when
/// the account has no avatar.
pub fn fill_avatar(container: &gtk::Box, user: &crate::users::User) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
    container.remove_css_class("desider-avatar-fallback");

    match load_avatar(user) {
        Some(texture) => container.append(&AvatarCircle::new(texture)),
        None => {
            // No custom avatar: draw the frosted glass circle ourselves (a CSS
            // border-radius background inside the account crossfade can leave
            // a clipped corner).
            container.add_css_class("desider-avatar-fallback");
            // Cairo paints a smooth circle into a drawing node; a GSK rounded
            // clip is tessellated when the page is rendered through a stack
            // transition, which leaves a flat corner.
            let glass = gtk::DrawingArea::new();
            glass.set_hexpand(true);
            glass.set_vexpand(true);
            glass.set_draw_func(|_, cr, width, height| {
                // Inset the circle (and draw its ring here, not via CSS):
                // a circle exactly tangent to the widget bounds gets its
                // antialiased top clipped flat by the drawing surface.
                let w = width as f64;
                let h = height as f64;
                let min = w.min(h);
                let ring = (min * 0.012).clamp(1.0, 2.0);
                let radius = (min / 2.0 - 1.0 - ring / 2.0).max(0.0);
                let (cx, cy) = (w / 2.0, h / 2.0);

                cr.set_source_rgba(20.0 / 255.0, 20.0 / 255.0, 24.0 / 255.0, 0.34);
                cr.arc(cx, cy, radius, 0.0, std::f64::consts::TAU);
                let _ = cr.fill();

                cr.set_source_rgba(6.0 / 255.0, 6.0 / 255.0, 8.0 / 255.0, 0.40);
                cr.set_line_width(ring);
                cr.arc(cx, cy, radius, 0.0, std::f64::consts::TAU);
                let _ = cr.stroke();
            });
            let initial = gtk::Label::new(Some(
                &user
                    .real_name
                    .chars()
                    .next()
                    .unwrap_or('D')
                    .to_uppercase()
                    .to_string(),
            ));
            initial.set_halign(gtk::Align::Center);
            initial.set_valign(gtk::Align::Center);

            let overlay = gtk::Overlay::new();
            overlay.set_hexpand(true);
            overlay.set_vexpand(true);
            overlay.set_child(Some(&glass));
            overlay.add_overlay(&initial);
            container.append(&overlay);
        }
    }
}

/// Build a circular avatar widget with a CSS class controlling its size.
pub fn avatar_widget(
    user: &crate::users::User,
    size: i32,
    css_class: &str,
) -> gtk::Box {
    let box_ = gtk::Box::new(gtk::Orientation::Vertical, 0);
    box_.add_css_class(css_class);
    box_.set_size_request(size, size);
    box_.set_halign(gtk::Align::Center);
    box_.set_valign(gtk::Align::Center);
    fill_avatar(&box_, user);
    box_
}
