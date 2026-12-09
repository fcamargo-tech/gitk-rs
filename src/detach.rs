//! Running in the background, so that the terminal gitk-rs is started from
//! stays free (`--foreground` keeps it attached).
//!
//! gitk-rs starts a copy of itself, with [`READY_ARG`], and waits until the
//! copy's window is up: then it exits, and the shell prompt comes back. If
//! the copy fails first (no git repository, no display), its error is shown
//! and its exit status returned, as if it had run in the foreground. How the
//! copy reports differs between Unix and Windows: see the modules.
//!
//! [`READY_ARG`]: crate::cli::READY_ARG

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

use std::time::Duration;

#[cfg(unix)]
pub use unix::{report_ready, start};
#[cfg(windows)]
pub use windows::{report_ready, start};

/// How long to wait for the window: past that, the prompt comes back anyway
/// and gitk-rs carries on in the background.
const READY_TIMEOUT: Duration = Duration::from_secs(10);

/// How often to check whether the copy has exited.
const POLL: Duration = Duration::from_millis(50);

fn warn(e: &std::io::Error) {
    log::warn!("cannot run in the background: {e}");
}
