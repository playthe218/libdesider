//! Frosted-glass blur for the floating topbar.
//!
//! GSK can only blur nodes inside the snapshot subtree it is given, so a
//! widget cannot blur an arbitrary backdrop on its own. This container keeps
//! the window content as its child, draws the sharp content everywhere except
//! under the topbar capsule, and paints a blurred copy clipped to the capsule.

use gtk4 as gtk;
use gtk4::glib;
use gtk4::graphene;
use gtk4::gsk;
use gtk4::prelude::*;
use gtk4::subclass::prelude::*;
use std::cell::RefCell;

// Keep these in sync with `.desider-topbar` and `make_titlebar()` in
// window.rs: the capsule has a 6px margin and a 32px content height plus a
// 1px border on each side (34px total).
const TOPBAR_MARGIN: f32 = 6.0;
const TOPBAR_HEIGHT: f32 = 34.0;
const TOPBAR_RADIUS: f32 = 16.0;
const BLUR_RADIUS: f64 = 16.0;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct TopbarBlur {
        pub child: RefCell<Option<gtk::Widget>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for TopbarBlur {
        const NAME: &'static str = "DesiderTopbarBlur";
        type Type = super::TopbarBlur;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for TopbarBlur {
        fn dispose(&self) {
            if let Some(child) = self.child.borrow_mut().take() {
                child.unparent();
            }
        }
    }

    impl WidgetImpl for TopbarBlur {
        fn measure(
            &self,
            orientation: gtk::Orientation,
            for_size: i32,
        ) -> (i32, i32, i32, i32) {
            if let Some(child) = self.child.borrow().as_ref() {
                child.measure(orientation, for_size)
            } else {
                (0, 0, -1, -1)
            }
        }

        fn size_allocate(&self, width: i32, height: i32, baseline: i32) {
            if let Some(child) = self.child.borrow().as_ref() {
                child.allocate(width, height, baseline, None);
            }
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let obj = self.obj();
            let Some(child) = self.child.borrow().clone() else {
                return;
            };

            let width = obj.width() as f32;
            let height = obj.height() as f32;
            if width <= 0.0 || height <= 0.0 {
                return;
            }

            // Snapshot the content once so the same render node can be
            // composited both sharp (outside the capsule) and blurred (inside).
            let content_snapshot = gtk::Snapshot::new();
            obj.snapshot_child(&child, &content_snapshot);
            let Some(node) = content_snapshot.to_node() else {
                return;
            };

            let capsule_w = width - 2.0 * TOPBAR_MARGIN;
            let bottom = TOPBAR_MARGIN + TOPBAR_HEIGHT;
            // Too small to have a meaningful capsule: just draw the content.
            if capsule_w <= 0.0 || height <= TOPBAR_MARGIN || height <= bottom {
                snapshot.append_node(&node);
                return;
            }

            let capsule = graphene::Rect::new(
                TOPBAR_MARGIN,
                TOPBAR_MARGIN,
                capsule_w,
                TOPBAR_HEIGHT,
            );

            // Sharp content everywhere outside the topbar capsule bounds.
            let regions = [
                graphene::Rect::new(0.0, 0.0, width, TOPBAR_MARGIN),
                graphene::Rect::new(
                    0.0,
                    bottom,
                    width,
                    (height - bottom).max(0.0),
                ),
                graphene::Rect::new(
                    0.0,
                    TOPBAR_MARGIN,
                    TOPBAR_MARGIN,
                    TOPBAR_HEIGHT,
                ),
                graphene::Rect::new(
                    width - TOPBAR_MARGIN,
                    TOPBAR_MARGIN,
                    TOPBAR_MARGIN,
                    TOPBAR_HEIGHT,
                ),
            ];
            for rect in regions {
                if rect.width() <= 0.0 || rect.height() <= 0.0 {
                    continue;
                }
                snapshot.push_clip(&rect);
                snapshot.append_node(&node);
                snapshot.pop();
            }

            // Blurred content clipped to the rounded capsule.
            let radius = TOPBAR_RADIUS
                .min(capsule_w / 2.0)
                .min(TOPBAR_HEIGHT / 2.0)
                .max(0.0);
            let rounded = gsk::RoundedRect::from_rect(capsule, radius);
            snapshot.push_rounded_clip(&rounded);
            snapshot.push_blur(BLUR_RADIUS);
            snapshot.append_node(&node);
            snapshot.pop();
            snapshot.pop();
        }
    }
}

glib::wrapper! {
    pub struct TopbarBlur(ObjectSubclass<imp::TopbarBlur>) @extends gtk::Widget;
}

impl TopbarBlur {
    pub fn new(child: gtk::Widget) -> Self {
        let obj: Self = glib::Object::new();
        child.set_parent(&obj);
        obj.imp().child.replace(Some(child));
        obj.set_hexpand(true);
        obj.set_vexpand(true);
        obj
    }
}
