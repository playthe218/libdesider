# Gentoo overlay for libdesider

This directory is a minimal Portage overlay containing libdesider-0.2.1.

## Usage

Clone this repository and register its `packaging/gentoo` directory as an
overlay in `/etc/portage/repos.conf/`:

```ini
[desider-libdesider]
location = /path/to/libdesider/packaging/gentoo
masters = gentoo
auto-sync = no
```

Because the ebuild is keyworded `~amd64`, accept it first, for example:

```bash
echo "dev-libs/libdesider ~amd64" >> /etc/portage/package.accept_keywords/desider
```

Then emerge the package:

```bash
emerge -a dev-libs/libdesider
```

The ebuild builds offline from the GitHub tag archive and crates listed in the
`Manifest`, using Gentoo's `cargo.eclass`.
