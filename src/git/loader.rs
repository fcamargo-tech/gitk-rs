//! Streams the commit list from `git log` on a background thread.

use std::io::{BufRead as _, BufReader, Read as _};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use super::commit::{Commit, CommitKind, parse_raw_commit};
use super::{GitError, Oid, Repo, Result};

/// What to load.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LogRequest {
    /// Revision arguments and `git log` options (no paths).
    pub args: Vec<String>,
    /// Path limits.
    pub paths: Vec<String>,
    /// A shell command whose output lines are extra arguments (`--argscmd`).
    pub args_cmd: Option<String>,
    /// `--date-order` instead of `--topo-order`.
    pub date_order: bool,
    /// Add the local-changes pseudo commits above `HEAD`.
    pub show_local_changes: bool,
    /// Untracked files count as unstaged changes.
    pub show_untracked: bool,
}

/// Progress reported by the loader.
#[derive(Debug)]
pub enum LogEvent {
    /// More commits, in display order.
    Batch(Vec<Commit>),
    /// Loading finished (successfully or not). Not sent when cancelled.
    Done(Result<()>),
}

/// Handle to a running load; dropping it cancels the load.
#[derive(Debug)]
pub struct LoadHandle {
    cancel: Arc<AtomicBool>,
}

impl LoadHandle {
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl Drop for LoadHandle {
    fn drop(&mut self) {
        self.cancel();
    }
}

/// Which local-changes pseudo commits to show.
#[derive(Debug, Clone, Copy, Default)]
struct LocalChanges {
    staged: bool,
    unstaged: bool,
}

/// Whether there are staged and unstaged changes (in `paths`): whether the
/// local-changes rows are shown.
#[must_use]
pub fn has_local_changes(repo: &Repo, paths: &[String], untracked: bool) -> (bool, bool) {
    let lc = detect_local_changes(repo, paths, untracked);
    (lc.staged, lc.unstaged)
}

fn detect_local_changes(repo: &Repo, paths: &[String], untracked: bool) -> LocalChanges {
    let quiet_diff = |cached: bool| {
        let mut args = vec![
            "diff",
            "--quiet",
            "--no-ext-diff",
            "--ignore-submodules=dirty",
        ];
        if cached {
            args.extend(["--cached", "HEAD"]);
        }
        args.push("--");
        args.extend(paths.iter().map(String::as_str));
        // Exit status 1 means "there are differences".
        repo.run_status(args).is_ok_and(|same| !same)
    };
    LocalChanges {
        staged: quiet_diff(true),
        unstaged: quiet_diff(false) || (untracked && has_untracked(repo, paths)),
    }
}

/// Whether there are untracked files (not ignored) in `paths`, or anywhere
/// in the work tree.
fn has_untracked(repo: &Repo, paths: &[String]) -> bool {
    let mut args = vec![
        "ls-files",
        "--others",
        "--exclude-standard",
        "--directory",
        "--no-empty-directory",
        "-z",
        "--",
    ];
    super::push_pathspecs(&mut args, paths);
    repo.run(args).is_ok_and(|out| !out.is_empty())
}

fn run_args_cmd(repo: &Repo, cmd: &str) -> Result<Vec<String>> {
    let (shell, flag) = if cfg!(windows) {
        ("cmd", "/C")
    } else {
        ("sh", "-c")
    };
    let mut command = std::process::Command::new(shell);
    command
        .args([flag, cmd])
        .current_dir(repo.cwd())
        .stdin(Stdio::null());
    super::hide_console_window(&mut command);
    let output = command.output().map_err(GitError::Spawn)?;
    if !output.status.success() {
        return Err(GitError::Failed {
            command: cmd.to_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        });
    }
    Ok(String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(str::to_owned)
        .collect())
}

/// Starts loading commits; `sink` is called from the loader thread.
pub fn start(
    repo: Arc<Repo>,
    req: LogRequest,
    mut sink: impl FnMut(LogEvent) + Send + 'static,
) -> LoadHandle {
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&cancel);
    thread::Builder::new()
        .name("git-log".into())
        .spawn(move || {
            let result = run(&repo, &req, &flag, &mut sink);
            if !flag.load(Ordering::Relaxed) {
                sink(LogEvent::Done(result));
            }
        })
        .expect("failed to spawn loader thread");
    LoadHandle { cancel }
}

fn run(
    repo: &Arc<Repo>,
    req: &LogRequest,
    cancel: &AtomicBool,
    sink: &mut impl FnMut(LogEvent),
) -> Result<()> {
    // Local changes are detected in parallel; we only wait for the answer
    // when we reach HEAD in the stream.
    let head = repo.rev_parse_commit("HEAD").ok();
    let mut local = head
        .filter(|_| req.show_local_changes && repo.work_tree().is_some())
        .map(|head| {
            let repo = Arc::clone(repo);
            let paths = req.paths.clone();
            let untracked = req.show_untracked;
            (
                head,
                thread::spawn(move || detect_local_changes(&repo, &paths, untracked)),
            )
        });

    let mut args: Vec<String> = [
        "log",
        "--no-color",
        "-z",
        "--pretty=raw",
        "--parents",
        "--boundary",
        "--no-show-signature",
        "--no-notes",
    ]
    .map(str::to_owned)
    .to_vec();
    args.push(
        if req.date_order {
            "--date-order"
        } else {
            "--topo-order"
        }
        .to_owned(),
    );
    args.extend(req.args.iter().cloned());
    if let Some(cmd) = &req.args_cmd {
        args.extend(run_args_cmd(repo, cmd)?);
    }
    args.push("--".into());
    args.extend(req.paths.iter().cloned());

    let mut cmd = repo.command(&args);
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(GitError::Spawn)?;
    let mut stderr = child.stderr.take().expect("stderr is piped");
    let stderr_reader = thread::spawn(move || {
        let mut s = String::new();
        let _ = stderr.read_to_string(&mut s);
        s
    });
    let mut reader = BufReader::with_capacity(1 << 16, child.stdout.take().expect("piped"));

    let mut batch = Vec::with_capacity(256);
    let mut last_send = Instant::now();
    let mut record = Vec::new();
    loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(());
        }
        record.clear();
        let n = reader.read_until(0, &mut record)?;
        if n == 0 {
            break;
        }
        if record.last() == Some(&0) {
            record.pop();
        }
        let Some(commit) = parse_raw_commit(&record) else {
            continue;
        };

        if let Some((head, handle)) = local.take_if(|(head, _)| *head == commit.id) {
            let lc = handle.join().unwrap_or_default();
            push_pseudo(&mut batch, head, lc);
        }
        batch.push(commit);

        if batch.len() >= 5000
            || (!batch.is_empty() && last_send.elapsed() > Duration::from_millis(60))
        {
            sink(LogEvent::Batch(std::mem::take(&mut batch)));
            last_send = Instant::now();
        }
    }
    if !batch.is_empty() {
        sink(LogEvent::Batch(batch));
    }
    let status = child.wait()?;
    let err = stderr_reader.join().unwrap_or_default();
    if status.success() {
        Ok(())
    } else {
        Err(GitError::Failed {
            command: "git log".into(),
            stderr: err.trim().to_owned(),
        })
    }
}

fn push_pseudo(batch: &mut Vec<Commit>, head: Oid, lc: LocalChanges) {
    if lc.unstaged {
        let parent = if lc.staged { Oid::INDEX } else { head };
        batch.push(Commit::pseudo(CommitKind::WorkTree, parent));
    }
    if lc.staged {
        batch.push(Commit::pseudo(CommitKind::Index, head));
    }
}
