//! Command line handling. Like gitk, almost everything is passed through to
//! `git log`; only a few options are interpreted by gitk-rs itself.

use std::path::{Path, PathBuf};

use crate::git::Repo;

pub const USAGE: &str = "\
Usage: gitk-rs [<options>] [<revision range>] [--] [<path>...]

A Rust rewrite of gitk, the git repository browser.

Options are passed to `git log` (e.g. --all, --since=2.weeks, --author=NAME,
-n 100, v1.0..v2.0). Additional options understood by gitk-rs:

  --argscmd=<cmd>         Command run each time the view is refreshed; its
                          output (one argument per line) is added to the
                          `git log` arguments.
  --select-commit=<ref>   Select the given commit after loading.
  --cd=<dir>              Run as if started in <dir>.
  --foreground            Stay attached to the terminal until the window
                          is closed (by default gitk-rs returns to the
                          shell once its window is up).
  -h, --help              Show this help.
  -V, --version           Show the version.

Environment: RUST_LOG=debug enables diagnostic logging.
";

/// The argument with which gitk-rs starts itself to run in the background:
/// the copy runs in the foreground, and reports when its window is up (see
/// `crate::detach`): on its standard input, a socket, on Unix, and on its
/// standard output, a pipe, on Windows. Not for users.
#[cfg(not(windows))]
pub const READY_ARG: &str = "--report-ready-on-stdin";
#[cfg(windows)]
pub const READY_ARG: &str = "--report-ready-on-stdout";

/// Parsed command line.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Cli {
    /// Revisions and `git log` options.
    pub args: Vec<String>,
    /// Paths (after `--`, or detected as existing files).
    pub paths: Vec<String>,
    pub select_commit: Option<String>,
    pub args_cmd: Option<String>,
    /// The directory to run in (`--cd`), instead of the current one.
    pub cd: Option<PathBuf>,
    /// Run attached to the terminal (`--foreground`), not in the background.
    pub foreground: bool,
    /// Started by gitk-rs to run in the background ([`READY_ARG`]): report
    /// when the window is up.
    pub report_ready: bool,
}

/// What `main` should do.
#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    Run(Cli),
    Help,
    Version,
}

/// Parses the arguments (without the program name).
pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Action, String> {
    let mut cli = Cli::default();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(Action::Help),
            "-V" | "--version" => return Ok(Action::Version),
            "--" => {
                cli.paths.extend(args.by_ref());
                break;
            }
            "--foreground" => cli.foreground = true,
            READY_ARG => {
                cli.foreground = true;
                cli.report_ready = true;
            }
            "--argscmd" | "--select-commit" | "--cd" => {
                return Err(format!("{arg} requires a value: use {arg}=<value>"));
            }
            _ => {
                if let Some(v) = arg.strip_prefix("--argscmd=") {
                    cli.args_cmd = Some(v.to_owned());
                } else if let Some(v) = arg.strip_prefix("--select-commit=") {
                    cli.select_commit = Some(v.to_owned());
                } else if let Some(v) = arg.strip_prefix("--cd=") {
                    cli.cd = Some(PathBuf::from(v));
                } else {
                    cli.args.push(arg);
                }
            }
        }
    }
    Ok(Action::Run(cli))
}

impl Cli {
    /// Moves arguments that name existing files (and are not revisions) from
    /// `args` to `paths`, as `git log` itself would interpret them.
    pub fn detect_paths(&mut self, repo: &Repo) {
        let mut kept = Vec::with_capacity(self.args.len());
        let mut skip_next = false;
        for arg in std::mem::take(&mut self.args) {
            if skip_next {
                skip_next = false;
                kept.push(arg);
                continue;
            }
            if arg == "-n" {
                skip_next = true;
                kept.push(arg);
                continue;
            }
            let candidate = !arg.starts_with('-') && !arg.contains("..") && !arg.starts_with('^');
            if candidate
                && Path::new(repo.cwd()).join(&arg).exists()
                && repo.rev_parse_commit(&arg).is_err()
            {
                self.paths.push(arg);
            } else {
                kept.push(arg);
            }
        }
        self.args = kept;
    }

    /// Whether any revision-selecting arguments were given.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.args.is_empty() && self.paths.is_empty() && self.args_cmd.is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(args: &[&str]) -> Action {
        parse(args.iter().map(|s| (*s).to_owned())).unwrap()
    }

    #[test]
    fn passes_through_git_args() {
        let Action::Run(cli) = run(&[
            "--all",
            "--select-commit=HEAD~2",
            "v1..v2",
            "--",
            "src",
            "-x",
        ]) else {
            panic!("expected Run");
        };
        assert_eq!(cli.args, ["--all", "v1..v2"]);
        assert_eq!(cli.paths, ["src", "-x"]);
        assert_eq!(cli.select_commit.as_deref(), Some("HEAD~2"));
        assert!(!cli.foreground, "runs in the background by default");
    }

    #[test]
    fn foreground_options() {
        let Action::Run(cli) = run(&["--foreground", "--all"]) else {
            panic!("expected Run");
        };
        assert!(cli.foreground && !cli.report_ready);
        assert_eq!(cli.args, ["--all"]);
        let Action::Run(cli) = run(&[READY_ARG, "--", "--foreground"]) else {
            panic!("expected Run");
        };
        assert!(cli.foreground && cli.report_ready);
        assert_eq!(cli.paths, ["--foreground"], "a path after --");
    }

    #[test]
    fn directory_option() {
        let Action::Run(cli) = run(&["--cd=C:\\repo\\.", "--all"]) else {
            panic!("expected Run");
        };
        assert_eq!(cli.cd, Some(PathBuf::from("C:\\repo\\.")));
        assert_eq!(cli.args, ["--all"]);
        assert!(parse(["--cd".to_owned()]).is_err(), "needs =<dir>");
    }

    #[test]
    fn help_and_version() {
        assert_eq!(run(&["--all", "-h"]), Action::Help);
        assert_eq!(run(&["--version"]), Action::Version);
        assert!(parse(["--argscmd".to_owned()]).is_err());
    }
}
