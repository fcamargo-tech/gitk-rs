//! The document shown in the details pane (lower left): a commit's header
//! and message followed by its diff, or the contents of a file.

use std::borrow::Cow;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};

use regex::Regex;

use crate::git::Oid;
use crate::git::commit::Commit;
use crate::git::diff::{Diff, DiffFile, DiffLine, LineKind};
use crate::git::refs::{NearTags, Refs};
use crate::settings::format_date;
use crate::store::CommitStore;

/// A piece of a header line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Seg {
    Text(String),
    /// A clickable commit id.
    Commit(Oid, String),
    /// A clickable web link.
    Url(String),
}

impl Seg {
    #[must_use]
    pub fn text(&self) -> &str {
        match self {
            Self::Text(s) | Self::Commit(_, s) | Self::Url(s) => s,
        }
    }
}

/// How a header line is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineStyle {
    Normal,
    Bold,
    /// "Parent:" line of a merge, coloured like that parent in the diff.
    Parent(u8),
    /// Commit message text.
    Comment,
}

/// One line of the header part of the document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeaderLine {
    pub segs: Vec<Seg>,
    pub style: LineStyle,
}

impl HeaderLine {
    #[must_use]
    pub fn plain(text: impl Into<String>, style: LineStyle) -> Self {
        Self {
            segs: vec![Seg::Text(text.into())],
            style,
        }
    }

    #[must_use]
    pub fn text(&self) -> Cow<'_, str> {
        match self.segs.as_slice() {
            [one] => Cow::Borrowed(one.text()),
            segs => Cow::Owned(segs.iter().map(Seg::text).collect()),
        }
    }
}

/// A visible row of the document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row {
    Header(u32),
    Diff(u32),
}

/// gitk's Diff / Old version / New version radio buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DiffFilter {
    #[default]
    Diff,
    Old,
    New,
}

/// Header + diff, flattened into rows.
#[derive(Debug, Default)]
pub struct Document {
    pub header: Vec<HeaderLine>,
    pub diff: Arc<Diff>,
    pub rows: Vec<Row>,
    /// For each file of the diff, the row of its separator line.
    pub file_rows: Vec<usize>,
    filter: DiffFilter,
    max_chars: usize,
    /// Changes whenever the rows do (for views that cache a layout).
    generation: u64,
}

/// The source of [`Document::generation`].
static GENERATION: AtomicU64 = AtomicU64::new(1);

impl Document {
    #[must_use]
    pub fn new(header: Vec<HeaderLine>, filter: DiffFilter) -> Self {
        let mut doc = Self {
            header,
            filter,
            ..Self::default()
        };
        doc.rebuild();
        doc
    }

    pub fn set_header(&mut self, header: Vec<HeaderLine>) {
        self.header = header;
        self.rebuild();
    }

    pub fn set_diff(&mut self, diff: Arc<Diff>) {
        self.diff = diff;
        self.rebuild();
    }

    pub fn set_filter(&mut self, filter: DiffFilter) {
        if self.filter != filter {
            self.filter = filter;
            self.rebuild();
        }
    }

    fn rebuild(&mut self) {
        self.rows.clear();
        self.rows
            .extend((0..self.header.len() as u32).map(Row::Header));
        let mut file_rows = vec![usize::MAX; self.diff.files.len()];
        for (i, line) in self.diff.lines.iter().enumerate() {
            let hidden = match self.filter {
                DiffFilter::Diff => false,
                DiffFilter::Old => matches!(line.kind, LineKind::Added | LineKind::MergeAdded),
                DiffFilter::New => {
                    matches!(line.kind, LineKind::Removed | LineKind::MergeRemoved(_))
                }
            };
            if hidden {
                continue;
            }
            if line.kind == LineKind::FileSep
                && let Some(f) = line.file
            {
                file_rows[f as usize] = self.rows.len();
            }
            self.rows.push(Row::Diff(i as u32));
        }
        self.file_rows = file_rows;
        self.max_chars = (0..self.rows.len())
            .map(|r| self.row_text(r).chars().count())
            .max()
            .unwrap_or(0);
        self.generation = GENERATION.fetch_add(1, Ordering::Relaxed);
    }

    /// A number that changes whenever the rows change.
    #[must_use]
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Length of the longest row, in characters (for horizontal scrolling).
    #[must_use]
    pub fn max_chars(&self) -> usize {
        self.max_chars
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    /// The diff line shown at `row`, if it is a diff row.
    #[must_use]
    pub fn diff_line(&self, row: usize) -> Option<&DiffLine> {
        match self.rows.get(row)? {
            Row::Diff(i) => self.diff.lines.get(*i as usize),
            Row::Header(_) => None,
        }
    }

    /// Plain text of `row` (for searching and copying).
    #[must_use]
    pub fn row_text(&self, row: usize) -> Cow<'_, str> {
        match self.rows.get(row) {
            Some(Row::Header(i)) => self.header[*i as usize].text(),
            Some(Row::Diff(i)) => Cow::Borrowed(&self.diff.lines[*i as usize].text),
            None => Cow::Borrowed(""),
        }
    }

    /// The file shown at the top of the view when `top` is the first visible
    /// row: the last file whose separator is at or above it. `None` stands
    /// for the header and commit message ("Comments" in the file list).
    #[must_use]
    pub fn file_at_top(&self, top: usize) -> Option<usize> {
        self.file_rows.iter().rposition(|&r| r <= top)
    }

    /// Index of the file whose section contains `row`.
    #[must_use]
    pub fn file_at_row(&self, row: usize) -> Option<usize> {
        if let Some(line) = self.diff_line(row) {
            return line.file.map(|f| f as usize);
        }
        None
    }

    /// The whole document as text.
    #[must_use]
    pub fn to_text(&self) -> String {
        let mut s = String::new();
        for row in 0..self.rows.len() {
            s.push_str(&self.row_text(row));
            s.push('\n');
        }
        s
    }
}

static LINK_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b[0-9a-fA-F]{7,64}\b|https?://[^\s<>\x22']+").expect("valid regex")
});

/// Splits `text` into plain text, commit links (hex ids that `resolve`
/// recognises) and URLs, like gitk's `appendwithlinks`.
pub fn linkify(text: &str, resolve: &dyn Fn(&str) -> Option<Oid>) -> Vec<Seg> {
    let mut segs = Vec::new();
    let mut last = 0;
    for m in LINK_RE.find_iter(text) {
        let mut s = m.as_str();
        let seg = if s.starts_with("http") {
            s = s.trim_end_matches(['.', ',', ';', ':', ')', ']', '}', '!', '?']);
            Seg::Url(s.to_owned())
        } else if let Some(id) = resolve(s) {
            Seg::Commit(id, s.to_owned())
        } else {
            continue;
        };
        if m.start() > last {
            segs.push(Seg::Text(text[last..m.start()].to_owned()));
        }
        segs.push(seg);
        last = m.start() + s.len();
    }
    if last < text.len() || segs.is_empty() {
        segs.push(Seg::Text(text[last..].to_owned()));
    }
    segs
}

/// Everything needed to describe a commit in the header.
pub struct HeaderContext<'a> {
    pub store: &'a CommitStore,
    pub refs: &'a Refs,
    pub date_format: &'a str,
    /// Branch/Follows/Precedes, once loaded.
    pub near: Option<&'a NearTags>,
    pub show_near: bool,
    pub max_refs: usize,
    /// Headlines of commits not in the view (e.g. boundary parents).
    pub extra_headlines: &'a dyn Fn(&Oid) -> Option<String>,
}

impl std::fmt::Debug for HeaderContext<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HeaderContext")
            .field("date_format", &self.date_format)
            .field("show_near", &self.show_near)
            .finish_non_exhaustive()
    }
}

impl HeaderContext<'_> {
    fn headline(&self, id: &Oid) -> String {
        self.store
            .get(id)
            .map(|c| c.headline.clone())
            .or_else(|| (self.extra_headlines)(id))
            .unwrap_or_else(|| "...".to_owned())
    }

    fn resolve(&self, s: &str) -> Option<Oid> {
        self.store.find_prefix(s).map(|r| self.store.list[r].id)
    }

    /// `<id> (<headline>)` with the id clickable.
    fn descriptor(&self, label: &str, id: Oid, style: LineStyle) -> HeaderLine {
        HeaderLine {
            segs: vec![
                Seg::Text(label.to_owned()),
                Seg::Commit(id, id.to_hex()),
                Seg::Text(format!(" ({})", self.headline(&id))),
            ],
            style,
        }
    }

    fn ref_list(&self, names: &[String]) -> String {
        let mut s = names
            .iter()
            .take(self.max_refs)
            .cloned()
            .collect::<Vec<_>>()
            .join(", ");
        if names.len() > self.max_refs {
            s.push_str(", ...");
        }
        s
    }
}

/// The header gitk shows when a commit is selected (`selectline`).
#[must_use]
pub fn commit_header(c: &Commit, cx: &HeaderContext<'_>) -> Vec<HeaderLine> {
    let mut out = Vec::new();
    if c.is_pseudo() {
        out.push(HeaderLine::plain(c.headline.clone(), LineStyle::Bold));
    } else {
        let date =
            |s: &crate::git::commit::Signature| format_date(cx.date_format, s.time, s.tz_offset);
        out.push(HeaderLine::plain(
            format!("Author: {}  {}", c.author.full(), date(&c.author)),
            LineStyle::Normal,
        ));
        out.push(HeaderLine::plain(
            format!("Committer: {}  {}", c.committer.full(), date(&c.committer)),
            LineStyle::Normal,
        ));
        let tags: Vec<&str> = cx.refs.tags(&c.id).map(|t| t.name.as_str()).collect();
        if !tags.is_empty() {
            out.push(HeaderLine::plain(
                format!("Tags: {}", tags.join(" ")),
                LineStyle::Normal,
            ));
        }
    }

    if c.parents.len() > 1 {
        for (i, p) in c.parents.iter().enumerate() {
            out.push(cx.descriptor("Parent: ", *p, LineStyle::Parent(i.min(255) as u8)));
        }
    } else {
        for p in &c.parents {
            out.push(cx.descriptor("Parent: ", *p, LineStyle::Normal));
        }
    }
    for child in cx.store.children(&c.id) {
        out.push(cx.descriptor("Child:  ", *child, LineStyle::Normal));
    }

    if cx.show_near && !c.is_pseudo() {
        let near = cx.near.cloned().unwrap_or_default();
        let label = if near.branches.len() > 1 {
            "Branches"
        } else {
            "Branch"
        };
        out.push(HeaderLine::plain(
            format!("{label}: {}", cx.ref_list(&near.branches)),
            LineStyle::Normal,
        ));
        out.push(HeaderLine::plain(
            format!("Follows: {}", cx.ref_list(&near.follows)),
            LineStyle::Normal,
        ));
        out.push(HeaderLine::plain(
            format!("Precedes: {}", cx.ref_list(&near.precedes)),
            LineStyle::Normal,
        ));
    }

    if !c.is_pseudo() {
        out.push(HeaderLine::plain("", LineStyle::Normal));
        let resolve = |s: &str| cx.resolve(s);
        for line in c.message.lines() {
            out.push(HeaderLine {
                segs: linkify(line, &resolve),
                style: LineStyle::Comment,
            });
        }
    }
    out
}

/// The header for a diff between two commits (gitk's `diffvssel`).
#[must_use]
pub fn between_header(from: Oid, to: Oid, cx: &HeaderContext<'_>) -> Vec<HeaderLine> {
    vec![
        cx.descriptor("From ", from, LineStyle::Normal),
        HeaderLine::plain("", LineStyle::Normal),
        cx.descriptor("To   ", to, LineStyle::Normal),
    ]
}

/// A "diff" showing a whole file (Tree mode).
#[must_use]
pub fn file_view(path: &str, data: &[u8], tab: usize) -> Diff {
    let mut diff = Diff::default();
    diff.files.push(DiffFile {
        path: path.to_owned(),
        old_path: None,
        line: 0,
    });
    let line = |kind, text: String| DiffLine {
        kind,
        text,
        file: Some(0),
        old_line: 0,
        new_line: 0,
        spans: Vec::new(),
    };
    diff.lines.push(line(
        LineKind::FileSep,
        crate::git::diff::file_separator(path),
    ));
    if crate::git::tree::is_binary(data) {
        diff.lines.push(line(
            LineKind::Meta,
            format!("Binary file ({} bytes)", data.len()),
        ));
        return diff;
    }
    let text = String::from_utf8_lossy(data);
    for (n, l) in text.lines().enumerate() {
        let mut d = line(LineKind::Context, expand_tabs(l, tab));
        d.new_line = n as u32 + 1;
        diff.lines.push(d);
    }
    diff
}

/// Plain text (e.g. a tag's contents) as a document body.
#[must_use]
pub fn text_view(text: &str, tab: usize) -> Diff {
    let mut diff = Diff::default();
    for l in text.lines() {
        diff.lines.push(DiffLine {
            kind: LineKind::Meta,
            text: expand_tabs(l, tab),
            file: None,
            old_line: 0,
            new_line: 0,
            spans: Vec::new(),
        });
    }
    diff
}

fn expand_tabs(s: &str, tab: usize) -> String {
    if !s.contains('\t') {
        return s.to_owned();
    }
    let tab = tab.max(1);
    let mut out = String::with_capacity(s.len() + 8);
    let mut col = 0;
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
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::diff;

    #[test]
    fn linkify_ids_and_urls() {
        let id = Oid::from_hex(&"ab".repeat(20)).unwrap();
        let resolve = |s: &str| id.has_hex_prefix(s).then_some(id);
        let segs = linkify("see abababa, and https://example.com/x. deadbeef", &resolve);
        assert_eq!(
            segs,
            [
                Seg::Text("see ".into()),
                Seg::Commit(id, "abababa".into()),
                Seg::Text(", and ".into()),
                Seg::Url("https://example.com/x".into()),
                Seg::Text(". deadbeef".into()),
            ]
        );
        assert_eq!(linkify("", &resolve), [Seg::Text(String::new())]);
    }

    #[test]
    fn filters_rows() {
        let patch = "diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -1 +1 @@\n-old\n+new\n";
        let d = Arc::new(diff::parse(patch, 8, false));
        let mut doc = Document::new(
            vec![HeaderLine::plain("h", LineStyle::Normal)],
            DiffFilter::Diff,
        );
        doc.set_diff(d);
        // header, blank, separator, hunk, -old, +new
        assert_eq!(doc.len(), 6);
        assert_eq!(doc.file_rows, [2]);
        assert_eq!(doc.file_at_top(1), None);
        assert_eq!(doc.file_at_top(2), Some(0));
        assert_eq!(doc.file_at_top(5), Some(0));
        doc.set_filter(DiffFilter::Old);
        assert!(doc.to_text().contains("-old"));
        assert!(!doc.to_text().contains("+new"));
        doc.set_filter(DiffFilter::New);
        assert!(!doc.to_text().contains("-old"));
        assert_eq!(doc.file_at_row(3), Some(0));
    }

    #[test]
    fn file_view_numbers_lines() {
        let d = file_view("a.txt", b"x\n\ty\n", 4);
        assert_eq!(d.lines.len(), 3);
        assert_eq!(d.lines[2].text, "    y");
        assert_eq!(d.lines[2].new_line, 2);
        let b = file_view("b.bin", b"\0\x01", 4);
        assert_eq!(b.lines[1].kind, LineKind::Meta);
    }
}
