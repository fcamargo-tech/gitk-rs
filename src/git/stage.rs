//! The working tree and the index, for committing (as `git gui` does):
//! listing changes, staging and unstaging files, hunks or lines, discarding
//! changes and committing.

use std::fmt::Write as _;

use super::{GitError, Repo, Result};

/// Which list a change is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Side {
    /// Between the index and the working tree.
    Unstaged,
    /// Between the commit to be made's parent and the index.
    Staged,
}

/// How a file changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Modified,
    Added,
    Deleted,
    Renamed,
    Copied,
    TypeChanged,
    /// A merge conflict.
    Unmerged,
    Untracked,
}

impl Change {
    /// The letter `git status --short` shows.
    #[must_use]
    pub fn letter(self) -> char {
        match self {
            Self::Modified => 'M',
            Self::Added => 'A',
            Self::Deleted => 'D',
            Self::Renamed => 'R',
            Self::Copied => 'C',
            Self::TypeChanged => 'T',
            Self::Unmerged => 'U',
            Self::Untracked => '?',
        }
    }

    #[must_use]
    pub fn describe(self) -> &'static str {
        match self {
            Self::Modified => "modified",
            Self::Added => "added",
            Self::Deleted => "deleted",
            Self::Renamed => "renamed",
            Self::Copied => "copied",
            Self::TypeChanged => "type changed",
            Self::Unmerged => "unmerged",
            Self::Untracked => "untracked",
        }
    }
}

/// A changed file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub path: String,
    /// The path before a rename or copy.
    pub old_path: Option<String>,
    pub change: Change,
}

/// The changes to commit and those left out.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Status {
    pub staged: Vec<Entry>,
    pub unstaged: Vec<Entry>,
    /// What the staged changes are relative to: `HEAD`, its parent when
    /// amending, or the empty tree.
    pub base: String,
}

impl Status {
    #[must_use]
    pub fn list(&self, side: Side) -> &[Entry] {
        match side {
            Side::Staged => &self.staged,
            Side::Unstaged => &self.unstaged,
        }
    }

    #[must_use]
    pub fn find(&self, side: Side, path: &str) -> Option<&Entry> {
        self.list(side).iter().find(|e| e.path == path)
    }
}

/// The id of the empty tree (in this repository's hash).
fn empty_tree(repo: &Repo) -> Result<String> {
    repo.run_with_input(["hash-object", "-t", "tree", "--stdin"], b"")
        .map(|out| String::from_utf8_lossy(&out).trim().to_owned())
}

fn verify(repo: &Repo, rev: &str) -> Option<String> {
    let spec = format!("{rev}^{{commit}}");
    repo.run_text(["rev-parse", "--verify", "--quiet", spec.as_str()])
        .ok()
        .filter(|s| !s.is_empty())
}

/// What a commit made now would be compared with: `HEAD`, or with `amend`
/// its parent; the empty tree for the first commit.
pub fn base(repo: &Repo, amend: bool) -> Result<String> {
    let rev = if amend { "HEAD^" } else { "HEAD" };
    match verify(repo, rev) {
        Some(id) => Ok(id),
        None => empty_tree(repo),
    }
}

/// Reads the changes, after refreshing the index's file stats (so that
/// files only touched do not show as modified).
pub fn status(repo: &Repo, amend: bool) -> Result<Status> {
    // Fails harmlessly when the index is locked.
    let _ = repo.run_status(["update-index", "-q", "--unmerged", "--refresh"]);
    let base = base(repo, amend)?;
    let staged_out = repo.run([
        "diff-index",
        "--cached",
        "--name-status",
        "-z",
        "-M",
        "--no-ext-diff",
        "--ignore-submodules=dirty",
        base.as_str(),
        "--",
    ])?;
    let unstaged_out = repo.run(["diff-files", "--name-status", "-z", "--no-ext-diff", "--"])?;
    let untracked_out = repo.run(["ls-files", "--others", "--exclude-standard", "-z", "--"])?;
    let mut unstaged = parse_name_status(&unstaged_out);
    // diff-files lists a conflicted file once per stage.
    unstaged.dedup_by(|a, b| a.path == b.path);
    let unmerged: Vec<String> = unstaged
        .iter()
        .filter(|e| e.change == Change::Unmerged)
        .map(|e| e.path.clone())
        .collect();
    let mut staged = parse_name_status(&staged_out);
    staged.retain(|e| e.change != Change::Unmerged && !unmerged.contains(&e.path));
    unstaged.extend(
        untracked_out
            .split(|&b| b == 0)
            .filter(|p| !p.is_empty())
            .map(|p| Entry {
                path: String::from_utf8_lossy(p).into_owned(),
                old_path: None,
                change: Change::Untracked,
            }),
    );
    unstaged.sort_by(|a, b| a.path.cmp(&b.path));
    staged.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(Status {
        staged,
        unstaged,
        base,
    })
}

/// Parses `--name-status -z` output.
fn parse_name_status(out: &[u8]) -> Vec<Entry> {
    let mut fields = out
        .split(|&b| b == 0)
        .map(|f| String::from_utf8_lossy(f).into_owned());
    let mut entries = Vec::new();
    while let Some(status) = fields.next() {
        let Some(letter) = status.chars().next() else {
            continue;
        };
        let change = match letter {
            'A' => Change::Added,
            'D' => Change::Deleted,
            'R' => Change::Renamed,
            'C' => Change::Copied,
            'T' => Change::TypeChanged,
            'U' => Change::Unmerged,
            _ => Change::Modified,
        };
        let Some(first) = fields.next() else { break };
        let (path, old_path) = if matches!(change, Change::Renamed | Change::Copied) {
            let Some(second) = fields.next() else { break };
            (second, Some(first))
        } else {
            (first, None)
        };
        entries.push(Entry {
            path,
            old_path,
            change,
        });
    }
    entries
}

/// The git command line showing the patch of one changed file.
#[must_use]
pub fn diff_args(entry: &Entry, side: Side, base: &str, context: u32) -> Vec<String> {
    let mut args: Vec<String> = match (side, entry.change) {
        (Side::Unstaged, Change::Untracked) => vec!["diff".into(), "--no-index".into()],
        (Side::Unstaged, _) => vec!["diff-files".into(), "-p".into()],
        (Side::Staged, _) => vec![
            "diff-index".into(),
            "--cached".into(),
            "-p".into(),
            "-M".into(),
        ],
    };
    args.extend(
        [
            "--no-color",
            "--no-ext-diff",
            "--submodule=short",
            "--src-prefix=a/",
            "--dst-prefix=b/",
        ]
        .map(String::from),
    );
    if entry.change == Change::Unmerged {
        args.push("--cc".into());
    }
    // Patches need context to apply where they belong.
    args.push(format!("-U{}", context.max(1)));
    if side == Side::Staged {
        args.push(base.to_owned());
    }
    args.push("--".into());
    if entry.change == Change::Untracked {
        args.push("/dev/null".into());
    } else if side == Side::Staged
        && let Some(old) = &entry.old_path
    {
        args.push(old.clone());
    }
    args.push(entry.path.clone());
    args
}

/// Runs a diff that exits with 1 when there are differences (`--no-index`).
pub fn run_diff(repo: &Repo, args: &[String]) -> Result<String> {
    let output = repo.command(args).output().map_err(GitError::Spawn)?;
    match output.status.code() {
        Some(0 | 1) => Ok(String::from_utf8_lossy(&output.stdout).into_owned()),
        _ => Err(GitError::Failed {
            command: format!("git {}", args.first().map_or("", String::as_str)),
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        }),
    }
}

/// One file's patch, kept as git wrote it so that parts of it can be
/// applied.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Patch {
    /// `diff --git`, `index`, `---`, `+++` and other header lines.
    pub header: Vec<String>,
    pub hunks: Vec<Hunk>,
}

/// A hunk: its `@@` line and its lines, with their `+`, `-` or space.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hunk {
    pub header: String,
    pub lines: Vec<String>,
}

impl Hunk {
    fn is_change(line: &str) -> bool {
        line.starts_with('+') || line.starts_with('-')
    }

    /// The `@@` line with other line counts. (A range that is no longer
    /// empty cannot start at line 0, as a new file's does.)
    fn recounted(&self, old_count: u32, new_count: u32) -> String {
        let mut words = self.header.split(' ');
        let (Some("@@"), Some(old), Some(new)) = (words.next(), words.next(), words.next()) else {
            return self.header.clone();
        };
        let start = |range: &str| -> u32 {
            range[1..]
                .split(',')
                .next()
                .and_then(|n| n.parse().ok())
                .unwrap_or(0)
        };
        let (old_start, new_start) = (start(old), start(new));
        let fix = |start: u32, count: u32| if count > 0 { start.max(1) } else { start };
        let rest: Vec<&str> = words.collect();
        format!(
            "@@ -{},{old_count} +{},{new_count} {}",
            fix(old_start, old_count),
            fix(new_start, new_count),
            rest.join(" ")
        )
    }
}

impl Patch {
    /// Parses the patch of a single file (`diff --cc` patches and those
    /// without hunks, as for binary files, have none that can be applied).
    #[must_use]
    pub fn parse(text: &str) -> Self {
        let mut patch = Self::default();
        let combined = text.starts_with("diff --cc ") || text.starts_with("diff --combined ");
        for line in text.lines() {
            if line.starts_with("@@ ") && !combined {
                patch.hunks.push(Hunk {
                    header: line.to_owned(),
                    lines: Vec::new(),
                });
            } else if let Some(hunk) = patch.hunks.last_mut() {
                hunk.lines.push(line.to_owned());
            } else if !combined {
                patch.header.push(line.to_owned());
            }
        }
        patch
    }

    /// Whether `line` of `hunk` is an added or removed line.
    #[must_use]
    pub fn is_change(&self, hunk: usize, line: usize) -> bool {
        self.hunks
            .get(hunk)
            .and_then(|h| h.lines.get(line))
            .is_some_and(|l| Hunk::is_change(l))
    }

    /// A patch with only the selected added and removed lines, to apply to
    /// the index (or with `reverse`, to take back from it or the working
    /// tree). `None` when no change is selected.
    ///
    /// Applied forward, an unselected removed line stays (as context) and an
    /// unselected added line is left out; applied in reverse, the other way
    /// round. Line numbers are left to `git apply --recount`.
    #[must_use]
    pub fn select(&self, selected: impl Fn(usize, usize) -> bool, reverse: bool) -> Option<String> {
        let mut all = true;
        let mut any = false;
        let mut body = String::new();
        for (h, hunk) in self.hunks.iter().enumerate() {
            let mut lines = String::new();
            let mut hunk_any = false;
            let (mut old_count, mut new_count) = (0, 0);
            // Whether the line before a "\ No newline" marker was kept.
            let mut kept = false;
            for (l, line) in hunk.lines.iter().enumerate() {
                let keep_as = match line.as_bytes().first() {
                    Some(b'+' | b'-') if selected(h, l) => {
                        hunk_any = true;
                        Some(line.clone())
                    }
                    Some(b'+' | b'-') => {
                        all = false;
                        // A line of the side the patch applies to stays, as
                        // context; one of the other side is left out.
                        (line.starts_with('+') == reverse).then(|| format!(" {}", &line[1..]))
                    }
                    Some(b'\\') => {
                        if kept {
                            let _ = writeln!(lines, "{line}");
                        }
                        continue;
                    }
                    _ => Some(line.clone()),
                };
                kept = keep_as.is_some();
                if let Some(text) = keep_as {
                    match text.as_bytes().first() {
                        Some(b'+') => new_count += 1,
                        Some(b'-') => old_count += 1,
                        _ => {
                            old_count += 1;
                            new_count += 1;
                        }
                    }
                    let _ = writeln!(lines, "{text}");
                }
            }
            if hunk_any {
                any = true;
                let _ = writeln!(body, "{}", hunk.recounted(old_count, new_count));
                body.push_str(&lines);
            } else if hunk.lines.iter().any(|l| Hunk::is_change(l)) {
                all = false;
            }
        }
        if !any {
            return None;
        }
        // Part of a new file can be added as a new file, and part of a
        // deletion taken back as one; but taking back part of a new file,
        // or deleting part of a file, changes the file instead.
        let has = |prefix: &str| self.header.iter().any(|l| l.starts_with(prefix));
        let as_change = !all
            && if reverse {
                has("new file mode ")
            } else {
                has("deleted file mode ")
            };
        let mut out = String::new();
        for line in &self.header {
            if as_change {
                if line.starts_with("new file mode ") || line.starts_with("deleted file mode ") {
                    continue;
                }
                if line.starts_with("index ") {
                    continue;
                }
                if line == "--- /dev/null" {
                    let _ = writeln!(out, "--- a/{}", self.path().unwrap_or_default());
                    continue;
                }
                if line == "+++ /dev/null" {
                    let _ = writeln!(out, "+++ b/{}", self.path().unwrap_or_default());
                    continue;
                }
            }
            let _ = writeln!(out, "{line}");
        }
        out.push_str(&body);
        Some(out)
    }

    /// The file's path, from the `+++` or `---` line.
    fn path(&self) -> Option<String> {
        self.header.iter().find_map(|l| {
            l.strip_prefix("+++ b/")
                .or_else(|| l.strip_prefix("--- a/"))
                .map(str::to_owned)
        })
    }
}

/// How a (part of a) patch is applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Apply {
    /// Add to the index.
    Stage,
    /// Take back from the index.
    Unstage,
    /// Take back from the working tree.
    Discard,
}

impl Apply {
    #[must_use]
    pub fn reverse(self) -> bool {
        self != Self::Stage
    }
}

/// Applies a patch made by [`Patch::select`].
pub fn apply(repo: &Repo, patch: &str, how: Apply) -> Result<()> {
    let mut args = vec!["apply", "--recount", "--whitespace=nowarn"];
    if how != Apply::Discard {
        args.push("--cached");
    }
    if how.reverse() {
        args.push("--reverse");
    }
    args.push("-");
    repo.run_with_input(args, patch.as_bytes()).map(drop)
}

/// Stages whole files (also deletions, new files and resolved conflicts).
pub fn stage_files(repo: &Repo, paths: &[String]) -> Result<()> {
    let mut args = vec!["add".to_owned(), "-A".into(), "--".into()];
    args.extend(paths.iter().cloned());
    repo.run(args).map(drop)
}

/// Unstages whole files: puts back in the index what `base` has.
pub fn unstage_files(repo: &Repo, base: &str, entries: &[&Entry]) -> Result<()> {
    let mut args = vec![
        "reset".to_owned(),
        "-q".into(),
        base.to_owned(),
        "--".into(),
    ];
    for e in entries {
        args.push(e.path.clone());
        args.extend(e.old_path.iter().cloned());
    }
    repo.run(args).map(drop)
}

/// Throws away the working tree's changes to files: puts back what the
/// index has, and deletes untracked files.
pub fn discard_files(repo: &Repo, entries: &[&Entry]) -> Result<()> {
    let (untracked, tracked): (Vec<&Entry>, Vec<&Entry>) =
        entries.iter().partition(|e| e.change == Change::Untracked);
    if !tracked.is_empty() {
        let mut args = vec!["checkout".to_owned(), "-q".into(), "--".into()];
        args.extend(tracked.iter().map(|e| e.path.clone()));
        repo.run(args)?;
    }
    if !untracked.is_empty() {
        let mut args = vec!["clean".to_owned(), "-q".into(), "-f".into(), "--".into()];
        args.extend(untracked.iter().map(|e| e.path.clone()));
        repo.run(args)?;
    }
    Ok(())
}

/// Commits the index with `message`; returns git's summary line.
pub fn commit(repo: &Repo, message: &str, amend: bool) -> Result<String> {
    let mut args = vec!["commit", "-q", "-F", "-"];
    if amend {
        args.push("--amend");
    }
    repo.run_with_input(args, message.as_bytes())?;
    repo.run_text(["log", "-1", "--format=%h %s"])
}

/// The message of the last commit (to amend it).
pub fn head_message(repo: &Repo) -> Result<String> {
    repo.run_text(["log", "-1", "--format=%B", "HEAD"])
}

/// Name and email from git's identity variable (`GIT_AUTHOR_IDENT` or
/// `GIT_COMMITTER_IDENT`), without the date.
pub fn ident(repo: &Repo, var: &str) -> Result<String> {
    let ident = repo.run_text(["var", var])?;
    // "Name <email> 1700000000 +0100"
    Ok(ident
        .rsplitn(3, ' ')
        .nth(2)
        .map_or(ident.clone(), str::to_owned))
}

/// `message` with a `Signed-off-by:` trailer for `ident`, as `git gui`'s
/// Sign Off button adds it.
#[must_use]
pub fn sign_off(message: &str, ident: &str) -> String {
    let trailer = format!("Signed-off-by: {ident}");
    let message = message.trim_end();
    if message.lines().any(|l| l == trailer) {
        return format!("{message}\n");
    }
    let last_is_trailer = message
        .lines()
        .last()
        .is_some_and(|l| l.split_once(": ").is_some_and(|(k, _)| !k.contains(' ')));
    let sep = if message.is_empty() {
        ""
    } else if last_is_trailer {
        "\n"
    } else {
        "\n\n"
    };
    format!("{message}{sep}{trailer}\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATCH: &str = "\
diff --git a/f.txt b/f.txt
index 1111111..2222222 100644
--- a/f.txt
+++ b/f.txt
@@ -1,4 +1,4 @@
 one
-two
+TWO
 three
 four
@@ -10,3 +10,4 @@ fn x
 ten
+ten and a half
 eleven
 twelve
";

    #[test]
    fn parses_hunks() {
        let p = Patch::parse(PATCH);
        assert_eq!(p.header.len(), 4);
        assert_eq!(p.hunks.len(), 2);
        assert_eq!(
            p.hunks[0].lines,
            [" one", "-two", "+TWO", " three", " four"]
        );
        assert!(p.is_change(0, 1) && !p.is_change(0, 0));
    }

    #[test]
    fn selects_a_hunk() {
        let p = Patch::parse(PATCH);
        let out = p.select(|h, _| h == 1, false).unwrap();
        assert!(out.starts_with("diff --git a/f.txt b/f.txt\nindex"));
        assert!(out.ends_with("@@ -10,3 +10,4 @@ fn x\n ten\n+ten and a half\n eleven\n twelve\n"));
        assert!(!out.contains("TWO"));
        assert_eq!(p.select(|_, _| false, false), None);
    }

    #[test]
    fn selects_lines_forward_and_reverse() {
        let p = Patch::parse(PATCH);
        // Only the removal of "two": the added line is left out.
        let stage = p.select(|h, l| h == 0 && l == 1, false).unwrap();
        assert!(stage.ends_with("@@ -1,4 +1,3 @@\n one\n-two\n three\n four\n"));
        // Taking back only "+TWO": the removed line is not in the index.
        let unstage = p.select(|h, l| h == 0 && l == 2, true).unwrap();
        assert!(unstage.ends_with("@@ -1,3 +1,4 @@\n one\n+TWO\n three\n four\n"));
        // Staging only "+TWO": "two" stays, as context.
        let stage = p.select(|h, l| h == 0 && l == 2, false).unwrap();
        assert!(stage.ends_with("@@ -1,4 +1,5 @@\n one\n two\n+TWO\n three\n four\n"));
    }

    #[test]
    fn part_of_a_new_file_changes_the_file() {
        let text = "\
diff --git a/n b/n
new file mode 100644
index 0000000..3333333
--- /dev/null
+++ b/n
@@ -0,0 +1,2 @@
+a
+b
";
        let p = Patch::parse(text);
        let whole = p.select(|_, _| true, true).unwrap();
        assert_eq!(whole, text);
        let part = p.select(|_, l| l == 1, true).unwrap();
        assert_eq!(
            part,
            "diff --git a/n b/n\n--- a/n\n+++ b/n\n@@ -1,1 +1,2 @@\n a\n+b\n"
        );
        // Staging part of it adds a smaller new file.
        let part = p.select(|_, l| l == 1, false).unwrap();
        assert!(part.contains("new file mode 100644\n"));
        assert!(part.ends_with("--- /dev/null\n+++ b/n\n@@ -0,0 +1,1 @@\n+b\n"));
    }

    #[test]
    fn keeps_no_newline_markers_with_their_line() {
        let text = "\
diff --git a/f b/f
--- a/f
+++ b/f
@@ -1 +1 @@
-old
\\ No newline at end of file
+new
\\ No newline at end of file
";
        let p = Patch::parse(text);
        let only_old = p.select(|_, l| l == 0, false).unwrap();
        assert!(only_old.ends_with("@@ -1,1 +1,0 @@\n-old\n\\ No newline at end of file\n"));
    }

    #[test]
    fn parses_name_status() {
        let out = b"M\0src/a.rs\0R087\0old.rs\0new.rs\0D\0gone\0U\0c.txt\0";
        let e = parse_name_status(out);
        assert_eq!(e.len(), 4);
        assert_eq!(e[1].path, "new.rs");
        assert_eq!(e[1].old_path.as_deref(), Some("old.rs"));
        assert_eq!(e[1].change, Change::Renamed);
        assert_eq!(e[2].change, Change::Deleted);
        assert_eq!(e[3].change, Change::Unmerged);
    }

    /// A repository with one commit of `f.txt` (twelve lines), in a
    /// temporary directory.
    fn repo_with_file() -> (tempfile::TempDir, Repo) {
        let dir = tempfile::tempdir().unwrap();
        let git = |args: &[&str]| {
            let ok = std::process::Command::new("git")
                .current_dir(dir.path())
                .args(args)
                .output()
                .unwrap()
                .status
                .success();
            assert!(ok, "git {args:?}");
        };
        git(&["init", "-q"]);
        git(&["config", "user.name", "T"]);
        git(&["config", "user.email", "t@example.com"]);
        let lines: Vec<String> = (1..=12).map(|i| format!("line {i}")).collect();
        std::fs::write(dir.path().join("f.txt"), lines.join("\n") + "\n").unwrap();
        git(&["add", "f.txt"]);
        git(&["commit", "-q", "-m", "one"]);
        let repo = Repo::discover(dir.path()).unwrap();
        (dir, repo)
    }

    #[test]
    fn stages_a_hunk_and_commits_it() {
        let (dir, repo) = repo_with_file();
        let path = dir.path().join("f.txt");
        let text = std::fs::read_to_string(&path).unwrap();
        let text = text
            .replace("line 2\n", "line two\n")
            .replace("line 11\n", "line eleven\n");
        std::fs::write(&path, text).unwrap();
        std::fs::write(dir.path().join("new.txt"), "new\n").unwrap();

        let st = status(&repo, false).unwrap();
        assert_eq!(st.staged, []);
        let changes: Vec<(&str, Change)> = st
            .unstaged
            .iter()
            .map(|e| (e.path.as_str(), e.change))
            .collect();
        assert_eq!(
            changes,
            [("f.txt", Change::Modified), ("new.txt", Change::Untracked)]
        );

        // Stage the second hunk only.
        let entry = &st.unstaged[0];
        let diff = run_diff(&repo, &diff_args(entry, Side::Unstaged, &st.base, 1)).unwrap();
        let patch = Patch::parse(&diff);
        assert_eq!(patch.hunks.len(), 2);
        let part = patch.select(|h, _| h == 1, false).unwrap();
        apply(&repo, &part, Apply::Stage).unwrap();
        let cached = repo.run_text(["diff", "--cached"]).unwrap();
        assert!(cached.contains("+line eleven") && !cached.contains("+line two"));

        // Unstage it again, then stage the whole file and the new one.
        let st = status(&repo, false).unwrap();
        let staged: Vec<&Entry> = st.staged.iter().collect();
        unstage_files(&repo, &st.base, &staged).unwrap();
        assert_eq!(repo.run_text(["diff", "--cached"]).unwrap(), "");
        stage_files(&repo, &["f.txt".into(), "new.txt".into()]).unwrap();
        let st = status(&repo, false).unwrap();
        assert_eq!(st.staged.len(), 2);
        assert_eq!(st.unstaged, []);

        let summary = commit(&repo, "Two\n\nBody\n", false).unwrap();
        assert!(summary.ends_with(" Two"), "{summary}");
        assert_eq!(head_message(&repo).unwrap(), "Two\n\nBody");
        // Amending compares with the commit before.
        let st = status(&repo, true).unwrap();
        assert_eq!(st.staged.len(), 2);
    }

    #[test]
    fn discards_lines_and_files() {
        let (dir, repo) = repo_with_file();
        let path = dir.path().join("f.txt");
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::write(&path, text.replace("line 5\n", "line 5\nextra\nmore\n")).unwrap();
        std::fs::write(dir.path().join("junk.txt"), "junk\n").unwrap();
        let st = status(&repo, false).unwrap();
        let diff = run_diff(
            &repo,
            &diff_args(&st.unstaged[0], Side::Unstaged, &st.base, 3),
        )
        .unwrap();
        let patch = Patch::parse(&diff);
        // Throw away "extra" only.
        let line = patch.hunks[0]
            .lines
            .iter()
            .position(|l| l == "+extra")
            .unwrap();
        let part = patch.select(|_, l| l == line, true).unwrap();
        apply(&repo, &part, Apply::Discard).unwrap();
        // With core.autocrlf (Git for Windows sets it), git writes CRLF.
        let now = std::fs::read_to_string(&path)
            .unwrap()
            .replace("\r\n", "\n");
        assert!(now.contains("line 5\nmore\nline 6"), "{now}");

        let st = status(&repo, false).unwrap();
        let all: Vec<&Entry> = st.unstaged.iter().collect();
        discard_files(&repo, &all).unwrap();
        assert!(!dir.path().join("junk.txt").exists());
        assert_eq!(status(&repo, false).unwrap().unstaged, []);
    }

    #[test]
    fn signs_off() {
        let id = "A U Thor <a@example.com>";
        assert_eq!(sign_off("", id), format!("Signed-off-by: {id}\n"));
        assert_eq!(
            sign_off("Fix it\n", id),
            format!("Fix it\n\nSigned-off-by: {id}\n")
        );
        assert_eq!(
            sign_off("Fix it\n\nCo-authored-by: X <x@y>", id),
            format!("Fix it\n\nCo-authored-by: X <x@y>\nSigned-off-by: {id}\n")
        );
        let signed = sign_off("Fix it", id);
        assert_eq!(sign_off(&signed, id), signed);
    }
}
