#!/bin/sh
set -eu

root="$(cd "$(dirname "$0")/.." && pwd)"
libdir="${1:-${CARGO_TARGET_DIR:-$root/../target}/release}"
incdir="$root/include"

if [ ! -f "$libdir/libdesider.so" ]; then
  echo "missing $libdir/libdesider.so; build with: cargo build --release -p libdesider" >&2
  exit 1
fi
libdir="$(cd "$libdir" && pwd)"

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

# The cdylib carries SONAME libdesider.so.0; stage both linker and runtime
# names so the test binaries match an installed system layout.
mkdir -p "$tmp/lib"
ln -s "$libdir/libdesider.so" "$tmp/lib/libdesider.so"
ln -s libdesider.so "$tmp/lib/libdesider.so.0"

gtk_flags="$(pkg-config --cflags --libs gtk4)"
cc -std=c11 -Wall -Wextra -Werror -I"$incdir" \
  "$root/tests/c_api_smoke.c" -L"$tmp/lib" -ldesider $gtk_flags \
  -Wl,-rpath,"$tmp/lib" -o "$tmp/c_api_smoke"
c++ -std=c++17 -Wall -Wextra -Werror -I"$incdir" \
  "$root/tests/c_api_smoke.cpp" -L"$tmp/lib" -ldesider $gtk_flags \
  -Wl,-rpath,"$tmp/lib" -o "$tmp/c_api_smoke_cpp"

XDG_CONFIG_HOME="$tmp/config" "$tmp/c_api_smoke"
XDG_CONFIG_HOME="$tmp/config" "$tmp/c_api_smoke_cpp"
