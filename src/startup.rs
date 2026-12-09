//! What the user sees of gitk-rs before its window is up: the usage, the
//! version, and why it cannot start, on the standard output or error, and
//! the repository it opens.
//!
//! On Windows, gitk-rs.exe, a GUI program, has neither output when started
//! from Explorer or the Start menu, or as `gitk-rs.exe` in cmd or
//! PowerShell, which give a GUI program no handles to their console. It
//! then shows those in message boxes, and asks for a repository when it is
//! not started in one.

use std::io::Write as _;
use std::path::Path;

use crate::git::Repo;

/// Whether gitk-rs has a standard error to write to. gitk-rs.exe, a GUI
/// program, has none when started from Explorer, the Start menu or a
/// console.
#[cfg(windows)]
#[must_use]
pub fn has_output() -> bool {
    use std::os::windows::io::AsRawHandle as _;
    !std::io::stderr().as_raw_handle().is_null()
}

/// Shows `text`, such as the usage.
pub fn info(text: &str) {
    #[cfg(windows)]
    if !has_output() {
        return windows::message_box(rfd::MessageLevel::Info, text.trim_end());
    }
    let mut stdout = std::io::stdout();
    let _ = stdout
        .write_all(text.as_bytes())
        .and_then(|()| stdout.flush());
}

/// Shows `message`, which says why gitk-rs cannot go on.
pub fn error(message: &str) {
    #[cfg(windows)]
    if !has_output() {
        return windows::message_box(rfd::MessageLevel::Error, message);
    }
    // The process that started this one may have stopped reading (see
    // `crate::detach`).
    let _ = writeln!(std::io::stderr(), "gitk-rs: {message}");
}

/// The repository containing `dir` (`--cd`), else the current directory.
/// `None` if there is none, after saying so (on Windows without a console,
/// after asking for one).
#[must_use]
pub fn open_repository(dir: Option<&Path>) -> Option<Repo> {
    // The process's directory too, so that relative paths given on the
    // command line keep working. (Windows also drops a trailing ".", which
    // Explorer's menu entries add, see packaging/windows/gitk-rs.nsi.)
    if let Some(dir) = dir
        && let Err(e) = std::env::set_current_dir(dir)
    {
        error(&format!("cannot change to {}: {e}", dir.display()));
        return None;
    }
    let cwd = match std::env::current_dir() {
        Ok(d) => d,
        Err(e) => {
            error(&format!("cannot determine the current directory: {e}"));
            return None;
        }
    };
    match Repo::discover(&cwd) {
        Ok(repo) => Some(repo),
        #[cfg(windows)]
        Err(e) if !has_output() => windows::choose_repository(&cwd, &e),
        Err(e) => {
            error(&format!("cannot find a git repository: {e}"));
            None
        }
    }
}

#[cfg(windows)]
mod windows {
    use std::path::Path;

    use rfd::MessageLevel;

    use crate::git::{GitError, Repo};

    /// Where Git for Windows is downloaded from.
    const GIT_DOWNLOAD: &str = "https://git-scm.com/download/win";

    pub fn message_box(level: MessageLevel, text: &str) {
        rfd::MessageDialog::new()
            .set_level(level)
            .set_title("gitk-rs")
            .set_description(text)
            .set_buttons(rfd::MessageButtons::Ok)
            .show();
    }

    /// Asks for a repository, gitk-rs having been started outside of one
    /// (because of `error`), in `start`. `None` if git cannot run, or if
    /// the user gives up.
    pub fn choose_repository(start: &Path, error: &GitError) -> Option<Repo> {
        if let GitError::Spawn(e) = error
            && e.kind() == std::io::ErrorKind::NotFound
        {
            message_box(
                MessageLevel::Error,
                &format!(
                    "gitk-rs runs git, which was not found.\n\n\
                     Install Git for Windows ({GIT_DOWNLOAD}), then start gitk-rs again."
                ),
            );
            return None;
        }
        let mut dir = start.to_path_buf();
        loop {
            let chosen = rfd::FileDialog::new()
                .set_title("gitk-rs: open a git repository")
                .set_directory(&dir)
                .pick_folder()?;
            match Repo::discover(&chosen) {
                Ok(repo) => return Some(repo),
                Err(e) => message_box(
                    MessageLevel::Warning,
                    &format!("{} is not in a git repository.\n\n{e}", chosen.display()),
                ),
            }
            dir = chosen;
        }
    }
}
