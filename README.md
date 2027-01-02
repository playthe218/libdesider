# libdesider

Shared Rust/GTK4 library for the Desider desktop, with a beta C ABI for C and
C++ applications.

`libdesider` provides the common infrastructure used by Desider applications:

- `window` — frosted-card windows with a floating topbar and window controls; Type-1 sidebar windows with an animated explanation mode
- `widgets` — switches, checkboxes, sliders, text entries and sidebar rows
- `theme` / `colors` — Adwaita theme setup and user colour overrides
- `animation` — optional animated page transitions via `libdesider-animation` at runtime (instant fallback when absent)
- `users` / `auth` — account discovery and PAM authentication / session helpers
- `avatar` / `backdrop` / `dialog` — avatar circles, blurred wallpaper and in-window dialogs
- `sessions` / `logind` — desktop session files and session management
- `battery` / `network` — background system status

The Rust API is unchanged. `libdesider` builds both an `rlib` (linked
statically by Rust applications) and a `cdylib` (`libdesider.so`, for C/C++
callers). Rust callers do not need to change their code.

## Requirements

- Rust (edition 2021)
- GTK 4
- systemd-logind, PAM and NetworkManager for the D-Bus-backed modules

## Build

```bash
cargo build --release
```

This produces `target/release/libdesider.rlib` and
`target/release/libdesider.so`. The shared library has SONAME
`libdesider.so.0` and exports only the explicit C API from
`include/desider/desider.h`.

To build the Arch package from this repository:

```bash
cd packaging/arch && makepkg -f
```

The package also installs the full Rust crate source (including
`Cargo.toml`, resources and tests) to `/usr/src/desider/libdesider`.
Dependent Desider Rust projects point their `libdesider` dependency at that
installed source, so they do not need a sibling `libdesider` checkout.

See [WIDGETS.md](WIDGETS.md) for widget usage examples.

## C / C++ API (beta)

The C API is declared in [`include/desider/desider.h`](include/desider/desider.h).
It is a beta interface in `0.3.0-beta`; see the workspace `VERSIONING.md` for
the ABI policy. The header is valid C11 and C++17 and wraps all declarations in
`extern "C"`.

### Compile and link

The package installs the header to `/usr/include/desider/desider.h` and a
`desider.pc` file. Use `pkg-config`:

```bash
cc app.c $(pkg-config --cflags --libs desider) -o app
c++ app.cpp $(pkg-config --cflags --libs desider) -o app
```

`desider.pc` pulls in `gtk4`, which is needed by the UI declarations.

### Example

```c
#include <desider/desider.h>
#include <stdio.h>

int main(void) {
    char *config = desider_config_dir();
    printf("config: %s\n", config);
    desider_string_free(config);

    DesiderUserList users = {0};
    if (desider_users_list(&users) == 0) {
        for (size_t i = 0; i < users.len; i++) {
            printf("%u: %s\n", users.users[i].uid, users.users[i].name);
        }
        desider_users_list_free(&users);
    }
    return 0;
}
```

The C API covers config paths, colours, battery/network status, users,
passwd lookup, PAM authentication/session opening, account lockout state,
desktop session files, logind queries, and the GTK helpers (windows, tab bar,
sidebar rows, switches, sliders, spinner, confirm dialogs, avatars, blurred
backdrop, theme init and Cairo rounded rectangles).

### Rules for C/C++ callers

- Strings returned as `char *` are newly allocated; free them with
  `desider_string_free()`. List results use their matching `*_free()`.
- Check integer return values; on failure call `desider_last_error()`. The
  returned error pointer is valid until the next failing call on the same
  thread.
- GTK UI functions run on the GTK main thread. If your program has not called
  `gtk_init()` / started a `GtkApplication`, call `desider_gtk_init()` first;
  if GTK is already initialized, UI calls adopt that state automatically.
- Callbacks must not throw C++ exceptions across the C boundary. Keep widget
  handles alive while their widget or callbacks are in use.
- The beta C API is additive during `0.x`; functions will not be removed
  without a version-rule change. Check `desider_c_api_version()` at runtime.

### Tests

Run the Rust tests plus the C and C++ smoke tests:

```bash
cargo test -p libdesider
make test-c-api
```

The smoke tests live in `tests/c_api_smoke.c` and `tests/c_api_smoke.cpp` and
are compiled with `-Wall -Wextra -Werror` against the built `cdylib`.

## License

libdesider is licensed under LGPL-3.0-or-later. See [LICENSE](LICENSE).
