//! The side-by-side layout of a diff, as meld shows one: the old version at
//! the left and the new one at the right, each changed line beside the line
//! that replaces it, and blank space where a side has no line.
//!
//! Rows of the document that belong to neither side (the commit's header,
//! file separators, `@@` lines, messages, and combined diffs of merges, which
//! have more than two sides) span the whole width.

use std::ops::Range;

use crate::details::Document;
use crate::git::diff::{DiffLine, LineKind, SpanKind};

/// A side of the view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Old,
    New,
}

/// A row of the view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitRow {
    /// A document row across both sides.
    Full(usize),
    /// Document rows shown side by side (the same row for an unchanged or
    /// word-diffed line); `None` leaves that side blank.
    Pair {
        old: Option<usize>,
        new: Option<usize>,
    },
}

impl SplitRow {
    /// The document row shown at `side` (a full row's own).
    #[must_use]
    pub fn doc_row(self, side: Side) -> Option<usize> {
        match (self, side) {
            (Self::Full(r), _) => Some(r),
            (Self::Pair { old, .. }, Side::Old) => old,
            (Self::Pair { new, .. }, Side::New) => new,
        }
    }

    /// The first document row it shows.
    #[must_use]
    pub fn first_doc_row(self) -> usize {
        match self {
            Self::Full(r) => r,
            Self::Pair { old, new } => match (old, new) {
                (Some(a), Some(b)) => a.min(b),
                (Some(a), None) | (None, Some(a)) => a,
                (None, None) => 0,
            },
        }
    }
}

/// Changed lines: `old` lines of the old version beside `new` lines of the
/// new one, from row `start`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Block {
    pub start: usize,
    pub old: usize,
    pub new: usize,
}

impl Block {
    /// The row after the block.
    #[must_use]
    pub fn end(&self) -> usize {
        self.start + self.old.max(self.new)
    }
}

/// The rows of the side-by-side view of a document.
#[derive(Debug, Default)]
pub struct SplitLayout {
    pub rows: Vec<SplitRow>,
    /// The view row of each document row.
    row_of: Vec<usize>,
    /// The changed blocks, in order.
    pub blocks: Vec<Block>,
    /// The longest line of a side, in characters.
    pub side_chars: usize,
    /// The longest full row, in characters.
    pub full_chars: usize,
    /// The largest line number.
    pub max_line_no: u32,
}

/// Where a line of the diff goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Class {
    Full,
    /// An unchanged line, on both sides.
    Same,
    /// A removed line.
    Old,
    /// An added line.
    New,
    /// A word-diffed line with changes, on both sides.
    Changed,
}

fn class(line: &DiffLine, combined: bool) -> Class {
    if combined {
        return Class::Full;
    }
    match line.kind {
        LineKind::Context => Class::Same,
        LineKind::Removed => Class::Old,
        LineKind::Added => Class::New,
        LineKind::Words => {
            let has = |kind: SpanKind| line.spans.iter().any(|(k, _)| *k == kind);
            match (
                has(SpanKind::Removed),
                has(SpanKind::Added),
                has(SpanKind::Common),
            ) {
                (false, false, _) => Class::Same,
                (true, false, false) => Class::Old,
                (false, true, false) => Class::New,
                _ => Class::Changed,
            }
        }
        _ => Class::Full,
    }
}

impl SplitLayout {
    #[must_use]
    pub fn build(doc: &Document) -> Self {
        let diff = &doc.diff;
        // Files of a combined diff (a merge's) stay as they are.
        let mut combined = vec![false; diff.files.len()];
        for l in &diff.lines {
            let merge = matches!(l.kind, LineKind::MergeRemoved(_) | LineKind::MergeAdded)
                || (l.kind == LineKind::Hunk && l.text.starts_with("@@@"));
            if merge && let Some(f) = l.file {
                combined[f as usize] = true;
            }
        }
        let class_of = |r: usize| match doc.diff_line(r) {
            Some(l) => class(l, l.file.is_some_and(|f| combined[f as usize])),
            None => Class::Full,
        };

        let n = doc.len();
        let mut out = Self {
            row_of: vec![0; n],
            ..Self::default()
        };
        let mut r = 0;
        while r < n {
            match class_of(r) {
                Class::Full => {
                    out.push(SplitRow::Full(r));
                    r += 1;
                }
                Class::Same => {
                    out.push(SplitRow::Pair {
                        old: Some(r),
                        new: Some(r),
                    });
                    r += 1;
                }
                Class::Changed => {
                    let start = out.rows.len();
                    while r < n && class_of(r) == Class::Changed {
                        out.push(SplitRow::Pair {
                            old: Some(r),
                            new: Some(r),
                        });
                        r += 1;
                    }
                    let len = out.rows.len() - start;
                    out.blocks.push(Block {
                        start,
                        old: len,
                        new: len,
                    });
                }
                Class::Old | Class::New => {
                    // A change: its removed lines, then the added ones.
                    let mut take = |c: Class| {
                        let from = r;
                        while r < n && class_of(r) == c {
                            r += 1;
                        }
                        from..r
                    };
                    let old = take(Class::Old);
                    let new = take(Class::New);
                    let start = out.rows.len();
                    for i in 0..old.len().max(new.len()) {
                        let at = |range: &Range<usize>| (i < range.len()).then(|| range.start + i);
                        out.push(SplitRow::Pair {
                            old: at(&old),
                            new: at(&new),
                        });
                    }
                    out.blocks.push(Block {
                        start,
                        old: old.len(),
                        new: new.len(),
                    });
                }
            }
        }

        for row in &out.rows {
            match *row {
                SplitRow::Full(r) => {
                    out.full_chars = out.full_chars.max(doc.row_text(r).chars().count());
                }
                SplitRow::Pair { old, new } => {
                    for (side, r) in [(Side::Old, old), (Side::New, new)] {
                        if let Some(line) = r.and_then(|r| doc.diff_line(r)) {
                            out.side_chars = out.side_chars.max(Cell::of(line, side).chars());
                        }
                    }
                }
            }
        }
        out.max_line_no = diff
            .lines
            .iter()
            .map(|l| l.old_line.max(l.new_line))
            .max()
            .unwrap_or(0);
        out
    }

    fn push(&mut self, row: SplitRow) {
        let k = self.rows.len();
        match row {
            SplitRow::Full(r) => self.row_of[r] = k,
            SplitRow::Pair { old, new } => {
                for r in [old, new].into_iter().flatten() {
                    self.row_of[r] = k;
                }
            }
        }
        self.rows.push(row);
    }

    /// The view row showing document row `row`.
    #[must_use]
    pub fn row_of(&self, row: usize) -> usize {
        self.row_of
            .get(row)
            .copied()
            .unwrap_or_else(|| self.rows.len().saturating_sub(1))
    }

    /// The blocks that reach into the rows `rows`.
    pub fn blocks_in(&self, rows: Range<usize>) -> impl Iterator<Item = &Block> {
        let first = self.blocks.partition_point(|b| b.end() <= rows.start);
        self.blocks[first..]
            .iter()
            .take_while(move |b| b.start < rows.end)
    }
}

/// One side of a line: its text there, and where the line's text is in it.
#[derive(Debug, Clone, Default)]
pub struct Cell {
    pub text: String,
    /// Pieces of the line's text: their byte range in the line, and where
    /// they start in `text`.
    pieces: Vec<(Range<usize>, usize)>,
    /// What a word diff marked as changed, as byte ranges of `text`.
    pub changed: Vec<Range<usize>>,
    pub line_no: u32,
}

impl Cell {
    /// The part of `line` shown at `side`: without its `+`, `-` or space,
    /// and of a word diff, the common words and that side's.
    #[must_use]
    pub fn of(line: &DiffLine, side: Side) -> Self {
        let line_no = match side {
            Side::Old => line.old_line,
            Side::New => line.new_line,
        };
        if line.kind == LineKind::Words {
            let mut cell = Self {
                line_no,
                ..Self::default()
            };
            for (kind, range) in &line.spans {
                let changed = match (kind, side) {
                    (SpanKind::Common, _) => false,
                    (SpanKind::Removed, Side::Old) | (SpanKind::Added, Side::New) => true,
                    _ => continue,
                };
                let Some(piece) = line.text.get(range.clone()) else {
                    continue;
                };
                let start = cell.text.len();
                cell.text.push_str(piece);
                cell.pieces.push((range.clone(), start));
                if changed && !piece.is_empty() {
                    cell.changed.push(start..cell.text.len());
                }
            }
            return cell;
        }
        let skip = usize::from(line.text.starts_with([' ', '-', '+']));
        Self {
            text: line.text[skip..].to_owned(),
            pieces: vec![(skip..line.text.len(), 0)],
            changed: Vec::new(),
            line_no,
        }
    }

    /// Length in characters.
    #[must_use]
    pub fn chars(&self) -> usize {
        self.text.chars().count()
    }

    /// Where the bytes `range` of the line's text are in `text` (the parts
    /// shown on this side).
    #[must_use]
    pub fn map(&self, range: &Range<usize>) -> Vec<Range<usize>> {
        self.pieces
            .iter()
            .filter_map(|(piece, at)| {
                let start = range.start.max(piece.start);
                let end = range.end.min(piece.end);
                (start < end).then(|| at + start - piece.start..at + end - piece.start)
            })
            .collect()
    }
}

/// Splits a line into words, runs of spaces and single other characters.
fn tokens(s: &str) -> Vec<Range<usize>> {
    let kind = |c: char| {
        if c.is_alphanumeric() || c == '_' {
            0
        } else if c.is_whitespace() {
            1
        } else {
            2
        }
    };
    let mut out: Vec<Range<usize>> = Vec::new();
    let mut last = None;
    for (i, c) in s.char_indices() {
        let k = kind(c);
        let end = i + c.len_utf8();
        match out.last_mut() {
            Some(t) if last == Some(k) && k != 2 => t.end = end,
            _ => out.push(i..end),
        }
        last = Some(k);
    }
    out
}

/// Byte ranges of a line.
pub type Ranges = Vec<Range<usize>>;

/// The most tokens compared word by word (beyond, the middle of the lines
/// counts as changed).
const MAX_CELLS: usize = 40_000;

/// The words that differ between a removed line and the line that replaced
/// it, as byte ranges of each. `None` when the lines have little in common:
/// then the whole line changed.
#[must_use]
pub fn inline_diff(a: &str, b: &str) -> Option<[Ranges; 2]> {
    let ta = tokens(a);
    let tb = tokens(b);
    let eq = |i: usize, j: usize| a[ta[i].clone()] == b[tb[j].clone()];
    let mut same_a = vec![false; ta.len()];
    let mut same_b = vec![false; tb.len()];
    let mut pre = 0;
    while pre < ta.len() && pre < tb.len() && eq(pre, pre) {
        same_a[pre] = true;
        same_b[pre] = true;
        pre += 1;
    }
    let mut suf = 0;
    while suf < ta.len() - pre && suf < tb.len() - pre && eq(ta.len() - 1 - suf, tb.len() - 1 - suf)
    {
        same_a[ta.len() - 1 - suf] = true;
        same_b[tb.len() - 1 - suf] = true;
        suf += 1;
    }
    // The longest common subsequence of the tokens between.
    let (m, n) = (ta.len() - pre - suf, tb.len() - pre - suf);
    if m > 0 && n > 0 && m * n <= MAX_CELLS {
        let w = n + 1;
        let mut lcs = vec![0u16; (m + 1) * w];
        for i in (0..m).rev() {
            for j in (0..n).rev() {
                lcs[i * w + j] = if eq(pre + i, pre + j) {
                    lcs[(i + 1) * w + j + 1] + 1
                } else {
                    lcs[(i + 1) * w + j].max(lcs[i * w + j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < m && j < n {
            if eq(pre + i, pre + j) {
                same_a[pre + i] = true;
                same_b[pre + j] = true;
                i += 1;
                j += 1;
            } else if lcs[(i + 1) * w + j] >= lcs[i * w + j + 1] {
                i += 1;
            } else {
                j += 1;
            }
        }
    }

    let common: usize = ta
        .iter()
        .zip(&same_a)
        .filter(|(t, same)| **same && !a[(*t).clone()].trim().is_empty())
        .map(|(t, _)| t.len())
        .sum();
    let longest = a.trim().len().max(b.trim().len());
    if longest == 0 || common * 3 < longest {
        return None;
    }
    let changed = |tokens: &[Range<usize>], same: &[bool]| {
        let mut out = Ranges::new();
        for (t, _) in tokens.iter().zip(same).filter(|(_, same)| !**same) {
            match out.last_mut() {
                Some(r) if r.end == t.start => r.end = t.end,
                _ => out.push(t.clone()),
            }
        }
        out
    };
    Some([changed(&ta, &same_a), changed(&tb, &same_b)])
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::details::{DiffFilter, HeaderLine, LineStyle};
    use crate::git::diff;

    fn one(range: Range<usize>) -> Ranges {
        vec![range]
    }

    fn doc(patch: &str, words: bool) -> Document {
        let mut doc = Document::new(
            vec![HeaderLine::plain("header", LineStyle::Normal)],
            DiffFilter::Diff,
        );
        doc.set_diff(Arc::new(diff::parse(patch, 8, words)));
        doc
    }

    const PATCH: &str = "\
diff --git a/f b/f
--- a/f
+++ b/f
@@ -1,5 +1,6 @@
 one
-two
-three
+2
+three!
+four
 five
-six
";

    #[test]
    fn pairs_removed_and_added_lines() {
        let d = doc(PATCH, false);
        let layout = SplitLayout::build(&d);
        let text = |r: Option<usize>| r.map(|r| d.row_text(r).into_owned());
        let pairs: Vec<(Option<String>, Option<String>)> = layout
            .rows
            .iter()
            .filter_map(|row| match *row {
                SplitRow::Pair { old, new } => Some((text(old), text(new))),
                SplitRow::Full(_) => None,
            })
            .collect();
        let s = |t: &str| Some(t.to_owned());
        assert_eq!(
            pairs,
            [
                (s(" one"), s(" one")),
                (s("-two"), s("+2")),
                (s("-three"), s("+three!")),
                (None, s("+four")),
                (s(" five"), s(" five")),
                (s("-six"), None),
            ]
        );
        assert_eq!(layout.blocks.len(), 2);
        assert_eq!((layout.blocks[0].old, layout.blocks[0].new), (2, 3));
        assert_eq!((layout.blocks[1].old, layout.blocks[1].new), (1, 0));
        // Every document row has its view row.
        for r in 0..d.len() {
            let row = layout.rows[layout.row_of(r)];
            assert!(
                row.doc_row(Side::Old) == Some(r) || row.doc_row(Side::New) == Some(r),
                "{r}"
            );
        }
        assert_eq!(layout.max_line_no, 5);
        assert_eq!(layout.blocks_in(0..layout.rows.len()).count(), 2);
    }

    #[test]
    fn merges_stay_whole() {
        let patch = "diff --cc f.txt\n--- a/f.txt\n+++ b/f.txt\n@@@ -1,1 -1,1 +1,2 @@@\n- one\n -two\n++both\n";
        let layout = SplitLayout::build(&doc(patch, false));
        assert!(layout.rows.iter().all(|r| matches!(r, SplitRow::Full(_))));
        assert_eq!(layout.blocks, Vec::<Block>::new());
    }

    #[test]
    fn word_diff_lines_split_by_side() {
        let patch = concat!(
            "diff --git a/a.txt b/a.txt\n",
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
        let d = doc(patch, true);
        let line = d
            .diff
            .lines
            .iter()
            .find(|l| l.kind == LineKind::Words)
            .unwrap();
        let old = Cell::of(line, Side::Old);
        let new = Cell::of(line, Side::New);
        assert_eq!(old.text, "hello world");
        assert_eq!(new.text, "hello there");
        assert_eq!(&old.text[old.changed[0].clone()], "world");
        assert_eq!(&new.text[new.changed[0].clone()], "there");
        // "worldthere" in the line: the bytes of "there" are on the right.
        let there = line.text.find("there").unwrap();
        assert_eq!(new.map(&(there..there + 5)), one(6..11));
        assert_eq!(old.map(&(there..there + 5)), Ranges::new());
        let layout = SplitLayout::build(&d);
        assert_eq!(layout.blocks.len(), 1);
    }

    #[test]
    fn cells_drop_the_prefix() {
        let d = doc(PATCH, false);
        let line = d
            .diff
            .lines
            .iter()
            .find(|l| l.kind == LineKind::Added)
            .unwrap();
        let cell = Cell::of(line, Side::New);
        assert_eq!(cell.text, "2");
        assert_eq!(cell.line_no, 2);
        // A search hit on "+2" covers "2".
        assert_eq!(cell.map(&(0..2)), one(0..1));
    }

    #[test]
    fn inline_changes() {
        let a = "    print(\"Hello, \" + name)";
        let b = "    print(f\"Hello, {name}!\")";
        let [ca, cb] = inline_diff(a, b).unwrap();
        let changed =
            |s: &str, r: &[Range<usize>]| -> String { r.iter().map(|r| &s[r.clone()]).collect() };
        let (ca, cb) = (changed(a, &ca), changed(b, &cb));
        assert!(ca.contains('+'), "{ca}");
        assert!(!ca.contains("Hello") && !ca.contains("print"), "{ca}");
        assert!(cb.contains('f') && cb.contains('{'), "{cb}");
        assert!(!cb.contains("Hello"), "{cb}");
        assert_eq!(
            inline_diff("return a + b", "return a - b").unwrap()[0],
            one(9..10)
        );
        // Nothing in common: the whole line changed.
        assert_eq!(inline_diff("alpha beta", "gamma delta"), None);
        assert_eq!(inline_diff("same", "same"), Some([vec![], vec![]]));
    }
}
