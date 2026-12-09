//! Running in the background on Windows.
//!
//! A console does not wait for a GUI program, such as gitk-rs.exe, and gives
//! it nothing to write to. So terminals run gitk-rs.com instead: the same
//! program marked as a console program (see `scripts/package-windows.sh`),
//! which cmd and PowerShell prefer to gitk-rs.exe. It starts gitk-rs.exe and
//! waits for its window, as on Unix. So does gitk-rs.exe when it is given a
//! standard error to write to, as by Git Bash, which waits for any program.
//!
//! The copy reports that its window is up on its standard output, a pipe.
//! A GUI program cannot write to the console of the program that started it,
//! so its standard error is a pipe too, which this process copies to its own
//! until the window is up. (Later messages are lost: nothing reads the pipe
//! once this process has exited.)

use std::io::{self, Read as _, Write as _};
use std::os::windows::process::CommandExt as _;
use std::path::PathBuf;
use std::process::{Child, Command, ExitCode, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use super::{POLL, READY_TIMEOUT};
use crate::cli::READY_ARG;

/// Process creation flag: no console window, should the copy be a console
/// program (gitk-rs.com without gitk-rs.exe beside it).
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// How long to keep copying the copy's messages once it has exited.
const LAST_MESSAGES: Duration = Duration::from_secs(1);

/// What the threads reading the copy's output tell.
#[derive(Debug, PartialEq, Eq)]
enum Report {
    /// The window is up.
    Ready,
    /// The copy closed its standard output without saying so.
    Closed,
    /// All the copy's messages are copied.
    Copied,
}

/// Starts gitk-rs again in the background, with the environment variables
/// `env` added, and waits until its window is up (`SUCCESS`) or it exits
/// (its exit status). `None` if it cannot be started: then this process
/// carries on in the foreground.
#[must_use]
pub fn start(env: &[(&str, &str)]) -> Option<ExitCode> {
    let exe = gui_program().inspect_err(super::warn).ok()?;
    let mut child = Command::new(exe)
        .arg(READY_ARG)
        .args(std::env::args_os().skip(1))
        .envs(env.iter().copied())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .inspect_err(super::warn)
        .ok()?;
    Some(wait_until_ready(&mut child))
}

/// The program to start: gitk-rs.exe beside this one (gitk-rs.com), or else
/// this one.
fn gui_program() -> io::Result<PathBuf> {
    let exe = std::env::current_exe()?;
    let gui = exe.with_extension("exe");
    Ok(if gui.is_file() { gui } else { exe })
}

/// Waits for the copy's report on its standard output, or for its exit,
/// copying its messages meanwhile.
fn wait_until_ready(child: &mut Child) -> ExitCode {
    let started = Instant::now();
    let reports = read_output(child);
    loop {
        if reports.recv_timeout(POLL) == Ok(Report::Ready) {
            return ExitCode::SUCCESS;
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                // Its last messages, which say why.
                let deadline = Instant::now() + LAST_MESSAGES;
                while let Some(left) = deadline.checked_duration_since(Instant::now()) {
                    if reports.recv_timeout(left) == Ok(Report::Copied) {
                        break;
                    }
                }
                return exit_code(status);
            }
            Ok(None) if started.elapsed() < READY_TIMEOUT => {}
            _ => return ExitCode::SUCCESS,
        }
    }
}

/// Reads the copy's standard output, which says when the window is up, and
/// copies its standard error to ours, on threads that report on the returned
/// channel.
fn read_output(child: &mut Child) -> Receiver<Report> {
    let (sender, reports) = mpsc::channel();
    if let Some(mut stdout) = child.stdout.take() {
        let sender = sender.clone();
        thread::spawn(move || {
            let mut byte = [0];
            let report = match stdout.read(&mut byte) {
                Ok(1..) => Report::Ready,
                _ => Report::Closed,
            };
            let _ = sender.send(report);
        });
    }
    if let Some(mut stderr) = child.stderr.take() {
        thread::spawn(move || {
            let _ = io::copy(&mut stderr, &mut io::stderr());
            let _ = sender.send(Report::Copied);
        });
    }
    reports
}

/// The exit status to return for the copy's (one byte: other values, such
/// as a crash's NTSTATUS, give 1).
fn exit_code(status: ExitStatus) -> ExitCode {
    let code = status.code().unwrap_or(1);
    ExitCode::from(u8::try_from(code).unwrap_or(1))
}

/// Tells the process that started this one (with [`READY_ARG`]) that the
/// window is up.
pub fn report_ready() {
    let mut stdout = io::stdout();
    // It may have stopped waiting.
    let _ = stdout.write_all(b"\n").and_then(|()| stdout.flush());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cmd(script: &str) -> Child {
        Command::new("cmd")
            .args(["/D", "/C", script])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .unwrap()
    }

    #[test]
    fn returns_once_ready() {
        let mut child = cmd("echo ready& ping -n 3 127.0.0.1 >NUL");
        let started = Instant::now();
        assert_eq!(wait_until_ready(&mut child), ExitCode::SUCCESS);
        assert!(
            started.elapsed() < Duration::from_millis(1500),
            "did not wait for the exit"
        );
        child.wait().unwrap();
    }

    #[test]
    fn returns_the_exit_status_of_a_failed_start() {
        let mut child = cmd("echo no repository 1>&2& exit 3");
        assert_eq!(wait_until_ready(&mut child), ExitCode::from(3));
    }

    #[test]
    fn large_exit_codes_give_1() {
        let status = Command::new("cmd")
            .args(["/D", "/C", "exit -1073741819"])
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .unwrap();
        assert_eq!(exit_code(status), ExitCode::from(1));
    }
}
