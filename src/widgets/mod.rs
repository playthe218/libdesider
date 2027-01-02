use gtk4::prelude::*;
use gtk4::{self as gtk};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

mod indicator;
pub use indicator::IndicatorBar;

/// A sidebar row composed of an icon and a label.
#[derive(Clone)]
pub struct SidebarRow {
    widget: gtk::Box,
    button: gtk::Button,
}

impl SidebarRow {
    pub fn new(icon_name: &str, title: &str) -> Self {
        // Keep the outer `GtkBox` as the public widget for API compatibility.
        // The interactive part is a real `GtkButton` so GTK provides hover,
        // pressed (`:active`), keyboard activation and focus handling itself.
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        row.set_css_classes(&["sidebar-row"]);
        row.set_margin_start(2);
        row.set_margin_end(2);
        row.set_margin_top(2);
        row.set_margin_bottom(2);

        let button = gtk::Button::new();
        button.set_css_classes(&["sidebar-row-button"]);
        button.set_hexpand(true);

        let content = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        content.set_hexpand(true);
        content.set_halign(gtk::Align::Fill);

        let image = gtk::Image::from_icon_name(icon_name);
        image.set_pixel_size(16);

        let label = gtk::Label::new(Some(title));
        label.set_halign(gtk::Align::Start);
        label.set_hexpand(true);

        content.append(&image);
        content.append(&label);
        button.set_child(Some(&content));
        row.append(&button);

        Self {
            widget: row,
            button,
        }
    }

    pub fn widget(&self) -> &gtk::Box {
        &self.widget
    }

    pub fn set_selected(&self, selected: bool) {
        if selected {
            self.widget.add_css_class("sidebar-selected");
        } else {
            self.widget.remove_css_class("sidebar-selected");
        }
    }

    pub fn is_selected(&self) -> bool {
        self.widget.has_css_class("sidebar-selected")
    }

    pub fn connect_clicked<F: Fn() + 'static>(&self, f: F) {
        self.button.connect_clicked(move |_| f());
    }
}

// ---------------------------------------------------------------------------
// Desider toggle switch — custom painted pill‑track + sliding knob.
// ---------------------------------------------------------------------------

const SW_W: f64 = 44.0;
const SW_H: f64 = 24.0;
const KNOB_R: f64 = 10.0;
const KNOB_MARGIN: f64 = 2.0;
const KNOB_ON_X: f64 = SW_W - KNOB_R - KNOB_MARGIN;
const KNOB_OFF_X: f64 = KNOB_R + KNOB_MARGIN;

pub struct DesiderSwitch {
    pub widget: gtk::Box,
    _da: gtk::DrawingArea,
    active: Rc<Cell<bool>>,
    knob_x: Rc<Cell<f64>>,
    target_x: Rc<Cell<f64>>,
    on_toggled: Rc<RefCell<Option<Rc<dyn Fn(bool)>>>>,
}

/// Animate the switch knob only while it is actually moving.  The tick
/// callback returns Break once the knob reaches its target, so an idle switch
/// never keeps the main loop awake.
fn ensure_switch_tick(
    da: &gtk::DrawingArea,
    knob_x: Rc<Cell<f64>>,
    target_x: Rc<Cell<f64>>,
    running: Rc<Cell<bool>>,
) {
    if running.replace(true) {
        return;
    }
    da.add_tick_callback(move |widget, _| {
        let cur = knob_x.get();
        let tgt = target_x.get();
        let diff = tgt - cur;
        if diff.abs() > 0.3 {
            knob_x.set(cur + diff * 0.25);
            widget.queue_draw();
            gtk::glib::ControlFlow::Continue
        } else {
            if diff.abs() > 0.01 {
                knob_x.set(tgt);
                widget.queue_draw();
            }
            running.set(false);
            gtk::glib::ControlFlow::Break
        }
    });
}

impl DesiderSwitch {
    pub fn new() -> Self {
        let active = Rc::new(Cell::new(false));
        let knob_x = Rc::new(Cell::new(KNOB_OFF_X));
        let target_x = Rc::new(Cell::new(KNOB_OFF_X));
        let on_toggled: Rc<RefCell<Option<Rc<dyn Fn(bool)>>>> = Rc::new(RefCell::new(None));
        let tick_running = Rc::new(Cell::new(false));

        let da = gtk::DrawingArea::new();
        da.set_content_width(SW_W as i32);
        da.set_content_height(SW_H as i32);
        da.set_css_classes(&["desider-switch"]);

        // Draw
        {
            let knob_x = knob_x.clone();
            da.set_draw_func(move |_, ctx, _w, _h| {
                let kx = knob_x.get();
                let r = SW_H / 2.0;

                // Track — pure pill (two semicircles + rectangle) with smooth color transition
                let t = ((kx - KNOB_OFF_X) / (KNOB_ON_X - KNOB_OFF_X)).clamp(0.0, 1.0);
                let cr = 0.5 * (1.0 - t);
                let cg = 0.5 * (1.0 - t) + (128.0 / 255.0) * t;
                let cb = 0.5 * (1.0 - t) + t;
                let ca = 0.3 * (1.0 - t) + t;
                ctx.set_source_rgba(cr, cg, cb, ca);
                ctx.arc(r, r, r, std::f64::consts::FRAC_PI_2, 3.0 * std::f64::consts::FRAC_PI_2);
                ctx.line_to(SW_W - r, 0.0);
                ctx.arc(SW_W - r, r, r, 3.0 * std::f64::consts::FRAC_PI_2, std::f64::consts::FRAC_PI_2);
                ctx.close_path();
                ctx.fill().ok();

                // Knob shadow
                ctx.set_source_rgba(0.0, 0.0, 0.0, 0.06);
                ctx.arc(kx, r + 1.0, KNOB_R, 0.0, 2.0 * std::f64::consts::PI);
                ctx.fill().ok();

                // Knob
                ctx.set_source_rgb(1.0, 1.0, 1.0);
                ctx.arc(kx, r, KNOB_R, 0.0, 2.0 * std::f64::consts::PI);
                ctx.fill().ok();
            });
        }

        // Click
        let g = gtk::GestureClick::new();
        {
            let active = active.clone();
            let knob_x = knob_x.clone();
            let target_x = target_x.clone();
            let on_toggled = on_toggled.clone();
            let da_click = da.clone();
            let tick_running = tick_running.clone();
            g.connect_pressed(move |_, _n, _x, _y| {
                let new = !active.get();
                active.set(new);
                target_x.set(if new { KNOB_ON_X } else { KNOB_OFF_X });
                ensure_switch_tick(
                    &da_click,
                    knob_x.clone(),
                    target_x.clone(),
                    tick_running.clone(),
                );
                let cb = on_toggled.borrow().clone();
                if let Some(f) = cb {
                    f(new);
                }
            });
        }
        da.add_controller(g);

        let container = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        container.append(&da);

        Self { widget: container, _da: da, active, knob_x, target_x, on_toggled }
    }

    pub fn set_active(&self, on: bool) {
        self.active.set(on);
        self.target_x.set(if on { KNOB_ON_X } else { KNOB_OFF_X });
        self.knob_x.set(if on { KNOB_ON_X } else { KNOB_OFF_X });
    }

    pub fn is_active(&self) -> bool {
        self.active.get()
    }

    pub fn connect_toggled<F: Fn(bool) + 'static>(&self, f: F) {
        *self.on_toggled.borrow_mut() = Some(Rc::new(f));
    }
}

// ---------------------------------------------------------------------------
// Desider checkbox — check mark indicating an enabled/on option.
// ---------------------------------------------------------------------------

pub struct DesiderCheckbox {
    pub widget: gtk::CheckButton,
}

impl DesiderCheckbox {
    pub fn new() -> Self {
        let check = gtk::CheckButton::new();
        check.set_css_classes(&["desider-checkbox"]);
        check.set_valign(gtk::Align::Center);
        Self { widget: check }
    }

    pub fn set_active(&self, on: bool) {
        self.widget.set_active(on);
    }

    pub fn is_active(&self) -> bool {
        self.widget.is_active()
    }

    pub fn connect_toggled<F: Fn(bool) + 'static>(&self, f: F) {
        self.widget.connect_toggled(move |check| {
            f(check.is_active());
        });
    }
}

// ---------------------------------------------------------------------------
// Desider slider — custom painted horizontal track + drag knob.
// ---------------------------------------------------------------------------

const SLIDER_H: f64 = 20.0;
const SLIDER_KNOB_R: f64 = 8.0;
const SLIDER_TRACK_H: f64 = 4.0;

pub struct DesiderSlider {
    pub widget: gtk::Box,
    _da: gtk::DrawingArea,
    value: Rc<Cell<f64>>,
    lo: Rc<Cell<f64>>,
    hi: Rc<Cell<f64>>,
    frac: Rc<Cell<f64>>,       // visual knob position 0..1
    tgt_frac: Rc<Cell<f64>>,   // animation target
    on_changed: Rc<RefCell<Option<Rc<dyn Fn(f64)>>>>,
}

/// Convert a value to a 0..1 knob position, tolerating a degenerate or
/// non-finite range instead of producing NaN.
fn slider_fraction(lo: f64, hi: f64, value: f64) -> f64 {
    if !lo.is_finite() || !hi.is_finite() || !value.is_finite() || hi <= lo {
        0.0
    } else {
        ((value - lo) / (hi - lo)).clamp(0.0, 1.0)
    }
}

/// Animate the slider knob only while it is actually moving.
fn ensure_slider_tick(
    da: &gtk::DrawingArea,
    frac: Rc<Cell<f64>>,
    target_frac: Rc<Cell<f64>>,
    running: Rc<Cell<bool>>,
) {
    if running.replace(true) {
        return;
    }
    da.add_tick_callback(move |widget, _| {
        let cur = frac.get();
        let tgt = target_frac.get();
        let diff = tgt - cur;
        if diff.abs() > 0.005 {
            frac.set(cur + diff * 0.30);
            widget.queue_draw();
            gtk::glib::ControlFlow::Continue
        } else {
            frac.set(tgt);
            widget.queue_draw();
            running.set(false);
            gtk::glib::ControlFlow::Break
        }
    });
}

impl DesiderSlider {
    pub fn new() -> Self {
        let value = Rc::new(Cell::new(0.0));
        let lo = Rc::new(Cell::new(0.0));
        let hi = Rc::new(Cell::new(100.0));
        let frac = Rc::new(Cell::new(0.0));
        let tgt_frac = Rc::new(Cell::new(0.0));
        let track_w = Rc::new(Cell::new(0.0));
        let on_changed: Rc<RefCell<Option<Rc<dyn Fn(f64)>>>> = Rc::new(RefCell::new(None));
        let tick_running = Rc::new(Cell::new(false));

        let da = gtk::DrawingArea::new();
        da.set_content_height(SLIDER_H as i32);
        da.set_hexpand(true);

        // Draw
        let fr_d = frac.clone();
        let tw_d = track_w.clone();
        da.set_draw_func(move |_, ctx, w, _h| {
            let fr = fr_d.get();
            let kr = SLIDER_KNOB_R;
            let cy = SLIDER_H / 2.0;
            let tr = SLIDER_TRACK_H / 2.0;
            let tw = (w as f64 - kr * 2.0).max(0.0);
            tw_d.set(tw);
            let kx = kr + fr * tw;

            // Track background
            ctx.set_source_rgba(0.5, 0.5, 0.5, 0.25);
            crate::cairo_utils::rounded_rect(ctx, kr, cy - tr, tw, tr * 2.0, tr);
            ctx.fill().ok();

            // Track filled
            let fill_w = (kx - kr).max(0.0);
            if fill_w > 0.0 {
                ctx.set_source_rgb(0.0, 128.0 / 255.0, 1.0);
                crate::cairo_utils::rounded_rect(ctx, kr, cy - tr, fill_w, tr * 2.0, tr);
                ctx.fill().ok();
            }

            // Knob
            ctx.set_source_rgb(1.0, 1.0, 1.0);
            ctx.arc(kx, cy, kr, 0.0, 2.0 * std::f64::consts::PI);
            ctx.fill().ok();

            // Knob ring
            ctx.set_source_rgba(0.0, 0.0, 0.0, 0.08);
            ctx.set_line_width(1.0);
            ctx.arc(kx, cy, kr, 0.0, 2.0 * std::f64::consts::PI);
            ctx.stroke().ok();
        });

        // Drag
        let start_f = Rc::new(Cell::new(0.0));
        let v_drag = value.clone();
        let l_drag = lo.clone();
        let h_drag = hi.clone();
        let tf_drag = tgt_frac.clone();
        let sf_drag = start_f.clone();
        let drag = gtk::GestureDrag::new();
        drag.connect_drag_begin(move |_, _x, _y| {
            let f = slider_fraction(l_drag.get(), h_drag.get(), v_drag.get());
            sf_drag.set(f);
            tf_drag.set(f);
        });
        let v_upd = value.clone();
        let l_upd = lo.clone();
        let h_upd = hi.clone();
        let fr_upd = frac.clone();
        let tf_upd = tgt_frac.clone();
        let sf_upd = start_f.clone();
        let tw_upd = track_w.clone();
        let oc_upd = on_changed.clone();
        let da_upd = da.clone();
        drag.connect_drag_update(move |_, dx, _dy| {
            let t = tw_upd.get().max(1.0);
            let f = f64::clamp(sf_upd.get() + dx / t, 0.0, 1.0);
            fr_upd.set(f);
            tf_upd.set(f);
            let v = l_upd.get() + f * (h_upd.get() - l_upd.get());
            v_upd.set(v);
            let cb = oc_upd.borrow().clone();
            if let Some(cb) = cb {
                cb(v);
            }
            da_upd.queue_draw();
        });
        da.add_controller(drag);

        // Click
        let v_cl = value.clone();
        let l_cl = lo.clone();
        let h_cl = hi.clone();
        let tf_cl = tgt_frac.clone();
        let tw_cl = track_w.clone();
        let oc_cl = on_changed.clone();
        let da_cl = da.clone();
        let fr_cl = frac.clone();
        let tick_cl = tick_running.clone();
        let click = gtk::GestureClick::new();
        click.connect_pressed(move |_, _n, x, _y| {
            let kr = SLIDER_KNOB_R;
            let t = tw_cl.get().max(1.0);
            let f = f64::clamp((x - kr) / t, 0.0, 1.0);
            tf_cl.set(f);
            let v = l_cl.get() + f * (h_cl.get() - l_cl.get());
            v_cl.set(v);
            ensure_slider_tick(&da_cl, fr_cl.clone(), tf_cl.clone(), tick_cl.clone());
            let cb = oc_cl.borrow().clone();
            if let Some(cb) = cb {
                cb(v);
            }
            da_cl.queue_draw();
        });
        da.add_controller(click);

        let container = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        container.set_hexpand(true);
        container.append(&da);

        Self {
            widget: container, _da: da,
            value, lo, hi,
            frac: frac.clone(),
            tgt_frac: tgt_frac.clone(),
            on_changed,
        }
    }

    pub fn set_range(&self, min: f64, max: f64) {
        if !min.is_finite() || !max.is_finite() {
            return;
        }
        let (lo, hi) = if min <= max { (min, max) } else { (max, min) };
        self.lo.set(lo);
        self.hi.set(hi);
        let v = self.value.get().clamp(lo, hi);
        self.value.set(v);
        let f = slider_fraction(lo, hi, v);
        self.frac.set(f);
        self.tgt_frac.set(f);
        self._da.queue_draw();
    }

    pub fn set_value(&self, v: f64) {
        if !v.is_finite() {
            return;
        }
        let v = v.clamp(self.lo.get(), self.hi.get());
        let prev = self.value.get();
        self.value.set(v);
        let f = slider_fraction(self.lo.get(), self.hi.get(), v);
        self.frac.set(f);
        self.tgt_frac.set(f);
        // Programmatic updates must repaint: the tick callback only redraws when
        // the animated knob is still catching up to its target.
        self._da.queue_draw();
        if (v - prev).abs() > f64::EPSILON {
            let cb = self.on_changed.borrow().clone();
            if let Some(cb) = cb {
                cb(v);
            }
        }
    }

    pub fn value(&self) -> f64 {
        self.value.get()
    }

    pub fn connect_value_changed<F: Fn(f64) + 'static>(&self, f: F) {
        *self.on_changed.borrow_mut() = Some(Rc::new(f));
    }
}

// ---------------------------------------------------------------------------
// Desider text entry — styled single-line input.
// ---------------------------------------------------------------------------

pub struct DesiderEntry {
    pub widget: gtk::Entry,
}

impl DesiderEntry {
    pub fn new(placeholder: &str) -> Self {
        let entry = gtk::Entry::new();
        entry.set_placeholder_text(Some(placeholder));
        entry.add_css_class("desider-entry");
        entry.set_valign(gtk::Align::Center);
        Self { widget: entry }
    }

    pub fn text(&self) -> String {
        self.widget.text().to_string()
    }

    pub fn set_text(&self, text: &str) {
        self.widget.set_text(text);
    }

    pub fn set_placeholder(&self, text: &str) {
        self.widget.set_placeholder_text(Some(text));
    }

    pub fn connect_changed<F: Fn(&str) + 'static>(&self, f: F) {
        self.widget.connect_changed(move |entry| {
            f(entry.text().as_str());
        });
    }
}

// ---------------------------------------------------------------------------
// Loading spinner with optional descriptive text.
// ---------------------------------------------------------------------------

pub struct LoadingSpinner {
    pub widget: gtk::Box,
}

impl LoadingSpinner {
    pub fn new(text: &str) -> Self {
        let box_ = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        box_.set_halign(gtk::Align::Center);
        box_.set_valign(gtk::Align::Center);
        box_.set_margin_top(16);
        box_.set_margin_bottom(16);

        let spinner = gtk::Spinner::new();
        spinner.start();
        box_.append(&spinner);

        let label = gtk::Label::new(Some(text));
        label.set_css_classes(&["settings-section-desc"]);
        box_.append(&label);

        Self { widget: box_ }
    }
}

#[cfg(test)]
mod tests {
    use super::slider_fraction;

    #[test]
    fn slider_fraction_handles_degenerate_and_non_finite_ranges() {
        assert_eq!(slider_fraction(0.0, 100.0, 50.0), 0.5);
        assert_eq!(slider_fraction(0.0, 100.0, 200.0), 1.0);
        assert_eq!(slider_fraction(5.0, 5.0, 5.0), 0.0);
        assert_eq!(slider_fraction(10.0, 0.0, 5.0), 0.0);
        assert_eq!(slider_fraction(0.0, 100.0, f64::NAN), 0.0);
        assert_eq!(slider_fraction(0.0, 100.0, f64::INFINITY), 0.0);
    }
}
