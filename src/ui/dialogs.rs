//! Dialog windows: preferences, view editor, git operations, references...
//! They all use the design of [`super::dialog`].

use eframe::egui::{self, Color32, Context, Grid, RichText, TextEdit, Ui};

use super::dialog::{self, Dialog, Footer, Icon, Outcome, Width};
use crate::app::{After, GitkApp};
use crate::git::Oid;
use crate::git::refs::RefKind;
use crate::git::worktree::Worktree;
use crate::settings::{Colors, Prefs, Theme};
use crate::store::CommitStore;
use crate::update::Version;
use crate::view::{View, split_args};

/// Which preferences tab is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PrefsTab {
    #[default]
    General,
    Colors,
    Fonts,
}

#[derive(Debug)]
pub struct PrefsDialog {
    draft: Prefs,
    tab: PrefsTab,
}

impl PrefsDialog {
    #[must_use]
    pub fn new(prefs: &Prefs) -> Self {
        Self {
            draft: prefs.clone(),
            tab: PrefsTab::General,
        }
    }
}

/// The view editor ("New view..." / "Edit view...").
#[derive(Debug)]
pub struct ViewEditor {
    index: Option<usize>,
    draft: View,
}

impl ViewEditor {
    #[must_use]
    pub fn new_view(n: usize) -> Self {
        Self {
            index: None,
            draft: View {
                name: format!("View {n}"),
                perm: false,
                opts: crate::view::ViewOptions::default(),
            },
        }
    }

    #[must_use]
    pub fn edit(index: usize, view: &View) -> Self {
        Self {
            index: Some(index),
            draft: view.clone(),
        }
    }
}

#[derive(Debug)]
pub struct TagDialog {
    id: Oid,
    name: String,
    message: String,
}

impl TagDialog {
    #[must_use]
    pub fn new(id: Oid) -> Self {
        Self {
            id,
            name: String::new(),
            message: String::new(),
        }
    }
}

#[derive(Debug)]
pub struct BranchDialog {
    id: Oid,
    name: String,
}

impl BranchDialog {
    #[must_use]
    pub fn new(id: Oid) -> Self {
        Self {
            id,
            name: String::new(),
        }
    }
}

#[derive(Debug)]
pub struct RenameDialog {
    old: String,
    new: String,
}

impl RenameDialog {
    #[must_use]
    pub fn new(old: String) -> Self {
        Self {
            new: old.clone(),
            old,
        }
    }
}

#[derive(Debug)]
pub struct PatchDialog {
    from: String,
    to: String,
    from_headline: String,
    to_headline: String,
    file: String,
}

impl PatchDialog {
    #[must_use]
    pub fn new(store: &CommitStore, from: Oid, to: Oid, file: String) -> Self {
        let headline = |id: Oid| store.get(&id).map_or_default(|c| c.headline.clone());
        Self {
            from: from.to_hex(),
            to: to.to_hex(),
            from_headline: headline(from),
            to_headline: headline(to),
            file,
        }
    }
}

#[derive(Debug)]
pub struct WriteCommitDialog {
    id: Oid,
    command: String,
    file: String,
}

impl WriteCommitDialog {
    #[must_use]
    pub fn new(id: Oid) -> Self {
        Self {
            id,
            command: "git diff-tree --stdin -p --pretty=email".into(),
            file: format!("commit-{}", id.short(7)),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ResetMode {
    Soft,
    Mixed,
    Hard,
}

#[derive(Debug)]
pub struct ResetDialog {
    id: Oid,
    branch: Option<String>,
    headline: String,
    mode: ResetMode,
}

impl ResetDialog {
    #[must_use]
    pub fn new(store: &CommitStore, id: Oid, branch: Option<String>) -> Self {
        Self {
            id,
            branch,
            headline: store.get(&id).map_or_default(|c| c.headline.clone()),
            mode: ResetMode::Mixed,
        }
    }
}

/// File → List references.
#[derive(Debug)]
pub struct RefsDialog {
    filter: String,
}

impl Default for RefsDialog {
    fn default() -> Self {
        Self { filter: "*".into() }
    }
}

/// An action that needs confirmation.
#[derive(Debug, Clone)]
pub enum ConfirmAction {
    CherryPick(Oid),
    Revert(Oid),
    DeleteBranch {
        name: String,
        force: bool,
    },
    OverwriteBranch {
        name: String,
        id: Oid,
    },
    /// Throw away the unstaged changes of files.
    DiscardFiles(Vec<String>),
    /// Throw away part of the unstaged changes (a patch to reverse).
    DiscardPatch(String),
}

impl ConfirmAction {
    fn title(&self) -> &'static str {
        match self {
            Self::CherryPick(_) => "Cherry-pick commit",
            Self::Revert(_) => "Revert commit",
            Self::DeleteBranch { .. } => "Remove branch",
            Self::OverwriteBranch { .. } => "Branch exists",
            Self::DiscardFiles(_) | Self::DiscardPatch(_) => "Discard changes",
        }
    }

    /// The label of the button that does it.
    fn verb(&self) -> &'static str {
        match self {
            Self::CherryPick(_) => "Cherry-pick",
            Self::Revert(_) => "Revert",
            Self::DeleteBranch { .. } => "Remove",
            Self::OverwriteBranch { .. } => "Overwrite",
            Self::DiscardFiles(_) | Self::DiscardPatch(_) => "Discard",
        }
    }

    /// Whether it loses work that cannot be got back.
    fn destroys_data(&self) -> bool {
        match self {
            Self::CherryPick(_) | Self::Revert(_) => false,
            Self::DeleteBranch { force, .. } => *force,
            Self::OverwriteBranch { .. } | Self::DiscardFiles(_) | Self::DiscardPatch(_) => true,
        }
    }
}

#[derive(Debug)]
pub struct Confirm {
    message: String,
    action: ConfirmAction,
}

impl Confirm {
    #[must_use]
    pub fn new(message: String, action: ConfirmAction) -> Self {
        Self { message, action }
    }
}

/// Removing a branch that a worktree has checked out (git refuses to
/// remove it): the worktree goes too, or lets go of the branch.
#[derive(Debug)]
pub struct WorktreeBranchDialog {
    branch: String,
    /// Its commits are on no other branch (`git branch -D`).
    force: bool,
    worktree: Worktree,
    /// The worktree has changes that removing it would lose.
    changes: bool,
}

impl WorktreeBranchDialog {
    #[must_use]
    pub fn new(branch: String, force: bool, worktree: Worktree, changes: bool) -> Self {
        Self {
            branch,
            force,
            worktree,
            changes,
        }
    }

    /// Why the worktree cannot be removed, if it cannot.
    fn cannot_remove(&self) -> Option<String> {
        if self.worktree.main {
            Some("The main worktree cannot be removed.".into())
        } else {
            self.worktree.locked.as_ref().map(|reason| {
                let why = if reason.is_empty() {
                    String::new()
                } else {
                    format!(" ({reason})")
                };
                format!("The worktree is locked{why}: unlock it to remove it.")
            })
        }
    }
}

/// Help → Check for updates.
#[derive(Debug)]
pub enum UpdateDialog {
    /// Waiting for GitHub's answer.
    Asking,
    /// The newest release, or why asking failed.
    Answered(Result<Option<Version>, String>),
}

/// All open dialogs.
#[derive(Debug, Default)]
pub struct Dialogs {
    pub prefs: Option<PrefsDialog>,
    pub view_editor: Option<ViewEditor>,
    pub about: bool,
    pub keys: bool,
    pub tag: Option<TagDialog>,
    pub branch: Option<BranchDialog>,
    pub rename_branch: Option<RenameDialog>,
    pub patch: Option<PatchDialog>,
    pub write_commit: Option<WriteCommitDialog>,
    pub reset: Option<ResetDialog>,
    pub refs: Option<RefsDialog>,
    pub confirm: Option<Confirm>,
    pub worktree_branch: Option<WorktreeBranchDialog>,
    pub update: Option<UpdateDialog>,
    pub error: Option<String>,
}

impl Dialogs {
    /// Whether a modal dialog (which gets all keyboard input) is open. The
    /// tool windows (view editor, key bindings, references) are not modal.
    #[must_use]
    pub fn is_modal_open(&self) -> bool {
        self.prefs.is_some()
            || self.about
            || self.tag.is_some()
            || self.branch.is_some()
            || self.rename_branch.is_some()
            || self.patch.is_some()
            || self.write_commit.is_some()
            || self.reset.is_some()
            || self.confirm.is_some()
            || self.worktree_branch.is_some()
            || self.update.is_some()
            || self.error.is_some()
    }
}

pub fn show(app: &mut GitkApp, ctx: &Context) {
    // Tool windows first, so that modal dialogs open over them.
    view_editor(app, ctx);
    keys_dialog(app, ctx);
    refs_dialog(app, ctx);
    prefs_dialog(app, ctx);
    about_dialog(app, ctx);
    tag_dialog(app, ctx);
    branch_dialog(app, ctx);
    rename_dialog(app, ctx);
    patch_dialog(app, ctx);
    write_commit_dialog(app, ctx);
    reset_dialog(app, ctx);
    confirm_dialog(app, ctx);
    worktree_branch_dialog(app, ctx);
    update_dialog(app, ctx);
    error_dialog(app, ctx);
}

/// The answer of a dialog whose only action is its main one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Ok;

/// A field that takes the rest of the form's width.
fn field(text: &mut String) -> TextEdit<'_> {
    TextEdit::singleline(text).desired_width(f32::INFINITY)
}

/// A field for a commit id.
fn mono(text: &mut String) -> TextEdit<'_> {
    field(text).font(egui::TextStyle::Monospace)
}

// --------------------------------------------------------------------------
// Preferences

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PrefsAction {
    Save,
    ResetColors,
}

fn prefs_dialog(app: &mut GitkApp, ctx: &Context) {
    let Some(d) = &mut app.dialogs.prefs else {
        return;
    };
    // Leave room for the header and the footer on small screens.
    let max_height = (ctx.content_rect().height() - 200.0).max(160.0);
    let outcome = Dialog::modal("prefs", "Preferences")
        .width(Width::Wide)
        .show(ctx, |ui, f| {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut d.tab, PrefsTab::General, "General");
                ui.selectable_value(&mut d.tab, PrefsTab::Colors, "Colors");
                ui.selectable_value(&mut d.tab, PrefsTab::Fonts, "Fonts");
            });
            ui.separator();
            dialog::scroll(ui, Some(max_height), |ui| {
                let p = &mut d.draft;
                match d.tab {
                    PrefsTab::General => prefs_general(ui, p),
                    PrefsTab::Colors => prefs_colors(ui, p),
                    PrefsTab::Fonts => prefs_fonts(ui, p),
                }
            });
            if d.tab == PrefsTab::Colors {
                f.leading("Reset colors", PrefsAction::ResetColors)
                    .hint("The theme's default colours");
            }
            f.cancel("Cancel");
            f.primary("OK", PrefsAction::Save);
        });
    match outcome {
        Some(Outcome::Action(PrefsAction::ResetColors)) => {
            if let Some(d) = &mut app.dialogs.prefs {
                d.draft.colors = Colors::for_theme(d.draft.theme);
            }
        }
        Some(Outcome::Action(PrefsAction::Save)) => {
            let mut new = app.dialogs.prefs.take().map_or_default(|d| d.draft);
            new.sanitize();
            let old = std::mem::replace(&mut app.prefs, new);
            let p = &app.prefs;
            let reload = old.show_local_changes != p.show_local_changes
                || (p.show_local_changes && old.show_untracked != p.show_untracked);
            let rediff = old.tab_stop != p.tab_stop
                || old.limit_diffs != p.limit_diffs
                || old.show_untracked != p.show_untracked;
            let reshow = old.stage_local_changes != p.stage_local_changes;
            let reheader = old.date_format != p.date_format
                || old.show_near_tags != p.show_near_tags
                || old.max_refs != p.max_refs;
            if reload {
                app.update_commits();
            } else if rediff {
                app.reload_diff();
            }
            if reheader {
                app.redisplay_header();
            }
            if reshow && !reload {
                app.reshow_local_changes();
            }
            if old.side_by_side != app.prefs.side_by_side {
                // Keep the same lines in view.
                app.details.scroll_to_row = Some(app.details.top_row);
                app.details.view.clear_selection();
            }
        }
        Some(Outcome::Cancel) => app.dialogs.prefs = None,
        None => {}
    }
}

fn prefs_general(ui: &mut Ui, p: &mut Prefs) {
    dialog::section(ui, "Commit list");
    dialog::form(ui, "prefs-list", |ui| {
        dialog::label(ui, "Maximum graph width");
        ui.horizontal(|ui| {
            ui.add(egui::DragValue::new(&mut p.max_graph_width).range(1..=200));
            ui.label("lines, and at most");
            ui.add(
                egui::DragValue::new(&mut p.max_graph_pct)
                    .range(10..=90)
                    .suffix(" %"),
            );
            ui.label("of the column");
        });
        ui.end_row();
        dialog::label(ui, "Local changes");
        ui.vertical(|ui| {
            ui.checkbox(&mut p.show_local_changes, "Show local changes");
            ui.horizontal(|ui| {
                ui.add_space(22.0);
                ui.add_enabled(
                    p.show_local_changes,
                    egui::Checkbox::new(&mut p.show_untracked, "Including untracked files"),
                );
            });
            ui.checkbox(
                &mut p.stage_local_changes,
                "Stage and commit from the local changes rows",
            )
            .on_hover_text(
                "Selecting a local changes row opens the staging view; \
                 otherwise it shows the changes as gitk does",
            );
        });
        ui.end_row();
        dialog::label(ui, "References");
        ui.checkbox(&mut p.hide_remotes, "Hide remote refs");
        ui.end_row();
        dialog::label(ui, "Commit ID");
        ui.horizontal(|ui| {
            ui.checkbox(&mut p.auto_copy, "Copy to the clipboard, the first");
            ui.add_enabled(
                p.auto_copy,
                egui::DragValue::new(&mut p.autosel_len).range(1..=64),
            );
            ui.label("characters");
        });
        ui.end_row();
    });

    dialog::section(ui, "Diffs");
    dialog::form(ui, "prefs-diff", |ui| {
        dialog::label(ui, "Layout");
        ui.checkbox(
            &mut p.side_by_side,
            "Side by side: the old and new versions next to each other",
        );
        ui.end_row();
        dialog::label(ui, "Tab spacing");
        ui.add(egui::DragValue::new(&mut p.tab_stop).range(1..=32));
        ui.end_row();
        dialog::label(ui, "Nearby tags");
        ui.horizontal(|ui| {
            ui.checkbox(&mut p.show_near_tags, "Display nearby tags/heads, at most");
            ui.add_enabled(
                p.show_near_tags,
                egui::DragValue::new(&mut p.max_refs).range(1..=1000),
            );
        });
        ui.end_row();
        dialog::label(ui, "Paths");
        ui.checkbox(&mut p.limit_diffs, "Limit diffs to listed paths");
        ui.end_row();
        dialog::label(ui, "External diff tool");
        ui.add(field(&mut p.ext_diff_tool));
        ui.end_row();
        dialog::label(ui, "Web browser");
        ui.add(field(&mut p.web_browser).hint_text("system default"));
        ui.end_row();
        dialog::label(ui, "Date format");
        ui.add(field(&mut p.date_format).hint_text("strftime format"));
        ui.end_row();
    });

    dialog::section(ui, "Appearance");
    dialog::form(ui, "prefs-look", |ui| {
        dialog::label(ui, "Theme");
        ui.horizontal(|ui| {
            let mut theme = p.theme;
            ui.radio_value(&mut theme, Theme::Light, "Light");
            ui.radio_value(&mut theme, Theme::Dark, "Dark");
            p.set_theme(theme);
        });
        ui.end_row();
        if super::title_bar::available() {
            dialog::label(ui, "Title bar");
            ui.checkbox(
                &mut p.own_title_bar,
                "Draw the title bar (from the next start)",
            )
            .on_hover_text(
                "In the theme's colours: WSLg draws window frames in light colours only",
            );
            ui.end_row();
        }
    });
}

fn prefs_colors(ui: &mut Ui, p: &mut Prefs) {
    dialog::note(ui, "Click a colour to change it.");
    ui.add_space(4.0);
    let c = &mut p.colors;
    let rows: [(&str, &mut Color32); 17] = [
        ("Interface", &mut c.ui),
        ("Background", &mut c.bg),
        ("Foreground", &mut c.fg),
        ("Diff: old lines", &mut c.diff_old),
        ("Diff: old lines bg", &mut c.diff_old_bg),
        ("Diff: new lines", &mut c.diff_new),
        ("Diff: new lines bg", &mut c.diff_new_bg),
        ("Diff: hunk header", &mut c.hunk),
        ("Marked line bg", &mut c.mark_bg),
        ("Select bg", &mut c.select_bg),
        ("Found text bg", &mut c.found_bg),
        ("Current search hit bg", &mut c.current_hit_bg),
        ("File separator bg", &mut c.file_sep_bg),
        ("Branch label bg", &mut c.head_bg),
        ("Remote branch bg", &mut c.remote_bg),
        ("Tag label bg", &mut c.tag_bg),
        ("Links", &mut c.link),
    ];
    // Two columns of colours.
    Grid::new("prefs_colors")
        .num_columns(4)
        .spacing([10.0, 8.0])
        .show(ui, |ui| {
            let mut rows = rows.into_iter();
            while let Some((label, color)) = rows.next() {
                ui.color_edit_button_srgba(color);
                dialog::label(ui, label);
                if let Some((label, color)) = rows.next() {
                    ui.color_edit_button_srgba(color);
                    dialog::label(ui, label);
                }
                ui.end_row();
            }
        });
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        dialog::label(ui, "Graph lines");
        for lane in &mut c.lanes {
            ui.color_edit_button_srgba(lane);
        }
    });
}

fn prefs_fonts(ui: &mut Ui, p: &mut Prefs) {
    dialog::note(ui, "Ctrl-+ and Ctrl-- change all of them.");
    ui.add_space(4.0);
    dialog::form(ui, "prefs-fonts", |ui| {
        for (label, size) in [
            ("Commit list", &mut p.main_font_size),
            ("Diff display", &mut p.text_font_size),
            ("User interface", &mut p.ui_font_size),
        ] {
            dialog::label(ui, label);
            ui.add(
                egui::DragValue::new(size)
                    .range(6.0..=40.0)
                    .speed(0.2)
                    .suffix(" pt"),
            );
            ui.end_row();
        }
    });
}

// --------------------------------------------------------------------------
// View editor

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ViewAction {
    Ok,
    Apply,
}

fn view_editor(app: &mut GitkApp, ctx: &Context) {
    let Some(ed) = &mut app.dialogs.view_editor else {
        return;
    };
    let title = format!("View: {}", ed.draft.name);
    let height = (ctx.content_rect().height() - 80.0).clamp(300.0, 640.0);
    let mut outcome = Dialog::tool("view-editor", &title)
        .width(Width::Wide)
        .resizable(height)
        .show(ctx, |ui, f| {
            dialog::scroll(ui, None, |ui| view_form(ui, &mut ed.draft));
            f.secondary("Apply", ViewAction::Apply)
                .hint("Show the view, and keep editing it (F5)");
            f.cancel("Cancel");
            f.primary("OK", ViewAction::Ok);
        });
    // (The main window's F5 is Update; here, it applies the view.)
    if outcome.is_none() && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F5)) {
        outcome = Some(Outcome::Action(ViewAction::Apply));
    }
    match outcome {
        Some(Outcome::Action(action)) => {
            let Some(ed) = app.dialogs.view_editor.as_mut() else {
                return;
            };
            if ed.draft.name.trim().is_empty() {
                ed.draft.name = format!("View {}", app.views.len());
            }
            let (index, draft) = (ed.index, ed.draft.clone());
            let i = app.apply_view(index, draft);
            if action == ViewAction::Ok {
                app.dialogs.view_editor = None;
            } else if let Some(ed) = app.dialogs.view_editor.as_mut() {
                ed.index = Some(i);
            }
        }
        Some(Outcome::Cancel) => app.dialogs.view_editor = None,
        None => {}
    }
}

fn view_form(ui: &mut Ui, v: &mut View) {
    let o = &mut v.opts;
    dialog::form(ui, "view-name", |ui| {
        dialog::label(ui, "View name");
        ui.add(field(&mut v.name));
        ui.end_row();
    });
    ui.add_space(6.0);
    dialog::indented(ui, |ui| {
        ui.checkbox(&mut v.perm, "Remember this view");
    });

    dialog::section(ui, "References");
    dialog::form(ui, "view-refs", |ui| {
        dialog::label(ui, "Branches & tags");
        ui.add(field(&mut o.refs).hint_text("space separated"));
        ui.end_row();
    });
    ui.add_space(6.0);
    dialog::indented(ui, |ui| {
        ui.horizontal(|ui| {
            ui.checkbox(&mut o.all_refs, "All refs");
            ui.checkbox(&mut o.branches, "All (local) branches");
            ui.checkbox(&mut o.tags, "All tags");
        });
        ui.checkbox(&mut o.remotes, "All remote-tracking branches");
    });

    dialog::section(ui, "Commit info (regular expressions)");
    dialog::form(ui, "view-info", |ui| {
        for (label, text) in [
            ("Author", &mut o.author),
            ("Committer", &mut o.committer),
            ("Commit message", &mut o.message),
        ] {
            dialog::label(ui, label);
            ui.add(field(text));
            ui.end_row();
        }
    });
    ui.add_space(6.0);
    dialog::indented(ui, |ui| {
        ui.horizontal(|ui| {
            ui.checkbox(&mut o.all_match, "Matches all criteria");
            ui.checkbox(&mut o.invert_grep, "Matches no criteria");
        });
    });

    dialog::section(ui, "Changes to files");
    dialog::form(ui, "view-pickaxe", |ui| {
        dialog::label(ui, "Search string");
        ui.add(field(&mut o.pickaxe));
        ui.end_row();
    });
    ui.add_space(6.0);
    dialog::indented(ui, |ui| {
        ui.horizontal(|ui| {
            ui.radio_value(&mut o.pickaxe_regex, false, "Fixed string");
            ui.radio_value(&mut o.pickaxe_regex, true, "Regular expression");
        });
    });

    dialog::section(ui, "Commit dates");
    dialog::form(ui, "view-dates", |ui| {
        dialog::label(ui, "Since");
        ui.add(field(&mut o.since).hint_text("2 weeks ago"));
        ui.end_row();
        dialog::label(ui, "Until");
        ui.add(field(&mut o.until).hint_text("2009-03-17 15:27:38"));
        ui.end_row();
    });

    dialog::section(ui, "Limit and skip revisions");
    dialog::form(ui, "view-limit", |ui| {
        dialog::label(ui, "Number to show");
        ui.add(TextEdit::singleline(&mut o.limit).desired_width(80.0));
        ui.end_row();
        dialog::label(ui, "Number to skip");
        ui.add(TextEdit::singleline(&mut o.skip).desired_width(80.0));
        ui.end_row();
    });

    dialog::section(ui, "Miscellaneous options");
    dialog::indented(ui, |ui| {
        ui.horizontal(|ui| {
            ui.checkbox(&mut o.date_order, "Strictly sort by date");
            ui.checkbox(&mut o.left_right, "Mark branch sides");
        });
        ui.horizontal(|ui| {
            ui.checkbox(&mut o.first_parent, "Limit to first parent");
            ui.checkbox(&mut o.simple_history, "Simple history");
        });
    });
    ui.add_space(6.0);
    dialog::form(ui, "view-misc", |ui| {
        dialog::label(ui, "Arguments to git log");
        ui.add(field(&mut o.extra_args));
        ui.end_row();
        dialog::label(ui, "Command for more commits");
        ui.add(field(&mut o.args_cmd));
        ui.end_row();
    });

    dialog::section(ui, "Files and directories to include, one per line");
    let paths = ui.add(
        TextEdit::multiline(&mut o.paths)
            .desired_rows(4)
            .desired_width(f32::INFINITY)
            .font(egui::TextStyle::Monospace),
    );
    dialog::enter_inserts_newline(ui, &paths);
}

// --------------------------------------------------------------------------
// Help

/// People who contributed to gitk-rs, listed in the About dialog.
const CONTRIBUTORS: &[&str] = &["Claudinho 55"];

fn about_dialog(app: &mut GitkApp, ctx: &Context) {
    if !app.dialogs.about {
        return;
    }
    let outcome = Dialog::modal("about", "About gitk-rs")
        .width(Width::Narrow)
        .show(ctx, |ui, f| {
            ui.vertical_centered(|ui| {
                ui.add_space(4.0);
                ui.heading(format!("gitk-rs {}", env!("CARGO_PKG_VERSION")));
                ui.label("A commit viewer for git");
                dialog::note(ui, "A Rust rewrite of gitk, using egui");
                ui.add_space(10.0);
                ui.label(RichText::new("Copyright © 2026 Felipe Camargo").small());
                ui.label(
                    RichText::new("Original gitk: Copyright © 2005-2016 Paul Mackerras").small(),
                );
                dialog::note(
                    ui,
                    "Use and redistribute under the terms of the GNU General Public License",
                );
                ui.add_space(10.0);
                ui.label(RichText::new("Contributors").strong());
                for name in CONTRIBUTORS {
                    ui.label(*name);
                }
            });
            f.primary("Close", Ok);
        });
    if outcome.is_some() {
        app.dialogs.about = false;
    }
}

fn keys_dialog(app: &mut GitkApp, ctx: &Context) {
    if !app.dialogs.keys {
        return;
    }
    let height = (ctx.content_rect().height() - 80.0).clamp(300.0, 620.0);
    let outcome = Dialog::tool("keys", "Key bindings")
        .width(Width::Normal)
        .resizable(height)
        .show(ctx, |ui, f: &mut Footer<Ok>| {
            dialog::scroll(ui, None, |ui| {
                Grid::new("keys")
                    .num_columns(2)
                    .striped(true)
                    .spacing([16.0, 4.0])
                    .show(ui, |ui| {
                        for line in super::keys::help_text().lines() {
                            if let Some((key, desc)) = line.split_once('\t') {
                                ui.monospace(key);
                                ui.label(desc.trim_start_matches('\t'));
                                ui.end_row();
                            } else if !line.is_empty() {
                                ui.end_row();
                                ui.label(RichText::new(line.trim_end_matches(':')).strong());
                                ui.end_row();
                            }
                        }
                    });
            });
            f.cancel("Close");
        });
    if outcome.is_some() {
        app.dialogs.keys = false;
    }
}

// --------------------------------------------------------------------------
// Git operations

fn tag_dialog(app: &mut GitkApp, ctx: &Context) {
    let refs = &app.refs;
    let Some(d) = &mut app.dialogs.tag else {
        return;
    };
    let outcome = Dialog::modal("tag", "Create tag").show(ctx, |ui, f| {
        let exists = |name: &str| {
            refs.all
                .iter()
                .any(|(r, _)| r.kind == RefKind::Tag && r.name == name)
        };
        let taken = exists(d.name.trim());
        dialog::form(ui, "tag", |ui| {
            dialog::label(ui, "Commit");
            dialog::value(ui, &d.id.to_hex());
            ui.end_row();
            dialog::label(ui, "Tag name");
            ui.vertical(|ui| {
                ui.add(field(&mut d.name)).request_focus_once(ui);
                if taken {
                    dialog::problem(ui, "A tag of that name exists");
                }
            });
            ui.end_row();
            dialog::label(ui, "Message");
            ui.vertical(|ui| {
                ui.add(field(&mut d.message));
                dialog::note(ui, "Optional: with a message, the tag is an annotated tag");
            });
            ui.end_row();
        });
        let name = d.name.trim();
        f.cancel("Cancel");
        f.primary("Create", Ok)
            .enabled(!name.is_empty() && !exists(name))
            .disabled_hint("Give the tag a new name");
    });
    match outcome {
        Some(Outcome::Action(Ok)) => {
            let Some(d) = app.dialogs.tag.take() else {
                return;
            };
            let name = d.name.trim().to_owned();
            let mut args = vec!["tag".to_owned()];
            if !d.message.trim().is_empty() {
                args.extend(["-a".into(), "-m".into(), d.message.clone()]);
            }
            args.extend([name.clone(), d.id.to_hex()]);
            app.run_git(&format!("Creating tag {name}"), args, After::RereadRefs);
        }
        Some(Outcome::Cancel) => app.dialogs.tag = None,
        None => {}
    }
}

fn branch_dialog(app: &mut GitkApp, ctx: &Context) {
    let refs = &app.refs;
    let Some(d) = &mut app.dialogs.branch else {
        return;
    };
    let outcome = Dialog::modal("branch", "Create new branch").show(ctx, |ui, f| {
        let exists = refs.is_local_branch(d.name.trim());
        dialog::form(ui, "branch", |ui| {
            dialog::label(ui, "Commit");
            dialog::value(ui, &d.id.to_hex());
            ui.end_row();
            dialog::label(ui, "Name");
            ui.vertical(|ui| {
                ui.add(field(&mut d.name)).request_focus_once(ui);
                if exists {
                    dialog::problem(ui, "A branch of that name exists: it would be moved here");
                }
            });
            ui.end_row();
        });
        f.cancel("Cancel");
        f.primary("Create", Ok)
            .enabled(!d.name.trim().is_empty())
            .disabled_hint("Give the branch a name");
    });
    match outcome {
        Some(Outcome::Action(Ok)) => {
            let Some(d) = app.dialogs.branch.take() else {
                return;
            };
            let name = d.name.trim().to_owned();
            if app.refs.is_local_branch(&name) {
                app.dialogs.confirm = Some(Confirm::new(
                    format!("Branch '{name}' already exists. Move it to this commit?"),
                    ConfirmAction::OverwriteBranch { name, id: d.id },
                ));
            } else {
                app.run_git(
                    &format!("Creating branch {name}"),
                    vec!["branch".into(), name.clone(), d.id.to_hex()],
                    After::RereadRefs,
                );
            }
        }
        Some(Outcome::Cancel) => app.dialogs.branch = None,
        None => {}
    }
}

fn rename_dialog(app: &mut GitkApp, ctx: &Context) {
    let Some(d) = &mut app.dialogs.rename_branch else {
        return;
    };
    let outcome = Dialog::modal("rename", "Rename branch").show(ctx, |ui, f| {
        dialog::form(ui, "rename", |ui| {
            dialog::label(ui, "Branch");
            dialog::value(ui, &d.old);
            ui.end_row();
            dialog::label(ui, "New name");
            ui.add(field(&mut d.new)).request_focus_once(ui);
            ui.end_row();
        });
        let new = d.new.trim();
        f.cancel("Cancel");
        f.primary("Rename", Ok)
            .enabled(!new.is_empty() && new != d.old)
            .disabled_hint("Type the new name");
    });
    match outcome {
        Some(Outcome::Action(Ok)) => {
            let Some(d) = app.dialogs.rename_branch.take() else {
                return;
            };
            let new = d.new.trim().to_owned();
            app.run_git(
                &format!("Renaming {} to {new}", d.old),
                vec!["branch".into(), "-m".into(), d.old, new],
                After::Update,
            );
        }
        Some(Outcome::Cancel) => app.dialogs.rename_branch = None,
        None => {}
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PatchAction {
    Generate,
    Reverse,
}

fn patch_dialog(app: &mut GitkApp, ctx: &Context) {
    let Some(d) = &mut app.dialogs.patch else {
        return;
    };
    let outcome = Dialog::modal("patch", "Generate patch")
        .width(Width::Wide)
        .show(ctx, |ui, f| {
            dialog::form(ui, "patch", |ui| {
                dialog::label(ui, "From");
                ui.vertical(|ui| {
                    ui.add(mono(&mut d.from));
                    dialog::note(ui, &d.from_headline);
                });
                ui.end_row();
                dialog::label(ui, "To");
                ui.vertical(|ui| {
                    ui.add(mono(&mut d.to));
                    dialog::note(ui, &d.to_headline);
                });
                ui.end_row();
                dialog::label(ui, "Output file");
                ui.add(field(&mut d.file));
                ui.end_row();
            });
            f.leading("Reverse", PatchAction::Reverse)
                .hint("Swap From and To");
            f.cancel("Cancel");
            f.primary("Generate", PatchAction::Generate)
                .enabled(!d.file.trim().is_empty());
        });
    match outcome {
        Some(Outcome::Action(PatchAction::Reverse)) => {
            if let Some(d) = &mut app.dialogs.patch {
                std::mem::swap(&mut d.from, &mut d.to);
                std::mem::swap(&mut d.from_headline, &mut d.to_headline);
            }
        }
        Some(Outcome::Action(PatchAction::Generate)) => {
            let Some(d) = app.dialogs.patch.take() else {
                return;
            };
            app.git_to_file(
                "Generating patch",
                vec![
                    "diff-tree".into(),
                    "-p".into(),
                    d.from.trim().into(),
                    d.to.trim().into(),
                ],
                None,
                d.file,
            );
        }
        Some(Outcome::Cancel) => app.dialogs.patch = None,
        None => {}
    }
}

fn write_commit_dialog(app: &mut GitkApp, ctx: &Context) {
    let Some(d) = &mut app.dialogs.write_commit else {
        return;
    };
    let outcome = Dialog::modal("write-commit", "Write commit to file")
        .width(Width::Wide)
        .show(ctx, |ui, f| {
            let git = split_args(&d.command).first().map(String::as_str) == Some("git");
            dialog::form(ui, "write_commit", |ui| {
                dialog::label(ui, "Commit");
                dialog::value(ui, &d.id.to_hex());
                ui.end_row();
                dialog::label(ui, "Command");
                ui.vertical(|ui| {
                    ui.add(field(&mut d.command).font(egui::TextStyle::Monospace));
                    if !git {
                        dialog::problem(ui, "The command must start with \"git\"");
                    }
                });
                ui.end_row();
                dialog::label(ui, "Output file");
                ui.add(field(&mut d.file));
                ui.end_row();
            });
            f.cancel("Cancel");
            f.primary("Write", Ok)
                .enabled(git && !d.file.trim().is_empty());
        });
    match outcome {
        Some(Outcome::Action(Ok)) => {
            let Some(d) = app.dialogs.write_commit.take() else {
                return;
            };
            let mut words = split_args(&d.command);
            if words.first().map(String::as_str) != Some("git") {
                app.dialogs.write_commit = Some(d);
                return;
            }
            words.remove(0);
            app.git_to_file("Writing commit", words, Some(format!("{}\n", d.id)), d.file);
        }
        Some(Outcome::Cancel) => app.dialogs.write_commit = None,
        None => {}
    }
}

fn reset_dialog(app: &mut GitkApp, ctx: &Context) {
    let Some(d) = &mut app.dialogs.reset else {
        return;
    };
    let outcome = Dialog::modal("reset", "Reset branch")
        .icon(Icon::Warning)
        .show(ctx, |ui, f| {
            let branch = d.branch.as_deref().unwrap_or("HEAD");
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.label("Reset ");
                ui.label(RichText::new(branch).strong());
                ui.label(" to ");
                ui.label(RichText::new(d.id.short(12)).monospace());
                ui.label("?");
            });
            if !d.headline.is_empty() {
                dialog::note(ui, &d.headline);
            }
            ui.add_space(8.0);
            for (mode, name, what) in [
                (
                    ResetMode::Soft,
                    "Soft",
                    "Leave the working tree and the index untouched",
                ),
                (
                    ResetMode::Mixed,
                    "Mixed",
                    "Leave the working tree untouched, reset the index",
                ),
                (
                    ResetMode::Hard,
                    "Hard",
                    "Reset the working tree and the index: discards ALL local changes",
                ),
            ] {
                ui.radio_value(&mut d.mode, mode, RichText::new(name).strong());
                ui.horizontal(|ui| {
                    ui.add_space(24.0);
                    dialog::note(ui, what);
                });
                ui.add_space(2.0);
            }
            f.cancel("Cancel");
            if d.mode == ResetMode::Hard {
                f.destructive("Reset", Ok);
            } else {
                f.primary("Reset", Ok);
            }
        });
    match outcome {
        Some(Outcome::Action(Ok)) => {
            let Some(d) = app.dialogs.reset.take() else {
                return;
            };
            let flag = match d.mode {
                ResetMode::Soft => "--soft",
                ResetMode::Mixed => "--mixed",
                ResetMode::Hard => "--hard",
            };
            app.run_git(
                "Resetting",
                vec!["reset".into(), "-q".into(), flag.into(), d.id.to_hex()],
                After::Update,
            );
        }
        Some(Outcome::Cancel) => app.dialogs.reset = None,
        None => {}
    }
}

/// Glob matching with `*` and `?`, as used by gitk's reference filter.
fn glob_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0, 0);
    let (mut star, mut mark) = (None, 0);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = ti;
            pi += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    p[pi..].iter().all(|&c| c == '*')
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RefsAction {
    Refresh,
}

fn refs_dialog(app: &mut GitkApp, ctx: &Context) {
    let Some(d) = &mut app.dialogs.refs else {
        return;
    };
    let title = format!("Tags and heads: {}", app.repo.display_name());
    let mut chosen = None;
    let colors = &app.prefs.colors;
    let outcome = Dialog::tool("refs", &title)
        .width(Width::Normal)
        .resizable(460.0)
        .show(ctx, |ui, f| {
            ui.horizontal(|ui| {
                dialog::label(ui, "Filter");
                ui.add(field(&mut d.filter).hint_text("* and ? match any text"));
            });
            ui.add_space(6.0);
            let mut entries: Vec<(&str, RefKind, Oid)> = app
                .refs
                .all
                .iter()
                .filter(|(r, _)| matches!(r.kind, RefKind::Head | RefKind::Tag))
                .filter(|(r, _)| glob_match(&d.filter, &r.name))
                .map(|(r, id)| (r.name.as_str(), r.kind, *id))
                .collect();
            entries.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(b.0)));
            let border = ui.visuals().widgets.noninteractive.bg_stroke;
            super::pane_frame(&app.prefs)
                .stroke(border)
                .corner_radius(4)
                .inner_margin(4)
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            for (name, kind, id) in entries {
                                let bg = match kind {
                                    RefKind::Head => colors.head_bg,
                                    _ => colors.tag_bg,
                                };
                                let label = RichText::new(format!(" {name} "))
                                    .background_color(bg)
                                    .color(colors.ref_fg);
                                if ui
                                    .selectable_label(false, label)
                                    .on_hover_text("Select this commit")
                                    .clicked()
                                {
                                    chosen = Some((name.to_owned(), id));
                                }
                            }
                        });
                });
            f.leading("Refresh", RefsAction::Refresh)
                .hint("Read the references again");
            f.cancel("Close");
        });
    match outcome {
        Some(Outcome::Action(RefsAction::Refresh)) => app.reread_refs(),
        Some(Outcome::Cancel) => app.dialogs.refs = None,
        None => {}
    }
    if let Some((name, id)) = chosen
        && !app.select_id(id, true)
    {
        app.error(format!("Reference {name} is not in the current view"));
    }
}

// --------------------------------------------------------------------------
// Messages

fn confirm_dialog(app: &mut GitkApp, ctx: &Context) {
    let Some(c) = &app.dialogs.confirm else {
        return;
    };
    let action = &c.action;
    let icon = if action.destroys_data() {
        Icon::Warning
    } else {
        Icon::Question
    };
    let outcome = Dialog::modal("confirm", action.title())
        .icon(icon)
        .width(Width::Narrow)
        .show(ctx, |ui, f| {
            ui.label(&c.message);
            f.cancel("Cancel");
            if action.destroys_data() {
                f.destructive(action.verb(), Ok);
            } else {
                f.primary(action.verb(), Ok);
            }
        });
    let Some(outcome) = outcome else { return };
    let Some(c) = app.dialogs.confirm.take() else {
        return;
    };
    if outcome == Outcome::Cancel {
        return;
    }
    match c.action {
        ConfirmAction::CherryPick(id) => app.run_git(
            &format!("Cherry-picking {}", id.short(12)),
            vec!["cherry-pick".into(), id.to_hex()],
            After::Update,
        ),
        ConfirmAction::Revert(id) => app.run_git(
            &format!("Reverting {}", id.short(12)),
            vec!["revert".into(), "--no-edit".into(), id.to_hex()],
            After::Update,
        ),
        ConfirmAction::DeleteBranch { name, force } => app.run_git(
            &format!("Removing branch {name}"),
            vec![
                "branch".into(),
                if force { "-D" } else { "-d" }.into(),
                name.clone(),
            ],
            After::Update,
        ),
        ConfirmAction::OverwriteBranch { name, id } => app.run_git(
            &format!("Creating branch {name}"),
            vec!["branch".into(), "-f".into(), name.clone(), id.to_hex()],
            After::RereadRefs,
        ),
        ConfirmAction::DiscardFiles(paths) => app.discard_files_now(&paths),
        ConfirmAction::DiscardPatch(patch) => app.discard_patch(patch),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WorktreeAction {
    /// Detach the worktree's HEAD, and remove the branch only.
    KeepWorktree,
    RemoveBoth,
}

fn worktree_branch_dialog(app: &mut GitkApp, ctx: &Context) {
    let Some(d) = &app.dialogs.worktree_branch else {
        return;
    };
    let wt = &d.worktree;
    let path = wt.path.display().to_string();
    let loses_data = d.force || d.changes;
    let cannot_remove = d.cannot_remove();
    let icon = if loses_data {
        Icon::Warning
    } else {
        Icon::Question
    };
    let outcome = Dialog::modal("worktree-branch", "Remove branch")
        .icon(icon)
        .width(Width::Wide)
        .show(ctx, |ui, f| {
            ui.label(format!(
                "Branch {} is checked out in the worktree at",
                d.branch
            ));
            dialog::value(ui, &path);
            ui.add_space(4.0);
            if wt.missing {
                dialog::note(
                    ui,
                    "Its directory is gone: only git's record of it is left.",
                );
            }
            if d.changes {
                dialog::problem(
                    ui,
                    "It has uncommitted changes or untracked files, which removing it loses.",
                );
            }
            if d.force {
                dialog::problem(
                    ui,
                    &format!(
                        "The commits on branch {} aren't on any other branch.",
                        d.branch
                    ),
                );
            }
            if let Some(why) = &cannot_remove {
                dialog::note(ui, why);
            }
            ui.add_space(4.0);
            ui.label(if cannot_remove.is_some() {
                "Remove the branch, and keep the worktree on its commit?"
            } else {
                "Remove the worktree as well?"
            });

            f.cancel("Cancel");
            // With a worktree that cannot go, removing the branch alone is
            // the dialog's action.
            let keep = if cannot_remove.is_none() {
                f.secondary("Remove branch only", WorktreeAction::KeepWorktree)
            } else if d.force {
                f.destructive("Remove branch", WorktreeAction::KeepWorktree)
            } else {
                f.primary("Remove branch", WorktreeAction::KeepWorktree)
            };
            keep.hint("The worktree stays, on a detached HEAD at the branch's commit")
                .enabled(!wt.missing)
                .disabled_hint("The worktree's directory is gone");
            if cannot_remove.is_none() {
                let both = "Remove branch and worktree";
                if loses_data {
                    f.destructive(both, WorktreeAction::RemoveBoth);
                } else {
                    f.primary(both, WorktreeAction::RemoveBoth);
                }
            }
        });
    let Some(outcome) = outcome else { return };
    let Some(d) = app.dialogs.worktree_branch.take() else {
        return;
    };
    let Outcome::Action(action) = outcome else {
        return;
    };
    let path = d.worktree.path.display().to_string();
    let remove_branch = vec![
        "branch".into(),
        if d.force { "-D" } else { "-d" }.into(),
        d.branch.clone(),
    ];
    let (what, first) = match action {
        WorktreeAction::KeepWorktree => (
            format!("Removing branch {}", d.branch),
            vec!["-C".into(), path, "checkout".into(), "--detach".into()],
        ),
        WorktreeAction::RemoveBoth => {
            let mut remove = vec!["worktree".into(), "remove".into()];
            if d.changes {
                remove.push("--force".into());
            }
            remove.push(path);
            (
                format!("Removing branch {} and its worktree", d.branch),
                remove,
            )
        }
    };
    app.run_git_steps(&what, vec![first, remove_branch], After::Update);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UpdateAction {
    Close,
    Open(Version),
    Retry,
}

fn update_dialog(app: &mut GitkApp, ctx: &Context) {
    let Some(state) = &app.dialogs.update else {
        return;
    };
    let current = Version::current();
    let outcome = Dialog::modal("update", "Check for updates")
        .width(Width::Narrow)
        .show(ctx, |ui, f| match state {
            UpdateDialog::Asking => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Asking GitHub for the latest release…");
                });
                f.cancel("Cancel");
            }
            UpdateDialog::Answered(Result::Ok(Some(newest))) if *newest > current => {
                ui.label(format!("gitk-rs {newest} is available."));
                dialog::note(ui, &format!("This is gitk-rs {current}."));
                f.cancel("Close");
                f.primary("Open the release page", UpdateAction::Open(*newest));
            }
            UpdateDialog::Answered(Result::Ok(newest)) => {
                ui.label(match newest {
                    Some(newest) if *newest < current => format!(
                        "This gitk-rs, {current}, is newer than the latest release, {newest}."
                    ),
                    Some(_) => format!("gitk-rs {current} is the latest release."),
                    None => "GitHub lists no releases of gitk-rs.".into(),
                });
                f.primary("Close", UpdateAction::Close);
            }
            UpdateDialog::Answered(Err(e)) => {
                ui.label("Cannot ask GitHub for the latest release:");
                dialog::note(ui, e);
                f.leading("Try again", UpdateAction::Retry);
                f.primary("Close", UpdateAction::Close);
            }
        });
    match outcome {
        None => {}
        Some(Outcome::Action(UpdateAction::Open(version))) => {
            app.dialogs.update = None;
            app.open_url(&version.page());
        }
        Some(Outcome::Action(UpdateAction::Retry)) => app.check_for_updates(),
        Some(Outcome::Action(UpdateAction::Close) | Outcome::Cancel) => app.dialogs.update = None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ErrorAction {
    Close,
    Copy,
}

fn error_dialog(app: &mut GitkApp, ctx: &Context) {
    let Some(msg) = &app.dialogs.error else {
        return;
    };
    let outcome = Dialog::modal("error", "Error")
        .icon(Icon::Error)
        .show(ctx, |ui, f| {
            egui::ScrollArea::vertical()
                .max_height(320.0)
                .auto_shrink([false, true])
                .show(ui, |ui| ui.label(msg));
            f.leading("Copy", ErrorAction::Copy)
                .hint("Copy the message");
            f.primary("OK", ErrorAction::Close);
        });
    match outcome {
        Some(Outcome::Action(ErrorAction::Copy)) => ctx.copy_text(msg.clone()),
        Some(_) => app.dialogs.error = None,
        None => {}
    }
}

/// Focus a text field the first time a dialog is shown.
trait FocusOnce {
    fn request_focus_once(self, ui: &Ui) -> Self;
}

impl FocusOnce for egui::Response {
    fn request_focus_once(self, ui: &Ui) -> Self {
        let key = self.id.with("focused-once");
        let done = ui.data(|d| d.get_temp::<bool>(key).unwrap_or(false));
        if !done {
            self.request_focus();
            ui.data_mut(|d| d.insert_temp(key, true));
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::glob_match;

    #[test]
    fn globbing() {
        assert!(glob_match("*", "anything"));
        assert!(glob_match("v1.*", "v1.2.3"));
        assert!(!glob_match("v1.*", "v2.0"));
        assert!(glob_match("fe?ture", "feature"));
        assert!(glob_match("*fix*", "bugfix/x"));
    }
}
