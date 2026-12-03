//! Commit records and the parser for `git log --pretty=raw --parents` output.

use smallvec::SmallVec;

use super::Oid;

/// An author or committer identity with a timestamp.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Signature {
    pub name: String,
    pub email: String,
    /// Seconds since the Unix epoch.
    pub time: i64,
    /// Offset from UTC in seconds.
    pub tz_offset: i32,
}

impl Signature {
    /// `Name <email>`, as gitk shows it in the details pane.
    #[must_use]
    pub fn full(&self) -> String {
        if self.email.is_empty() {
            self.name.clone()
        } else {
            format!("{} <{}>", self.name, self.email)
        }
    }

    /// Parses `Name <email> 1234567890 +0200`.
    fn parse(s: &str) -> Self {
        let (ident, rest) = match s.rfind('>') {
            Some(i) => (&s[..=i], s[i + 1..].trim()),
            None => (s, ""),
        };
        let (name, email) = match ident.rfind('<') {
            Some(i) => (
                ident[..i].trim(),
                ident[i + 1..].trim_end_matches('>').trim(),
            ),
            None => (ident.trim(), ""),
        };
        let mut parts = rest.split_whitespace();
        let time = parts.next().and_then(|t| t.parse().ok()).unwrap_or(0);
        let tz_offset = parts.next().map_or(0, parse_tz);
        Self {
            name: name.to_owned(),
            email: email.to_owned(),
            time,
            tz_offset,
        }
    }
}

/// Parses a `+hhmm` / `-hhmm` timezone into seconds east of UTC.
fn parse_tz(tz: &str) -> i32 {
    let (sign, digits) = match tz.as_bytes().first() {
        Some(b'-') => (-1, &tz[1..]),
        Some(b'+') => (1, &tz[1..]),
        _ => (1, tz),
    };
    let Ok(v) = digits.parse::<i32>() else {
        return 0;
    };
    sign * ((v / 100) * 3600 + (v % 100) * 60)
}

/// What a row in the commit list represents.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CommitKind {
    /// An ordinary commit selected by the view's revision arguments.
    #[default]
    Normal,
    /// A boundary commit (`--boundary`): a parent just outside the range.
    Boundary,
    /// Uncommitted changes in the working tree (pseudo commit).
    WorkTree,
    /// Changes staged in the index but not committed (pseudo commit).
    Index,
}

/// Which side of a symmetric difference a commit is on (`--left-right`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

/// One commit, as needed for display and searching.
#[derive(Debug, Clone, Default)]
pub struct Commit {
    pub id: Oid,
    pub parents: SmallVec<[Oid; 2]>,
    pub author: Signature,
    pub committer: Signature,
    /// First line of the message.
    pub headline: String,
    /// The whole message, without git's four-space indentation.
    pub message: String,
    pub kind: CommitKind,
    pub side: Option<Side>,
}

impl Commit {
    /// Creates one of the local-changes pseudo commits.
    #[must_use]
    pub fn pseudo(kind: CommitKind, parent: Oid) -> Self {
        let (id, text) = match kind {
            CommitKind::Index => (
                Oid::INDEX,
                "Local changes checked in to index but not committed",
            ),
            _ => (
                Oid::WORKTREE,
                "Local uncommitted changes, not checked in to index",
            ),
        };
        Self {
            id,
            parents: SmallVec::from_slice(&[parent]),
            headline: text.to_owned(),
            message: text.to_owned(),
            kind,
            ..Self::default()
        }
    }

    #[must_use]
    pub fn is_pseudo(&self) -> bool {
        matches!(self.kind, CommitKind::WorkTree | CommitKind::Index)
    }
}

/// Parses one NUL-separated record of
/// `git log --pretty=raw --parents --boundary`.
pub fn parse_raw_commit(record: &[u8]) -> Option<Commit> {
    let text = String::from_utf8_lossy(record);
    let text = text.trim_start_matches('\n');
    let (header, body) = text.split_once("\n\n").unwrap_or((text, ""));
    let mut lines = header.lines();

    // "commit [marker ]<id> <parent>..."
    let first = lines.next()?.strip_prefix("commit ")?;
    let mut words = first.split_whitespace().peekable();
    let mut kind = CommitKind::Normal;
    let mut side = None;
    // The marker may be glued to the id ("-abc") or separated ("- abc").
    let mut id_word = words.next()?;
    if let Some(marker) = id_word.chars().next().filter(|c| "-<>^".contains(*c)) {
        match marker {
            '-' => kind = CommitKind::Boundary,
            '<' => side = Some(Side::Left),
            '>' => side = Some(Side::Right),
            _ => {}
        }
        id_word = if id_word.len() == 1 {
            words.next()?
        } else {
            &id_word[1..]
        };
    }
    let id = Oid::from_hex(id_word)?;
    let parents = words.filter_map(Oid::from_hex).collect();

    let mut commit = Commit {
        id,
        parents,
        kind,
        side,
        ..Commit::default()
    };
    for line in lines {
        if let Some(rest) = line.strip_prefix("author ") {
            commit.author = Signature::parse(rest);
        } else if let Some(rest) = line.strip_prefix("committer ") {
            commit.committer = Signature::parse(rest);
        }
    }

    let mut message = String::with_capacity(body.len());
    for line in body.lines() {
        message.push_str(line.strip_prefix("    ").unwrap_or(line));
        message.push('\n');
    }
    while message.ends_with('\n') {
        message.pop();
    }
    message
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("")
        .trim()
        .clone_into(&mut commit.headline);
    commit.message = message;
    Some(commit)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RAW: &str = "commit c6a4a922bcf2b03af46e169abf9df622d577cac3 2a2ae3534d8c5dca96238c229e032aa49f617a93 5f039633b02d3a128f1e6ae083c27033c23388c5
tree f0aad58995d28b7c96fa0e3f5b5ed23cd88f7681
parent 2a2ae3534d8c5dca96238c229e032aa49f617a93
parent 5f039633b02d3a128f1e6ae083c27033c23388c5
author Ada Lovelace <ada@example.com> 1796295763 -0300
committer Grace Hopper <grace@example.com> 1796295800 +0530

    Merge branch 'feature'

    Second paragraph.
";

    #[test]
    fn parses_merge_commit() {
        let c = parse_raw_commit(RAW.as_bytes()).unwrap();
        assert_eq!(c.id.short(7), "c6a4a92");
        assert_eq!(c.parents.len(), 2);
        assert_eq!(c.author.name, "Ada Lovelace");
        assert_eq!(c.author.email, "ada@example.com");
        assert_eq!(c.author.time, 1_796_295_763);
        assert_eq!(c.author.tz_offset, -3 * 3600);
        assert_eq!(c.committer.tz_offset, 5 * 3600 + 30 * 60);
        assert_eq!(c.headline, "Merge branch 'feature'");
        assert_eq!(c.message, "Merge branch 'feature'\n\nSecond paragraph.");
        assert_eq!(c.kind, CommitKind::Normal);
    }

    #[test]
    fn parses_boundary_and_sides() {
        let raw = RAW.replacen("commit c6a4", "commit - c6a4", 1);
        let c = parse_raw_commit(raw.as_bytes()).unwrap();
        assert_eq!(c.kind, CommitKind::Boundary);
        assert_eq!(c.id.short(4), "c6a4");

        let raw = RAW.replacen("commit c6a4", "commit >c6a4", 1);
        let c = parse_raw_commit(raw.as_bytes()).unwrap();
        assert_eq!(c.side, Some(Side::Right));
        assert_eq!(c.parents.len(), 2);
    }

    #[test]
    fn root_commit_without_message() {
        let raw = "commit c6a4a922bcf2b03af46e169abf9df622d577cac3\ntree f0aad58995d28b7c96fa0e3f5b5ed23cd88f7681\nauthor A <a@b> 1 +0000\ncommitter A <a@b> 1 +0000\n";
        let c = parse_raw_commit(raw.as_bytes()).unwrap();
        assert!(c.parents.is_empty());
        assert_eq!(c.headline, "");
    }

    #[test]
    fn signature_without_email() {
        let s = Signature::parse("Nobody 100 +0100");
        assert_eq!(s.name, "Nobody 100 +0100");
        let s = Signature::parse("Some One <> 100 +0100");
        assert_eq!(s.name, "Some One");
        assert_eq!(s.email, "");
        assert_eq!(s.time, 100);
        assert_eq!(s.tz_offset, 3600);
    }
}
