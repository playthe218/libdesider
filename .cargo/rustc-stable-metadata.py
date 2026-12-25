#!/usr/bin/env python3
"""Pin Cargo's -C metadata for Desider dylibs.

Cargo includes the package version in the metadata hash it passes to rustc.
Rust symbol names hash that metadata, so bumping y/z would otherwise change
every exported symbol and break already-built dependents.  Replace only the
metadata argument for the release libraries; leave every other crate untouched.
"""

import os
import sys

# Keep these fixed for as long as the crate's major version (x) is unchanged.
# Changing a value changes every exported symbol and requires rebuilding all
# dependents.
STABLE_METADATA = {
    "desider": "f1d8a50c78807e73",            # libdesider 0.2.0-beta baseline
    "desider_animation": "fdc42ea1a14b4357",  # libdesider-animation 0.1.7-alpha baseline
}


def crate_name(args):
    for i, arg in enumerate(args):
        if arg == "--crate-name" and i + 1 < len(args):
            return args[i + 1]
        if arg.startswith("--crate-name="):
            return arg.split("=", 1)[1]
    return None


def rewrite(args):
    name = crate_name(args)
    stable = STABLE_METADATA.get(name)
    if stable is None:
        return args

    out = []
    replaced = False
    i = 0
    while i < len(args):
        arg = args[i]
        if arg == "-C" and i + 1 < len(args) and args[i + 1].startswith("metadata="):
            if not replaced:
                out += ["-C", "metadata=" + stable]
                replaced = True
            i += 2
            continue
        if arg.startswith("-Cmetadata="):
            if not replaced:
                out.append("-Cmetadata=" + stable)
                replaced = True
            i += 1
            continue
        out.append(arg)
        i += 1
    if not replaced:
        out += ["-C", "metadata=" + stable]
    return out


def main():
    if len(sys.argv) < 2:
        sys.exit("usage: rustc-stable-metadata.py <rustc> [args...]")
    real_rustc = sys.argv[1]
    os.execv(real_rustc, [real_rustc] + rewrite(sys.argv[2:]))


if __name__ == "__main__":
    main()
