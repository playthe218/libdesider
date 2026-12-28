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

## DesiderCheckbox

Checkbox — a check mark indicates the option is on.

```rust
use desider::widgets::DesiderCheckbox;

let cb = DesiderCheckbox::new();

cb.set_active(true);                     // programmatic toggle
assert!(cb.is_active());

cb.connect_toggled(|on: bool| {          // user toggled
    println!("checkbox is now {}", on);
});

row.append(&cb.widget);                  // add to layout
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

## DesiderEntry

Styled single-line text input.

```rust
use desider::widgets::DesiderEntry;

let entry = DesiderEntry::new("输入文字...");
entry.set_text("hello");
assert_eq!(entry.text(), "hello");

entry.connect_changed(|text: &str| {
    println!("now: {text}");
});

row.append(&entry.widget);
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

### Type-1 sidebar window

`make_sidebar_window()` builds the regular Type-1 window: a fixed-width
navigation sidebar on the left and the page content on the right.

```rust
let (win, sidebar, content) = desider::window::make_sidebar_window(app, "Settings");
sidebar.append(my_nav_row.widget());
content.append(&my_page);
```

### Sidebar + topbar layouts (Type 1+2 / Type 2+1)

`make_sidebar_window()` uses the default Type 1+2 layout: the sidebar takes
the full window height and the topbar occupies the remaining width to its
right.  The same is available explicitly with a `SidebarLayout`:

```rust
use desider::window::{self, SidebarLayout};

// Type 1+2: sidebar full height, topbar in the remaining width.
let (win, sidebar, content) =
    window::make_sidebar_window_with_layout(app, "Title", SidebarLayout::Type1Plus2);

// Type 2+1: topbar full width, sidebar in the remaining height below it.
let (win, sidebar, content) =
    window::make_sidebar_window_with_layout(app, "Title", SidebarLayout::Type2Plus1);
```

`make_sidebar_window_with_explanation_layout(app, title, layout)` offers the
same choice together with an `ExplanationMode` controller.

### Explanation mode

`make_sidebar_window_with_explanation()` returns the same three values plus an
`ExplanationMode` controller. Entering explanation mode smoothly widens the
sidebar to half the window and replaces the navigation with a media widget
(an image, video, or any `GtkWidget`). The right half shows a title, an
information text, and a built-in exit button.

```rust
use desider::window;

let (win, sidebar, content, explain) =
    window::make_sidebar_window_with_explanation(app, "Settings");

explain.set_media(&picture);          // GtkPicture, GtkVideo, or any widget
explain.set_title("Desider Ridges");
explain.set_description("Explanation text shown on the right.");
explain.enter();                      // sidebar widens to half the window
// explain.exit();                    // or the user presses "退出说明模式"
```

`enter()` / `exit()` fade the old sidebar and right-hand content out before
switching pages; the sidebar media then fades directly in, while the right
panel fades in while sliding up from below (the same transition used for page
switches). The sidebar width eases in and out nonlinearly to its new size.
Both transitions come from the optional `libdesider-animation` library; when
it is absent (or an older copy lacks the new entry points) the page switch
and width change happen instantly.
Media widgets are wrapped in a non-propagating frame so a full-resolution
image or video cannot force the sidebar wider than the animated width.
`is_active()` reports the current state, and `connect_exited(...)` fires when
explanation mode is left. Normal mode keeps the default Type-1 layout
unchanged.

Also via CLI:

```bash
desider-security-warning \
  --who "Unknown App" \
  --type software \
  --violation-type serious \
  --why "Attempted to access /etc/shadow"
```
