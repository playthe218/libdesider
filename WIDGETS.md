# Desider Widgets

All widgets live in `desider::widgets`.

## DesiderSwitch

Toggle switch — pill-shaped track with animated sliding knob.

```rust
use desider::widgets::DesiderSwitch;

let sw = DesiderSwitch::new();

sw.set_active(true);                     // programmatic toggle
assert!(sw.is_active());

sw.connect_toggled(|on: bool| {          // user toggled
    println!("switch is now {}", on);
});

row.append(&sw.widget);                  // add to layout
```

## DesiderSlider

Horizontal slider — thin track with draggable circular knob.

```rust
use desider::widgets::DesiderSlider;

let sl = DesiderSlider::new();

sl.set_range(0.0, 100.0);               // default is already 0..100
sl.set_value(75.0);
assert_eq!(sl.value(), 75.0);

sl.connect_value_changed(|v: f64| {     // fires on drag + click
    set_volume(v / 100.0);
});

sl.widget.set_hexpand(true);            // fill available width
row.append(&sl.widget);
```

## SidebarRow

Icon + label row for navigation sidebars.

```rust
use desider::widgets::SidebarRow;

let row = SidebarRow::new("audio-speakers-symbolic", "声音");
list.append(row.widget());
```

## Window

A frosted window card whose titlebar floats as a rounded capsule over the card
(drag handle, title, minimize / maximize / close).

```rust
use desider::window;

let (win, content) = window::make_window(app, "Title");
// Append your UI to `content`
content.append(&some_widget);
win.present();
```

The topbar controls can be disabled:

```rust
window::set_maximize_enabled(&win, false); // hide + make the window non-resizable
window::set_minimize_enabled(&win, false); // hide the minimize button
```

Also via CLI:

```bash
desider-security-warning \
  --who "Unknown App" \
  --type software \
  --violation-type serious \
  --why "Attempted to access /etc/shadow"
```
