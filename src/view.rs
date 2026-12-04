//! Views: named sets of revision-selection criteria (gitk's View menu).

use serde::{Deserialize, Serialize};

use crate::git::loader::LogRequest;

/// The criteria editable in the view dialog, mirroring gitk's
/// `known_view_options`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewOptions {
    /// Branches & tags (space separated revisions/ranges).
    pub refs: String,
    pub all_refs: bool,
    pub branches: bool,
    pub tags: bool,
    pub remotes: bool,
    pub author: String,
    pub committer: String,
    pub message: String,
    pub all_match: bool,
    pub invert_grep: bool,
    pub pickaxe_regex: bool,
    pub pickaxe: String,
    pub since: String,
    pub until: String,
    pub limit: String,
    pub skip: String,
    pub date_order: bool,
    pub left_right: bool,
    pub first_parent: bool,
    pub simple_history: bool,
    /// Additional arguments to git log (shell-style quoting).
    pub extra_args: String,
    /// Files and directories to include, one per line.
    pub paths: String,
    /// Command to generate more commits to include.
    pub args_cmd: String,
}

/// A named view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct View {
    pub name: String,
    /// "Remember this view": saved across sessions.
    pub perm: bool,
    pub opts: ViewOptions,
}

impl View {
    /// gitk's built-in view 0, showing the history of `HEAD`.
    #[must_use]
    pub fn all_files() -> Self {
        Self {
            name: "All files".into(),
            perm: false,
            opts: ViewOptions::default(),
        }
    }

    /// The view created from command line arguments.
    #[must_use]
    pub fn from_command_line(args: &[String], paths: &[String], args_cmd: Option<&str>) -> Self {
        let mut opts = ViewOptions::from_args(args);
        opts.paths = paths.join("\n");
        args_cmd.unwrap_or_default().clone_into(&mut opts.args_cmd);
        Self {
            name: "Command line".into(),
            perm: false,
            opts,
        }
    }
}

/// Arguments that would break parsing of `git log` output, or that gitk-rs
/// sets itself; they are dropped.
fn is_ignored_arg(arg: &str) -> bool {
    const EXACT: &[&str] = &[
        "-p",
        "-u",
        "--patch",
        "-z",
        "--raw",
        "--patch-with-raw",
        "--patch-with-stat",
        "--name-only",
        "--name-status",
        "--color",
        "--log-size",
        "--decorate",
        "--abbrev-commit",
        "--cc",
        "-c",
        "-m",
        "--header",
        "--parents",
        "--boundary",
        "--no-color",
        "-g",
        "--walk-reflogs",
        "--no-walk",
        "--timestamp",
        "--stdin",
        "--objects",
        "--objects-edge",
        "--reverse",
        "--graph",
        "--oneline",
        "--stat",
        "--numstat",
        "--shortstat",
        "--summary",
        "--topo-order",
        "--date-order",
        "-d",
        "--show-signature",
        "--notes",
        "--show-notes",
    ];
    const PREFIXES: &[&str] = &[
        "--pretty",
        "--format=",
        "--decorate=",
        "--color=",
        "--date=",
        "--stat=",
        "--no-walk=",
        "--word-diff",
        "--color-words",
        "--abbrev=",
        "-U",
        "--unified=",
    ];
    EXACT.contains(&arg) || PREFIXES.iter().any(|p| arg.starts_with(p))
}

impl ViewOptions {
    /// Decodes command line arguments into view options, like gitk's
    /// `parseviewargs`: known options go into their fields, revisions into
    /// `refs`, and anything else into `extra_args`.
    #[must_use]
    pub fn from_args(args: &[String]) -> Self {
        let mut o = Self::default();
        let mut refs = Vec::new();
        let mut extra = Vec::new();
        let mut it = args.iter().peekable();
        while let Some(arg) = it.next() {
            let a = arg.as_str();
            let value = |p: &str| a.strip_prefix(p).map(str::to_owned);
            match a {
                "--all" => o.all_refs = true,
                "--branches" => o.branches = true,
                "--tags" => o.tags = true,
                "--remotes" => o.remotes = true,
                "--all-match" => o.all_match = true,
                "--invert-grep" => o.invert_grep = true,
                "--pickaxe-regex" => o.pickaxe_regex = true,
                "--date-order" | "-d" => o.date_order = true,
                "--left-right" => o.left_right = true,
                "--first-parent" => o.first_parent = true,
                "--simplify-by-decoration" => o.simple_history = true,
                "-n" => {
                    if let Some(v) = it.next() {
                        o.limit.clone_from(v);
                    }
                }
                _ => {
                    if let Some(v) = value("--author=") {
                        o.author = v;
                    } else if let Some(v) = value("--committer=") {
                        o.committer = v;
                    } else if let Some(v) = value("--grep=") {
                        o.message = v;
                    } else if let Some(v) = value("--since=").or_else(|| value("--after=")) {
                        o.since = v;
                    } else if let Some(v) = value("--until=").or_else(|| value("--before=")) {
                        o.until = v;
                    } else if let Some(v) = value("--max-count=") {
                        o.limit = v;
                    } else if let Some(v) = value("--skip=") {
                        o.skip = v;
                    } else if let Some(v) = value("-S").filter(|v| !v.is_empty()) {
                        o.pickaxe = v;
                    } else if a.len() > 1
                        && a.starts_with('-')
                        && a[1..].bytes().all(|b| b.is_ascii_digit())
                    {
                        a[1..].clone_into(&mut o.limit);
                    } else if a.starts_with('-') && a != "--not" {
                        extra.push(a.to_owned());
                    } else {
                        refs.push(a.to_owned());
                    }
                }
            }
        }
        o.refs = join_args(&refs);
        o.extra_args = join_args(&extra);
        o
    }

    /// Paths, one per non-empty line.
    #[must_use]
    pub fn path_list(&self) -> Vec<String> {
        self.paths
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(str::to_owned)
            .collect()
    }

    /// The `git log` request for this view.
    #[must_use]
    pub fn log_request(&self, show_local_changes: bool, show_untracked: bool) -> LogRequest {
        let mut args = Vec::new();
        let flag = |args: &mut Vec<String>, on: bool, f: &str| {
            if on {
                args.push(f.to_owned());
            }
        };
        let valued = |args: &mut Vec<String>, v: &str, f: &str| {
            if !v.trim().is_empty() {
                args.push(format!("{f}{}", v.trim()));
            }
        };
        flag(&mut args, self.all_refs, "--all");
        flag(&mut args, self.branches, "--branches");
        flag(&mut args, self.tags, "--tags");
        flag(&mut args, self.remotes, "--remotes");
        valued(&mut args, &self.author, "--author=");
        valued(&mut args, &self.committer, "--committer=");
        valued(&mut args, &self.message, "--grep=");
        flag(&mut args, self.all_match, "--all-match");
        flag(&mut args, self.invert_grep, "--invert-grep");
        if !self.pickaxe.is_empty() {
            args.push(format!("-S{}", self.pickaxe));
            flag(&mut args, self.pickaxe_regex, "--pickaxe-regex");
        }
        valued(&mut args, &self.since, "--since=");
        valued(&mut args, &self.until, "--until=");
        valued(&mut args, &self.limit, "--max-count=");
        valued(&mut args, &self.skip, "--skip=");
        flag(&mut args, self.left_right, "--left-right");
        flag(&mut args, self.first_parent, "--first-parent");
        flag(&mut args, self.simple_history, "--simplify-by-decoration");

        let mut date_order = self.date_order;
        for a in split_args(&self.extra_args) {
            if a == "--date-order" || a == "-d" {
                date_order = true;
            } else if !is_ignored_arg(&a) {
                args.push(a);
            }
        }
        args.extend(split_args(&self.refs));

        let args_cmd = self.args_cmd.trim();
        LogRequest {
            args,
            paths: self.path_list(),
            args_cmd: (!args_cmd.is_empty()).then(|| args_cmd.to_owned()),
            date_order,
            show_local_changes,
            show_untracked,
        }
    }

    /// Word-diff mode requested on the command line, if any.
    #[must_use]
    pub fn requested_word_diff(&self) -> Option<bool> {
        let args = split_args(&self.extra_args);
        if args
            .iter()
            .any(|a| a.starts_with("--color-words") || a == "--word-diff=color")
        {
            Some(true)
        } else if args.iter().any(|a| a.starts_with("--word-diff")) {
            Some(false)
        } else {
            None
        }
    }
}

/// Splits a string into arguments, honouring single and double quotes and
/// backslash escapes (a small subset of POSIX shell syntax).
#[must_use]
pub fn split_args(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_word = false;
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        match c {
            '\'' => {
                in_word = true;
                for c in chars.by_ref() {
                    if c == '\'' {
                        break;
                    }
                    cur.push(c);
                }
            }
            '"' => {
                in_word = true;
                while let Some(c) = chars.next() {
                    match c {
                        '"' => break,
                        '\\' => {
                            if let Some(n) = chars.next() {
                                cur.push(n);
                            }
                        }
                        _ => cur.push(c),
                    }
                }
            }
            '\\' => {
                in_word = true;
                if let Some(n) = chars.next() {
                    cur.push(n);
                }
            }
            c if c.is_whitespace() => {
                if in_word {
                    out.push(std::mem::take(&mut cur));
                    in_word = false;
                }
            }
            c => {
                in_word = true;
                cur.push(c);
            }
        }
    }
    if in_word {
        out.push(cur);
    }
    out
}

/// Joins arguments into a string that [`split_args`] turns back into them.
#[must_use]
pub fn join_args(args: &[String]) -> String {
    args.iter()
        .map(|a| {
            if !a.is_empty() && !a.chars().any(|c| c.is_whitespace() || "'\"\\".contains(c)) {
                a.clone()
            } else {
                format!("'{}'", a.replace('\'', r"'\''"))
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn split_and_join_roundtrip() {
        let args = strings(&["a", "b c", "it's", "", "x\"y"]);
        assert_eq!(split_args(&join_args(&args)), args);
        assert_eq!(
            split_args(r#"--grep="fix bug" -n 5"#),
            ["--grep=fix bug", "-n", "5"]
        );
    }

    #[test]
    fn decodes_command_line() {
        let o = ViewOptions::from_args(&strings(&[
            "--all",
            "--author=ada",
            "-n",
            "10",
            "v1.0..v2.0",
            "--no-merges",
            "-d",
        ]));
        assert!(o.all_refs);
        assert_eq!(o.author, "ada");
        assert_eq!(o.limit, "10");
        assert_eq!(o.refs, "v1.0..v2.0");
        assert_eq!(o.extra_args, "--no-merges");
        assert!(o.date_order);

        let req = o.log_request(true, true);
        assert!(req.date_order);
        assert_eq!(
            req.args,
            strings(&[
                "--all",
                "--author=ada",
                "--max-count=10",
                "--no-merges",
                "v1.0..v2.0"
            ])
        );
    }

    #[test]
    fn drops_output_breaking_args() {
        let o = ViewOptions {
            extra_args: "--pretty=oneline --graph --no-merges -p".into(),
            paths: "src\n\n README \n".into(),
            ..ViewOptions::default()
        };
        let req = o.log_request(false, false);
        assert_eq!(req.args, ["--no-merges"]);
        assert_eq!(req.paths, ["src", "README"]);
    }
}
