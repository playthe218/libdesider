//! In-window confirmation dialog.
//!
//! A dimmed scrim with a centred frosted card and two buttons, drawn inside
//! the application's own overlay instead of a separate window.  This suits
//! kiosk shells (the greeter) and full-screen apps that cannot rely on a
//! window manager to place or focus a dialog.
//!
//! Styles are part of the Desider base stylesheet, so applications should call
//! [`crate::theme::init`] like they normally do.
//!
//! ```ignore
//! let dialog = desider::dialog::ConfirmDialog::new();
//! dialog.set_confirm_label("继续");
//! dialog.set_confirm_danger(true);
//! overlay.add_overlay(dialog.widget());
//! dialog.connect_confirmed(move || { /* ... */ });
//! dialog.show("已有用户登录，即使这样也要继续吗？");
//! ```

use gtk4 as gtk;
use gtk4::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

/// Fade duration of the scrim and card.
const FADE_MS: u32 = 170;

type Callback = Rc<dyn Fn()>;
type CallbackSlot = Rc<RefCell<Option<Callback>>>;

fn fire(slot: &CallbackSlot) {
    let callback = slot.borrow().clone();
    if let Some(callback) = callback {
        callback();
    }
}

/// Show a modal overlay.
pub fn show_modal(revealer: &gtk::Revealer) {
    revealer.set_visible(true);
    revealer.set_reveal_child(true);
}

/// Start fading a modal overlay out.
pub fn hide_modal(revealer: &gtk::Revealer) {
    revealer.set_reveal_child(false);
}

/// Hide an overlay revealer once its fade-out has finished.
///
/// A mapped `GtkRevealer` keeps its (here: full-window) allocation even when
/// the child is concealed, and would swallow every pointer event aimed at the
/// controls underneath.
pub fn conceal_when_hidden(revealer: &gtk::Revealer) {
    let revealer = revealer.clone();
    revealer.connect_child_revealed_notify(move |revealer| {
        if !revealer.is_child_revealed() {
            revealer.set_visible(false);
        }
    });
}

#[derive(Clone)]
pub struct ConfirmDialog {
    inner: Rc<Inner>,
}

struct Inner {
    revealer: gtk::Revealer,
    scrim: gtk::Box,
    card: gtk::Box,
    text: gtk::Label,
    cancel: gtk::Button,
    confirm: gtk::Button,
    actions: gtk::Box,
    on_confirm: CallbackSlot,
    on_cancel: CallbackSlot,
}

impl ConfirmDialog {
    /// A dialog with `取消` / `确定` buttons.  It starts hidden.
    pub fn new() -> Self {
        let text = gtk::Label::new(None);
        text.add_css_class("desider-dialog-text");
        text.set_wrap(true);
        text.set_wrap_mode(gtk::pango::WrapMode::WordChar);
        text.set_justify(gtk::Justification::Left);
        text.set_halign(gtk::Align::Start);
        text.set_max_width_chars(42);

        let cancel = gtk::Button::with_label("取消");
        cancel.add_css_class("desider-dialog-button");
        cancel.set_focus_on_click(false);

        let confirm = gtk::Button::with_label("确定");
        confirm.add_css_class("desider-dialog-button");
        confirm.set_focus_on_click(false);

        let actions = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        actions.add_css_class("desider-dialog-actions");
        actions.set_halign(gtk::Align::End);
        actions.append(&cancel);
        actions.append(&confirm);

        let card = gtk::Box::new(gtk::Orientation::Vertical, 0);
        card.add_css_class("desider-dialog-card");
        card.set_halign(gtk::Align::Center);
        card.set_valign(gtk::Align::Center);
        card.append(&text);
        card.append(&actions);

        let scrim = gtk::Box::new(gtk::Orientation::Vertical, 0);
        scrim.add_css_class("desider-dialog-scrim");
        scrim.set_hexpand(true);
        scrim.set_vexpand(true);
        // Two expanding spacers centre the card: in a vertical box the child's
        // own `valign` only controls the cross axis.
        let top_spacer = gtk::Box::new(gtk::Orientation::Vertical, 0);
        top_spacer.set_vexpand(true);
        let bottom_spacer = gtk::Box::new(gtk::Orientation::Vertical, 0);
        bottom_spacer.set_vexpand(true);
        scrim.append(&top_spacer);
        scrim.append(&card);
        scrim.append(&bottom_spacer);

        let revealer = gtk::Revealer::new();
        revealer.set_transition_type(gtk::RevealerTransitionType::Crossfade);
        revealer.set_transition_duration(FADE_MS);
        revealer.set_hexpand(true);
        revealer.set_vexpand(true);
        revealer.set_reveal_child(false);
        revealer.set_visible(false);
        revealer.set_child(Some(&scrim));
        conceal_when_hidden(&revealer);

        let inner = Rc::new(Inner {
            revealer,
            scrim,
            card,
            text,
            cancel,
            confirm,
            actions,
            on_confirm: Rc::new(RefCell::new(None)),
            on_cancel: Rc::new(RefCell::new(None)),
        });

        {
            let revealer = inner.revealer.downgrade();
            let on_cancel = inner.on_cancel.clone();
            inner.cancel.connect_clicked(move |_| {
                if let Some(revealer) = revealer.upgrade() {
                    hide_modal(&revealer);
                    fire(&on_cancel);
                }
            });
        }
        {
            let revealer = inner.revealer.downgrade();
            let on_confirm = inner.on_confirm.clone();
            inner.confirm.connect_clicked(move |_| {
                if let Some(revealer) = revealer.upgrade() {
                    hide_modal(&revealer);
                    fire(&on_confirm);
                }
            });
        }
        {
            // Clicking the dimmed background cancels.
            let revealer = inner.revealer.downgrade();
            let scrim_weak = inner.scrim.downgrade();
            let card_weak = inner.card.downgrade();
            let on_cancel = inner.on_cancel.clone();
            let gesture = gtk::GestureClick::new();
            gesture.connect_pressed(move |_, _, x, y| {
                let (Some(revealer), Some(scrim), Some(card)) =
                    (revealer.upgrade(), scrim_weak.upgrade(), card_weak.upgrade())
                else {
                    return;
                };
                let inside = card
                    .compute_bounds(&scrim)
                    .map(|bounds| {
                        bounds.contains_point(&gtk::graphene::Point::new(x as f32, y as f32))
                    })
                    .unwrap_or(false);
                if !inside {
                    hide_modal(&revealer);
                    fire(&on_cancel);
                }
            });
            inner.scrim.add_controller(gesture);
        }

        Self { inner }
    }

    /// The overlay widget; add it to a `GtkOverlay` above the page content.
    pub fn widget(&self) -> &gtk::Revealer {
        &self.inner.revealer
    }

    /// Set the message shown in the card.
    pub fn set_text(&self, text: &str) {
        self.inner.text.set_label(text);
    }

    /// Insert a custom widget at the top of the dialog card.
    pub fn set_content(&self, widget: &impl IsA<gtk::Widget>) {
        self.inner.text.set_visible(false);
        self.inner.card.prepend(widget);
    }

    /// Change the cancel button label (default `取消`).
    pub fn set_cancel_label(&self, label: &str) {
        self.inner.cancel.set_label(label);
    }

    /// Change the confirm button label (default `确定`).
    pub fn set_confirm_label(&self, label: &str) {
        self.inner.confirm.set_label(label);
    }

    /// Paint the confirm button as a destructive action.
    pub fn set_confirm_danger(&self, danger: bool) {
        if danger {
            self.inner.confirm.add_css_class("desider-dialog-danger");
        } else {
            self.inner.confirm.remove_css_class("desider-dialog-danger");
        }
    }

    /// Show or hide the cancel button.  Hiding both buttons also hides the
    /// action row.
    pub fn set_cancel_visible(&self, visible: bool) {
        self.inner.cancel.set_visible(visible);
        self.inner.sync_actions();
    }

    /// Show or hide the confirm button.  Hiding both buttons also hides the
    /// action row.
    pub fn set_confirm_visible(&self, visible: bool) {
        self.inner.confirm.set_visible(visible);
        self.inner.sync_actions();
    }

    /// Show the dialog with `text` and focus the cancel button.
    pub fn show(&self, text: &str) {
        self.set_text(text);
        show_modal(&self.inner.revealer);
        if self.inner.cancel.get_visible() {
            self.inner.cancel.grab_focus();
        } else if self.inner.confirm.get_visible() {
            self.inner.confirm.grab_focus();
        }
    }

    /// Start fading the dialog out (does not run the cancel callback).
    pub fn hide(&self) {
        hide_modal(&self.inner.revealer);
    }

    /// Hide the dialog and run the cancel callback.
    ///
    /// Useful for an Escape-key handler that should behave like the cancel
    /// button.
    pub fn cancel(&self) {
        self.hide();
        self.inner.fire_cancel();
    }

    /// Whether the dialog is currently revealed (false once hiding starts).
    pub fn is_open(&self) -> bool {
        self.inner.revealer.reveals_child()
    }

    /// Called after the confirm button is clicked and the dialog starts hiding.
    pub fn connect_confirmed<F: Fn() + 'static>(&self, callback: F) {
        *self.inner.on_confirm.borrow_mut() = Some(Rc::new(callback));
    }

    /// Called after the cancel button or the dimmed background is clicked.
    pub fn connect_cancelled<F: Fn() + 'static>(&self, callback: F) {
        *self.inner.on_cancel.borrow_mut() = Some(Rc::new(callback));
    }
}

impl Default for ConfirmDialog {
    fn default() -> Self {
        Self::new()
    }
}

impl Inner {
    fn sync_actions(&self) {
        let any = self.cancel.get_visible() || self.confirm.get_visible();
        self.actions.set_visible(any);
    }

    fn fire_cancel(&self) {
        fire(&self.on_cancel);
    }
}
