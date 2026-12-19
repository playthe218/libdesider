/// Control-point factor for Apple-style continuous rounded corners.
///
/// Standard circular arc uses `4/3 * (√2 - 1) ≈ 0.552`.
/// The squircle (continuous corner) uses a larger factor that makes the
/// curve fuller, producing G²‑like continuity — curvature smoothly ramps
/// from 0 at the straight edge to maximum at the 45° diagonal.
pub const SQUIRCLE_K: f64 = 0.667;

/// Append a rounded-rectangle path inspired by Apple's continuous corner
/// (squircle) to the given Cairo context.
///
/// Each corner uses a single cubic Bézier with a control-point factor that
/// bulges outward more than a circular arc, giving the smooth, "continuous"
/// look characteristic of macOS/iOS.
pub fn rounded_rect(cr: &cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let r = r.clamp(0.0, (w / 2.0).min(h / 2.0));
    let k = SQUIRCLE_K;
    // offset from corner to control point along each edge
    let o = r * (1.0 - k);

    cr.move_to(x + r, y);
    // Top edge → top-right corner
    cr.line_to(x + w - r, y);
    cr.curve_to(x + w - o, y, x + w, y + o, x + w, y + r);

    // Right edge → bottom-right corner
    cr.line_to(x + w, y + h - r);
    cr.curve_to(x + w, y + h - o, x + w - o, y + h, x + w - r, y + h);

    // Bottom edge → bottom-left corner
    cr.line_to(x + r, y + h);
    cr.curve_to(x + o, y + h, x, y + h - o, x, y + h - r);

    // Left edge → top-left corner
    cr.line_to(x, y + r);
    cr.curve_to(x, y + o, x + o, y, x + r, y);

    cr.close_path();
}
