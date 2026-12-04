//! Choice of the windowing system (X11 or Wayland) and of the OpenGL
//! renderer on Linux and the BSDs.
//!
//! winit prefers Wayland when both are available. Under WSLg that is a poor
//! choice: Wayland windows draw their own title bar and shadow, and WSLg's
//! compositor leaves the old shadow on screen when such a window is
//! maximized. X11 windows get native Windows title bars instead, as the
//! Tcl/Tk gitk does, so gitk-rs uses X11 there.
//!
//! WSLg's GPU path (Mesa's d3d12 driver) is also slow for egui: a frame takes
//! 30 to 60 ms, against about 2 ms with Mesa's software renderer, llvmpipe.
//! So under WSLg gitk-rs restarts itself with Mesa's software renderer.

use std::ffi::OsStr;
use std::path::Path;

use winit::platform::wayland::EventLoopBuilderExtWayland as _;
use winit::platform::x11::EventLoopBuilderExtX11 as _;

/// Environment variable that forces a backend: `x11` or `wayland`.
pub const ENV_VAR: &str = "GITK_RS_BACKEND";

/// Mesa's environment variable that selects its software renderer.
const SOFTWARE_GL_VAR: &str = "LIBGL_ALWAYS_SOFTWARE";

/// Mesa's environment variable that names the driver to use.
const GALLIUM_DRIVER_VAR: &str = "GALLIUM_DRIVER";

/// Whether gitk-rs runs under WSLg (Windows' Linux GUI support).
#[must_use]
pub fn is_wslg() -> bool {
    Path::new("/mnt/wslg").is_dir()
}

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

fn has_display(var: &str) -> bool {
    std::env::var_os(var).is_some_and(|d| !d.is_empty())
}

/// The backend chosen from the environment, if any.
fn from_environment() -> Option<Backend> {
    let forced = std::env::var(ENV_VAR).ok();
    choose(forced.as_deref(), is_wslg(), has_display("DISPLAY"))
}

/// Whether the window will be an X11 window: X11 was chosen, or winit, which
/// prefers Wayland, has no Wayland display to use.
#[must_use]
pub fn uses_x11() -> bool {
    match from_environment() {
        Some(backend) => backend == Backend::X11,
        None => !has_display("WAYLAND_DISPLAY") && has_display("DISPLAY"),
    }
}

/// The eframe hook selecting the backend chosen from the environment, if any.
#[must_use]
pub fn event_loop_hook() -> Option<eframe::EventLoopBuilderHook> {
    let backend = from_environment()?;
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

/// Whether to ask Mesa for its software renderer: under WSLg, unless Mesa's
/// renderer variables (`always_software`, `gallium_driver`) are already set.
#[must_use]
pub fn wants_software_gl(
    wslg: bool,
    always_software: Option<&OsStr>,
    gallium_driver: Option<&OsStr>,
) -> bool {
    wslg && always_software.is_none() && gallium_driver.is_none()
}

/// The environment variable that selects Mesa's software renderer, when
/// [`wants_software_gl`] here.
#[must_use]
pub fn software_gl_env() -> Option<(&'static str, &'static str)> {
    let always_software = std::env::var_os(SOFTWARE_GL_VAR);
    let gallium_driver = std::env::var_os(GALLIUM_DRIVER_VAR);
    wants_software_gl(
        is_wslg(),
        always_software.as_deref(),
        gallium_driver.as_deref(),
    )
    .then_some((SOFTWARE_GL_VAR, "1"))
}

/// Under WSLg, restarts gitk-rs with `LIBGL_ALWAYS_SOFTWARE=1`, so that Mesa
/// uses its software renderer. (Setting the variable in this process would
/// need `unsafe`.) `LIBGL_ALWAYS_SOFTWARE=0` keeps the GPU. Returns when no
/// restart is needed, or when it fails.
pub fn prefer_software_gl() {
    use std::os::unix::process::CommandExt as _;

    let Some((var, value)) = software_gl_env() else {
        return;
    };
    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(e) => {
            log::warn!("cannot restart with {SOFTWARE_GL_VAR}=1: {e}");
            return;
        }
    };
    log::info!("restarting with Mesa's software renderer; {SOFTWARE_GL_VAR}=0 selects the GPU");
    let mut args = std::env::args_os();
    let mut command = std::process::Command::new(exe);
    if let Some(arg0) = args.next() {
        command.arg0(arg0);
    }
    let error = command.args(args).env(var, value).exec();
    log::warn!("cannot restart with {SOFTWARE_GL_VAR}=1: {error}");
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

    #[test]
    fn wslg_prefers_software_gl() {
        assert!(wants_software_gl(true, None, None));
        assert!(!wants_software_gl(false, None, None), "not WSLg");
        let zero = Some(OsStr::new("0"));
        assert!(!wants_software_gl(true, zero, None), "GPU asked for");
        let d3d12 = Some(OsStr::new("d3d12"));
        assert!(!wants_software_gl(true, None, d3d12), "driver chosen");
    }
}
