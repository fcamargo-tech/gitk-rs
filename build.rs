//! Build script: on Windows, gives the program its icon, version information
//! and application manifest.

use std::path::Path;

/// The icon, in Git LFS like the PNGs it is made of (see
/// `assets/icons/make-icons.py`).
const ICON: &str = "assets/icons/gitk-rs.ico";

/// The application manifest: the Windows versions supported, DPI awareness,
/// long paths, and the visual style of message boxes.
const MANIFEST: &str = "packaging/windows/gitk-rs.manifest";

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        windows_resources();
    }
}

fn windows_resources() {
    let root = std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR");
    let path = |file: &str| Path::new(&root).join(file).display().to_string();
    println!("cargo::rerun-if-changed={ICON}");
    println!("cargo::rerun-if-changed={MANIFEST}");
    let mut resources = winresource::WindowsResource::new();
    resources
        .set_manifest_file(&path(MANIFEST))
        // What Task Manager and "Open with" call the program.
        .set("FileDescription", "gitk-rs")
        .set("ProductName", "gitk-rs")
        .set(
            "LegalCopyright",
            "2026 The gitk-rs authors. GPL-2.0-or-later.",
        );
    // A checkout without Git LFS has the icon's pointer file instead (and the
    // window has no icon either: see `ui::window_icon`).
    if std::fs::read(path(ICON)).is_ok_and(|data| data.starts_with(&[0, 0, 1, 0])) {
        resources.set_icon(&path(ICON));
    } else {
        println!("cargo::warning={ICON} is not an icon (no Git LFS?): building without it");
    }
    if let Err(e) = resources.compile() {
        panic!("cannot compile the Windows resources: {e}");
    }
}
