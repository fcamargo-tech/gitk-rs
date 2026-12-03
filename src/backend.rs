//! Choice of the windowing system (X11 or Wayland) on Linux and the BSDs.
//!
//! winit prefers Wayland when both are available. Under WSLg that is a poor
//! choice: Wayland windows draw their own title bar and shadow, and WSLg's
//! compositor leaves the old shadow on screen when such a window is
//! maximized. X11 windows get native Windows title bars instead, as the
//! Tcl/Tk gitk does, so gitk-rs uses X11 there.

use std::path::Path;

use winit::platform::wayland::EventLoopBuilderExtWayland as _;
use winit::platform::x11::EventLoopBuilderExtX11 as _;

/// Environment variable that forces a backend: `x11` or `wayland`.
pub const ENV_VAR: &str = "GITK_RS_BACKEND";

/// A windowing system winit can use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    X11,
    Wayland,
}

/// Picks the backend from `forced` (the value of [`ENV_VAR`]), whether we run
/// under WSLg and whether an X11 display is available. `None` lets winit
/// decide.
#[must_use]
pub fn choose(forced: Option<&str>, wslg: bool, x11_display: bool) -> Option<Backend> {
    match forced.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("x11") => return Some(Backend::X11),
        Some("wayland") => return Some(Backend::Wayland),
        None | Some("" | "auto") => {}
        Some(other) => log::warn!("ignoring {ENV_VAR}={other}: expected x11 or wayland"),
    }
    (wslg && x11_display).then_some(Backend::X11)
}

/// The eframe hook selecting the backend chosen from the environment, if any.
#[must_use]
pub fn event_loop_hook() -> Option<eframe::EventLoopBuilderHook> {
    let forced = std::env::var(ENV_VAR).ok();
    let wslg = Path::new("/mnt/wslg").is_dir();
    let x11_display = std::env::var_os("DISPLAY").is_some_and(|d| !d.is_empty());
    let backend = choose(forced.as_deref(), wslg, x11_display)?;
    log::info!("using the {backend:?} backend");
    Some(Box::new(move |builder| match backend {
        Backend::X11 => {
            builder.with_x11();
        }
        Backend::Wayland => {
            builder.with_wayland();
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wslg_prefers_x11() {
        assert_eq!(choose(None, true, true), Some(Backend::X11));
        assert_eq!(choose(None, true, false), None, "no X server");
        assert_eq!(choose(None, false, true), None, "winit decides");
    }

    #[test]
    fn environment_overrides() {
        assert_eq!(choose(Some("wayland"), true, true), Some(Backend::Wayland));
        assert_eq!(choose(Some(" X11 "), false, false), Some(Backend::X11));
        assert_eq!(choose(Some("auto"), true, true), Some(Backend::X11));
        assert_eq!(choose(Some("bogus"), false, true), None);
    }
}
