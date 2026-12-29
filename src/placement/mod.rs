//! Where the main window opens, and its size and pane layout between
//! sessions.
//!
//! The window opens on the monitor the command was started from: the monitor
//! of the window that has the focus (the terminal), or else the one under the
//! pointer. Its last size and position are restored when they still fit:
//!
//! - on the monitor it was closed on, it opens where it was;
//! - on another monitor, it opens at the same place relative to that monitor;
//! - if the monitor it was closed on is gone, it opens centred, and at the
//!   default size if the old one does not fit.
//!
//! The pane layout is kept as fractions of the window, so it also fits a
//! window of another size.
//!
//! Positions can only be chosen on X11 (including WSLg). On Wayland the
//! compositor places windows itself, usually on the monitor with the focus.
//! On Windows and macOS, eframe puts the window back where it was.

// Without X11, only the pane layout and the window's size are tracked here.
#![cfg_attr(
    not(all(unix, not(target_vendor = "apple"), not(target_os = "android"))),
    allow(dead_code)
)]

#[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
pub mod keep_size;
#[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
pub mod wslg;
#[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
pub mod x11;

use std::time::{Duration, Instant};

use eframe::egui;
use serde::{Deserialize, Serialize};

/// Key under which the window state is stored.
pub const STORAGE_KEY: &str = "gitk-rs/window";

/// Default inner size of the window, in points.
pub const DEFAULT_SIZE: [f32; 2] = [1200.0, 850.0];

/// Smallest inner size of the window, in points.
pub const MIN_SIZE: [f32; 2] = [500.0, 400.0];

/// Room left for the window frame (title bar and borders) when fitting a
/// window into a monitor, in pixels.
const FRAME: i32 = 40;

/// A rectangle in physical pixels (X11 root window coordinates).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PxRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl PxRect {
    #[must_use]
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    #[must_use]
    pub fn center(&self) -> (i32, i32) {
        (self.x + self.w / 2, self.y + self.h / 2)
    }

    #[must_use]
    pub fn contains(&self, (x, y): (i32, i32)) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
}

/// A monitor of the desktop.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Monitor {
    pub rect: PxRect,
    pub primary: bool,
    /// The scale factor winit gives windows on it.
    pub scale: f32,
}

/// The window as it was when gitk-rs last closed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowState {
    /// The position to ask for to put the window (not maximized) back where
    /// it was: the top left corner of its frame, in pixels, if known.
    pub pos: Option<(i32, i32)>,
    /// Where the window manager put the client area relative to the
    /// position asked for (the frame's left and top edges), as measured.
    /// (What it says about its frame cannot be trusted: Weston, as in WSLg,
    /// counts the shadow around it.)
    pub frame: Option<(i32, i32)>,
    /// Inner size of the window (not maximized), in pixels.
    pub size: (i32, i32),
    /// The window's scale factor (pixels per point) when the state was
    /// saved.
    pub scale: f32,
    pub maximized: bool,
    /// The monitor the window was on.
    pub monitor: Option<PxRect>,
    /// Height of the commit list pane, as a fraction of the window's height.
    pub upper: f32,
    /// Width of the file list pane, as a fraction of the window's width.
    pub files: f32,
}

impl Default for WindowState {
    fn default() -> Self {
        Self {
            pos: None,
            frame: None,
            size: (DEFAULT_SIZE[0] as i32, DEFAULT_SIZE[1] as i32),
            scale: 1.0,
            maximized: false,
            monitor: None,
            upper: 0.45,
            files: 0.3,
        }
    }
}

impl WindowState {
    /// Clamps values that would make the window or a pane unusable.
    pub fn sanitize(&mut self) {
        if !(self.scale.is_finite() && (0.25..=8.0).contains(&self.scale)) {
            self.scale = 1.0;
        }
        // A window smaller than it can be made was not left so by the user
        // (gitk-rs 0.7.1 and earlier could shrink it: see `keep_size`):
        // it opens as if for the first time.
        let least = MIN_SIZE.map(|v| (v * self.scale.min(1.0)) as i32);
        if self.size.0 < least[0] || self.size.1 < least[1] {
            self.size = DEFAULT_SIZE.map(|v| (v * self.scale).round() as i32).into();
            self.pos = None;
        }
        self.size = (self.size.0.min(32_000), self.size.1.min(32_000));
        let fraction = |f: f32, default: f32| {
            if f.is_finite() {
                f.clamp(0.1, 0.9)
            } else {
                default
            }
        };
        self.frame = self
            .frame
            .filter(|&(l, t)| l.abs() <= MAX_FRAME && t.abs() <= MAX_FRAME);
        let default = Self::default();
        self.upper = fraction(self.upper, default.upper);
        self.files = fraction(self.files, default.files);
    }
}

/// Where and how big the window opens, in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    /// Outer position; `None` lets the window manager choose.
    pub pos: Option<(i32, i32)>,
    /// Inner size.
    pub size: (i32, i32),
    pub maximized: bool,
    /// The scale factor of the monitor it opens on.
    pub scale: f32,
}

/// Chooses the window's placement from the saved state, the monitors and the
/// point the command was started from (`origin`).
#[must_use]
pub fn place(saved: &WindowState, monitors: &[Monitor], origin: Option<(i32, i32)>) -> Placement {
    // The monitor the window was closed on, if it is still there.
    let previous = saved
        .monitor
        .and_then(|r| monitors.iter().find(|m| m.rect == r));
    let target = origin
        .and_then(|p| monitors.iter().find(|m| m.rect.contains(p)))
        .or(previous)
        .or_else(|| monitors.iter().find(|m| m.primary))
        .or(monitors.first());
    let Some(target) = target else {
        return Placement {
            pos: None,
            size: saved.size,
            maximized: saved.maximized,
            scale: saved.scale,
        };
    };
    let area = target.rect;
    // Sizes in pixels at the target's scale: on another monitor, the window
    // keeps its size in points, as winit does when it is moved there.
    let scale = target.scale;
    let to_target = |(w, h): (f32, f32), s: f32| ((w * s).round() as i32, (h * s).round() as i32);
    let default_size = to_target(DEFAULT_SIZE.into(), scale);
    let saved_size = if previous.is_some_and(|p| p.rect == area) {
        saved.size
    } else {
        let (w, h) = saved.size;
        to_target((w as f32, h as f32), scale / saved.scale)
    };
    let least = to_target(MIN_SIZE.into(), scale);
    let saved_size = (saved_size.0.max(least.0), saved_size.1.max(least.1));
    let fits = |(w, h): (i32, i32)| w <= area.w && h + FRAME <= area.h;
    let clamped = |(w, h): (i32, i32)| (w.min(area.w), h.min(area.h - FRAME));
    let fitted = |(w, h): (i32, i32)| (w.min(area.w * 9 / 10), h.min(area.h * 9 / 10 - FRAME));
    let (pos, size) = match (saved.pos, previous) {
        // Where it was, as far as it still fits.
        (Some(pos), Some(prev)) if prev.rect == area => (pos, clamped(saved_size)),
        // At the same place on another monitor that is still connected.
        (Some((x, y)), Some(prev)) if fits(saved_size) => (
            (x - prev.rect.x + area.x, y - prev.rect.y + area.y),
            saved_size,
        ),
        // Centred, at the old size if it fits.
        _ => {
            let size = if saved.pos.is_some() && fits(saved_size) {
                saved_size
            } else {
                fitted(default_size)
            };
            let centred = (
                area.x + (area.w - size.0) / 2,
                area.y + (area.h - size.1 - FRAME) / 2,
            );
            (centred, size)
        }
    };
    Placement {
        pos: Some(keep_inside(pos, size, area)),
        size,
        maximized: saved.maximized,
        scale,
    }
}

/// Moves a window at `pos` of inner size `size` so that it lies within
/// `area`, its title bar first.
fn keep_inside((x, y): (i32, i32), (w, h): (i32, i32), area: PxRect) -> (i32, i32) {
    let x = x.min(area.x + area.w - w).max(area.x);
    let y = y.min(area.y + area.h - h - FRAME).max(area.y);
    (x, y)
}

/// The monitor containing the centre of the window at `pos` of size `size`.
#[must_use]
pub fn monitor_of(monitors: &[Monitor], (x, y): (i32, i32), (w, h): (i32, i32)) -> Option<PxRect> {
    let centre = (x + w / 2, y + h / 2);
    monitors
        .iter()
        .find(|m| m.rect.contains(centre))
        .map(|m| m.rect)
}

/// What is known about an X11 desktop at startup.
#[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
#[derive(Debug)]
pub struct Probe {
    desktop: x11::Desktop,
    monitors: Vec<Monitor>,
    /// Under WSLg with several monitors: the question to Windows.
    windows: Option<wslg::Query>,
    wslg: bool,
}

#[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
impl Probe {
    /// Reads the monitors and, under WSLg, starts asking Windows where the
    /// command was started from. `None` if there is no X11 display.
    #[must_use]
    pub fn start(wslg: bool) -> Option<Self> {
        let desktop = x11::Desktop::connect()?;
        let monitors = desktop.monitors();
        log::debug!("monitors: {monitors:?}");
        let windows = (wslg && monitors.len() > 1).then(wslg::Query::start);
        Some(Self {
            desktop,
            monitors,
            windows,
            wslg,
        })
    }

    /// The monitors, the point the command was started from, and the scale
    /// factor winit will give the new window, if known.
    #[must_use]
    pub fn finish(self) -> Desktop {
        let origin = match self.windows {
            Some(query) => query.origin(&self.monitors),
            // X11 does not know where Windows' windows are.
            None if self.wslg => None,
            None => self.desktop.origin(),
        };
        let scale = self.desktop.new_window_scale();
        log::debug!("started from {origin:?}; a new window gets scale factor {scale:?}");
        Desktop {
            monitors: self.monitors,
            origin,
            scale: Some(scale),
        }
    }
}

/// The desktop the window opens on.
#[derive(Debug, Default)]
pub struct Desktop {
    pub monitors: Vec<Monitor>,
    /// The point the command was started from.
    pub origin: Option<(i32, i32)>,
    /// The scale factor of the new window, which turns its position from
    /// points into pixels.
    pub scale: Option<f32>,
}

/// The largest frame edge believed when measuring the frame (anything more
/// means the window manager put the window somewhere else).
const MAX_FRAME: i32 = 200;

/// How long after startup the window manager may take to frame the window.
const FRAMING_TIME: Duration = Duration::from_secs(5);

/// How long after startup the window may take to get the expected scale
/// factor, before it is maximized anyway.
const SCALING_TIME: Duration = Duration::from_secs(1);

/// Follows the window and the panes during the session, for saving.
#[derive(Debug)]
pub struct Tracker {
    pub state: WindowState,
    monitors: Vec<Monitor>,
    /// The window size the pane fractions were last applied to.
    applied_for: Option<egui::Vec2>,
    started: Instant,
    /// Where the window was asked to be, until checked on the first frame.
    placed_at: Option<(i32, i32)>,
    /// Where the window was asked to be, until the window manager has
    /// framed it, to measure the frame.
    framing: Option<(i32, i32)>,
    /// The scale factor to wait for before maximizing the window.
    maximize: Option<f32>,
    /// The scale factor the window's smallest size was last set for.
    min_size_for: Option<f32>,
    /// The window has no frame: gitk-rs draws its title bar.
    pub undecorated: bool,
    /// The window has a clear rim, which resizes it and shows its shadow:
    /// see `ui::title_bar::RIM`.
    pub rim: bool,
    /// Hide (unmap) the window as it closes. Under WSLg a closed window stays
    /// on the screen, frozen, for about a second (whatever the application),
    /// while a hidden one leaves it at once. (Minimizing it did too, but left
    /// its taskbar button behind for a while after gitk-rs had exited: with
    /// several gitk-rs windows open, closing them seemed not to work.)
    pub hide_on_close: bool,
}

impl Tracker {
    /// `placement`: where the window was placed, if it was.
    #[must_use]
    pub fn new(state: WindowState, monitors: Vec<Monitor>, placement: Option<&Placement>) -> Self {
        let placed_at = placement.and_then(|p| p.pos);
        Self {
            state,
            monitors,
            applied_for: None,
            started: Instant::now(),
            placed_at,
            framing: placed_at,
            maximize: placement.filter(|p| p.maximized).map(|p| p.scale),
            min_size_for: None,
            undecorated: false,
            rim: false,
            hide_on_close: false,
        }
    }

    /// For a window without a frame (gitk-rs draws its title bar): its
    /// position is its client area's.
    pub fn set_undecorated(&mut self) {
        self.undecorated = true;
        self.state.frame = Some((0, 0));
        self.framing = None;
    }

    /// Whether to maximize the window now: it opens unmaximized, and is
    /// maximized once it has the scale factor of the monitor it is on.
    /// (winit first gives it the scale factor it guesses, and when that
    /// turns out wrong, it scales the window, even maximized, past the
    /// edges of the monitor.)
    pub fn maximize_now(&mut self, info: &egui::ViewportInfo) -> bool {
        let Some(scale) = self.maximize else {
            return false;
        };
        let scaled = info
            .native_pixels_per_point
            .is_some_and(|s| (s - scale).abs() < 1e-3);
        if !scaled && self.started.elapsed() < SCALING_TIME {
            return false;
        }
        self.maximize = None;
        true
    }

    /// Whether the window is still to be maximized.
    #[must_use]
    pub fn maximizing(&self) -> bool {
        self.maximize.is_some()
    }

    /// Whether to set the window's smallest size again: winit keeps it in
    /// pixels when the scale factor changes.
    pub fn min_size_outdated(&mut self, info: &egui::ViewportInfo) -> bool {
        let scale = info.native_pixels_per_point;
        let before = std::mem::replace(&mut self.min_size_for, scale);
        before.is_some() && scale.is_some() && before != scale
    }

    /// On the first frame: where to move the window if it was not created
    /// where it was asked to be (because its position, given in points, was
    /// turned into pixels with another scale factor than expected).
    pub fn misplaced(
        &mut self,
        info: &egui::ViewportInfo,
        pixels_per_point: f32,
    ) -> Option<egui::Pos2> {
        // Not framed yet, the window is where it was created.
        let created = info.inner_rect?.min * pixels_per_point;
        let (x, y) = self.placed_at.take()?;
        let off = (created.x - x as f32).abs() > 1.0 || (created.y - y as f32).abs() > 1.0;
        off.then(|| {
            log::debug!("window created at {created:?} instead of ({x}, {y}): moving it");
            self.framing = None;
            egui::pos2(x as f32, y as f32) / pixels_per_point
        })
    }

    /// Records the window's size, position and monitor (each frame). The
    /// client area's position is reliable, unlike the frame's.
    pub fn observe_window(&mut self, info: &egui::ViewportInfo, pixels_per_point: f32) {
        if info.minimized == Some(true) || info.fullscreen == Some(true) {
            return;
        }
        let maximized = info.maximized == Some(true);
        self.state.maximized = maximized || self.maximizing();
        let Some(inner) = info.inner_rect.filter(|_| !maximized) else {
            // Keep the size and position to restore when unmaximized.
            return;
        };
        let px = |v: f32| (v * pixels_per_point).round() as i32;
        self.state.size = (px(inner.width()), px(inner.height()));
        // Without egui's zoom (Ctrl-+), which is not the monitor's.
        self.state.scale = info.native_pixels_per_point.unwrap_or(pixels_per_point);
        let (x, y) = (px(inner.min.x), px(inner.min.y));
        if let Some((rx, ry)) = self.framing {
            let frame = (x - rx, y - ry);
            if self.started.elapsed() > FRAMING_TIME {
                self.framing = None;
            } else if frame != (0, 0) && frame.0.abs() <= MAX_FRAME && frame.1.abs() <= MAX_FRAME {
                // The window manager has framed the window. (While doing so,
                // Weston puts it far off the screen for a moment.)
                log::debug!("window frame: {frame:?}");
                self.framing = None;
                self.state.frame = Some(frame);
            }
        }
        let (left, top) = self.state.frame.unwrap_or_default();
        self.state.pos = Some((x - left, y - top));
        self.state.monitor = monitor_of(&self.monitors, (x, y), self.state.size);
    }

    /// The pane sizes to impose this frame, `(commit list height, file list
    /// width)`: the saved fractions of the window, whenever its size changed
    /// (and on the first frame).
    pub fn pane_sizes(&mut self, window: egui::Vec2) -> Option<(f32, f32)> {
        if self.applied_for == Some(window) {
            return None;
        }
        self.applied_for = Some(window);
        Some((self.state.upper * window.y, self.state.files * window.x))
    }

    /// Records the pane sizes after the user dragged a divider.
    pub fn observe_panes(&mut self, window: egui::Vec2, upper: f32, files: f32) {
        if window.x > 0.0 && window.y > 0.0 {
            self.state.upper = (upper / window.y).clamp(0.1, 0.9);
            self.state.files = (files / window.x).clamp(0.1, 0.9);
        }
    }
}

/// Reads the saved window state from eframe's storage file, before eframe
/// opens it, so that the window can be created in the right place.
#[must_use]
pub fn load(app_id: &str) -> Option<WindowState> {
    let mut state: WindowState = stored(app_id, STORAGE_KEY)?;
    state.sanitize();
    Some(state)
}

/// Reads a value from eframe's storage file, before eframe opens it.
#[must_use]
pub fn stored<T: serde::de::DeserializeOwned>(app_id: &str, key: &str) -> Option<T> {
    let path = eframe::storage_dir(app_id)?.join("app.ron");
    let text = std::fs::read_to_string(path).ok()?;
    let entries: std::collections::HashMap<String, String> = ron::from_str(&text).ok()?;
    ron::from_str(entries.get(key)?).ok()
}

/// eframe's own record of the window, which it restores even when it does not
/// save it (`persist_window: false`), overriding the position and size asked
/// for. gitk-rs 0.2 and earlier saved it.
const EFRAME_WINDOW_KEY: &str = "window";

/// Removes eframe's record of the window from its storage file, before eframe
/// opens it, when gitk-rs places the window itself.
pub fn forget_eframe_window(app_id: &str) {
    let Some(path) = eframe::storage_dir(app_id).map(|d| d.join("app.ron")) else {
        return;
    };
    let Ok(text) = std::fs::read_to_string(&path) else {
        return;
    };
    let Some(text) = without_eframe_window(&text) else {
        return;
    };
    log::debug!("forgetting eframe's saved window geometry");
    // Replaced in one step, so that the file is never seen half written.
    let tmp = path.with_extension("ron.tmp");
    let written = std::fs::write(&tmp, text).and_then(|()| std::fs::rename(&tmp, &path));
    if let Err(e) = written {
        log::warn!("cannot update {}: {e}", path.display());
        let _ = std::fs::remove_file(&tmp);
    }
}

/// eframe's storage file without its record of the window, if it has one.
fn without_eframe_window(text: &str) -> Option<String> {
    let mut entries: std::collections::HashMap<String, String> = ron::from_str(text).ok()?;
    entries.remove(EFRAME_WINDOW_KEY)?;
    ron::ser::to_string_pretty(&entries, ron::ser::PrettyConfig::default()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEFT: PxRect = PxRect {
        x: 0,
        y: 0,
        w: 1920,
        h: 1200,
    };
    const RIGHT: PxRect = PxRect {
        x: 1920,
        y: 0,
        w: 1920,
        h: 1080,
    };

    fn monitors() -> Vec<Monitor> {
        vec![
            Monitor {
                rect: LEFT,
                primary: true,
                scale: 1.0,
            },
            Monitor {
                rect: RIGHT,
                primary: false,
                scale: 1.0,
            },
        ]
    }

    fn saved_on_left() -> WindowState {
        WindowState {
            pos: Some((300, 100)),
            size: (1280, 840),
            monitor: Some(LEFT),
            ..WindowState::default()
        }
    }

    #[test]
    fn restores_on_the_same_monitor() {
        let p = place(&saved_on_left(), &monitors(), Some((500, 500)));
        assert_eq!(p.pos, Some((300, 100)));
        assert_eq!(p.size, (1280, 840));
    }

    #[test]
    fn follows_the_origin_to_another_monitor() {
        let p = place(&saved_on_left(), &monitors(), Some((2500, 300)));
        assert_eq!(p.pos, Some((1920 + 300, 100)));
        assert_eq!(p.size, (1280, 840));
    }

    #[test]
    fn without_origin_stays_on_its_monitor() {
        let mut saved = saved_on_left();
        saved.pos = Some((2000, 50));
        saved.monitor = Some(RIGHT);
        let p = place(&saved, &monitors(), None);
        assert_eq!(p.pos, Some((2000, 50)));
    }

    #[test]
    fn centres_when_its_monitor_is_gone() {
        let mut saved = saved_on_left();
        saved.pos = Some((4000, 100));
        saved.monitor = Some(PxRect::new(3840, 0, 2560, 1440));
        let p = place(&saved, &monitors(), Some((100, 100)));
        assert_eq!(p.size, (1280, 840));
        assert_eq!(p.pos, Some(((1920 - 1280) / 2, (1200 - 840 - FRAME) / 2)));
    }

    #[test]
    fn too_big_for_the_new_monitor_resets_the_size() {
        let mut saved = saved_on_left();
        saved.size = (1900, 1150);
        let p = place(&saved, &monitors(), Some((2500, 300)));
        assert!(p.size.0 <= RIGHT.w && p.size.1 + FRAME <= RIGHT.h);
        let (x, y) = p.pos.unwrap();
        assert!(RIGHT.contains((x, y)));
        assert!(x + p.size.0 <= RIGHT.x + RIGHT.w);
    }

    #[test]
    fn keeps_the_title_bar_on_screen() {
        let mut saved = saved_on_left();
        saved.pos = Some((-200, -30));
        let p = place(&saved, &monitors(), None);
        assert_eq!(p.pos, Some((0, 0)));
    }

    #[test]
    fn first_start_is_centred_on_the_origin_monitor() {
        let p = place(&WindowState::default(), &monitors(), Some((3000, 500)));
        assert_eq!(p.size, (1200, 850));
        assert_eq!(p.pos, Some((1920 + 360, (1080 - 850 - FRAME) / 2)));
    }

    #[test]
    fn keeps_the_size_in_points_on_a_monitor_of_another_scale() {
        let mut monitors = monitors();
        monitors[1].scale = 13.0 / 12.0;
        let mut saved = saved_on_left();
        saved.size = (1200, 780);
        let p = place(&saved, &monitors, Some((2500, 300)));
        assert_eq!(p.size, (1300, 845));
        assert!((p.scale - 13.0 / 12.0).abs() < f32::EPSILON);
        let p = place(&WindowState::default(), &monitors, Some((2500, 300)));
        assert_eq!(p.size, (1300, 921));
    }

    #[test]
    fn without_monitors_the_window_manager_decides() {
        let p = place(&saved_on_left(), &[], Some((10, 10)));
        assert_eq!(p.pos, None);
        assert_eq!(p.size, (1280, 840));
    }

    #[test]
    fn maximized_stays_maximized() {
        let mut saved = saved_on_left();
        saved.maximized = true;
        assert!(place(&saved, &monitors(), Some((2500, 300))).maximized);
    }

    fn placed_at(pos: (i32, i32)) -> Placement {
        Placement {
            pos: Some(pos),
            size: (1200, 800),
            maximized: false,
            scale: 1.0,
        }
    }

    #[test]
    fn maximizes_once_the_scale_is_right() {
        let placement = Placement {
            maximized: true,
            scale: 2.0,
            ..placed_at((100, 100))
        };
        let mut tracker = Tracker::new(WindowState::default(), monitors(), Some(&placement));
        let mut info = window_at(100.0, 100.0);
        assert!(!tracker.maximize_now(&info));
        tracker.observe_window(&info, 1.0);
        assert!(tracker.state.maximized, "saved as maximized meanwhile");
        info.native_pixels_per_point = Some(2.0);
        assert!(tracker.maximize_now(&info));
        assert!(!tracker.maximize_now(&info), "only once");
    }

    fn window_at(x: f32, y: f32) -> egui::ViewportInfo {
        egui::ViewportInfo {
            inner_rect: Some(egui::Rect::from_min_size(
                egui::pos2(x, y),
                egui::vec2(1200.0, 800.0),
            )),
            native_pixels_per_point: Some(1.0),
            ..Default::default()
        }
    }

    #[test]
    fn measures_the_frame_and_saves_the_position_to_ask_for() {
        let mut tracker = Tracker::new(
            WindowState::default(),
            monitors(),
            Some(&placed_at((100, 100))),
        );
        assert_eq!(tracker.misplaced(&window_at(100.0, 100.0), 1.0), None);
        tracker.observe_window(&window_at(100.0, 100.0), 1.0);
        // Framed by the window manager.
        tracker.observe_window(&window_at(106.0, 127.0), 1.0);
        assert_eq!(tracker.state.frame, Some((6, 27)));
        assert_eq!(tracker.state.pos, Some((100, 100)));
        // Moved by the user.
        tracker.observe_window(&window_at(306.0, 227.0), 1.0);
        assert_eq!(tracker.state.frame, Some((6, 27)));
        assert_eq!(tracker.state.pos, Some((300, 200)));
        assert_eq!(tracker.state.monitor, Some(LEFT));
    }

    #[test]
    fn ignores_positions_far_from_the_one_asked_for() {
        let mut tracker = Tracker::new(
            WindowState::default(),
            monitors(),
            Some(&placed_at((100, 100))),
        );
        tracker.observe_window(&window_at(-32730.0, -32709.0), 1.0);
        tracker.observe_window(&window_at(2000.0, 100.0), 1.0);
        assert_eq!(tracker.state.frame, None);
        assert_eq!(tracker.state.pos, Some((2000, 100)));
        // Off the screen for a moment while being framed.
        tracker.observe_window(&window_at(106.0, 127.0), 1.0);
        assert_eq!(tracker.state.frame, Some((6, 27)));
    }

    #[test]
    fn moves_a_window_created_elsewhere() {
        let mut tracker = Tracker::new(
            WindowState::default(),
            monitors(),
            Some(&placed_at((2230, 59))),
        );
        let moved = tracker.misplaced(&window_at(2058.0, 54.0), 1.0);
        assert_eq!(moved, Some(egui::pos2(2230.0, 59.0)));
        // Only on the first frame, and without measuring the frame then.
        assert_eq!(tracker.misplaced(&window_at(2058.0, 54.0), 1.0), None);
        tracker.observe_window(&window_at(2236.0, 86.0), 1.0);
        assert_eq!(tracker.state.frame, None);
    }

    #[test]
    fn sanitize_fixes_fractions_and_scale() {
        let mut s = WindowState {
            upper: f32::NAN,
            files: 2.0,
            scale: 0.0,
            ..WindowState::default()
        };
        s.sanitize();
        assert!((s.upper - 0.45).abs() < f32::EPSILON);
        assert!((s.files - 0.9).abs() < f32::EPSILON);
        assert!((s.scale - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn a_shrunken_window_opens_as_if_for_the_first_time() {
        let mut saved = WindowState {
            pos: Some((0, 0)),
            size: (238, 169),
            scale: 1.5,
            monitor: Some(LEFT),
            ..WindowState::default()
        };
        saved.sanitize();
        let p = place(&saved, &monitors(), Some((100, 100)));
        assert_eq!(p.size, (1200, 850));
        assert_eq!(p.pos, Some((360, (1200 - 850 - FRAME) / 2)));
        // The smallest window the user can make is kept.
        let mut saved = saved_on_left();
        saved.size = (500, 400);
        saved.sanitize();
        assert_eq!(saved.pos, Some((300, 100)));
        assert_eq!(saved.size, (500, 400));
    }

    #[test]
    fn opens_no_smaller_than_the_smallest_size() {
        let mut saved = saved_on_left();
        saved.size = (600, 450);
        saved.scale = 1.5;
        // 400x300 points: too small for the other monitor, of scale 1.
        let p = place(&saved, &monitors(), Some((2500, 300)));
        assert_eq!(p.size, (500, 400));
    }

    #[test]
    fn sets_the_smallest_size_again_for_another_scale() {
        let mut tracker = Tracker::new(WindowState::default(), monitors(), None);
        let mut info = window_at(100.0, 100.0);
        assert!(!tracker.min_size_outdated(&info), "just created with it");
        assert!(!tracker.min_size_outdated(&info));
        info.native_pixels_per_point = Some(1.5);
        assert!(tracker.min_size_outdated(&info));
        assert!(!tracker.min_size_outdated(&info), "only once");
    }

    #[test]
    fn forgets_eframes_window_record() {
        let text = r#"{
    "window": "(normal_geometry:(outer_position_pixels:Some((x:59.0,y:-24.0))))",
    "gitk-rs/window": "(pos:Some((2178,64)))",
    "egui": "()",
}"#;
        let kept = without_eframe_window(text).expect("has a window record");
        let entries: std::collections::HashMap<String, String> = ron::from_str(&kept).unwrap();
        let mut keys: Vec<_> = entries.keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(keys, ["egui", "gitk-rs/window"]);
        assert_eq!(entries["gitk-rs/window"], "(pos:Some((2178,64)))");
        assert_eq!(without_eframe_window(&kept), None, "nothing to remove");
    }
}
