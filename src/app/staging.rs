//! The staging view (gitk-rs's `git gui` mode): selecting one of the
//! local-changes rows (or File → Stage and commit) turns the lower panes
//! into lists of unstaged and staged files, the selected file's diff with
//! buttons to stage, unstage or discard hunks and lines, and a commit
//! message editor.

use std::collections::HashSet;
use std::sync::Arc;

use super::{Content, GitkApp, Msg};
use crate::details::{HeaderLine, LineStyle, Row};
use crate::git::diff::{self, Diff, LineKind};
use crate::git::stage::{self, Apply, Entry, Patch, Side, Status};
use crate::git::{self, Oid, loader};
use crate::ui::dialogs::{Confirm, ConfirmAction};

/// What a row of the diff is in the file's patch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatchRow {
    /// The `@@` line of a hunk.
    Hunk(usize),
    /// A line of a hunk.
    Line(usize, usize),
}

/// State of the staging view.
#[derive(Debug, Default)]
pub struct StageState {
    /// Whether the lower panes show the staging view.
    pub active: bool,
    /// Opened from the menu, not by selecting a local-changes row: it stays
    /// when a reload selects another commit.
    pub forced: bool,
    pub status: Status,
    /// Whether `status` has been read.
    pub loaded: bool,
    pub amend: bool,
    pub message: String,
    /// The last commit's message, loaded to amend it.
    amend_message: Option<String>,
    /// The file whose diff is shown.
    pub file: Option<(Side, String)>,
    /// Its patch, and what each of its diff lines is in it.
    pub patch: Patch,
    pub rows: Vec<Option<PatchRow>>,
    /// A git command is running, or its outcome is not shown yet.
    pub busy: bool,
    /// What the last commit was, until the message is edited.
    pub notice: Option<String>,
    /// Who commits ("Name <email>").
    pub author: String,
    status_req: u64,
    /// The side to show a file of when the status comes in.
    prefer: Option<Side>,
    /// Scroll the file lists to the file shown (after Up or Down).
    pub reveal_file: bool,
}

impl StageState {
    /// The entry of the file shown.
    #[must_use]
    pub fn entry(&self) -> Option<(Side, &Entry)> {
        let (side, path) = self.file.as_ref()?;
        Some((*side, self.status.find(*side, path)?))
    }

    /// Whether hunks and lines of the file shown can be staged separately.
    #[must_use]
    pub fn has_hunks(&self) -> bool {
        !self.patch.hunks.is_empty()
    }
}

impl GitkApp {
    /// Shows the staging view (selecting the local-changes row `from`, if
    /// any, picks the side shown first).
    pub fn enter_staging(&mut self, from: Option<Oid>) {
        let side = match from {
            Some(Oid::INDEX) => Side::Staged,
            _ => Side::Unstaged,
        };
        if !self.stage.active {
            self.stage.active = true;
            self.stage.busy = false;
            self.stage.file = None;
            self.stage.prefer = Some(side);
            self.show_stage_placeholder("Reading changes…");
        } else if from.is_some()
            && !self.auto_selecting
            && self.stage.file.as_ref().is_some_and(|(s, _)| *s != side)
        {
            // The user picked the other local-changes row.
            self.stage.prefer = Some(side);
            self.stage.file = None;
        }
        if self.stage.author.is_empty() {
            self.stage.author = stage::ident(&self.repo, "GIT_AUTHOR_IDENT").unwrap_or_default();
        }
        self.stage_rescan();
    }

    /// File → Stage and commit: opens the staging view even without local
    /// changes (to amend the last commit, say), or closes it.
    pub fn toggle_staging(&mut self) {
        if self.stage.active {
            self.leave_staging();
            if let Some(c) = self.selected_commit() {
                let id = c.id;
                self.show_commit_details(id);
            }
        } else {
            self.enter_staging(None);
            self.stage.forced = true;
        }
    }

    /// Shows the selected local-changes row again, after the preference
    /// choosing how changed.
    pub fn reshow_local_changes(&mut self) {
        let selected = self.selected_commit().map(|c| c.id);
        if let Some(id) = selected.filter(Oid::is_local_changes)
            && !self.stage.forced
        {
            self.show_commit(id);
        }
    }

    pub fn leave_staging(&mut self) {
        self.stage.active = false;
        self.stage.busy = false;
        self.stage.forced = false;
        self.stage.file = None;
        self.stage.patch = Patch::default();
        self.stage.rows.clear();
    }

    fn show_stage_placeholder(&mut self, text: &str) {
        self.new_details(Content::Stage(None));
        self.details.loading = false;
        self.details
            .doc
            .set_header(vec![HeaderLine::plain(text, LineStyle::Comment)]);
        self.stage.patch = Patch::default();
        self.stage.rows.clear();
    }

    /// Reads the changes again (in the background).
    pub fn stage_rescan(&mut self) {
        self.stage.status_req += 1;
        let req = self.stage.status_req;
        let repo = Arc::clone(&self.repo);
        let amend = self.stage.amend;
        let paths = self.view_paths.clone();
        let untracked = self.prefs.show_untracked;
        self.jobs.spawn(move || Msg::StageStatus {
            req,
            result: stage::status(&repo, amend)
                .map(|status| (status, loader::has_local_changes(&repo, &paths, untracked))),
        });
    }

    pub(super) fn on_stage_status(
        &mut self,
        req: u64,
        result: git::Result<(Status, (bool, bool))>,
    ) {
        if req != self.stage.status_req || !self.stage.active {
            return;
        }
        let (status, (staged, unstaged)) = match result {
            Ok(r) => r,
            Err(e) => {
                self.stage.busy = false;
                self.error(format!("Error reading the changes: {e}"));
                return;
            }
        };
        let old = std::mem::replace(&mut self.stage.status, status);
        self.stage.loaded = true;
        self.pick_stage_file(&old);
        self.sync_local_change_rows(staged, unstaged);
    }

    /// Shows the same file again, or the next one on its side when it left
    /// that list, or the first one of the preferred side.
    fn pick_stage_file(&mut self, old: &Status) {
        let status = &self.stage.status;
        let next = match (self.stage.prefer.take(), &self.stage.file) {
            (None, Some((side, path))) if status.find(*side, path).is_some() => {
                Some((*side, path.clone(), true))
            }
            (None, Some((side, path))) => {
                // Gone from its list (staged, say): the one that took its
                // place there, or else the first one of the other list.
                let i = old.list(*side).iter().position(|e| &e.path == path);
                let list = status.list(*side);
                let other = match side {
                    Side::Staged => Side::Unstaged,
                    Side::Unstaged => Side::Staged,
                };
                i.and_then(|i| list.get(i.min(list.len().saturating_sub(1))))
                    .map(|e| (*side, e.path.clone(), false))
                    .or_else(|| {
                        status
                            .list(other)
                            .first()
                            .map(|e| (other, e.path.clone(), false))
                    })
            }
            (prefer, _) => {
                let side = prefer.unwrap_or(Side::Unstaged);
                let other = match side {
                    Side::Staged => Side::Unstaged,
                    Side::Unstaged => Side::Staged,
                };
                status
                    .list(side)
                    .first()
                    .map(|e| (side, e.path.clone(), false))
                    .or_else(|| {
                        status
                            .list(other)
                            .first()
                            .map(|e| (other, e.path.clone(), false))
                    })
            }
        };
        if let Some((side, path, same)) = next {
            self.show_stage_file(side, path, same);
        } else {
            self.stage.busy = false;
            self.stage.file = None;
            let text = if self.stage.amend {
                "No changes: amending changes only the message."
            } else {
                "No changes to commit."
            };
            self.show_stage_placeholder(text);
        }
    }

    /// Reloads the commit list when the local-changes rows no longer match
    /// the changes, keeping the staging view.
    fn sync_local_change_rows(&mut self, staged: bool, unstaged: bool) {
        if !self.prefs.show_local_changes || self.loading {
            return;
        }
        let shown = (
            self.store.get(&Oid::INDEX).is_some(),
            self.store.get(&Oid::WORKTREE).is_some(),
        );
        if shown == (staged, unstaged) {
            return;
        }
        // The row selected if it stays, else the one that does.
        let keep = match self.selected_commit().map(|c| c.id) {
            Some(Oid::INDEX) if staged => Some(Oid::INDEX),
            _ if unstaged => Some(Oid::WORKTREE),
            _ => staged.then_some(Oid::INDEX),
        };
        self.start_load();
        if keep.is_some() {
            self.pending_select = keep;
        }
    }

    /// Up and Down in the staging view: shows the previous or next file of
    /// the file lists, the unstaged files then the staged ones.
    pub fn select_stage_file_relative(&mut self, delta: isize) {
        let status = &self.stage.status;
        let files: Vec<(Side, &str)> = status
            .unstaged
            .iter()
            .map(|e| (Side::Unstaged, e.path.as_str()))
            .chain(
                status
                    .staged
                    .iter()
                    .map(|e| (Side::Staged, e.path.as_str())),
            )
            .collect();
        let Some(last) = files.len().checked_sub(1) else {
            return;
        };
        let current = self
            .stage
            .file
            .as_ref()
            .and_then(|(side, path)| files.iter().position(|&(s, p)| s == *side && p == path));
        let target = match current {
            Some(i) => i.saturating_add_signed(delta).min(last),
            None if delta > 0 => 0,
            None => last,
        };
        if current != Some(target) {
            let (side, path) = files[target];
            let path = path.to_owned();
            self.show_stage_file(side, path, false);
            self.stage.reveal_file = true;
        }
    }

    /// Shows the diff of a changed file; `same` keeps the scroll position
    /// (when it is shown again after a change).
    pub fn show_stage_file(&mut self, side: Side, path: String, same: bool) {
        let Some(entry) = self.stage.status.find(side, &path).cloned() else {
            return;
        };
        let req = if same && self.stage.file.as_ref() == Some(&(side, path.clone())) {
            // The lines selected may no longer be there.
            self.details.view.clear_selection();
            self.details.req += 1;
            self.details.req
        } else {
            self.stage.patch = Patch::default();
            self.stage.rows.clear();
            let req = self.new_details(Content::Stage(Some((side, path.clone()))));
            self.details.doc.set_header(stage_header(side, &entry));
            req
        };
        self.stage.file = Some((side, path));
        let args = stage::diff_args(
            &entry,
            side,
            &self.stage.status.base,
            self.prefs.diff_context,
        );
        let repo = Arc::clone(&self.repo);
        self.jobs.spawn(move || Msg::StageDiff {
            req,
            result: stage::run_diff(&repo, &args),
        });
    }

    pub(super) fn on_stage_diff(&mut self, req: u64, result: git::Result<String>) {
        if req != self.details.req {
            return;
        }
        // What the last command did is on screen.
        self.stage.busy = false;
        self.details.loading = false;
        let text = match result {
            Ok(text) => text,
            Err(e) => {
                let diff = crate::details::text_view(&format!("Error getting the diff: {e}"), 8);
                self.details.doc.set_diff(Arc::new(diff));
                return;
            }
        };
        let diff = diff::parse(&text, self.prefs.tab_stop, false);
        self.stage.patch = Patch::parse(&text);
        self.stage.rows = patch_rows(&diff, &self.stage.patch);
        if let Some((side, entry)) = self.stage.entry() {
            let header = stage_header(side, entry);
            self.details.doc.set_header(header);
        }
        self.details.doc.set_diff(Arc::new(diff));
        self.recompute_search();
    }

    /// What the diff row `row` is in the shown file's patch.
    #[must_use]
    pub fn patch_row(&self, row: usize) -> Option<PatchRow> {
        match self.details.doc.rows.get(row)? {
            Row::Diff(i) => self.stage.rows.get(*i as usize).copied().flatten(),
            Row::Header(_) => None,
        }
    }

    /// The patch lines (hunk, line) of the diff rows `rows`.
    #[must_use]
    pub fn patch_lines(&self, rows: impl IntoIterator<Item = usize>) -> HashSet<(usize, usize)> {
        rows.into_iter()
            .filter_map(|r| match self.patch_row(r)? {
                PatchRow::Line(h, l) => Some((h, l)),
                PatchRow::Hunk(_) => None,
            })
            .collect()
    }

    /// Stages, unstages or discards the given lines (all of a hunk's for
    /// `PatchRow::Hunk`) of the shown file.
    pub fn apply_lines(&mut self, lines: &HashSet<(usize, usize)>, hunk: Option<usize>) {
        let Some((side, entry)) = self.stage.entry() else {
            return;
        };
        let how = match side {
            Side::Unstaged => Apply::Stage,
            Side::Staged => Apply::Unstage,
        };
        let path = entry.path.clone();
        let selected = |h: usize, l: usize| hunk == Some(h) || lines.contains(&(h, l));
        let Some(patch) = self.stage.patch.select(selected, how.reverse()) else {
            return;
        };
        let what = match (how, hunk.is_some()) {
            (Apply::Stage, true) => "Staging a hunk",
            (Apply::Stage, false) => "Staging lines",
            (_, true) => "Unstaging a hunk",
            (_, false) => "Unstaging lines",
        };
        self.run_stage_op(format!("{what} of {path}"), move |repo| {
            stage::apply(repo, &patch, how).map(|()| String::new())
        });
    }

    /// Asks before throwing away the given lines (or hunk) of the shown
    /// (unstaged) file.
    pub fn discard_lines(&mut self, lines: &HashSet<(usize, usize)>, hunk: Option<usize>) {
        let Some((Side::Unstaged, entry)) = self.stage.entry() else {
            return;
        };
        let path = entry.path.clone();
        let selected = |h: usize, l: usize| hunk == Some(h) || lines.contains(&(h, l));
        let Some(patch) = self.stage.patch.select(selected, true) else {
            return;
        };
        let what = if hunk.is_some() {
            "this hunk"
        } else {
            "the selected lines"
        };
        self.dialogs.confirm = Some(Confirm::new(
            format!("Throw away the changes of {what} in {path}? This cannot be undone."),
            ConfirmAction::DiscardPatch(patch),
        ));
    }

    pub fn discard_patch(&mut self, patch: String) {
        self.run_stage_op("Discarding changes".into(), move |repo| {
            stage::apply(repo, &patch, Apply::Discard).map(|()| String::new())
        });
    }

    /// Stages (unstaged side) or unstages (staged side) whole files.
    pub fn toggle_files(&mut self, side: Side, paths: Vec<String>) {
        if paths.is_empty() || self.stage.busy {
            return;
        }
        let entries: Vec<Entry> = paths
            .iter()
            .filter_map(|p| self.stage.status.find(side, p).cloned())
            .collect();
        let what = match (side, paths.len()) {
            (Side::Unstaged, 1) => format!("Staging {}", paths[0]),
            (Side::Unstaged, n) => format!("Staging {n} files"),
            (Side::Staged, 1) => format!("Unstaging {}", paths[0]),
            (Side::Staged, n) => format!("Unstaging {n} files"),
        };
        let base = self.stage.status.base.clone();
        self.run_stage_op(what, move |repo| {
            match side {
                Side::Unstaged => stage::stage_files(repo, &paths),
                Side::Staged => {
                    let refs: Vec<&Entry> = entries.iter().collect();
                    stage::unstage_files(repo, &base, &refs)
                }
            }
            .map(|()| String::new())
        });
    }

    /// Asks before throwing away the changes of unstaged files.
    pub fn discard_files(&mut self, paths: Vec<String>) {
        let what = match paths.as_slice() {
            [one] => one.clone(),
            many => format!("{} files", many.len()),
        };
        let untracked = paths.iter().any(|p| {
            self.stage
                .status
                .find(Side::Unstaged, p)
                .is_some_and(|e| e.change == stage::Change::Untracked)
        });
        let note = if untracked {
            " Untracked files are deleted."
        } else {
            ""
        };
        self.dialogs.confirm = Some(Confirm::new(
            format!("Throw away the unstaged changes of {what}?{note} This cannot be undone."),
            ConfirmAction::DiscardFiles(paths),
        ));
    }

    pub fn discard_files_now(&mut self, paths: &[String]) {
        let entries: Vec<Entry> = paths
            .iter()
            .filter_map(|p| self.stage.status.find(Side::Unstaged, p).cloned())
            .collect();
        self.run_stage_op("Discarding changes".into(), move |repo| {
            let refs: Vec<&Entry> = entries.iter().collect();
            stage::discard_files(repo, &refs).map(|()| String::new())
        });
    }

    /// Ticks or unticks "Amend last commit".
    pub fn set_amend(&mut self, amend: bool) {
        if self.stage.amend == amend {
            return;
        }
        self.stage.amend = amend;
        if amend {
            match stage::head_message(&self.repo) {
                Ok(message) => {
                    if self.stage.message.trim().is_empty() {
                        self.stage.message = format!("{message}\n");
                    }
                    self.stage.amend_message = Some(format!("{message}\n"));
                }
                Err(e) => {
                    self.stage.amend = false;
                    self.error(format!("There is no commit to amend: {e}"));
                    return;
                }
            }
        } else if self.stage.amend_message.take().as_ref() == Some(&self.stage.message) {
            self.stage.message.clear();
        }
        self.stage_rescan();
    }

    /// Adds a `Signed-off-by:` line for the committer.
    pub fn sign_off(&mut self) {
        match stage::ident(&self.repo, "GIT_COMMITTER_IDENT") {
            Ok(ident) => self.stage.message = stage::sign_off(&self.stage.message, &ident),
            Err(e) => self.error(format!("Cannot tell who you are: {e}")),
        }
    }

    #[must_use]
    pub fn can_commit(&self) -> bool {
        !self.stage.busy
            && !self.stage.message.trim().is_empty()
            && (self.stage.amend || !self.stage.status.staged.is_empty())
            && !self
                .stage
                .status
                .unstaged
                .iter()
                .any(|e| e.change == stage::Change::Unmerged)
    }

    pub fn commit(&mut self) {
        if !self.can_commit() {
            return;
        }
        let message = self.stage.message.clone();
        let amend = self.stage.amend;
        let what = if amend {
            "Amending the last commit"
        } else {
            "Committing"
        };
        self.stage.busy = true;
        self.status = format!("{what}…");
        let repo = Arc::clone(&self.repo);
        self.jobs.spawn(move || Msg::StageOp {
            what: what.to_owned(),
            commit: true,
            result: stage::commit(&repo, &message, amend),
        });
    }

    fn run_stage_op(
        &mut self,
        what: String,
        op: impl FnOnce(&git::Repo) -> git::Result<String> + Send + 'static,
    ) {
        if self.stage.busy {
            return;
        }
        self.stage.busy = true;
        self.status = format!("{what}…");
        let repo = Arc::clone(&self.repo);
        self.jobs.spawn(move || Msg::StageOp {
            result: op(&repo),
            what,
            commit: false,
        });
    }

    /// A command finished: shows the changes again (the commands stay
    /// disabled until then, so that none works on a stale diff).
    pub(super) fn on_stage_op(&mut self, what: &str, commit: bool, result: git::Result<String>) {
        if result.is_err() || !self.stage.active {
            self.stage.busy = false;
        }
        match result {
            Ok(summary) if commit => {
                self.status.clear();
                self.stage.notice = Some(format!("Committed {summary}"));
                self.stage.message.clear();
                self.stage.amend = false;
                self.stage.amend_message = None;
                self.stage.forced = false;
                self.update_commits();
            }
            Ok(_) => self.status.clear(),
            Err(e) => {
                self.status.clear();
                self.error(format!("{what} failed:\n{e}"));
            }
        }
        if self.stage.active {
            self.stage_rescan();
        }
    }
}

/// The header above a changed file's diff.
fn stage_header(side: Side, entry: &Entry) -> Vec<HeaderLine> {
    let side = match side {
        Side::Unstaged => "Unstaged",
        Side::Staged => "Staged",
    };
    let mut text = format!(
        "{side} change ({}): {}",
        entry.change.describe(),
        entry.path
    );
    if let Some(old) = &entry.old_path {
        text = format!("{text} (from {old})");
    }
    vec![HeaderLine::plain(text, LineStyle::Bold)]
}

/// What each line of `diff` (parsed from the same text as `patch`) is in
/// `patch`.
fn patch_rows(diff: &Diff, patch: &Patch) -> Vec<Option<PatchRow>> {
    let mut hunk: Option<usize> = None;
    let mut line = 0;
    diff.lines
        .iter()
        .map(|l| match l.kind {
            LineKind::Hunk => {
                let h = hunk.map_or(0, |h| h + 1);
                hunk = Some(h);
                line = 0;
                (h < patch.hunks.len()).then_some(PatchRow::Hunk(h))
            }
            LineKind::FileSep | LineKind::FileHeader => None,
            _ => {
                let h = hunk?;
                let l = line;
                line += 1;
                (h < patch.hunks.len()).then_some(PatchRow::Line(h, l))
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_diff_rows_to_the_patch() {
        let text = "\
diff --git a/f b/f
index 1..2 100644
--- a/f
+++ b/f
@@ -1,2 +1,2 @@
 a
-b
+B
@@ -9 +9,2 @@
 i
+j
";
        let diff = diff::parse(text, 8, false);
        let patch = Patch::parse(text);
        let rows = patch_rows(&diff, &patch);
        let shown: Vec<(LineKind, Option<PatchRow>)> = diff
            .lines
            .iter()
            .zip(&rows)
            .filter(|(l, _)| l.kind != LineKind::Meta || !l.text.is_empty())
            .map(|(l, r)| (l.kind, *r))
            .collect();
        assert!(shown.contains(&(LineKind::Hunk, Some(PatchRow::Hunk(0)))));
        assert!(shown.contains(&(LineKind::Removed, Some(PatchRow::Line(0, 1)))));
        assert!(shown.contains(&(LineKind::Added, Some(PatchRow::Line(0, 2)))));
        assert!(shown.contains(&(LineKind::Hunk, Some(PatchRow::Hunk(1)))));
        assert!(shown.contains(&(LineKind::Added, Some(PatchRow::Line(1, 1)))));
        for (kind, row) in &shown {
            if let Some(PatchRow::Line(h, l)) = row {
                let raw = &patch.hunks[*h].lines[*l];
                let expect = match kind {
                    LineKind::Added => '+',
                    LineKind::Removed => '-',
                    _ => ' ',
                };
                assert!(raw.starts_with(expect), "{raw}");
            }
        }
    }
}
