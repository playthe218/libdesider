//! Small animated bar used under taskbar app icons.
//!
//! The bar is painted by a `GtkDrawingArea` so its width and colour can be
//! interpolated in one place. It grows and turns blue while its window is
//! focused, and shrinks and turns grey when the window is unfocused or
//! minimized.

use gtk4 as gtk;
use gtk4::prelude::*;
use std::cell::Cell;
use std::rc::Rc;

const ACTIVE_WIDTH: f64 = 20.0;
const IDLE_WIDTH: f64 = 12.0;
const BAR_HEIGHT: f64 = 3.0;

/// Fraction of the remaining distance applied per frame.
const FRAME_EASE: f64 = 0.30;

const ACTIVE_COLOR: [f64; 4] = [0.0, 128.0 / 255.0, 1.0, 1.0];
const INACTIVE_COLOR_LIGHT: [f64; 4] = [120.0 / 255.0, 120.0 / 255.0, 128.0 / 255.0, 0.55];
const INACTIVE_COLOR_DARK: [f64; 4] = [235.0 / 255.0, 235.0 / 255.0, 245.0 / 255.0, 0.42];

fn blend(from: [f64; 4], to: [f64; 4], t: f64) -> [f64; 4] {
    [
        from[0] + (to[0] - from[0]) * t,
        from[1] + (to[1] - from[1]) * t,
        from[2] + (to[2] - from[2]) * t,
        from[3] + (to[3] - from[3]) * t,
    ]
}

/// Animated focus/minimized indicator bar.
///
/// Put the public `widget` in a centred layout; the drawing area always
/// reserves the width of the focused bar and paints the current bar centred
/// inside it, so growing and shrinking never shifts its neighbours.
pub struct IndicatorBar {
    pub widget: gtk::DrawingArea,
    width: Rc<Cell<f64>>,
    target_width: Rc<Cell<f64>>,
    color: Rc<Cell<[f64; 4]>>,
    target_color: Rc<Cell<[f64; 4]>>,
    tick_running: Rc<Cell<bool>>,
    active: Rc<Cell<bool>>,
    minimized: Rc<Cell<bool>>,
    dark: Rc<Cell<bool>>,
}

impl Default for IndicatorBar {
    fn default() -> Self {
        Self::new()
    }
}

impl IndicatorBar {
    pub fn new() -> Self {
        let width = Rc::new(Cell::new(IDLE_WIDTH));
        let target_width = Rc::new(Cell::new(IDLE_WIDTH));
        let color = Rc::new(Cell::new(ACTIVE_COLOR));
        let target_color = Rc::new(Cell::new(ACTIVE_COLOR));
        let tick_running = Rc::new(Cell::new(false));
        let active = Rc::new(Cell::new(false));
        let minimized = Rc::new(Cell::new(false));
        let dark = Rc::new(Cell::new(false));

        let da = gtk::DrawingArea::new();
        da.set_content_width(ACTIVE_WIDTH as i32);
        da.set_content_height(BAR_HEIGHT as i32);
        da.set_halign(gtk::Align::Center);
        da.set_valign(gtk::Align::Center);

        let w_draw = width.clone();
        let c_draw = color.clone();
        da.set_draw_func(move |_, ctx, w, h| {
            let bar_w = w_draw.get().clamp(0.0, w as f64);
            let bar_h = (h as f64).clamp(0.0, BAR_HEIGHT);
            if bar_w <= 0.0 || bar_h <= 0.0 {
                return;
            }
            let x = (w as f64 - bar_w) / 2.0;
            let y = (h as f64 - bar_h) / 2.0;
            let [r, g, b, a] = c_draw.get();
            ctx.set_source_rgba(r, g, b, a);
            // A true pill: circular caps rather than the squircle used by
            // the larger cards.
            let radius = bar_h / 2.0;
            let left = x + radius;
            let right = x + bar_w - radius;
            ctx.new_sub_path();
            ctx.arc(
                right,
                y + radius,
                radius,
                -std::f64::consts::FRAC_PI_2,
                std::f64::consts::FRAC_PI_2,
            );
            ctx.arc(
                left,
                y + radius,
                radius,
                std::f64::consts::FRAC_PI_2,
                3.0 * std::f64::consts::FRAC_PI_2,
            );
            ctx.close_path();
            ctx.fill().ok();
        });

        Self {
            widget: da,
            width,
            target_width,
            color,
            target_color,
            tick_running,
            active,
            minimized,
            dark,
        }
    }

    /// Update the focus/minimized state and animate the bar when it changes.
    pub fn set_state(&self, active: bool, minimized: bool) {
        let old_active = self.active.replace(active);
        let old_minimized = self.minimized.replace(minimized);
        if old_active != active || old_minimized != minimized {
            self.update_target();
        }
    }

    /// Change which theme's minimized colour the bar should use.
    pub fn set_dark(&self, dark: bool) {
        if self.dark.replace(dark) != dark {
            self.update_target();
        }
    }

    fn update_target(&self) {
        let active = self.active.get();
        let minimized = self.minimized.get();
        let target_width = if active && !minimized {
            ACTIVE_WIDTH
        } else {
            IDLE_WIDTH
        };
        let target_color = if active && !minimized {
            ACTIVE_COLOR
        } else if self.dark.get() {
            INACTIVE_COLOR_DARK
        } else {
            INACTIVE_COLOR_LIGHT
        };

        let width_changed = (self.target_width.get() - target_width).abs() > f64::EPSILON;
        let color_changed = self.target_color.get() != target_color;
        if !width_changed && !color_changed {
            return;
        }
        self.target_width.set(target_width);
        self.target_color.set(target_color);
        self.ensure_tick();
    }

    fn ensure_tick(&self) {
        if self.tick_running.replace(true) {
            return;
        }
        let width = self.width.clone();
        let target_width = self.target_width.clone();
        let color = self.color.clone();
        let target_color = self.target_color.clone();
        let running = self.tick_running.clone();

        self.widget.add_tick_callback(move |widget, _| {
            let current_w = width.get();
            let target_w = target_width.get();
            let current_c = color.get();
            let target_c = target_color.get();
            let dw = target_w - current_w;
            let dc = (0..4)
                .map(|i| (target_c[i] - current_c[i]).abs())
                .fold(0.0_f64, f64::max);

            if dw.abs() > 0.15 || dc > 0.004 {
                width.set(current_w + dw * FRAME_EASE);
                color.set(blend(current_c, target_c, FRAME_EASE));
                widget.queue_draw();
                gtk::glib::ControlFlow::Continue
            } else {
                width.set(target_w);
                color.set(target_c);
                widget.queue_draw();
                running.set(false);
                gtk::glib::ControlFlow::Break
            }
        });
    }
}
