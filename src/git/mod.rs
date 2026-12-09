//! A thin, UI-agnostic layer over the `git` command line.
//!
//! Like the original gitk, gitk-rs shells out to `git` instead of using a
//! library: this keeps full compatibility with git's revision syntax, config,
//! hooks, textconv drivers and so on.

pub mod commit;
pub mod diff;
pub mod loader;
pub mod oid;
pub mod refs;
pub mod stage;
pub mod tree;
pub mod worktree;

use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

pub use oid::Oid;

/// Errors produced while talking to git.
#[derive(Debug, thiserror::Error)]
pub enum GitError {
    #[error("could not run git: {0}")]
    Spawn(#[source] io::Error),
    #[error("{command} failed: {stderr}")]
    Failed { command: String, stderr: String },
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),
    #[error("unexpected git output: {0}")]
    Parse(String),
}

pub type Result<T, E = GitError> = std::result::Result<T, E>;

/// A git repository, plus the directory gitk-rs was started in (git commands
/// run there so that relative paths on the command line keep working).
#[derive(Debug, Clone)]
pub struct Repo {
    cwd: PathBuf,
    git_dir: PathBuf,
    work_tree: Option<PathBuf>,
}

impl Repo {
    /// Locates the repository containing `cwd`.
    pub fn discover(cwd: &Path) -> Result<Self> {
        let probe = Self {
            cwd: cwd.to_path_buf(),
            git_dir: PathBuf::new(),
            work_tree: None,
        };
        let git_dir = probe.run_text(["rev-parse", "--absolute-git-dir"])?;
        let is_bare = probe.run_text(["rev-parse", "--is-bare-repository"])? == "true";
        let work_tree = if is_bare {
            None
        } else {
            probe
                .run_text(["rev-parse", "--show-toplevel"])
                .ok()
                .filter(|s| !s.is_empty())
                .map(PathBuf::from)
        };
        Ok(Self {
            cwd: cwd.to_path_buf(),
            git_dir: PathBuf::from(git_dir),
            work_tree,
        })
    }

    /// The top of the working tree, if the repository is not bare.
    #[must_use]
    pub fn work_tree(&self) -> Option<&Path> {
        self.work_tree.as_deref()
    }

    /// The directory git commands run in.
    #[must_use]
    pub fn cwd(&self) -> &Path {
        &self.cwd
    }

    /// A human-readable name for window titles.
    #[must_use]
    pub fn display_name(&self) -> String {
        let dir = self.work_tree.as_deref().unwrap_or(&self.git_dir);
        dir.file_name().map_or_else(
            || dir.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        )
    }

    /// Builds a `git` command running in the repository, with settings that
    /// make the output stable and non-interactive.
    pub fn command<I, S>(&self, args: I) -> Command
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let mut cmd = Command::new("git");
        cmd.current_dir(&self.cwd)
            .args(args)
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_EDITOR", "true")
            .env("GIT_PAGER", "cat")
            .env_remove("GIT_EXTERNAL_DIFF")
            .stdin(Stdio::null());
        hide_console_window(&mut cmd);
        cmd
    }

    /// Runs git and returns its raw stdout, failing on a non-zero exit status.
    pub fn run<I, S>(&self, args: I) -> Result<Vec<u8>>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let mut cmd = self.command(args);
        let output = cmd.output().map_err(GitError::Spawn)?;
        check_output(&cmd, output)
    }

    /// Like [`Repo::run`] but decodes stdout (lossily) and trims trailing
    /// whitespace.
    pub fn run_text<I, S>(&self, args: I) -> Result<String>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let out = self.run(args)?;
        Ok(String::from_utf8_lossy(&out).trim_end().to_owned())
    }

    /// Runs git with `stdin` as its standard input.
    pub fn run_with_input<I, S>(&self, args: I, stdin: &[u8]) -> Result<Vec<u8>>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        use std::io::Write as _;
        let mut cmd = self.command(args);
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = cmd.spawn().map_err(GitError::Spawn)?;
        // Feed stdin from another thread so a large input cannot deadlock
        // against a full stdout pipe.
        let mut child_stdin = child.stdin.take().expect("stdin is piped");
        let input = stdin.to_vec();
        let writer = std::thread::spawn(move || {
            // A closed pipe just means git stopped reading early.
            let _ = child_stdin.write_all(&input);
        });
        let output = child.wait_with_output()?;
        let _ = writer.join();
        check_output(&cmd, output)
    }

    /// Runs git and reports only whether it exited successfully (for
    /// `--quiet`-style queries). Fails only if git could not be started.
    pub fn run_status<I, S>(&self, args: I) -> Result<bool>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let mut cmd = self.command(args);
        cmd.stdout(Stdio::null()).stderr(Stdio::null());
        Ok(cmd.status().map_err(GitError::Spawn)?.success())
    }

    /// Starts git (or another program) without waiting for it, e.g. `git gui`.
    pub fn spawn_detached<I, S>(&self, program: &str, args: I) -> Result<()>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let mut cmd = Command::new(program);
        cmd.current_dir(&self.cwd)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        hide_console_window(&mut cmd);
        let mut child = cmd.spawn().map_err(GitError::Spawn)?;
        // Reap the child in the background so it does not linger as a zombie.
        std::thread::spawn(move || child.wait());
        Ok(())
    }

    /// Resolves any revision expression to a commit id.
    pub fn rev_parse_commit(&self, rev: &str) -> Result<Oid> {
        let spec = format!("{rev}^{{commit}}");
        let out = self.run_text(["rev-parse", "--verify", "--quiet", spec.as_str()])?;
        Oid::from_hex(&out).ok_or_else(|| GitError::Parse(format!("not a commit: {rev}")))
    }
}

/// Adds `paths` to a command line after `--`, or the whole work tree when
/// there are none (commands like `ls-files` default to the current
/// directory).
pub(crate) fn push_pathspecs<'a>(args: &mut Vec<&'a str>, paths: &'a [String]) {
    if paths.is_empty() {
        args.push(":/");
    } else {
        args.extend(paths.iter().map(String::as_str));
    }
}

fn check_output(cmd: &Command, output: Output) -> Result<Vec<u8>> {
    if output.status.success() {
        Ok(output.stdout)
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        let stderr = if stderr.is_empty() {
            format!("exited with {}", output.status)
        } else {
            stderr
        };
        Err(GitError::Failed {
            command: describe(cmd),
            stderr,
        })
    }
}

/// A short printable form of a command, for error messages.
fn describe(cmd: &Command) -> String {
    let mut s = cmd.get_program().to_string_lossy().into_owned();
    for arg in cmd.get_args().take(3) {
        s.push(' ');
        s.push_str(&arg.to_string_lossy());
    }
    s
}

/// On Windows, keeps a console program (git, or the command of `--argscmd`)
/// from opening a console window. (A GUI program is not affected.)
#[cfg(windows)]
pub(crate) fn hide_console_window(cmd: &mut Command) {
    use std::os::windows::process::CommandExt as _;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
pub(crate) fn hide_console_window(_cmd: &mut Command) {}

/// Undoes git's C-style quoting of paths (`"a/foo\tbar"`), returning the input
/// unchanged if it is not quoted.
#[must_use]
pub fn unquote_path(s: &str) -> String {
    let Some(inner) = s.strip_prefix('"').and_then(|s| s.strip_suffix('"')) else {
        return s.to_owned();
    };
    let mut bytes = Vec::with_capacity(inner.len());
    let mut it = inner.bytes().peekable();
    while let Some(c) = it.next() {
        if c != b'\\' {
            bytes.push(c);
            continue;
        }
        match it.next() {
            Some(b'n') => bytes.push(b'\n'),
            Some(b't') => bytes.push(b'\t'),
            Some(b'r') => bytes.push(b'\r'),
            Some(b'a') => bytes.push(7),
            Some(b'b') => bytes.push(8),
            Some(b'f') => bytes.push(12),
            Some(b'v') => bytes.push(11),
            Some(d @ b'0'..=b'7') => {
                let mut v = u32::from(d - b'0');
                for _ in 0..2 {
                    match it.peek() {
                        Some(&d @ b'0'..=b'7') => {
                            v = v * 8 + u32::from(d - b'0');
                            it.next();
                        }
                        _ => break,
                    }
                }
                bytes.push(v as u8);
            }
            Some(other) => bytes.push(other),
            None => bytes.push(b'\\'),
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unquote() {
        assert_eq!(unquote_path("plain"), "plain");
        assert_eq!(unquote_path(r#""a\tb""#), "a\tb");
        assert_eq!(unquote_path(r#""caf\303\251""#), "café");
        assert_eq!(unquote_path(r#""q\"x""#), "q\"x");
    }
}
