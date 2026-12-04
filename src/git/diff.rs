//! Running `git diff-*` and parsing patches into display lines.

use std::fmt::Write as _;
use std::ops::Range;
use std::path::Path;

use super::{Oid, Repo, Result, unquote_path};

/// How a diff line is shown (gitk's text tags).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    /// The `---- path ----` bar that starts each file.
    FileSep,
    /// Extended header lines: index, mode, rename, binary...
    FileHeader,
    /// `@@ -a,b +c,d @@`.
    Hunk,
    Context,
    /// A removed line (single-parent diff).
    Removed,
    /// An added line (single-parent diff).
    Added,
    /// Combined diff: removed relative to parent `n` (the first parent with a `-`).
    MergeRemoved(u8),
    /// Combined diff: line present in the merge result only.
    MergeAdded,
    /// A line assembled from `--word-diff=porcelain` output; see `spans`.
    Words,
    /// Anything else (`\ No newline at end of file`, separators, ...).
    Meta,
}

/// Part of a word-diff line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpanKind {
    Common,
    Removed,
    Added,
}

/// One line of a parsed diff.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffLine {
    pub kind: LineKind,
    /// The text, with tabs expanded.
    pub text: String,
    /// Index into [`Diff::files`].
    pub file: Option<u32>,
    /// Line number in the old (first parent) version, 0 if not applicable.
    pub old_line: u32,
    /// Line number in the new version, 0 if not applicable.
    pub new_line: u32,
    /// For [`LineKind::Words`]: byte ranges of `text` and their kind.
    pub spans: Vec<(SpanKind, Range<usize>)>,
}

impl DiffLine {
    fn new(kind: LineKind, text: String, file: Option<u32>) -> Self {
        Self {
            kind,
            text,
            file,
            old_line: 0,
            new_line: 0,
            spans: Vec::new(),
        }
    }
}

/// A file touched by the diff.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffFile {
    /// Path in the new version (repository relative).
    pub path: String,
    /// Path in the old version, for renames and copies.
    pub old_path: Option<String>,
    /// Index of the file's [`LineKind::FileSep`] line.
    pub line: usize,
}

/// A parsed diff: the files it touches and its lines.
#[derive(Debug, Clone, Default)]
pub struct Diff {
    pub files: Vec<DiffFile>,
    pub lines: Vec<DiffLine>,
}

/// User-selectable diff options (from the details pane toolbar).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffOptions {
    pub context: u32,
    pub ignore_space: bool,
    pub word_diff: bool,
    /// Limit the diff to these paths (empty = everything).
    pub paths: Vec<String>,
    pub tab_width: usize,
    /// Show untracked files as new files in the diff of the unstaged
    /// changes.
    pub untracked: bool,
}

impl Default for DiffOptions {
    fn default() -> Self {
        Self {
            context: 3,
            ignore_space: false,
            word_diff: false,
            paths: Vec::new(),
            tab_width: 8,
            untracked: false,
        }
    }
}

/// What to diff.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffTarget {
    /// A commit against its parent(s); combined diff for merges. Also works
    /// for the local-changes pseudo commits.
    Commit(Oid),
    /// Between two arbitrary commits (either may be a pseudo commit).
    Between { from: Oid, to: Oid },
}

/// One side of a diff.
#[derive(Clone, Copy, PartialEq, Eq)]
enum End {
    WorkTree,
    Index,
    Head,
    Commit(Oid),
}

/// Builds the git command line for a diff, following gitk's `diffcmd`.
#[must_use]
pub fn diff_args(target: DiffTarget, opts: &DiffOptions) -> Vec<String> {
    let mut flags: Vec<String> = [
        "-p",
        "--textconv",
        "--submodule",
        "-C",
        "--cc",
        "--no-color",
        "--no-ext-diff",
        "--src-prefix=a/",
        "--dst-prefix=b/",
    ]
    .iter()
    .map(|s| (*s).to_owned())
    .collect();
    flags.push(format!("-U{}", opts.context));
    if opts.ignore_space {
        flags.push("-w".into());
    }
    if opts.word_diff {
        flags.push("--word-diff=porcelain".into());
    }

    let end = |id: Oid| match id {
        Oid::WORKTREE => End::WorkTree,
        Oid::INDEX => End::Index,
        id => End::Commit(id),
    };
    let (from, to) = match target {
        DiffTarget::Commit(Oid::WORKTREE) => (End::Index, End::WorkTree),
        DiffTarget::Commit(Oid::INDEX) => (End::Head, End::Index),
        DiffTarget::Commit(id) => {
            let mut args = vec!["diff-tree".into(), "-r".into(), "--root".into()];
            args.push("--no-commit-id".into());
            args.extend(flags);
            args.push(id.to_hex());
            push_paths(&mut args, &opts.paths);
            return args;
        }
        DiffTarget::Between { from, to } => (end(from), end(to)),
    };
    let rev = |e: End| match e {
        End::Commit(id) => id.to_hex(),
        _ => "HEAD".to_owned(),
    };

    let mut args: Vec<String>;
    match (from, to) {
        (End::WorkTree, End::WorkTree) | (End::Index, End::Index) => {
            args = vec!["diff-files".into()];
            args.extend(flags);
            // Identical sides: make the diff empty.
            args.push("--quiet".into());
        }
        (End::Index, End::WorkTree) | (End::WorkTree, End::Index) => {
            args = vec!["diff-files".into()];
            args.extend(flags);
            if from == End::WorkTree {
                args.push("-R".into());
            }
        }
        (End::WorkTree, other) | (other, End::WorkTree) => {
            args = vec!["diff-index".into()];
            args.extend(flags);
            if from == End::WorkTree {
                args.push("-R".into());
            }
            args.push(rev(other));
        }
        (End::Index, other) | (other, End::Index) => {
            args = vec!["diff-index".into(), "--cached".into()];
            args.extend(flags);
            args.push("--ignore-submodules=dirty".into());
            if from == End::Index {
                args.push("-R".into());
            }
            args.push(rev(other));
        }
        (a, b) => {
            args = vec!["diff-tree".into(), "-r".into(), "--no-commit-id".into()];
            args.extend(flags);
            args.push(rev(a));
            args.push(rev(b));
        }
    }
    push_paths(&mut args, &opts.paths);
    args
}

fn push_paths(args: &mut Vec<String>, paths: &[String]) {
    args.push("--".into());
    args.extend(paths.iter().cloned());
}

/// Runs the diff and parses it.
pub fn load(repo: &Repo, target: DiffTarget, opts: &DiffOptions) -> Result<Diff> {
    let mut text = String::from_utf8_lossy(&repo.run(diff_args(target, opts))?).into_owned();
    if opts.untracked && target == DiffTarget::Commit(Oid::WORKTREE) {
        untracked_patches(repo, opts, &mut text);
    }
    Ok(parse(&text, opts.tab_width, opts.word_diff))
}

/// The most untracked files shown in a diff.
const MAX_UNTRACKED: usize = 200;

/// The largest untracked file whose content is shown.
const MAX_UNTRACKED_SIZE: u64 = 1 << 20;

/// Appends patches adding the untracked files (in `opts.paths`, or the
/// whole work tree), as `git diff` shows new files. git itself leaves them
/// out of the unstaged changes.
fn untracked_patches(repo: &Repo, opts: &DiffOptions, out: &mut String) {
    let Some(top) = repo.work_tree() else {
        return;
    };
    let mut args = vec![
        "ls-files",
        "--others",
        "--exclude-standard",
        "--full-name",
        "-z",
        "--",
    ];
    super::push_pathspecs(&mut args, &opts.paths);
    let Ok(list) = repo.run(args) else {
        return;
    };
    let names = list
        .split(|&b| b == 0)
        // A directory: a nested repository.
        .filter(|name| !name.is_empty() && !name.ends_with(b"/"));
    for name in names.take(MAX_UNTRACKED) {
        let name = String::from_utf8_lossy(name);
        let Some(file) = NewFile::read(&top.join(&*name)) else {
            continue;
        };
        file.patch(&name, opts.word_diff, out);
    }
}

/// An untracked file, as a patch shows it.
struct NewFile {
    mode: &'static str,
    /// `None` when too large to show.
    content: Option<Vec<u8>>,
}

impl NewFile {
    fn read(path: &Path) -> Option<Self> {
        let meta = std::fs::symlink_metadata(path).ok()?;
        if meta.file_type().is_symlink() {
            let target = std::fs::read_link(path).ok()?;
            return Some(Self {
                mode: "120000",
                content: Some(target.into_os_string().into_encoded_bytes()),
            });
        }
        if !meta.is_file() {
            return None;
        }
        let content = if meta.len() <= MAX_UNTRACKED_SIZE {
            Some(std::fs::read(path).ok()?)
        } else {
            None
        };
        Some(Self {
            mode: if is_executable(&meta) {
                "100755"
            } else {
                "100644"
            },
            content,
        })
    }

    /// Appends the patch adding the file `name` (relative to the top of the
    /// work tree).
    fn patch(&self, name: &str, word_diff: bool, out: &mut String) {
        let (a, b) = (
            quote_path(&format!("a/{name}")),
            quote_path(&format!("b/{name}")),
        );
        let _ = writeln!(out, "diff --git {a} {b}");
        let _ = writeln!(out, "new file mode {}", self.mode);
        let Some(content) = &self.content else {
            let _ = writeln!(out, "(untracked file larger than 1 MiB: not shown)");
            return;
        };
        if content.is_empty() {
            return;
        }
        // git's test for binary content.
        if content.iter().take(8000).any(|&c| c == 0) {
            let _ = writeln!(out, "Binary files /dev/null and {b} differ");
            return;
        }
        let text = String::from_utf8_lossy(content);
        let complete = text.ends_with('\n');
        let lines: Vec<&str> = text
            .strip_suffix('\n')
            .unwrap_or(&text)
            .split('\n')
            .collect();
        let _ = writeln!(out, "--- /dev/null");
        let _ = writeln!(out, "+++ {b}");
        match lines.len() {
            1 => out.push_str("@@ -0,0 +1 @@\n"),
            n => {
                let _ = writeln!(out, "@@ -0,0 +1,{n} @@");
            }
        }
        for line in lines {
            let _ = writeln!(out, "+{line}");
            if word_diff {
                out.push_str("~\n");
            }
        }
        if !complete {
            out.push_str("\\ No newline at end of file\n");
        }
    }
}

#[cfg(unix)]
fn is_executable(meta: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt as _;
    meta.permissions().mode() & 0o111 != 0
}

#[cfg(not(unix))]
fn is_executable(_meta: &std::fs::Metadata) -> bool {
    false
}

/// Quotes a path as git does in patches (`"a/tab\there"`), when needed.
fn quote_path(path: &str) -> String {
    let needs = |b: u8| b < 0x20 || b == b'"' || b == b'\\' || b >= 0x7f;
    if !path.bytes().any(needs) {
        return path.to_owned();
    }
    let mut s = String::from("\"");
    for b in path.bytes() {
        match b {
            b'\t' => s.push_str("\\t"),
            b'\n' => s.push_str("\\n"),
            b'\r' => s.push_str("\\r"),
            b'"' => s.push_str("\\\""),
            b'\\' => s.push_str("\\\\"),
            b if needs(b) => {
                let _ = write!(s, "\\{b:03o}");
            }
            b => s.push(char::from(b)),
        }
    }
    s.push('"');
    s
}

/// Appends `s` to `out`, expanding tabs relative to the start of `out`.
fn push_expanded(out: &mut String, s: &str, tab: usize) {
    if !s.contains('\t') {
        out.push_str(s);
        return;
    }
    let tab = tab.max(1);
    let mut col = out.chars().count();
    for c in s.chars() {
        if c == '\t' {
            let n = tab - col % tab;
            out.extend(std::iter::repeat_n(' ', n));
            col += n;
        } else {
            out.push(c);
            col += 1;
        }
    }
}

fn expand(s: &str, tab: usize) -> String {
    let mut out = String::with_capacity(s.len());
    push_expanded(&mut out, s, tab);
    out
}

/// The `---- name ----` separator text gitk uses (centred in 80 columns).
#[must_use]
pub fn file_separator(name: &str) -> String {
    let pad = (78usize.saturating_sub(name.chars().count()) / 2).min(39);
    let dashes = "-".repeat(pad.saturating_sub(1));
    format!("{dashes} {name} {dashes}")
}

/// Extracts the file name from the rest of a `diff --git ` line, when it is
/// unambiguous (same name on both sides).
fn git_header_name(rest: &str) -> Option<String> {
    if rest.starts_with('"') {
        // Quoted: find the end of the first token.
        let bytes = rest.as_bytes();
        let mut i = 1;
        while i < bytes.len() {
            match bytes[i] {
                b'\\' => i += 2,
                b'"' => break,
                _ => i += 1,
            }
        }
        let first = unquote_path(rest.get(..=i)?);
        return first.strip_prefix("a/").map(str::to_owned);
    }
    let l = rest.len();
    let i = l / 2;
    if l % 2 == 1
        && rest.as_bytes().get(i) == Some(&b' ')
        && rest.get(2..i).is_some()
        && rest.get(2..i) == rest.get(i + 3..)
    {
        return rest.get(2..i).map(str::to_owned);
    }
    None
}

fn strip_side_prefix(s: &str) -> Option<String> {
    let s = unquote_path(s);
    if s == "/dev/null" {
        return None;
    }
    Some(
        s.strip_prefix("a/")
            .or_else(|| s.strip_prefix("b/"))
            .unwrap_or(&s)
            .to_owned(),
    )
}

#[derive(Default)]
struct Parser {
    diff: Diff,
    tab: usize,
    word_mode: bool,
    in_header: bool,
    file: Option<u32>,
    nparents: usize,
    old_no: u32,
    new_no: u32,
    word_line: Option<DiffLine>,
    word_has_old: bool,
    word_has_new: bool,
}

impl Parser {
    fn push(&mut self, kind: LineKind, text: &str) {
        let mut line = DiffLine::new(kind, expand(text, self.tab), self.file);
        match kind {
            LineKind::Context => {
                line.old_line = self.old_no;
                line.new_line = self.new_no;
                self.old_no += 1;
                self.new_no += 1;
            }
            LineKind::Removed | LineKind::MergeRemoved(_) => {
                line.old_line = self.old_no;
                self.old_no += 1;
            }
            LineKind::Added | LineKind::MergeAdded => {
                line.new_line = self.new_no;
                self.new_no += 1;
            }
            _ => {}
        }
        self.diff.lines.push(line);
    }

    fn set_file_name(&mut self, name: String) {
        if let Some(f) = self.file {
            let file = &mut self.diff.files[f as usize];
            self.diff.lines[file.line].text = file_separator(&name);
            file.path = name;
        }
    }

    fn file_name_known(&self) -> bool {
        self.file
            .is_some_and(|f| !self.diff.files[f as usize].path.is_empty())
    }

    fn start_file(&mut self, name: Option<String>) {
        self.flush_words();
        self.diff
            .lines
            .push(DiffLine::new(LineKind::Meta, String::new(), None));
        let idx = self.diff.files.len() as u32;
        self.diff.files.push(DiffFile {
            path: String::new(),
            old_path: None,
            line: self.diff.lines.len(),
        });
        self.file = Some(idx);
        self.diff
            .lines
            .push(DiffLine::new(LineKind::FileSep, String::new(), self.file));
        if let Some(name) = name {
            self.set_file_name(name);
        }
        self.in_header = true;
        self.nparents = 1;
    }

    fn flush_words(&mut self) {
        if let Some(line) = self.word_line.take() {
            self.diff.lines.push(line);
            if self.word_has_old {
                self.old_no += 1;
            }
            if self.word_has_new {
                self.new_no += 1;
            }
        }
        self.word_has_old = false;
        self.word_has_new = false;
    }

    fn word_part(&mut self, kind: SpanKind, s: &str) {
        let (old_no, new_no, file) = (self.old_no, self.new_no, self.file);
        let line = self.word_line.get_or_insert_with(|| {
            let mut l = DiffLine::new(LineKind::Words, String::new(), file);
            l.old_line = old_no;
            l.new_line = new_no;
            l
        });
        let start = line.text.len();
        push_expanded(&mut line.text, s, self.tab);
        let end = line.text.len();
        line.spans.push((kind, start..end));
        match kind {
            SpanKind::Common => {
                self.word_has_old = true;
                self.word_has_new = true;
            }
            SpanKind::Removed => self.word_has_old = true,
            SpanKind::Added => self.word_has_new = true,
        }
    }

    fn hunk(&mut self, line: &str) {
        self.flush_words();
        let ats = line.bytes().take_while(|&b| b == b'@').count();
        self.nparents = ats.saturating_sub(1).max(1);
        let mut old = 0;
        let mut new = 0;
        for word in line[ats..].split_whitespace() {
            if word.starts_with('@') {
                break;
            }
            let num = |w: &str| {
                w[1..]
                    .split(',')
                    .next()
                    .and_then(|n| n.parse::<u32>().ok())
                    .unwrap_or(0)
            };
            if word.starts_with('-') && old == 0 {
                old = num(word);
            } else if word.starts_with('+') {
                new = num(word);
            }
        }
        self.old_no = old;
        self.new_no = new;
        self.in_header = false;
        self.push(LineKind::Hunk, line);
    }

    fn header_line(&mut self, line: &str) {
        if let Some(name) = line
            .strip_prefix("rename from ")
            .or_else(|| line.strip_prefix("copy from "))
        {
            if let Some(f) = self.file {
                self.diff.files[f as usize].old_path = Some(unquote_path(name));
            }
        } else if let Some(name) = line
            .strip_prefix("rename to ")
            .or_else(|| line.strip_prefix("copy to "))
        {
            self.set_file_name(unquote_path(name));
        } else if let Some(name) = line.strip_prefix("--- ") {
            if !self.file_name_known()
                && let Some(n) = strip_side_prefix(name)
            {
                self.set_file_name(n);
            }
            return;
        } else if let Some(name) = line.strip_prefix("+++ ") {
            if let Some(n) = strip_side_prefix(name)
                && !self.file_name_known()
            {
                self.set_file_name(n);
            }
            self.in_header = false;
            return;
        }
        self.push(LineKind::FileHeader, line);
    }

    fn body_line(&mut self, line: &str) {
        if self.word_mode && self.nparents == 1 {
            // Word-diff porcelain mode (only ever produced for one parent).
            if let Some(rest) = line.strip_prefix(' ') {
                self.word_part(SpanKind::Common, rest);
                return;
            }
            if let Some(rest) = line.strip_prefix('-') {
                self.word_part(SpanKind::Removed, rest);
                return;
            }
            if let Some(rest) = line.strip_prefix('+') {
                self.word_part(SpanKind::Added, rest);
                return;
            }
            if line.starts_with('~') {
                if self.word_line.is_none() {
                    // An empty line.
                    self.word_part(SpanKind::Common, "");
                }
                self.flush_words();
                return;
            }
            self.flush_words();
            self.push(LineKind::Meta, line);
            return;
        }
        let n = self.nparents;
        let prefix = line.get(..n).unwrap_or(line);
        if prefix.len() == n && prefix.bytes().all(|b| matches!(b, b' ' | b'-' | b'+')) {
            let kind = if n == 1 {
                match prefix.as_bytes()[0] {
                    b'-' => LineKind::Removed,
                    b'+' => LineKind::Added,
                    _ => LineKind::Context,
                }
            } else if let Some(i) = prefix.find('-') {
                LineKind::MergeRemoved(i.min(255) as u8)
            } else if prefix.contains('+') {
                LineKind::MergeAdded
            } else {
                LineKind::Context
            };
            self.push(kind, line);
        } else {
            self.push(LineKind::Meta, line);
        }
    }
}

/// Parses `git diff` patch output (normal, `--cc` or, with `word_mode`,
/// `--word-diff=porcelain`).
#[must_use]
pub fn parse(text: &str, tab_width: usize, word_mode: bool) -> Diff {
    let mut p = Parser {
        tab: tab_width,
        word_mode,
        nparents: 1,
        ..Parser::default()
    };
    let text = text.strip_suffix('\n').unwrap_or(text);
    if text.is_empty() {
        return p.diff;
    }
    for line in text.split('\n') {
        if let Some(rest) = line.strip_prefix("diff --git ") {
            p.start_file(git_header_name(rest));
        } else if let Some(rest) = line
            .strip_prefix("diff --cc ")
            .or_else(|| line.strip_prefix("diff --combined "))
        {
            p.start_file(Some(unquote_path(rest)));
        } else if let Some(rest) = line.strip_prefix("* Unmerged path ") {
            p.start_file(Some(unquote_path(rest)));
            p.in_header = false;
        } else if line.starts_with("@@") {
            p.hunk(line);
        } else if line.starts_with("Submodule ") {
            p.flush_words();
            p.push(LineKind::FileHeader, line);
        } else if p.in_header {
            p.header_line(line);
        } else if p.file.is_none() {
            p.push(LineKind::Meta, line);
        } else {
            p.body_line(line);
        }
    }
    p.flush_words();
    p.diff
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATCH: &str = "diff --git a/src/main.rs b/src/main.rs
index 83db48f..bf269f4 100644
--- a/src/main.rs
+++ b/src/main.rs
@@ -1,3 +1,3 @@
 fn main() {
-\tprintln!(\"old\");
+\tprintln!(\"new\");
 }
diff --git a/old name.txt b/new name.txt
similarity index 90%
rename from old name.txt
rename to new name.txt
diff --git a/gone.txt b/gone.txt
deleted file mode 100644
index e69de29..0000000
";

    #[test]
    fn parses_files_and_lines() {
        let d = parse(PATCH, 4, false);
        let names: Vec<_> = d.files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(names, ["src/main.rs", "new name.txt", "gone.txt"]);
        assert_eq!(d.files[1].old_path.as_deref(), Some("old name.txt"));
        assert_eq!(d.lines[d.files[0].line].kind, LineKind::FileSep);
        assert!(d.lines[d.files[0].line].text.contains(" src/main.rs "));

        let kinds: Vec<_> = d
            .lines
            .iter()
            .filter(|l| l.file == Some(0))
            .map(|l| l.kind)
            .collect();
        assert_eq!(
            kinds,
            [
                LineKind::FileSep,
                LineKind::FileHeader,
                LineKind::Hunk,
                LineKind::Context,
                LineKind::Removed,
                LineKind::Added,
                LineKind::Context,
            ]
        );
        let removed = d
            .lines
            .iter()
            .find(|l| l.kind == LineKind::Removed)
            .unwrap();
        assert_eq!(removed.text, "-   println!(\"old\");");
        assert_eq!(removed.old_line, 2);
        let added = d.lines.iter().find(|l| l.kind == LineKind::Added).unwrap();
        assert_eq!(added.new_line, 2);
    }

    #[test]
    fn parses_combined_diff() {
        let patch = "diff --cc f.txt
index 1,2..3
--- a/f.txt
+++ b/f.txt
@@@ -1,1 -1,1 +1,2 @@@
- one
 -two
++both
";
        let d = parse(patch, 8, false);
        assert_eq!(d.files[0].path, "f.txt");
        let kinds: Vec<_> = d.lines.iter().map(|l| l.kind).collect();
        assert!(kinds.contains(&LineKind::MergeRemoved(0)));
        assert!(kinds.contains(&LineKind::MergeRemoved(1)));
        assert!(kinds.contains(&LineKind::MergeAdded));
    }

    #[test]
    fn parses_word_diff() {
        let patch = concat!(
            "diff --git a/a.txt b/a.txt\n",
            "index 1..2 100644\n",
            "--- a/a.txt\n",
            "+++ b/a.txt\n",
            "@@ -1,2 +1,2 @@\n",
            " hello \n",
            "-world\n",
            "+there\n",
            "~\n",
            " unchanged\n",
            "~\n",
        );
        let d = parse(patch, 8, true);
        let words: Vec<_> = d
            .lines
            .iter()
            .filter(|l| l.kind == LineKind::Words)
            .collect();
        assert_eq!(words.len(), 2);
        assert_eq!(words[0].text, "hello worldthere");
        assert_eq!(
            words[0].spans.iter().map(|s| s.0).collect::<Vec<_>>(),
            [SpanKind::Common, SpanKind::Removed, SpanKind::Added]
        );
        assert_eq!(words[1].old_line, 2);
        assert_eq!(words[1].new_line, 2);
    }

    #[test]
    fn quoted_header_names() {
        assert_eq!(
            git_header_name(r#""a/t\303\251st" "b/t\303\251st""#).as_deref(),
            Some("tést")
        );
        assert_eq!(git_header_name("a/x y b/x y").as_deref(), Some("x y"));
        assert_eq!(git_header_name("a/x b/y"), None);
    }

    #[test]
    fn command_lines() {
        let o = DiffOptions::default();
        let id = Oid::from_hex(&"1".repeat(40)).unwrap();
        let args = diff_args(DiffTarget::Commit(id), &o);
        assert_eq!(args[0], "diff-tree");
        assert!(args.contains(&"--cc".to_owned()));
        assert!(args.contains(&"-U3".to_owned()));

        let args = diff_args(DiffTarget::Commit(Oid::WORKTREE), &o);
        assert_eq!(args[0], "diff-files");
        assert!(!args.contains(&"-R".to_owned()));

        let args = diff_args(DiffTarget::Commit(Oid::INDEX), &o);
        assert_eq!(&args[..2], ["diff-index", "--cached"]);
        assert!(args.contains(&"HEAD".to_owned()));

        let args = diff_args(
            DiffTarget::Between {
                from: Oid::WORKTREE,
                to: id,
            },
            &o,
        );
        assert_eq!(args[0], "diff-index");
        assert!(args.contains(&"-R".to_owned()));
    }

    #[test]
    fn separator_is_centred() {
        let s = file_separator("abc");
        assert!(s.starts_with("---"));
        assert!(s.contains(" abc "));
        assert!(s.len() >= 70);
    }

    fn git(dir: &Path, args: &[&str]) -> Vec<u8> {
        let out = std::process::Command::new("git")
            .current_dir(dir)
            .args(args)
            .output()
            .unwrap();
        out.stdout
    }

    /// A repository with one commit, a change to a tracked file, and
    /// untracked files.
    fn repo_with_untracked_files() -> (tempfile::TempDir, Repo) {
        let dir = tempfile::tempdir().unwrap();
        let top = dir.path();
        git(top, &["init", "-q"]);
        git(top, &["config", "user.name", "T"]);
        git(top, &["config", "user.email", "t@example.com"]);
        std::fs::write(top.join(".gitignore"), "*.log\n").unwrap();
        std::fs::write(top.join("tracked.txt"), "one\n").unwrap();
        git(top, &["add", "."]);
        git(top, &["commit", "-q", "-m", "one"]);
        std::fs::write(top.join("tracked.txt"), "two\n").unwrap();
        std::fs::write(top.join("new.txt"), "first\n\tsecond").unwrap();
        std::fs::write(top.join("build.log"), "ignored\n").unwrap();
        std::fs::create_dir(top.join("sub")).unwrap();
        std::fs::write(top.join("sub/data.bin"), b"\0\x01").unwrap();
        let repo = Repo::discover(top).unwrap();
        (dir, repo)
    }

    #[test]
    fn untracked_file_patch_matches_git() {
        let (dir, _repo) = repo_with_untracked_files();
        let mut ours = String::new();
        NewFile::read(&dir.path().join("new.txt"))
            .unwrap()
            .patch("new.txt", false, &mut ours);
        let args = [
            "diff",
            "--no-index",
            "--no-color",
            "--",
            "/dev/null",
            "new.txt",
        ];
        let theirs = String::from_utf8(git(dir.path(), &args)).unwrap();
        // Without the blob ids, which gitk-rs does not compute.
        let theirs: String = theirs
            .split_inclusive('\n')
            .filter(|l| !l.starts_with("index "))
            .collect();
        assert_eq!(ours, theirs);
    }

    #[test]
    fn shows_untracked_files_as_new_files() {
        let (_dir, repo) = repo_with_untracked_files();
        let paths = |diff: &Diff| {
            diff.files
                .iter()
                .map(|f| f.path.clone())
                .collect::<Vec<_>>()
        };
        let target = DiffTarget::Commit(Oid::WORKTREE);
        let mut opts = DiffOptions::default();
        assert_eq!(paths(&load(&repo, target, &opts).unwrap()), ["tracked.txt"]);
        opts.untracked = true;
        let diff = load(&repo, target, &opts).unwrap();
        assert_eq!(paths(&diff), ["tracked.txt", "new.txt", "sub/data.bin"]);
        let added: Vec<_> = diff
            .lines
            .iter()
            .filter(|l| l.kind == LineKind::Added)
            .map(|l| l.text.as_str())
            .collect();
        assert_eq!(added, ["+two", "+first", "+       second"]);
        // Limited to some paths.
        opts.paths = vec!["sub".into()];
        assert_eq!(
            paths(&load(&repo, target, &opts).unwrap()),
            ["sub/data.bin"]
        );
    }

    #[test]
    fn untracked_files_are_local_changes() {
        let (dir, repo) = repo_with_untracked_files();
        git(dir.path(), &["checkout", "-q", "tracked.txt"]);
        let paths = Vec::new();
        assert_eq!(
            super::super::loader::has_local_changes(&repo, &paths, false),
            (false, false)
        );
        assert_eq!(
            super::super::loader::has_local_changes(&repo, &paths, true),
            (false, true)
        );
        let ignored = vec!["build.log".to_owned()];
        assert_eq!(
            super::super::loader::has_local_changes(&repo, &ignored, true),
            (false, false)
        );
    }

    #[test]
    fn quotes_paths_like_git() {
        assert_eq!(quote_path("a/plain name"), "a/plain name");
        assert_eq!(quote_path("a/tab\there"), r#""a/tab\there""#);
        assert_eq!(quote_path("a/café"), r#""a/caf\303\251""#);
        assert_eq!(unquote_path(&quote_path("a/q\"x\\y")), "a/q\"x\\y");
    }
}
