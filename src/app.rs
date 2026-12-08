//! Application state and the actions behind menus, buttons and key bindings.
//!
//! All git work happens on background threads; results come back as [`Msg`]s
//! which are applied at the start of each frame. Requests carry a sequence
//! number so that stale results (for a commit no longer selected, say) are
//! dropped.

mod staging;

pub use staging::{PatchRow, StageState};

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use eframe::egui;

use crate::cli::Cli;
use crate::details::{self, DiffFilter, Document, HeaderContext, HeaderLine};
use crate::find::{Find, MatchMode, Matcher};
use crate::git::commit::Commit;
use crate::git::diff::{self, Diff, DiffOptions, DiffTarget};
use crate::git::loader::{self, LoadHandle, LogEvent};
use crate::git::refs::{NearTags, Refs};
use crate::git::stage::{Side, Status};
use crate::git::tree::{self, TreeEntry};
use crate::git::{self, Oid, Repo};
use crate::graph::GraphLayout;
use crate::placement::{self, Tracker};
use crate::settings::Prefs;
use crate::store::CommitStore;
use crate::ui::commit_list::CommitListState;
use crate::ui::dialogs::{Dialogs, UpdateDialog};
use crate::update::{self, Version};
use crate::view::{View, join_args, split_args};

/// Results sent from background jobs to the UI thread.
#[derive(Debug)]
pub enum Msg {
    Log {
        generation: u64,
        event: LogEvent,
    },
    Diff {
        req: u64,
        result: git::Result<Diff>,
    },
    Tree {
        req: u64,
        id: Oid,
        result: git::Result<Vec<String>>,
    },
    File {
        req: u64,
        path: String,
        result: git::Result<Vec<u8>>,
    },
    NearTags {
        req: u64,
        tags: NearTags,
    },
    FindMatches {
        generation: u64,
        result: git::Result<HashSet<Oid>>,
    },
    Text {
        req: u64,
        result: git::Result<String>,
    },
    GitOp {
        what: String,
        result: git::Result<String>,
        after: After,
    },
    LineOrigin {
        result: git::Result<Option<(Oid, String, u32)>>,
    },
    /// The staging view's changes, and whether there are staged and
    /// unstaged changes in the view's paths.
    StageStatus {
        req: u64,
        result: git::Result<(Status, (bool, bool))>,
    },
    StageDiff {
        req: u64,
        result: git::Result<String>,
    },
    /// A staging command (or with `commit`, a commit) finished.
    StageOp {
        what: String,
        commit: bool,
        result: git::Result<String>,
    },
    /// The newest release of gitk-rs (Help → Check for updates).
    NewestRelease {
        result: Result<Option<Version>, String>,
    },
}

/// What to refresh after a git command changed the repository.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum After {
    Nothing,
    RereadRefs,
    Update,
}

/// Spawns background jobs whose results arrive as [`Msg`]s.
#[derive(Clone, Debug)]
pub struct Jobs {
    tx: Sender<Msg>,
    ctx: egui::Context,
}

impl Jobs {
    pub fn send(&self, msg: Msg) {
        // The receiver only goes away when the app shuts down.
        let _ = self.tx.send(msg);
        self.ctx.request_repaint();
    }

    pub fn spawn(&self, job: impl FnOnce() -> Msg + Send + 'static) {
        let jobs = self.clone();
        std::thread::spawn(move || jobs.send(job()));
    }
}

/// Patch (files of the diff) or Tree (all files of the commit).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FileListMode {
    #[default]
    Patch,
    Tree,
}

/// gitk's diff style drop-down.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WordDiff {
    #[default]
    Line,
    Markup,
    Color,
}

impl WordDiff {
    pub const ALL: [Self; 3] = [Self::Line, Self::Markup, Self::Color];

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Line => "Line diff",
            Self::Markup => "Markup words",
            Self::Color => "Color words",
        }
    }
}

/// What the details pane is showing.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Content {
    #[default]
    None,
    Commit(Oid),
    Between {
        from: Oid,
        to: Oid,
    },
    File {
        id: Oid,
        path: String,
    },
    Text,
    /// The staging view, with a changed file's diff.
    Stage(Option<(Side, String)>),
}

/// A request that may be queued behind a running one ("latest wins").
#[derive(Debug)]
struct Slot<T> {
    busy: bool,
    queued: Option<T>,
}

impl<T> Default for Slot<T> {
    fn default() -> Self {
        Self {
            busy: false,
            queued: None,
        }
    }
}

/// State of the details (diff) pane.
#[derive(Debug, Default)]
pub struct DetailsState {
    pub doc: Document,
    pub content: Content,
    pub word_diff: WordDiff,
    pub filter: DiffFilter,
    pub search: String,
    pub search_hits: Vec<(usize, Range<usize>)>,
    pub search_cur: Option<usize>,
    /// Scroll so that this row is at the top.
    pub scroll_to_row: Option<usize>,
    /// Scroll by this many rows.
    pub scroll_by_rows: Option<f32>,
    /// First visible row and number of visible rows (written by the UI).
    pub top_row: usize,
    pub visible_rows: usize,
    pub near: Option<NearTags>,
    pub loading: bool,
    /// Scroll and selection state of the text view.
    pub view: crate::ui::details_view::DocViewState,
    req: u64,
    diff_slot: Slot<(u64, DiffTarget, DiffOptions)>,
    near_slot: Slot<(u64, Oid, Vec<Oid>)>,
    /// After the diff loads, scroll to this file and (new) line number.
    pending_jump: Option<(String, u32)>,
}

/// An entry clicked in the patch list.
#[derive(Debug, Clone, Copy)]
pub struct ChosenFile {
    /// The file, or `None` for "Comments".
    pub index: Option<usize>,
    /// The diff's top row once it scrolled to the entry.
    top_row: Option<usize>,
}

/// State of the file list pane.
#[derive(Debug, Default)]
pub struct FilesState {
    pub mode: FileListMode,
    pub tree: Vec<TreeEntry>,
    pub tree_id: Option<Oid>,
    pub open_dirs: HashSet<String>,
    pub selected: Option<String>,
    /// The entry last clicked in the patch list. It stays highlighted until
    /// the diff scrolls elsewhere, even when the diff cannot scroll it to the
    /// top (a short file at the end), as in gitk.
    pub chosen: Option<ChosenFile>,
    /// Scroll the list to the highlighted entry (after a key moved it).
    pub reveal: bool,
    tree_req: u64,
}

/// The whole application.
pub struct GitkApp {
    pub repo: Arc<Repo>,
    pub jobs: Jobs,
    rx: Receiver<Msg>,
    pub prefs: Prefs,
    pub(crate) style_key: Option<u64>,

    pub views: Vec<View>,
    pub cur_view: usize,
    view_paths: Vec<String>,

    pub store: CommitStore,
    pub graph: GraphLayout,
    pub refs: Refs,
    load: Option<LoadHandle>,
    load_generation: u64,
    pub loading: bool,
    load_started: Instant,
    pub status: String,
    extra_headlines: HashMap<Oid, String>,

    pub selected: Option<usize>,
    pending_select: Option<Oid>,
    pub history: Vec<Oid>,
    pub history_pos: usize,
    pub mark: Option<Oid>,
    pub sha_entry: String,

    pub list: CommitListState,
    pub details: DetailsState,
    pub files: FilesState,
    pub find: Find,
    find_dirty: Option<Instant>,
    find_busy: bool,
    pending_find: Option<isize>,
    pub focus_find: bool,
    pub focus_sha: bool,
    pub focus_search: bool,

    pub dialogs: Dialogs,
    /// The staging view (git gui mode).
    pub stage: StageState,
    /// A reload is selecting a commit again (not the user).
    auto_selecting: bool,
    /// The window's geometry and pane layout, saved between sessions.
    pub window: Tracker,
    temp_dir: Option<PathBuf>,
    patch_num: u32,
    /// Running in the background: report when the window is up
    /// ([`Cli::report_ready`]).
    pub report_ready: bool,
}

impl std::fmt::Debug for GitkApp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GitkApp")
            .field("repo", &self.repo)
            .field("commits", &self.store.len())
            .finish_non_exhaustive()
    }
}

const VIEWS_KEY: &str = "gitk-rs/views";

impl GitkApp {
    pub fn new(cc: &eframe::CreationContext<'_>, repo: Repo, cli: &Cli, window: Tracker) -> Self {
        let (tx, rx) = mpsc::channel();
        let jobs = Jobs {
            tx,
            ctx: cc.egui_ctx.clone(),
        };
        let mut prefs: Prefs = cc
            .storage
            .and_then(|s| eframe::get_value(s, Prefs::STORAGE_KEY))
            .unwrap_or_default();
        prefs.sanitize();
        crate::ui::install_fonts(&cc.egui_ctx);

        let mut views = vec![View::all_files()];
        let saved: Vec<View> = cc
            .storage
            .and_then(|s| eframe::get_value(s, VIEWS_KEY))
            .unwrap_or_default();
        views.extend(saved.into_iter().filter(|v| v.perm));
        let mut cur_view = 0;
        if !cli.is_empty() {
            views.push(View::from_command_line(
                &cli.args,
                &cli.paths,
                cli.args_cmd.as_deref(),
            ));
            cur_view = views.len() - 1;
        }

        let repo = Arc::new(repo);
        let refs = Refs::read(&repo).unwrap_or_default();
        let pending_select = match &cli.select_commit {
            Some(rev) => repo.rev_parse_commit(rev).ok(),
            None => refs.head,
        };

        let mut details = DetailsState::default();
        if let Some(word) = views[cur_view].opts.requested_word_diff() {
            details.word_diff = if word {
                WordDiff::Color
            } else {
                WordDiff::Markup
            };
        }

        let mut app = Self {
            repo,
            jobs,
            rx,
            prefs,
            style_key: None,
            views,
            cur_view,
            view_paths: Vec::new(),
            store: CommitStore::default(),
            graph: GraphLayout::new(),
            refs,
            load: None,
            load_generation: 0,
            loading: false,
            load_started: Instant::now(),
            status: String::new(),
            extra_headlines: HashMap::new(),
            selected: None,
            pending_select,
            history: Vec::new(),
            history_pos: 0,
            mark: None,
            sha_entry: String::new(),
            list: CommitListState::default(),
            details,
            files: FilesState::default(),
            find: Find::default(),
            find_dirty: None,
            find_busy: false,
            pending_find: None,
            focus_find: false,
            focus_sha: false,
            focus_search: false,
            dialogs: Dialogs::default(),
            stage: StageState::default(),
            auto_selecting: false,
            window,
            temp_dir: None,
            patch_num: 0,
            report_ready: cli.report_ready,
        };
        app.start_load();
        app
    }

    pub fn ctx(&self) -> &egui::Context {
        &self.jobs.ctx
    }

    /// Saves preferences, remembered views and the window state.
    pub fn save_state(&self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, Prefs::STORAGE_KEY, &self.prefs);
        eframe::set_value(storage, placement::STORAGE_KEY, &self.window.state);
        let perm: Vec<&View> = self.views.iter().skip(1).filter(|v| v.perm).collect();
        eframe::set_value(storage, VIEWS_KEY, &perm);
    }

    // ----------------------------------------------------------------------
    // Loading

    /// (Re)starts loading the current view, keeping the selection if possible.
    pub fn start_load(&mut self) {
        if let Some(row) = self.selected
            && let Some(c) = self.store.list.get(row)
        {
            self.pending_select = Some(c.id);
        }
        self.load_generation += 1;
        self.load = None; // cancels the previous load
        self.store = CommitStore::default();
        self.graph = GraphLayout::new();
        self.selected = None;
        self.find.reset_results();
        self.extra_headlines.clear();
        self.list.reset_scroll();

        let req = self.views[self.cur_view]
            .opts
            .log_request(self.prefs.show_local_changes, self.prefs.show_untracked);
        self.view_paths.clone_from(&req.paths);
        let generation = self.load_generation;
        let jobs = self.jobs.clone();
        self.load = Some(loader::start(Arc::clone(&self.repo), req, move |event| {
            jobs.send(Msg::Log { generation, event });
        }));
        self.loading = true;
        self.load_started = Instant::now();
        self.status = "Reading".into();
    }

    /// File → Update / Reload.
    pub fn update_commits(&mut self) {
        self.reread_refs();
        self.start_load();
        if self.stage.active {
            self.stage_rescan();
        }
    }

    /// File → Reread references.
    pub fn reread_refs(&mut self) {
        match Refs::read(&self.repo) {
            Ok(refs) => self.refs = refs,
            Err(e) => self.error(format!("Error reading references: {e}")),
        }
        self.redisplay_header();
    }

    fn on_log(&mut self, event: LogEvent) {
        match event {
            LogEvent::Batch(commits) => {
                for c in commits {
                    self.graph.push(&c);
                    self.store.push(c);
                }
                if let Some(id) = self.pending_select
                    && let Some(row) = self.store.row_of(&id)
                {
                    self.pending_select = None;
                    self.auto_selecting = true;
                    self.select_row(row, self.history.is_empty());
                    self.auto_selecting = false;
                }
            }
            LogEvent::Done(result) => {
                self.loading = false;
                self.load = None;
                match result {
                    Ok(()) => {
                        log::info!(
                            "loaded {} commits in {:?}",
                            self.store.len(),
                            self.load_started.elapsed()
                        );
                        self.status.clear();
                    }
                    Err(e) => {
                        let msg = e.to_string();
                        if self.store.is_empty() && msg.contains("does not have any commits") {
                            self.status = "No commits selected".into();
                        } else {
                            self.error(format!("Error reading commits: {msg}"));
                            self.status.clear();
                        }
                    }
                }
                if self.selected.is_none() && !self.store.is_empty() {
                    self.pending_select = None;
                    self.auto_selecting = true;
                    self.select_row(0, self.history.is_empty());
                    self.auto_selecting = false;
                }
                if self.find.kind.uses_git() && self.find.is_active() {
                    self.find.reset_results();
                    self.find_dirty = Some(Instant::now());
                }
            }
        }
    }

    // ----------------------------------------------------------------------
    // Message pump

    /// Applies results from background jobs; called once per frame.
    pub fn process_messages(&mut self) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Log { generation, event } => {
                    if generation == self.load_generation {
                        self.on_log(event);
                    }
                }
                Msg::Diff { req, result } => self.on_diff(req, result),
                Msg::Tree { req, id, result } => {
                    if req == self.files.tree_req {
                        match result {
                            Ok(files) => {
                                self.files.tree = tree::build_tree(&files);
                                self.files.tree_id = Some(id);
                            }
                            Err(e) => self.error(format!("Error reading tree: {e}")),
                        }
                    }
                }
                Msg::File { req, path, result } => {
                    if req == self.details.req {
                        self.details.loading = false;
                        let diff = match result {
                            Ok(data) => details::file_view(&path, &data, self.prefs.tab_stop),
                            Err(e) => details::text_view(&format!("Error reading {path}: {e}"), 8),
                        };
                        self.details.doc = Document::new(Vec::new(), self.details.filter);
                        self.details.doc.set_diff(Arc::new(diff));
                        self.recompute_search();
                    }
                }
                Msg::NearTags { req, tags } => {
                    self.details.near_slot.busy = false;
                    if let Some(next) = self.details.near_slot.queued.take() {
                        self.spawn_near_tags(next);
                    }
                    if req == self.details.req {
                        self.details.near = Some(tags);
                        self.redisplay_header();
                    }
                }
                Msg::FindMatches { generation, result } => {
                    self.find_busy = false;
                    if generation == self.find.generation {
                        self.status.clear();
                        match result {
                            Ok(set) => self.find.git_matches = Some(set),
                            Err(e) => {
                                self.find.error = Some(e.to_string());
                                self.find.git_matches = Some(HashSet::new());
                            }
                        }
                        if let Some(dir) = self.pending_find.take() {
                            self.find_next(dir);
                        }
                    }
                }
                Msg::Text { req, result } => {
                    if req == self.details.req {
                        self.details.loading = false;
                        let text = result.unwrap_or_else(|e| e.to_string());
                        let diff = details::text_view(&text, self.prefs.tab_stop);
                        self.details.doc.set_diff(Arc::new(diff));
                        self.recompute_search();
                    }
                }
                Msg::GitOp {
                    what,
                    result,
                    after,
                } => match result {
                    Ok(_) => {
                        self.status = format!("{what}: done");
                        match after {
                            After::Nothing => {}
                            After::RereadRefs => self.reread_refs(),
                            After::Update => self.update_commits(),
                        }
                    }
                    Err(e) => {
                        self.status.clear();
                        self.error(format!("{what} failed:\n{e}"));
                        if after == After::Update {
                            self.update_commits();
                        }
                    }
                },
                Msg::LineOrigin { result } => match result {
                    Ok(Some((id, path, line))) => {
                        if let Some(row) = self.store.row_of(&id) {
                            self.details.pending_jump = Some((path, line));
                            self.select_row(row, true);
                        } else {
                            self.error(format!(
                                "That line comes from commit {}, which is not in this view",
                                id.short(12)
                            ));
                        }
                    }
                    Ok(None) => self.error("Couldn't determine the origin of that line".into()),
                    Err(e) => self.error(format!("Error running git blame: {e}")),
                },
                Msg::StageStatus { req, result } => self.on_stage_status(req, result),
                Msg::StageDiff { req, result } => self.on_stage_diff(req, result),
                Msg::StageOp {
                    what,
                    commit,
                    result,
                } => self.on_stage_op(&what, commit, result),
                Msg::NewestRelease { result } => {
                    // (Unless the dialog was closed meanwhile.)
                    if let Some(dialog) = &mut self.dialogs.update {
                        *dialog = UpdateDialog::Answered(result);
                    }
                }
            }
        }
        if let Some(t) = self.find_dirty
            && t.elapsed() > Duration::from_millis(350)
            && !self.find_busy
        {
            self.find_dirty = None;
            self.start_git_find();
        } else if self.find_dirty.is_some() {
            self.ctx().request_repaint_after(Duration::from_millis(100));
        }
    }

    pub fn error(&mut self, message: String) {
        log::warn!("{message}");
        self.dialogs.error = Some(message);
    }

    // ----------------------------------------------------------------------
    // Selection and history

    /// The selected commit.
    #[must_use]
    pub fn selected_commit(&self) -> Option<&Commit> {
        self.selected.and_then(|r| self.store.list.get(r))
    }

    /// Selects `row`, shows its details and scrolls it into view.
    pub fn select_row(&mut self, row: usize, add_to_history: bool) {
        let Some(commit) = self.store.list.get(row) else {
            return;
        };
        let id = commit.id;
        self.selected = Some(row);
        self.list.scroll_to = Some(row);
        if add_to_history {
            self.push_history(id);
        }
        self.sha_entry = id.to_hex();
        if self.prefs.auto_copy && !id.is_local_changes() {
            self.ctx().copy_text(id.short(self.prefs.autosel_len));
        }
        self.show_commit(id);
    }

    /// Selects the commit with id `id` if it is in the view.
    pub fn select_id(&mut self, id: Oid, add_to_history: bool) -> bool {
        match self.store.row_of(&id) {
            Some(row) => {
                self.select_row(row, add_to_history);
                true
            }
            None => false,
        }
    }

    fn push_history(&mut self, id: Oid) {
        if self.history_pos > 0 && self.history.get(self.history_pos - 1) == Some(&id) {
            return;
        }
        self.history.truncate(self.history_pos);
        self.history.push(id);
        self.history_pos = self.history.len();
    }

    pub fn can_go_back(&self) -> bool {
        self.history_pos > 1
    }

    pub fn can_go_forward(&self) -> bool {
        self.history_pos < self.history.len()
    }

    pub fn go_back(&mut self) {
        if self.can_go_back() {
            self.history_pos -= 1;
            let id = self.history[self.history_pos - 1];
            self.select_id(id, false);
        }
    }

    pub fn go_forward(&mut self) {
        if self.can_go_forward() {
            self.history_pos += 1;
            let id = self.history[self.history_pos - 1];
            self.select_id(id, false);
        }
    }

    /// Moves the selection by `delta` rows.
    pub fn select_relative(&mut self, delta: isize) {
        let Some(row) = self.selected else {
            if !self.store.is_empty() {
                self.select_row(0, true);
            }
            return;
        };
        let target = row
            .saturating_add_signed(delta)
            .min(self.store.len().saturating_sub(1));
        if target != row {
            self.select_row(target, true);
        }
    }

    /// Ctrl-<n>: go to the n-th parent of the selected commit.
    pub fn go_to_parent(&mut self, n: usize) {
        if let Some(p) = self
            .selected_commit()
            .and_then(|c| c.parents.get(n.saturating_sub(1)).copied())
            && !self.select_id(p, true)
        {
            self.status = "Parent is not in this view".into();
        }
    }

    /// The "Commit ID" entry: go to a commit by (abbreviated) id or any
    /// revision expression git understands.
    pub fn goto_commit(&mut self) {
        let text = self.sha_entry.trim().to_owned();
        if text.is_empty() {
            return;
        }
        let row = if git::oid::looks_like_hex_id(&text, 4) {
            self.store.find_prefix(&text)
        } else {
            None
        };
        let row = row.or_else(|| {
            self.repo
                .rev_parse_commit(&text)
                .ok()
                .and_then(|id| self.store.row_of(&id))
        });
        if let Some(r) = row {
            self.select_row(r, true);
        } else {
            let msg = if self.repo.rev_parse_commit(&text).is_ok() {
                format!("Revision {text} is not in the current view")
            } else if git::oid::looks_like_hex_id(&text, 4) {
                format!("SHA1 id {text} is not known")
            } else {
                format!("Revision {text} is not known")
            };
            self.error(msg);
        }
    }

    // ----------------------------------------------------------------------
    // Details pane

    fn diff_options(&self) -> DiffOptions {
        DiffOptions {
            context: self.prefs.diff_context,
            ignore_space: self.prefs.ignore_space,
            word_diff: self.details.word_diff != WordDiff::Line,
            paths: if self.prefs.limit_diffs {
                self.view_paths.clone()
            } else {
                Vec::new()
            },
            tab_width: self.prefs.tab_stop,
            untracked: self.prefs.show_untracked,
        }
    }

    /// Fetches headlines of commits referenced by the header but not loaded
    /// (gitk reads these with `getcommit`).
    fn fetch_missing_headlines(&mut self, ids: &[Oid]) {
        let missing: Vec<String> = ids
            .iter()
            .filter(|id| {
                !id.is_local_changes()
                    && self.store.get(id).is_none()
                    && !self.extra_headlines.contains_key(id)
            })
            .map(|id| id.to_hex())
            .collect();
        if missing.is_empty() {
            return;
        }
        let mut args = vec!["show".to_owned(), "-s".into(), "--format=%H %s".into()];
        args.extend(missing);
        if let Ok(out) = self.repo.run_text(args) {
            for line in out.lines() {
                if let Some((h, s)) = line.split_once(' ')
                    && let Some(id) = Oid::from_hex(h)
                {
                    self.extra_headlines.insert(id, s.to_owned());
                }
            }
        }
    }

    fn build_header(&mut self) -> Vec<HeaderLine> {
        let ids: Vec<Oid> = match &self.details.content {
            Content::Commit(id) => self.store.get(id).map_or_default(|c| {
                c.parents
                    .iter()
                    .chain(self.store.children(id))
                    .copied()
                    .collect()
            }),
            Content::Between { from, to } => vec![*from, *to],
            _ => Vec::new(),
        };
        self.fetch_missing_headlines(&ids);
        let extra = &self.extra_headlines;
        let lookup = |id: &Oid| extra.get(id).cloned();
        let cx = HeaderContext {
            store: &self.store,
            refs: &self.refs,
            date_format: &self.prefs.date_format,
            near: self.details.near.as_ref(),
            show_near: self.prefs.show_near_tags,
            max_refs: self.prefs.max_refs,
            extra_headlines: &lookup,
        };
        match &self.details.content {
            Content::Commit(id) => self
                .store
                .get(id)
                .map_or_default(|c| details::commit_header(c, &cx)),
            Content::Between { from, to } => details::between_header(*from, *to, &cx),
            _ => self.details.doc.header.clone(),
        }
    }

    /// Rebuilds the header part (e.g. after refs or near tags changed).
    pub fn redisplay_header(&mut self) {
        if matches!(
            self.details.content,
            Content::Commit(_) | Content::Between { .. }
        ) {
            let header = self.build_header();
            self.details.doc.set_header(header);
            self.recompute_search();
        }
    }

    fn new_details(&mut self, content: Content) -> u64 {
        self.details.req += 1;
        self.details.content = content;
        self.details.near = None;
        self.details.loading = true;
        self.details.scroll_to_row = Some(0);
        self.details.search_cur = None;
        self.details.view.clear_selection();
        self.files.selected = None;
        self.files.chosen = None;
        let header = self.build_header();
        self.details.doc = Document::new(header, self.details.filter);
        self.recompute_search();
        self.details.req
    }

    /// Shows a selected commit: in the details pane, or for the
    /// local-changes rows, in the staging view.
    pub fn show_commit(&mut self, id: Oid) {
        if id.is_local_changes()
            && self.prefs.stage_local_changes
            && self.repo.work_tree().is_some()
        {
            self.enter_staging(Some(id));
            return;
        }
        if self.stage.active {
            if self.stage.forced && self.auto_selecting {
                return;
            }
            self.leave_staging();
        }
        self.show_commit_details(id);
    }

    /// Shows a commit in the details pane (header + diff, or tree).
    pub fn show_commit_details(&mut self, id: Oid) {
        self.new_details(Content::Commit(id));
        match self.files.mode {
            FileListMode::Patch => self.request_diff(DiffTarget::Commit(id)),
            FileListMode::Tree => {
                self.details.loading = false;
                self.request_tree(id);
            }
        }
        if self.prefs.show_near_tags
            && !id.is_local_changes()
            && let Some(c) = self.store.get(&id)
        {
            let req = (self.details.req, id, c.parents.to_vec());
            if self.details.near_slot.busy {
                self.details.near_slot.queued = Some(req);
            } else {
                self.spawn_near_tags(req);
            }
        }
    }

    /// Shows the diff between two commits (context menu "Diff this ->
    /// selected" and friends).
    pub fn show_diff_between(&mut self, from: Oid, to: Oid) {
        self.new_details(Content::Between { from, to });
        self.files.mode = FileListMode::Patch;
        self.request_diff(DiffTarget::Between { from, to });
    }

    fn spawn_near_tags(&mut self, (req, id, parents): (u64, Oid, Vec<Oid>)) {
        self.details.near_slot.busy = true;
        let repo = Arc::clone(&self.repo);
        let remotes = !self.prefs.hide_remotes;
        self.jobs.spawn(move || Msg::NearTags {
            req,
            tags: NearTags::load(&repo, id, &parents, remotes),
        });
    }

    fn request_diff(&mut self, target: DiffTarget) {
        let job = (self.details.req, target, self.diff_options());
        if self.details.diff_slot.busy {
            self.details.diff_slot.queued = Some(job);
        } else {
            self.spawn_diff(job);
        }
    }

    fn spawn_diff(&mut self, (req, target, opts): (u64, DiffTarget, DiffOptions)) {
        self.details.diff_slot.busy = true;
        let repo = Arc::clone(&self.repo);
        self.jobs.spawn(move || Msg::Diff {
            req,
            result: diff::load(&repo, target, &opts),
        });
    }

    fn on_diff(&mut self, req: u64, result: git::Result<Diff>) {
        self.details.diff_slot.busy = false;
        if let Some(next) = self.details.diff_slot.queued.take()
            && next.0 == self.details.req
        {
            self.spawn_diff(next);
        }
        if req != self.details.req {
            return;
        }
        self.details.loading = false;
        let diff =
            result.unwrap_or_else(|e| details::text_view(&format!("Error getting diffs: {e}"), 8));
        self.details.doc.set_diff(Arc::new(diff));
        self.recompute_search();
        if let Some((path, line)) = self.details.pending_jump.take() {
            self.jump_to_line(&path, line);
        }
    }

    /// Scrolls the diff to `line` (new version numbering) of `path`.
    fn jump_to_line(&mut self, path: &str, line: u32) {
        let doc = &self.details.doc;
        let Some(file) = doc.diff.files.iter().position(|f| f.path == path) else {
            return;
        };
        let start = doc.file_rows.get(file).copied().unwrap_or(0);
        let target = (start..doc.len())
            .take_while(|&r| doc.file_at_row(r) == Some(file))
            .find(|&r| {
                doc.diff_line(r)
                    .is_some_and(|l| l.new_line >= line && l.new_line > 0)
            })
            .unwrap_or(start);
        self.details.scroll_to_row = Some(target.saturating_sub(3));
    }

    /// Re-fetches the diff with the current options (context, whitespace...).
    pub fn reload_diff(&mut self) {
        match self.details.content.clone() {
            Content::Commit(id) if self.files.mode == FileListMode::Patch => {
                self.details.req += 1;
                self.details.loading = true;
                self.request_diff(DiffTarget::Commit(id));
            }
            Content::Between { from, to } => {
                self.details.req += 1;
                self.details.loading = true;
                self.request_diff(DiffTarget::Between { from, to });
            }
            Content::Stage(Some((side, path))) => self.show_stage_file(side, path, true),
            _ => {}
        }
    }

    pub fn set_diff_filter(&mut self, filter: DiffFilter) {
        self.files.chosen = None;
        self.details.filter = filter;
        self.details.doc.set_filter(filter);
        self.recompute_search();
    }

    pub fn set_file_list_mode(&mut self, mode: FileListMode) {
        if self.files.mode == mode {
            return;
        }
        self.files.mode = mode;
        // gitk's reselectline: show the selected commit again in the new mode.
        if let Some(c) = self.selected_commit() {
            let id = c.id;
            self.show_commit(id);
        }
    }

    fn request_tree(&mut self, id: Oid) {
        self.files.tree_req += 1;
        if self.files.tree_id == Some(id) {
            return;
        }
        let req = self.files.tree_req;
        let repo = Arc::clone(&self.repo);
        self.jobs.spawn(move || Msg::Tree {
            req,
            id,
            result: tree::list_files(&repo, id),
        });
    }

    /// Tree mode: show the contents of a file.
    pub fn show_file(&mut self, path: String) {
        let Some(id) = self.files.tree_id else {
            return;
        };
        self.files.selected = Some(path.clone());
        let req = self.new_details(Content::File {
            id,
            path: path.clone(),
        });
        self.files.selected = Some(path.clone());
        let repo = Arc::clone(&self.repo);
        self.jobs.spawn(move || Msg::File {
            req,
            result: tree::read_file(&repo, id, &path),
            path,
        });
    }

    /// Patch mode: scroll the diff to file `index` (`None` = the comments).
    pub fn scroll_to_file(&mut self, index: Option<usize>) {
        let row = match index {
            None => 0,
            Some(i) => self.details.doc.file_rows.get(i).copied().unwrap_or(0),
        };
        self.details.scroll_to_row = Some(row.saturating_sub(1).min(row));
        self.files.selected =
            index.and_then(|i| self.details.doc.diff.files.get(i).map(|f| f.path.clone()));
        self.files.chosen = Some(ChosenFile {
            index,
            top_row: None,
        });
    }

    /// Shift-Up / Shift-Down: shows the previous or next file of the file
    /// list (in the staging view, of the changed files), as a click on it
    /// does. The list ends do not wrap around.
    pub fn step_file(&mut self, delta: isize) {
        if self.stage.active {
            self.select_stage_file_relative(delta);
            return;
        }
        match self.files.mode {
            FileListMode::Patch => {
                let n = self.details.doc.diff.files.len();
                if n == 0 {
                    return;
                }
                // "Comments" is the first entry, then the files.
                let current = self.highlighted_file().map_or(0, |i| i + 1);
                let target = current.saturating_add_signed(delta).min(n);
                if target != current {
                    self.scroll_to_file(target.checked_sub(1));
                    self.files.reveal = true;
                }
            }
            FileListMode::Tree => {
                let files = self.visible_tree_files();
                let Some(last) = files.len().checked_sub(1) else {
                    return;
                };
                let current = self
                    .files
                    .selected
                    .as_deref()
                    .and_then(|s| files.iter().position(|f| *f == s));
                let target = match current {
                    Some(i) => i.saturating_add_signed(delta).min(last),
                    None if delta > 0 => 0,
                    None => last,
                };
                if current != Some(target) {
                    let path = files[target].to_owned();
                    self.show_file(path);
                    self.files.reveal = true;
                }
            }
        }
    }

    /// The files of the tree list that show: not in a closed directory.
    fn visible_tree_files(&self) -> Vec<&str> {
        let mut out = Vec::new();
        let mut closed_at: Option<usize> = None;
        for e in &self.files.tree {
            if let Some(depth) = closed_at {
                if e.depth > depth {
                    continue;
                }
                closed_at = None;
            }
            if !e.is_dir {
                out.push(e.path.as_str());
            } else if !self.files.open_dirs.contains(&e.path) {
                closed_at = Some(e.depth);
            }
        }
        out
    }

    /// The entry of the patch list to highlight (`None` = "Comments"): the
    /// one last clicked, or else the file at the top of the diff, as in gitk.
    /// Like `f`/`b`, this skips the top row, which is often the blank line
    /// above a file's separator.
    #[must_use]
    pub fn highlighted_file(&self) -> Option<usize> {
        match self.files.chosen {
            Some(c) => c.index,
            None => self.details.doc.file_at_top(self.details.top_row + 1),
        }
    }

    /// Records the diff's first visible row (called by the diff view after
    /// each frame). Scrolling away from a clicked file releases it.
    pub fn diff_scrolled_to(&mut self, top_row: usize) {
        self.details.top_row = top_row;
        if let Some(c) = &mut self.files.chosen {
            match c.top_row {
                None => c.top_row = Some(top_row),
                Some(t) if t != top_row => self.files.chosen = None,
                Some(_) => {}
            }
        }
    }

    /// `f` / `b`: next or previous file in the diff.
    pub fn next_file(&mut self, dir: isize) {
        let rows = &self.details.doc.file_rows;
        let top = self.details.top_row + 1;
        let target = if dir > 0 {
            rows.iter().position(|&r| r > top)
        } else {
            rows.iter().rposition(|&r| r + 1 < top)
        };
        if let Some(i) = target {
            self.scroll_to_file(Some(i));
        } else if dir < 0 {
            self.scroll_to_file(None);
        }
    }

    /// Shows a tag's contents (clicking a tag label).
    pub fn show_tag(&mut self, name: String) {
        let req = self.new_details(Content::Text);
        self.details.doc.set_header(Vec::new());
        let repo = Arc::clone(&self.repo);
        self.jobs.spawn(move || {
            let full = format!("refs/tags/{name}");
            let result = repo.run_text(["cat-file", "-p", &full]).map(|text| {
                if text.starts_with("tree ") {
                    // A lightweight tag points straight at a commit.
                    format!("Tag: {name}\n(lightweight tag)")
                } else {
                    text
                }
            });
            Msg::Text { req, result }
        });
    }

    // ----------------------------------------------------------------------
    // Search within the details pane

    pub fn recompute_search(&mut self) {
        let d = &mut self.details;
        d.search_hits.clear();
        let query = d.search.as_str();
        let mode = if query.chars().any(char::is_uppercase) {
            MatchMode::Exact
        } else {
            MatchMode::IgnCase
        };
        let Ok(Some(matcher)) = Matcher::new(query, mode) else {
            d.search_cur = None;
            return;
        };
        for row in 0..d.doc.len() {
            for r in matcher.find_all(&d.doc.row_text(row)) {
                d.search_hits.push((row, r));
            }
        }
        if d.search_cur.is_some_and(|c| c >= d.search_hits.len()) {
            d.search_cur = None;
        }
    }

    /// Typing in the search box: highlight and jump to the first hit at or
    /// below the top of the view.
    pub fn incremental_search(&mut self) {
        self.recompute_search();
        let top = self.details.top_row;
        let d = &mut self.details;
        d.search_cur =
            d.search_hits
                .iter()
                .position(|(row, _)| *row >= top)
                .or(if d.search_hits.is_empty() {
                    None
                } else {
                    Some(0)
                });
        self.scroll_to_search_hit();
    }

    /// Ctrl-S / Ctrl-R: next or previous hit.
    pub fn search_step(&mut self, dir: isize) {
        let d = &mut self.details;
        if d.search_hits.is_empty() {
            return;
        }
        let n = d.search_hits.len();
        d.search_cur = Some(match d.search_cur {
            Some(c) if dir > 0 => (c + 1) % n,
            Some(c) => (c + n - 1) % n,
            None if dir > 0 => d
                .search_hits
                .iter()
                .position(|(r, _)| *r >= d.top_row)
                .unwrap_or(0),
            None => d
                .search_hits
                .iter()
                .rposition(|(r, _)| *r <= d.top_row + d.visible_rows)
                .unwrap_or(n - 1),
        });
        self.scroll_to_search_hit();
    }

    fn scroll_to_search_hit(&mut self) {
        let d = &mut self.details;
        if let Some((row, _)) = d.search_cur.and_then(|c| d.search_hits.get(c)) {
            let row = *row;
            if row < d.top_row || row + 2 > d.top_row + d.visible_rows {
                d.scroll_to_row = Some(row.saturating_sub(d.visible_rows / 3));
            }
        }
    }

    // ----------------------------------------------------------------------
    // Find

    /// Call after editing any find criteria.
    pub fn find_changed(&mut self) {
        self.find.criteria_changed();
        self.pending_find = None;
        if self.find.kind.uses_git() && self.find.is_active() {
            self.find_dirty = Some(Instant::now());
        } else {
            self.find_dirty = None;
        }
    }

    fn start_git_find(&mut self) {
        let Some(args) = self.find.git_args() else {
            return;
        };
        let generation = self.find.generation;
        let mut input = String::with_capacity(self.store.len() * 41);
        for c in self.store.list.iter().filter(|c| !c.is_pseudo()) {
            input.push_str(&c.id.to_hex());
            input.push('\n');
        }
        let repo = Arc::clone(&self.repo);
        self.find_busy = true;
        self.status = "Searching".into();
        self.jobs.spawn(move || Msg::FindMatches {
            generation,
            result: repo
                .run_with_input(args, input.as_bytes())
                .map(|out| crate::find::parse_git_matches(&String::from_utf8_lossy(&out))),
        });
    }

    /// Moves the selection to the next (`dir` = 1, older) or previous
    /// (`dir` = -1) commit matching the find criteria.
    pub fn find_next(&mut self, dir: isize) {
        if !self.find.is_active() {
            if let Some(e) = &self.find.error {
                self.status = format!("Error: {e}");
            }
            return;
        }
        if self.find.kind.uses_git() && self.find.git_matches.is_none() {
            self.pending_find = Some(dir);
            if !self.find_busy {
                self.find_dirty = None;
                self.start_git_find();
            }
            return;
        }
        let n = self.store.len();
        if n == 0 {
            return;
        }
        let mut row = match self.selected {
            Some(r) => r as isize + dir,
            None if dir > 0 => 0,
            None => n as isize - 1,
        };
        while row >= 0 && (row as usize) < n {
            let r = row as usize;
            if self.find.matches(r, &self.store.list[r]) == Some(true) {
                self.status.clear();
                self.select_row(r, true);
                return;
            }
            row += dir;
        }
        self.status = if dir > 0 {
            "Not found (reached end of commit list)".into()
        } else {
            "Not found (reached top of commit list)".into()
        };
    }

    /// File list context menu: "Highlight this too" / "Highlight this only".
    pub fn highlight_path(&mut self, path: &str, only: bool) {
        let mut paths = if only || self.find.kind != crate::find::FindType::TouchingPaths {
            Vec::new()
        } else {
            split_args(&self.find.query)
        };
        if !paths.iter().any(|p| p == path) {
            paths.push(path.to_owned());
        }
        self.find.kind = crate::find::FindType::TouchingPaths;
        self.find.query = join_args(&paths);
        self.find_changed();
    }

    // ----------------------------------------------------------------------
    // Views

    pub fn switch_view(&mut self, index: usize) {
        if index < self.views.len() && index != self.cur_view {
            self.cur_view = index;
            if let Some(word) = self.views[index].opts.requested_word_diff() {
                self.details.word_diff = if word {
                    WordDiff::Color
                } else {
                    WordDiff::Markup
                };
            }
            self.start_load();
        }
    }

    /// Saves a view from the editor; `index` is `None` for a new view.
    pub fn apply_view(&mut self, index: Option<usize>, view: View) -> usize {
        let i = match index {
            Some(i) if i < self.views.len() => {
                self.views[i] = view;
                i
            }
            _ => {
                self.views.push(view);
                self.views.len() - 1
            }
        };
        self.cur_view = i;
        self.start_load();
        i
    }

    pub fn delete_view(&mut self) {
        if self.cur_view > 0 {
            self.views.remove(self.cur_view);
            self.cur_view = 0;
            self.start_load();
        }
    }

    // ----------------------------------------------------------------------
    // Git operations (context menus)

    /// Runs a git command in the background, then refreshes as requested.
    pub fn run_git(&mut self, what: &str, args: Vec<String>, after: After) {
        let repo = Arc::clone(&self.repo);
        let what = what.to_owned();
        self.status = format!("{what}...");
        self.jobs.spawn(move || Msg::GitOp {
            result: repo.run_text(&args),
            what,
            after,
        });
    }

    /// Runs git commands one after the other, in the background, stopping at
    /// the first that fails; then refreshes as `after` says.
    pub fn run_git_steps(&mut self, what: &str, steps: Vec<Vec<String>>, after: After) {
        let repo = Arc::clone(&self.repo);
        let what = what.to_owned();
        self.status = format!("{what}...");
        self.jobs.spawn(move || {
            let mut result = Ok(String::new());
            for args in &steps {
                result = repo.run_text(args);
                if result.is_err() {
                    break;
                }
            }
            Msg::GitOp {
                result,
                what,
                after,
            }
        });
    }

    /// Opens `url` in the web browser of the preferences, or the system's.
    pub fn open_url(&mut self, url: &str) {
        let browser = self.prefs.web_browser.trim();
        if browser.is_empty() {
            self.ctx().open_url(egui::OpenUrl::new_tab(url));
        } else if let Err(e) = self.repo.spawn_detached(browser, [url]) {
            self.error(format!("Error starting web browser: {e}"));
        }
    }

    /// Help → Check for updates: asks GitHub in the background, and says
    /// what it answers in a dialog.
    pub fn check_for_updates(&mut self) {
        self.dialogs.update = Some(UpdateDialog::Asking);
        let repo = Arc::clone(&self.repo);
        self.jobs.spawn(move || Msg::NewestRelease {
            result: update::newest_release(&repo),
        });
    }

    /// "Copy commit reference".
    pub fn copy_reference(&mut self, id: Oid) {
        match self
            .repo
            .run_text(["show", "-s", "--pretty=reference", &id.to_hex()])
        {
            Ok(text) => self.ctx().copy_text(text),
            Err(e) => self.error(e.to_string()),
        }
    }

    /// "Compare with marked commit".
    pub fn compare_with_mark(&mut self, id: Oid) {
        let Some(mark) = self.mark else { return };
        let req = self.new_details(Content::Text);
        self.details.doc.set_header(vec![
            HeaderLine::plain(
                format!(
                    "Comparing {} (marked) with {}",
                    mark.short(12),
                    id.short(12)
                ),
                details::LineStyle::Bold,
            ),
            HeaderLine::plain(
                "< only in marked commit, > only in this commit, = equivalent patch on both sides",
                details::LineStyle::Normal,
            ),
            HeaderLine::plain("", details::LineStyle::Normal),
        ]);
        let repo = Arc::clone(&self.repo);
        self.jobs.spawn(move || Msg::Text {
            req,
            result: repo.run_text([
                "log".to_owned(),
                "--left-right".into(),
                "--cherry-mark".into(),
                "--no-merges".into(),
                "--format=%m %h %s".into(),
                format!("{mark}...{id}"),
            ]),
        });
    }

    /// "Find descendant of this and mark".
    pub fn find_common_descendant(&mut self, id: Oid) {
        let Some(mark) = self.mark else { return };
        match self.store.common_descendant(id, mark) {
            Some(d) => {
                self.select_id(d, true);
                self.mark = Some(d);
            }
            None => self.error("No common descendant found in this view".into()),
        }
    }

    /// "Show origin of this line" in the diff context menu.
    pub fn show_line_origin(&mut self, row: usize) {
        let Some(line) = self.details.doc.diff_line(row).cloned() else {
            return;
        };
        let Some(file) = line
            .file
            .and_then(|f| self.details.doc.diff.files.get(f as usize))
        else {
            return;
        };
        let Content::Commit(id) = self.details.content else {
            return;
        };
        let Some(commit) = self.store.get(&id) else {
            return;
        };
        let (rev, path, lineno) = match line.kind {
            diff::LineKind::Added | diff::LineKind::MergeAdded => {
                (id.to_hex(), file.path.clone(), line.new_line)
            }
            _ if line.old_line > 0 => {
                let Some(parent) = commit.parents.first() else {
                    return;
                };
                (
                    parent.to_hex(),
                    file.old_path.clone().unwrap_or_else(|| file.path.clone()),
                    line.old_line,
                )
            }
            _ => return,
        };
        if id.is_local_changes() && rev == id.to_hex() {
            return;
        }
        let repo = Arc::clone(&self.repo);
        self.status = "Searching for line origin...".into();
        self.jobs.spawn(move || {
            let range = format!("{lineno},+1");
            let result = repo
                .run_text(["blame", "--porcelain", "-L", &range, &rev, "--", &path])
                .map(|out| {
                    let mut words = out.lines().next()?.split_whitespace();
                    let id = Oid::from_hex(words.next()?)?;
                    let orig_line = words.next()?.parse().ok()?;
                    let orig_path = out
                        .lines()
                        .find_map(|l| l.strip_prefix("filename "))
                        .unwrap_or(&path)
                        .to_owned();
                    Some((id, orig_path, orig_line))
                });
            Msg::LineOrigin { result }
        });
    }

    /// "External diff" in the file list menu.
    pub fn external_diff(&mut self, path: &str) {
        // `None` stands for "no old version" (a root commit).
        let (from, to): (Option<Oid>, Oid) = match self.details.content {
            Content::Commit(id) => {
                let Some(c) = self.store.get(&id) else { return };
                let from = if id == Oid::WORKTREE {
                    Some(Oid::INDEX)
                } else {
                    c.parents.first().copied()
                };
                (from, id)
            }
            Content::Between { from, to } => (Some(from), to),
            _ => return,
        };
        let old_path = self
            .details
            .doc
            .diff
            .files
            .iter()
            .find(|f| f.path == path)
            .and_then(|f| f.old_path.clone())
            .unwrap_or_else(|| path.to_owned());
        let dir = self.temp_dir.get_or_insert_with(|| {
            std::env::temp_dir().join(format!("gitk-rs-{}", std::process::id()))
        });
        if let Err(e) = std::fs::create_dir_all(&*dir) {
            self.error(format!("Error creating temporary directory: {e}"));
            return;
        }
        let dir = dir.clone();
        let extract = |id: Option<Oid>, p: &str| -> Result<PathBuf, String> {
            let name = std::path::Path::new(p)
                .file_name()
                .map_or_else(|| "file".into(), |n| n.to_string_lossy().into_owned());
            if id == Some(Oid::WORKTREE) {
                let root = self.repo.work_tree().unwrap_or(self.repo.cwd());
                return Ok(root.join(p));
            }
            let label = match id {
                Some(Oid::INDEX) => "index".to_owned(),
                Some(id) => id.short(8),
                None => "empty".to_owned(),
            };
            let dest = dir.join(format!("{label}-{name}"));
            // A file missing on one side (added/deleted) is shown as empty.
            let data = id
                .and_then(|id| tree::read_file(&self.repo, id, p).ok())
                .unwrap_or_default();
            std::fs::write(&dest, data).map_err(|e| e.to_string())?;
            Ok(dest)
        };
        let (a, b) = match (extract(from, &old_path), extract(Some(to), path)) {
            (Ok(a), Ok(b)) => (a, b),
            (Err(e), _) | (_, Err(e)) => {
                self.error(format!("Error writing temporary files: {e}"));
                return;
            }
        };
        let mut words = split_args(&self.prefs.ext_diff_tool);
        if words.is_empty() {
            self.error("No external diff tool configured (Edit → Preferences)".into());
            return;
        }
        let program = words.remove(0);
        words.push(a.display().to_string());
        words.push(b.display().to_string());
        if let Err(e) = self.repo.spawn_detached(&program, &words) {
            self.error(format!("Error running {program}: {e}"));
        }
    }

    /// "Blame parent commit" in the file list menu.
    pub fn blame_parent(&mut self, path: &str) {
        let parent = match self.details.content {
            Content::Commit(id) => self.store.get(&id).and_then(|c| c.parents.first().copied()),
            Content::Between { from, .. } => Some(from),
            _ => None,
        };
        let Some(parent) = parent.filter(|p| !p.is_local_changes()) else {
            self.error("No parent commit to blame".into());
            return;
        };
        if let Err(e) = self
            .repo
            .spawn_detached("git", ["gui", "blame", &parent.to_hex(), "--", path])
        {
            self.error(format!("Error running git gui blame: {e}"));
        }
    }

    /// "Run git gui blame on this line" in the diff context menu.
    pub fn gui_blame_line(&mut self, row: usize) {
        let Some(line) = self.details.doc.diff_line(row).cloned() else {
            return;
        };
        let Some(file) = line
            .file
            .and_then(|f| self.details.doc.diff.files.get(f as usize))
            .cloned()
        else {
            return;
        };
        let Content::Commit(id) = self.details.content else {
            return;
        };
        let (rev, path, n) = if line.new_line > 0 && !id.is_local_changes() {
            (id.to_hex(), file.path, line.new_line)
        } else if let Some(p) = self.store.get(&id).and_then(|c| c.parents.first()) {
            (
                p.to_hex(),
                file.old_path.unwrap_or(file.path),
                line.old_line.max(1),
            )
        } else {
            return;
        };
        let line_arg = format!("--line={n}");
        if let Err(e) = self
            .repo
            .spawn_detached("git", ["gui", "blame", &line_arg, &rev, "--", &path])
        {
            self.error(format!("Error running git gui blame: {e}"));
        }
    }

    /// Next default file name for "Make patch".
    pub fn next_patch_name(&mut self) -> String {
        self.patch_num += 1;
        format!("patch{}.patch", self.patch_num)
    }

    /// Writes the output of a git command to a file (Make patch, Write
    /// commit to file).
    pub fn git_to_file(
        &mut self,
        what: &str,
        args: Vec<String>,
        stdin: Option<String>,
        file: String,
    ) {
        let repo = Arc::clone(&self.repo);
        let what = what.to_owned();
        self.jobs.spawn(move || {
            let out = match stdin {
                Some(input) => repo.run_with_input(&args, input.as_bytes()),
                None => repo.run(&args),
            };
            let path = repo.cwd().join(&file);
            let result = out.and_then(|data| {
                std::fs::write(&path, data)?;
                Ok(format!("wrote {}", path.display()))
            });
            Msg::GitOp {
                what,
                result,
                after: After::Nothing,
            }
        });
    }

    /// Removes temporary files created for external diffs.
    pub fn cleanup(&mut self) {
        if let Some(dir) = self.temp_dir.take() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

/// How long gitk-rs may take to exit once its window has closed.
const EXIT_GRACE: Duration = Duration::from_secs(5);

/// Makes sure that gitk-rs exits soon after its window has closed (called
/// then, with the state saved). What is left is teardown: the window, the
/// OpenGL context, the clipboard (which on X11 is handed to the clipboard
/// manager). If any of it stalls, gitk-rs exits anyway rather than linger
/// without a window.
pub fn exit_soon() {
    let spawned = std::thread::Builder::new()
        .name("exit-watchdog".into())
        .spawn(|| {
            std::thread::sleep(EXIT_GRACE);
            log::warn!("still running {EXIT_GRACE:?} after the window closed: exiting");
            std::process::exit(0);
        });
    if let Err(e) = spawned {
        log::warn!("cannot watch the exit: {e}");
    }
}
