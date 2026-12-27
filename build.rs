fn main() {
    // Give the cdylib a stable SONAME for C/C++ consumers.  The major (`x`)
    // version is still 0, so the SONAME stays on `.so.0` until 1.0.
    println!("cargo:rustc-cdylib-link-arg=-Wl,-soname,libdesider.so.0");
}
