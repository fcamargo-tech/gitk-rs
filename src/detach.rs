//! Running in the background, so that the terminal gitk-rs is started from
//! stays free (`--foreground` keeps it attached).
//!
//! gitk-rs starts a copy of itself, with [`READY_ARG`], and waits until the
//! copy's window is up: then it exits, and the shell prompt comes back. If
//! the copy fails first (no git repository, no display), its error is shown
//! and its exit status returned, as if it had run in the foreground.
//!
//! The copy reports that its window is up on its standard input, one end of
//! a socket pair whose other end the first process reads. It runs in a
//! process group of its own, out of reach of the hangup signal the
//! terminal's foreground process group gets when the first process leads
//! the terminal's session (a terminal running `gitk` as its command, say)
//! and exits. So Ctrl-C before the window is up stops only the first process.

use std::io::{Read as _, Write as _};
use std::os::fd::{AsFd as _, OwnedFd};
use std::os::unix::net::UnixStream;
use std::os::unix::process::{CommandExt as _, ExitStatusExt as _};
use std::process::{Child, Command, ExitCode, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use crate::cli::READY_ARG;

/// How long to wait for the window: past that, the prompt comes back anyway
/// and gitk-rs carries on in the background.
const READY_TIMEOUT: Duration = Duration::from_secs(10);

/// How often to check whether the copy has exited.
const POLL: Duration = Duration::from_millis(50);

/// Starts gitk-rs again in the background, with the environment variables
/// `env` added, and waits until its window is up (`SUCCESS`) or it exits
/// (its exit status). `None` if it cannot be started: then this process
/// carries on in the foreground.
#[must_use]
pub fn start(env: &[(&str, &str)]) -> Option<ExitCode> {
    let exe = std::env::current_exe().inspect_err(warn).ok()?;
    let (mut ours, theirs) = UnixStream::pair().inspect_err(warn).ok()?;
    let mut args = std::env::args_os();
    let mut command = Command::new(exe);
    if let Some(arg0) = args.next() {
        command.arg0(arg0);
    }
    command
        .process_group(0)
        .arg(READY_ARG)
        .args(args)
        .envs(env.iter().copied())
        .stdin(Stdio::from(OwnedFd::from(theirs)))
        // Unused, and kept open it would hold up a pipe the output goes to.
        .stdout(Stdio::null());
    let mut child = command.spawn().inspect_err(warn).ok()?;
    // Our copy of the copy's end, so that the socket closes when it exits.
    drop(command);
    Some(wait_until_ready(&mut ours, &mut child))
}

fn warn(e: &std::io::Error) {
    log::warn!("cannot run in the background: {e}");
}

/// Waits for the copy's report on `socket`, or for its exit.
fn wait_until_ready(socket: &mut UnixStream, child: &mut Child) -> ExitCode {
    let started = Instant::now();
    if let Err(e) = socket.set_read_timeout(Some(POLL)) {
        log::warn!("cannot wait for the window: {e}");
        return ExitCode::SUCCESS;
    }
    // Whether the copy closed its end (it is exiting).
    let mut closed = false;
    loop {
        if closed {
            std::thread::sleep(POLL);
        } else {
            let mut byte = [0];
            match socket.read(&mut byte) {
                Ok(0) => closed = true,
                Ok(_) => return ExitCode::SUCCESS,
                Err(e) if is_timeout(&e) => {}
                Err(_) => closed = true,
            }
        }
        match child.try_wait() {
            Ok(Some(status)) => return exit_code(status),
            Ok(None) if started.elapsed() < READY_TIMEOUT => {}
            _ => return ExitCode::SUCCESS,
        }
    }
}

fn is_timeout(e: &std::io::Error) -> bool {
    use std::io::ErrorKind::{Interrupted, TimedOut, WouldBlock};
    matches!(e.kind(), WouldBlock | TimedOut | Interrupted)
}

/// The exit status to return for the copy's: a shell's `128 + n` for a
/// signal `n`.
fn exit_code(status: ExitStatus) -> ExitCode {
    let code = status
        .code()
        .or_else(|| status.signal().map(|signal| 128 + signal))
        .unwrap_or(1);
    ExitCode::from(u8::try_from(code).unwrap_or(1))
}

/// Tells the process that started this one (with [`READY_ARG`]) that the
/// window is up.
pub fn report_ready() {
    let Ok(stdin) = std::io::stdin().as_fd().try_clone_to_owned() else {
        return;
    };
    // It may have stopped waiting.
    let _ = UnixStream::from(stdin).write_all(b"\n");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn returns_once_ready() {
        let (mut ours, theirs) = UnixStream::pair().unwrap();
        let mut child = Command::new("sh")
            .args(["-c", "echo >&0; sleep 1"])
            .stdin(Stdio::from(OwnedFd::from(theirs)))
            .spawn()
            .unwrap();
        let started = Instant::now();
        assert_eq!(wait_until_ready(&mut ours, &mut child), ExitCode::SUCCESS);
        assert!(
            started.elapsed() < Duration::from_millis(900),
            "did not wait for the exit"
        );
        child.wait().unwrap();
    }

    #[test]
    fn returns_the_exit_status_of_a_failed_start() {
        let (mut ours, theirs) = UnixStream::pair().unwrap();
        let mut child = Command::new("sh")
            .args(["-c", "exit 3"])
            .stdin(Stdio::from(OwnedFd::from(theirs)))
            .spawn()
            .unwrap();
        assert_eq!(wait_until_ready(&mut ours, &mut child), ExitCode::from(3));
    }

    #[test]
    fn signals_give_128_plus_the_signal() {
        let status = Command::new("sh")
            .args(["-c", "kill -TERM $$"])
            .status()
            .unwrap();
        assert_eq!(exit_code(status), ExitCode::from(128 + 15));
    }
}
