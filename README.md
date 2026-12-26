# libdesider

Shared Rust/GTK4 library for the Desider desktop.

`libdesider` provides the common infrastructure used by Desider applications:

- `window` — frosted-card windows with a floating topbar and window controls
- `widgets` — switches, sliders and sidebar rows
- `theme` / `colors` — Adwaita theme setup and user colour overrides
- `users` / `auth` — account discovery and PAM authentication / session helpers
- `avatar` / `backdrop` / `dialog` — avatar circles, blurred wallpaper and in-window dialogs
- `sessions` / `logind` — desktop session files and session management
- `battery` / `network` — background system status

## Requirements

- Rust (edition 2021)
- GTK 4
- systemd-logind, PAM and NetworkManager for the D-Bus-backed modules

## Build

```bash
cargo build --release
```

To build the Arch package from this repository:

```bash
cd packaging/arch && makepkg -f
```

See [WIDGETS.md](WIDGETS.md) for widget usage examples.

## License

libdesider is licensed under LGPL-3.0-or-later. See [LICENSE](LICENSE).
