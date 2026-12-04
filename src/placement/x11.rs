//! The monitors of an X11 desktop and the point the command was started
//! from, read with a short-lived connection before the window exists; and
//! under WSLg, the window type that keeps WSLg's shadow off the window.
//!
//! winit gives the window's position in points, and turns it into pixels
//! with a scale factor of its own choosing, so that choice is repeated here
//! (see `winit::platform_impl::linux::x11::util::randr`).

use x11rb::connection::{Connection as _, RequestConnection as _};
use x11rb::protocol::randr::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{Atom, AtomEnum, ConnectionExt as _, PropMode, Window};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

use super::{Monitor, PxRect};

/// A connection to the X server named by `DISPLAY`.
#[derive(Debug)]
pub struct Desktop {
    conn: RustConnection,
    screen: usize,
    root: Window,
}

impl Desktop {
    #[must_use]
    pub fn connect() -> Option<Self> {
        let (conn, screen) = x11rb::connect(None)
            .inspect_err(|e| log::info!("cannot connect to X11: {e}"))
            .ok()?;
        let root = conn.setup().roots.get(screen)?.root;
        Some(Self { conn, screen, root })
    }

    /// The monitors, from RandR 1.5, or else the whole screen as one monitor,
    /// with the scale factor winit gives windows on each.
    #[must_use]
    pub fn monitors(&self) -> Vec<Monitor> {
        let winit = self.winit_monitors();
        let scale_at = |rect: PxRect| {
            winit
                .iter()
                .find(|(r, _)| r.contains(rect.center()))
                .map_or(1.0, |&(_, scale)| scale)
        };
        let monitors = self.randr_monitors().unwrap_or_default();
        if !monitors.is_empty() {
            return monitors
                .into_iter()
                .map(|(rect, primary)| Monitor {
                    rect,
                    primary,
                    scale: scale_at(rect),
                })
                .collect();
        }
        let Some(geometry) = self
            .conn
            .get_geometry(self.root)
            .ok()
            .and_then(|c| c.reply().ok())
        else {
            return Vec::new();
        };
        let rect = PxRect::new(0, 0, geometry.width.into(), geometry.height.into());
        vec![Monitor {
            rect,
            primary: true,
            scale: scale_at(rect),
        }]
    }

    /// The monitors' rectangles and whether each is the primary one.
    fn randr_monitors(&self) -> Option<Vec<(PxRect, bool)>> {
        self.conn
            .extension_information(randr::X11_EXTENSION_NAME)
            .ok()??;
        let version = self.conn.randr_query_version(1, 5).ok()?.reply().ok()?;
        if (version.major_version, version.minor_version) < (1, 5) {
            return None;
        }
        let reply = self
            .conn
            .randr_get_monitors(self.root, true)
            .ok()?
            .reply()
            .ok()?;
        Some(
            reply
                .monitors
                .iter()
                .map(|m| {
                    let rect = PxRect::new(m.x.into(), m.y.into(), m.width.into(), m.height.into());
                    (rect, m.primary)
                })
                .collect(),
        )
    }

    /// The monitors as winit sees them, in its order: each active CRTC's
    /// rectangle and the scale factor winit gives it.
    fn winit_monitors(&self) -> Vec<(PxRect, f32)> {
        let Some(resources) = self
            .conn
            .randr_get_screen_resources_current(self.root)
            .ok()
            .and_then(|c| c.reply().ok())
        else {
            return Vec::new();
        };
        let uniform = self.uniform_scale();
        resources
            .crtcs
            .iter()
            .filter_map(|&crtc| {
                let crtc = self
                    .conn
                    .randr_get_crtc_info(crtc, x11rb::CURRENT_TIME)
                    .ok()?
                    .reply()
                    .ok()?;
                if crtc.width == 0 || crtc.height == 0 {
                    return None;
                }
                let output = self
                    .conn
                    .randr_get_output_info(*crtc.outputs.first()?, x11rb::CURRENT_TIME)
                    .ok()?
                    .reply()
                    .ok()?;
                let rect = PxRect::new(
                    crtc.x.into(),
                    crtc.y.into(),
                    crtc.width.into(),
                    crtc.height.into(),
                );
                let scale = uniform
                    .unwrap_or_else(|| density_scale(rect, (output.mm_width, output.mm_height)));
                Some((rect, scale))
            })
            .collect()
    }

    /// The scale factor winit gives a new window, which turns its position
    /// into pixels. winit means to take the monitor under the pointer, but
    /// it reads the pointer's position in the wrong unit (16.16 fixed point
    /// as pixels), so it ends up with its first monitor.
    #[must_use]
    pub fn new_window_scale(&self) -> f32 {
        self.winit_monitors()
            .first()
            .map_or(1.0, |&(_, scale)| scale)
    }

    /// winit's scale factor when it is the same on every monitor: the
    /// `WINIT_X11_SCALE_FACTOR` variable, else `Xft.dpi` (from XSETTINGS or
    /// the X resources). `None` when it follows each monitor's density.
    fn uniform_scale(&self) -> Option<f32> {
        match std::env::var("WINIT_X11_SCALE_FACTOR").ok().as_deref() {
            Some(value) if value.eq_ignore_ascii_case("randr") => return None,
            None | Some("") => {}
            Some(value) => return value.parse().ok(),
        }
        self.xsettings_dpi()
            .or_else(|| self.xft_dpi())
            .map(|dpi| dpi / 96.0)
    }

    fn atom(&self, name: &[u8]) -> Option<Atom> {
        let atom = self.conn.intern_atom(true, name).ok()?.reply().ok()?.atom;
        (atom != x11rb::NONE).then_some(atom)
    }

    /// `Xft/DPI` from the XSETTINGS manager (as GNOME's), if one runs.
    fn xsettings_dpi(&self) -> Option<f32> {
        let selection = self.atom(format!("_XSETTINGS_S{}", self.screen).as_bytes())?;
        let owner = self
            .conn
            .get_selection_owner(selection)
            .ok()?
            .reply()
            .ok()?
            .owner;
        if owner == x11rb::NONE {
            return None;
        }
        let settings = self.atom(b"_XSETTINGS_SETTINGS")?;
        let reply = self
            .conn
            .get_property(false, owner, settings, settings, 0, 1 << 16)
            .ok()?
            .reply()
            .ok()?;
        xsettings_dpi(&reply.value)
    }

    /// `Xft.dpi` from the X resources (`xrdb`).
    fn xft_dpi(&self) -> Option<f32> {
        let reply = self
            .conn
            .get_property(
                false,
                self.root,
                AtomEnum::RESOURCE_MANAGER,
                AtomEnum::STRING,
                0,
                1 << 16,
            )
            .ok()?
            .reply()
            .ok()?;
        String::from_utf8_lossy(&reply.value)
            .lines()
            .find_map(|l| l.strip_prefix("Xft.dpi:"))
            .and_then(|v| v.trim().parse().ok())
    }

    /// The centre of the window that has the focus (`_NET_ACTIVE_WINDOW`,
    /// normally the terminal gitk-rs was started from), or else the pointer.
    #[must_use]
    pub fn origin(&self) -> Option<(i32, i32)> {
        self.active_window_centre().or_else(|| self.pointer())
    }

    fn active_window_centre(&self) -> Option<(i32, i32)> {
        let atom = self.atom(b"_NET_ACTIVE_WINDOW")?;
        let window = self
            .conn
            .get_property(false, self.root, atom, AtomEnum::WINDOW, 0, 1)
            .ok()?
            .reply()
            .ok()?
            .value32()?
            .next()
            .filter(|&w| w != x11rb::NONE && w != self.root)?;
        let geometry = self.conn.get_geometry(window).ok()?.reply().ok()?;
        let corner = self
            .conn
            .translate_coordinates(window, self.root, 0, 0)
            .ok()?
            .reply()
            .ok()?;
        Some((
            i32::from(corner.dst_x) + i32::from(geometry.width) / 2,
            i32::from(corner.dst_y) + i32::from(geometry.height) / 2,
        ))
    }

    /// Asks WSLg's window manager (Weston) not to draw its shadow around
    /// `window`, before the window is mapped. Weston draws none around a
    /// window whose types include `_KDE_NET_WM_WINDOW_TYPE_OVERRIDE`. Listed
    /// after `_NET_WM_WINDOW_TYPE_NORMAL`, the type Weston goes by, that
    /// type changes nothing else.
    pub fn hide_wslg_shadow(&self, window: Window) -> Option<()> {
        let atom = |name: &[u8]| Some(self.conn.intern_atom(false, name).ok()?.reply().ok()?.atom);
        let types = [
            atom(b"_NET_WM_WINDOW_TYPE_NORMAL")?,
            atom(b"_KDE_NET_WM_WINDOW_TYPE_OVERRIDE")?,
        ];
        let property = atom(b"_NET_WM_WINDOW_TYPE")?;
        self.conn
            .change_property32(PropMode::REPLACE, window, property, AtomEnum::ATOM, &types)
            .ok()?;
        self.conn.sync().ok()
    }

    fn pointer(&self) -> Option<(i32, i32)> {
        let reply = self.conn.query_pointer(self.root).ok()?.reply().ok()?;
        Some((reply.root_x.into(), reply.root_y.into()))
    }
}

/// winit's scale factor for a monitor without `Xft.dpi`: its pixel density
/// relative to 96 dpi, in steps of 1/12, at least 1.
fn density_scale(rect: PxRect, (w_mm, h_mm): (u32, u32)) -> f32 {
    if w_mm == 0 || h_mm == 0 {
        return 1.0;
    }
    let pixels = f64::from(rect.w) * f64::from(rect.h);
    let ppmm = (pixels / (f64::from(w_mm) * f64::from(h_mm))).sqrt();
    let scale = ((ppmm * (12.0 * 25.4 / 96.0)).round() / 12.0).max(1.0);
    if scale <= 20.0 { scale as f32 } else { 1.0 }
}

/// The `Xft/DPI` setting in an `_XSETTINGS_SETTINGS` property, in dots per
/// inch (the property holds 1024 times that).
fn xsettings_dpi(data: &[u8]) -> Option<f32> {
    let big_endian = match data.first()? {
        0 => false,
        1 => true,
        _ => return None,
    };
    let u16_at = |i: usize| {
        let b = [*data.get(i)?, *data.get(i + 1)?];
        Some(if big_endian {
            u16::from_be_bytes(b)
        } else {
            u16::from_le_bytes(b)
        })
    };
    let u32_at = |i: usize| {
        let b: [u8; 4] = data.get(i..i + 4)?.try_into().ok()?;
        Some(if big_endian {
            u32::from_be_bytes(b)
        } else {
            u32::from_le_bytes(b)
        })
    };
    let count = u32_at(8)?;
    let mut i = 12;
    for _ in 0..count {
        let kind = *data.get(i)?;
        let name_len = usize::from(u16_at(i + 2)?);
        let name = data.get(i + 4..i + 4 + name_len)?;
        // Type, padding, name length, name (padded) and last-change serial.
        i += 4 + name_len.next_multiple_of(4) + 4;
        match kind {
            0 if name == b"Xft/DPI" => return Some(u32_at(i)?.cast_signed() as f32 / 1024.0),
            0 => i += 4,
            1 => i += 4 + (u32_at(i)? as usize).next_multiple_of(4),
            2 => i += 8,
            _ => return None,
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scale(w: i32, h: i32, mm: (u32, u32)) -> f32 {
        density_scale(PxRect::new(0, 0, w, h), mm)
    }

    #[test]
    fn density_scale_follows_winit() {
        // WSLg's monitors, as xrandr shows them.
        assert!((scale(1920, 1200, (0, 0)) - 1.0).abs() < 1e-6);
        assert!((scale(1920, 1080, (480, 270)) - 13.0 / 12.0).abs() < 1e-6);
        assert!((scale(3840, 2160, (677, 381)) - 1.5).abs() < 1e-6);
        assert!((scale(1920, 1200, (508, 317)) - 1.0).abs() < 1e-6);
    }

    fn bytes(big_endian: bool, v: u32) -> [u8; 4] {
        if big_endian {
            v.to_be_bytes()
        } else {
            v.to_le_bytes()
        }
    }

    /// An `_XSETTINGS_SETTINGS` property holding the given settings.
    fn settings(big_endian: bool, entries: &[(u8, &[u8], &[u8])]) -> Vec<u8> {
        let mut data = vec![u8::from(big_endian), 0, 0, 0];
        data.extend(bytes(big_endian, 7)); // serial
        data.extend(bytes(big_endian, entries.len() as u32));
        for &(kind, name, value) in entries {
            data.extend([kind, 0]);
            let len = name.len() as u16;
            data.extend(if big_endian {
                len.to_be_bytes()
            } else {
                len.to_le_bytes()
            });
            data.extend(name);
            data.resize(data.len().next_multiple_of(4), 0);
            data.extend(bytes(big_endian, 0)); // last-change serial
            data.extend(value);
        }
        data
    }

    #[test]
    fn reads_the_dpi_from_xsettings() {
        for big_endian in [false, true] {
            let mut text = bytes(big_endian, 7).to_vec();
            text.extend(b"Adwaita\0");
            let data = settings(
                big_endian,
                &[
                    (1, b"Net/ThemeName", &text),
                    (2, b"Gtk/Color", &[0; 8]),
                    (0, b"Gtk/CursorThemeSize", &bytes(big_endian, 24)),
                    (0, b"Xft/DPI", &bytes(big_endian, 144 * 1024)),
                ],
            );
            assert_eq!(xsettings_dpi(&data), Some(144.0));
        }
        let data = settings(false, &[(0, b"Gtk/CursorThemeSize", &bytes(false, 24))]);
        assert_eq!(xsettings_dpi(&data), None);
        assert_eq!(xsettings_dpi(&[]), None);
    }
}
