//! The "Find" bar: which commits match, and where in their text.

use std::collections::HashSet;
use std::ops::Range;

use regex::{Regex, RegexBuilder};

use crate::git::Oid;
use crate::git::commit::Commit;

/// gitk's "commit" drop-down: what kind of search to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FindType {
    /// Match text in the commit (in memory).
    #[default]
    Containing,
    /// Commits that modify the given paths (`git diff-tree -- paths`).
    TouchingPaths,
    /// Commits adding or removing a string (`-S`).
    AddingRemoving,
    /// Commits changing lines matching a regex (`-G`).
    ChangingLines,
}

impl FindType {
    pub const ALL: [Self; 4] = [
        Self::Containing,
        Self::TouchingPaths,
        Self::AddingRemoving,
        Self::ChangingLines,
    ];

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Containing => "containing:",
            Self::TouchingPaths => "touching paths:",
            Self::AddingRemoving => "adding/removing string:",
            Self::ChangingLines => "changing lines matching:",
        }
    }

    /// Whether the search needs git (and runs in the background).
    #[must_use]
    pub fn uses_git(self) -> bool {
        self != Self::Containing
    }
}

/// Exact / `IgnCase` / Regexp.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MatchMode {
    #[default]
    Exact,
    IgnCase,
    Regexp,
}

impl MatchMode {
    pub const ALL: [Self; 3] = [Self::Exact, Self::IgnCase, Self::Regexp];

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Exact => "Exact",
            Self::IgnCase => "IgnCase",
            Self::Regexp => "Regexp",
        }
    }
}

/// Which fields a "containing:" search looks at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FindField {
    #[default]
    All,
    Headline,
    Comments,
    Author,
    Committer,
}

impl FindField {
    pub const ALL: [Self; 5] = [
        Self::All,
        Self::Headline,
        Self::Comments,
        Self::Author,
        Self::Committer,
    ];

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All fields",
            Self::Headline => "Headline",
            Self::Comments => "Comments",
            Self::Author => "Author",
            Self::Committer => "Committer",
        }
    }
}

/// A compiled text matcher (also used by the diff-pane search).
#[derive(Debug, Clone)]
pub enum Matcher {
    Exact(String),
    IgnCase(Regex),
    Regex(Regex),
}

impl Matcher {
    /// Compiles `query`; `Ok(None)` for an empty query.
    pub fn new(query: &str, mode: MatchMode) -> Result<Option<Self>, regex::Error> {
        if query.is_empty() {
            return Ok(None);
        }
        Ok(Some(match mode {
            MatchMode::Exact => Self::Exact(query.to_owned()),
            MatchMode::IgnCase => Self::IgnCase(
                RegexBuilder::new(&regex::escape(query))
                    .case_insensitive(true)
                    .build()?,
            ),
            MatchMode::Regexp => Self::Regex(Regex::new(query)?),
        }))
    }

    #[must_use]
    pub fn is_match(&self, text: &str) -> bool {
        match self {
            Self::Exact(s) => text.contains(s.as_str()),
            Self::IgnCase(r) | Self::Regex(r) => r.is_match(text),
        }
    }

    /// Byte ranges of all (non-empty) matches in `text`.
    #[must_use]
    pub fn find_all(&self, text: &str) -> Vec<Range<usize>> {
        match self {
            Self::Exact(s) => text
                .match_indices(s.as_str())
                .map(|(i, m)| i..i + m.len())
                .collect(),
            Self::IgnCase(r) | Self::Regex(r) => r
                .find_iter(text)
                .filter(|m| !m.is_empty())
                .map(|m| m.range())
                .collect(),
        }
    }
}

/// State of the find bar and its results.
#[derive(Debug, Default)]
pub struct Find {
    pub kind: FindType,
    pub mode: MatchMode,
    pub field: FindField,
    pub query: String,
    matcher: Option<Matcher>,
    /// Per-row cache for in-memory searches: 0 = unknown, 1 = no, 2 = yes.
    cache: Vec<u8>,
    /// Matching commits for git-based searches, once known.
    pub git_matches: Option<HashSet<Oid>>,
    /// Bumped whenever the criteria change, to discard stale git results.
    pub generation: u64,
    pub error: Option<String>,
}

impl Find {
    /// Call after changing any of the criteria.
    pub fn criteria_changed(&mut self) {
        self.generation += 1;
        self.cache.clear();
        self.git_matches = None;
        self.error = None;
        self.matcher = None;
        if self.kind == FindType::Containing {
            match Matcher::new(&self.query, self.mode) {
                Ok(m) => self.matcher = m,
                Err(e) => self.error = Some(e.to_string()),
            }
        }
    }

    /// Whether there is anything to search for.
    #[must_use]
    pub fn is_active(&self) -> bool {
        !self.query.trim().is_empty() && self.error.is_none()
    }

    /// Invalidates cached results (e.g. after reloading the commit list).
    pub fn reset_results(&mut self) {
        self.criteria_changed();
    }

    /// Whether the commit at `row` matches. `None` while a git-based search is
    /// still running.
    pub fn matches(&mut self, row: usize, commit: &Commit) -> Option<bool> {
        if !self.is_active() {
            return Some(false);
        }
        if self.kind.uses_git() {
            return self.git_matches.as_ref().map(|m| m.contains(&commit.id));
        }
        let matcher = self.matcher.as_ref()?;
        if self.cache.len() <= row {
            self.cache.resize(row + 1, 0);
        }
        if self.cache[row] == 0 {
            let hit = fields(commit, self.field)
                .iter()
                .any(|text| matcher.is_match(text));
            self.cache[row] = if hit { 2 } else { 1 };
        }
        Some(self.cache[row] == 2)
    }

    /// Ranges to highlight in a piece of commit-list text belonging to
    /// `field` (only for "containing:" searches covering that field).
    #[must_use]
    pub fn highlight_ranges(&self, text: &str, field: FindField) -> Vec<Range<usize>> {
        match &self.matcher {
            Some(m) if self.field == FindField::All || self.field == field => m.find_all(text),
            _ => Vec::new(),
        }
    }

    /// Arguments for `git diff-tree --stdin` for git-based search types.
    #[must_use]
    pub fn git_args(&self) -> Option<Vec<String>> {
        let q = self.query.trim();
        if q.is_empty() {
            return None;
        }
        let mut args: Vec<String> = ["diff-tree", "-r", "-s", "--stdin"]
            .map(str::to_owned)
            .to_vec();
        match self.kind {
            FindType::Containing => return None,
            FindType::TouchingPaths => {
                args.push("--".into());
                args.extend(crate::view::split_args(q));
            }
            FindType::AddingRemoving => args.push(format!("-S{q}")),
            FindType::ChangingLines => args.push(format!("-G{q}")),
        }
        Some(args)
    }
}

/// The texts of `commit` that a search in `field` looks at.
fn fields(commit: &Commit, field: FindField) -> Vec<&str> {
    match field {
        FindField::All => vec![
            commit.message.as_str(),
            commit.author.name.as_str(),
            commit.author.email.as_str(),
            commit.committer.name.as_str(),
            commit.committer.email.as_str(),
        ],
        FindField::Headline => vec![commit.headline.as_str()],
        FindField::Comments => vec![commit.message.as_str()],
        FindField::Author => vec![commit.author.name.as_str(), commit.author.email.as_str()],
        FindField::Committer => vec![
            commit.committer.name.as_str(),
            commit.committer.email.as_str(),
        ],
    }
}

/// Parses the output of `git diff-tree --stdin -s`: one commit id per line
/// for every commit that matched.
#[must_use]
pub fn parse_git_matches(output: &str) -> HashSet<Oid> {
    output
        .lines()
        .filter_map(|l| Oid::from_hex(l.split_whitespace().next()?))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::commit::Signature;

    fn commit() -> Commit {
        Commit {
            headline: "Fix the frobnicator".into(),
            message: "Fix the frobnicator\n\nIt was broken.".into(),
            author: Signature {
                name: "Ada Lovelace".into(),
                email: "ada@example.com".into(),
                ..Signature::default()
            },
            ..Commit::default()
        }
    }

    fn find(query: &str, mode: MatchMode, field: FindField) -> Find {
        let mut f = Find {
            query: query.into(),
            mode,
            field,
            ..Find::default()
        };
        f.criteria_changed();
        f
    }

    #[test]
    fn containing_modes() {
        let c = commit();
        assert_eq!(
            find("frob", MatchMode::Exact, FindField::All).matches(0, &c),
            Some(true)
        );
        assert_eq!(
            find("FROB", MatchMode::Exact, FindField::All).matches(0, &c),
            Some(false)
        );
        assert_eq!(
            find("FROB", MatchMode::IgnCase, FindField::All).matches(0, &c),
            Some(true)
        );
        assert_eq!(
            find("br[o]ken", MatchMode::Regexp, FindField::Comments).matches(0, &c),
            Some(true)
        );
        assert_eq!(
            find("broken", MatchMode::Exact, FindField::Headline).matches(0, &c),
            Some(false)
        );
        assert_eq!(
            find("Ada", MatchMode::Exact, FindField::Author).matches(0, &c),
            Some(true)
        );
        assert_eq!(
            find("Ada", MatchMode::Exact, FindField::Committer).matches(0, &c),
            Some(false)
        );
    }

    #[test]
    fn bad_regex_reports_error() {
        let f = find("(", MatchMode::Regexp, FindField::All);
        assert!(f.error.is_some());
        assert!(!f.is_active());
    }

    #[test]
    fn highlight_ranges_respect_field() {
        let f = find("the", MatchMode::IgnCase, FindField::Headline);
        assert_eq!(
            f.highlight_ranges("The theme", FindField::Headline),
            [0..3, 4..7]
        );
        assert_eq!(
            f.highlight_ranges("the", FindField::Author),
            [] as [Range<usize>; 0]
        );
    }

    #[test]
    fn git_search_args() {
        let mut f = Find {
            kind: FindType::TouchingPaths,
            query: "src 'a b'".into(),
            ..Find::default()
        };
        f.criteria_changed();
        let args = f.git_args().unwrap();
        assert_eq!(&args[args.len() - 3..], ["--", "src", "a b"]);
        assert_eq!(f.matches(0, &commit()), None);

        f.git_matches = Some(parse_git_matches(&format!("{}\n", commit().id)));
        assert_eq!(f.matches(0, &commit()), Some(true));
    }
}
