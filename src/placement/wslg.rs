//! Under WSLg the terminal gitk-rs was started from is a Windows window,
//! which X11 knows nothing about (and X11's pointer position only follows the
//! mouse over Linux windows). So Windows is asked, through PowerShell, where
//! its foreground window and its monitors are. That takes about half a
//! second, so it runs while gitk-rs starts up.

use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use super::{Monitor, PxRect};

/// Prints the foreground window's rectangle and each monitor's, in physical
/// pixels (the thread is made per-monitor DPI aware), as
/// `window|monitor <left> <top> <right> <bottom>` lines.
const SCRIPT: &str = r#"$ProgressPreference = 'SilentlyContinue'
Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class GitkRsDesktop {
    public struct RECT { public int Left, Top, Right, Bottom; }
    delegate bool MonitorProc(IntPtr monitor, IntPtr dc, ref RECT rect, IntPtr data);
    [DllImport("user32.dll")] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr window, out RECT rect);
    [DllImport("user32.dll")] static extern bool EnumDisplayMonitors(IntPtr dc, IntPtr clip, MonitorProc proc, IntPtr data);
    public static string Query() {
        SetThreadDpiAwarenessContext(new IntPtr(-4));
        StringBuilder text = new StringBuilder();
        RECT w;
        if (GetWindowRect(GetForegroundWindow(), out w))
            text.AppendFormat("window {0} {1} {2} {3}\n", w.Left, w.Top, w.Right, w.Bottom);
        EnumDisplayMonitors(IntPtr.Zero, IntPtr.Zero, delegate (IntPtr m, IntPtr dc, ref RECT r, IntPtr d) {
            text.AppendFormat("monitor {0} {1} {2} {3}\n", r.Left, r.Top, r.Right, r.Bottom);
            return true;
        }, IntPtr.Zero);
        return text.ToString();
    }
}
"@
[GitkRsDesktop]::Query()
"#;

/// Where PowerShell is when WSL's Windows interop puts it on the `PATH`.
const POWERSHELL: &str = "powershell.exe";

/// Where it usually is otherwise.
const POWERSHELL_PATH: &str = "/mnt/c/Windows/System32/WindowsPowerShell/v1.0/powershell.exe";

/// The longest wait for Windows' answer (PowerShell's first start can be
/// slow).
const TIMEOUT: Duration = Duration::from_secs(2);

/// Windows' answer: the foreground window and the monitors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostDesktop {
    pub window: PxRect,
    pub monitors: Vec<PxRect>,
}

/// A query to Windows running in the background.
#[derive(Debug)]
pub struct Query {
    started: Instant,
    rx: Receiver<Option<HostDesktop>>,
}

impl Query {
    /// Starts asking Windows.
    #[must_use]
    pub fn start() -> Self {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(run());
        });
        Self {
            started: Instant::now(),
            rx,
        }
    }

    /// Waits for the answer (up to a time limit) and returns the centre of
    /// Windows' foreground window in X11 coordinates.
    #[must_use]
    pub fn origin(self, monitors: &[Monitor]) -> Option<(i32, i32)> {
        let left = TIMEOUT.saturating_sub(self.started.elapsed());
        let Ok(host) = self.rx.recv_timeout(left) else {
            log::info!("Windows did not say where its foreground window is in time");
            return None;
        };
        let host = host?;
        log::debug!(
            "Windows' foreground window: {host:?} (after {:?})",
            self.started.elapsed()
        );
        to_x11(&host, monitors)
    }
}

fn run() -> Option<HostDesktop> {
    let program = if Path::new(POWERSHELL_PATH).is_file() {
        POWERSHELL_PATH
    } else {
        POWERSHELL
    };
    let output = Command::new(program)
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-EncodedCommand",
        ])
        .arg(encode_command(SCRIPT))
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .inspect_err(|e| log::info!("cannot run {program}: {e}"))
        .ok()?;
    parse(&String::from_utf8_lossy(&output.stdout))
}

/// PowerShell's `-EncodedCommand` argument: base64 of the UTF-16LE script,
/// which survives being passed to a Windows program unquoted.
fn encode_command(script: &str) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let bytes: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, &b)| n | (u32::from(b) << (16 - 8 * i)));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(char::from(ALPHABET[((n >> (18 - 6 * i)) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Reads the script's output.
fn parse(text: &str) -> Option<HostDesktop> {
    let mut window = None;
    let mut monitors = Vec::new();
    for line in text.lines() {
        let mut words = line.split_whitespace();
        let kind = words.next();
        let n: Vec<i32> = words.filter_map(|w| w.parse().ok()).collect();
        let &[left, top, right, bottom] = n.as_slice() else {
            continue;
        };
        let rect = PxRect::new(left, top, right - left, bottom - top);
        match kind {
            Some("window") => window = Some(rect),
            Some("monitor") => monitors.push(rect),
            _ => {}
        }
    }
    Some(HostDesktop {
        window: window?,
        monitors,
    })
}

/// The centre of the foreground window in X11 coordinates. WSLg lays the
/// monitors out as Windows does, in physical pixels, but X11 coordinates
/// cannot be negative, so the layouts are matched by their top left corners.
fn to_x11(host: &HostDesktop, monitors: &[Monitor]) -> Option<(i32, i32)> {
    let origin = |rects: &mut dyn Iterator<Item = PxRect>| {
        rects.fold(None, |acc: Option<(i32, i32)>, r| {
            Some(acc.map_or((r.x, r.y), |(x, y)| (x.min(r.x), y.min(r.y))))
        })
    };
    let host_origin = origin(&mut host.monitors.iter().copied())?;
    let x11_origin = origin(&mut monitors.iter().map(|m| m.rect))?;
    let (cx, cy) = host.window.center();
    let p = (
        cx - host_origin.0 + x11_origin.0,
        cy - host_origin.1 + x11_origin.1,
    );
    monitors.iter().any(|m| m.rect.contains(p)).then_some(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_utf16_base64() {
        // PowerShell's documented example: "dir 'c:\program files' "
        assert_eq!(
            encode_command("dir 'c:\\program files' "),
            "ZABpAHIAIAAnAGMAOgBcAHAAcgBvAGcAcgBhAG0AIABmAGkAbABlAHMAJwAgAA=="
        );
        assert_eq!(encode_command("a"), "YQA=");
        assert_eq!(encode_command("ab"), "YQBiAA==");
    }

    #[test]
    fn parses_the_answer() {
        let text = "#< CLIXML\nwindow 491 112 1851 1050\nmonitor 0 0 1920 1200\n\
                    monitor 1920 0 3840 1080\n<Objs Version=\"1.1.0.1\"></Objs>";
        let host = parse(text).unwrap();
        assert_eq!(host.window, PxRect::new(491, 112, 1360, 938));
        assert_eq!(
            host.monitors,
            [
                PxRect::new(0, 0, 1920, 1200),
                PxRect::new(1920, 0, 1920, 1080)
            ]
        );
        assert_eq!(parse("monitor 0 0 10 10\n"), None);
    }

    fn x11_monitors() -> Vec<Monitor> {
        [
            PxRect::new(0, 0, 1920, 1200),
            PxRect::new(1920, 0, 1920, 1080),
        ]
        .into_iter()
        .map(|rect| Monitor {
            rect,
            primary: false,
            scale: 1.0,
        })
        .collect()
    }

    #[test]
    fn maps_a_maximized_window_to_its_monitor() {
        let host = HostDesktop {
            window: PxRect::new(1912, -8, 1936, 1056),
            monitors: vec![
                PxRect::new(0, 0, 1920, 1200),
                PxRect::new(1920, 0, 1920, 1080),
            ],
        };
        assert_eq!(to_x11(&host, &x11_monitors()), Some((2880, 520)));
    }

    #[test]
    fn maps_a_layout_left_of_the_primary_monitor() {
        // Windows puts the second monitor at negative coordinates.
        let host = HostDesktop {
            window: PxRect::new(-1500, 100, 800, 600),
            monitors: vec![
                PxRect::new(0, 0, 1920, 1080),
                PxRect::new(-1920, 0, 1920, 1200),
            ],
        };
        assert_eq!(to_x11(&host, &x11_monitors()), Some((820, 400)));
    }
}
