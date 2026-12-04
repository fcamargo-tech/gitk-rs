//! Dialog windows: preferences, view editor, git operations, references...

use eframe::egui::{self, Align2, Color32, Context, Grid, RichText, TextEdit, Ui, Window};

use crate::app::{After, GitkApp};
use crate::git::Oid;
use crate::git::refs::RefKind;
use crate::settings::{Colors, Prefs, Theme};
use crate::store::CommitStore;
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
    mode: ResetMode,
}

impl ResetDialog {
    #[must_use]
    pub fn new(id: Oid, branch: Option<String>) -> Self {
        Self {
            id,
            branch,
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
    pub error: Option<String>,
}

impl Dialogs {
    /// Whether a modal dialog (which should get all keyboard input) is open.
    #[must_use]
    pub fn is_modal_open(&self) -> bool {
        self.confirm.is_some() || self.error.is_some()
    }
}

/// A dialog window, initially centred on the main window.
fn window<'a>(ctx: &Context, title: &'a str) -> Window<'a> {
    let screen = ctx.content_rect();
    Window::new(title)
        .collapsible(false)
        .resizable(false)
        .pivot(Align2::CENTER_CENTER)
        .default_pos(screen.center())
        .constrain(true)
}

/// "OK"/"Cancel"-style button row; returns which button was clicked.
fn buttons(ui: &mut Ui, labels: &[&str]) -> Option<usize> {
    let mut clicked = None;
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        for (i, l) in labels.iter().enumerate() {
            if ui.button(*l).clicked() {
                clicked = Some(i);
            }
        }
    });
    clicked
}

fn escape_pressed(ui: &Ui) -> bool {
    ui.input(|i| i.key_pressed(egui::Key::Escape))
}

pub fn show(app: &mut GitkApp, ctx: &Context) {
    prefs_dialog(app, ctx);
    view_editor(app, ctx);
    about_dialog(app, ctx);
    keys_dialog(app, ctx);
    tag_dialog(app, ctx);
    branch_dialog(app, ctx);
    rename_dialog(app, ctx);
    patch_dialog(app, ctx);
    write_commit_dialog(app, ctx);
    reset_dialog(app, ctx);
    refs_dialog(app, ctx);
    confirm_dialog(app, ctx);
    error_dialog(app, ctx);
}

// --------------------------------------------------------------------------
// Preferences

fn prefs_dialog(app: &mut GitkApp, ctx: &Context) {
    let Some(d) = &mut app.dialogs.prefs else {
        return;
    };
    let mut result = None;
    window(ctx, "Gitk preferences").show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.selectable_value(&mut d.tab, PrefsTab::General, "General");
            ui.selectable_value(&mut d.tab, PrefsTab::Colors, "Colors");
            ui.selectable_value(&mut d.tab, PrefsTab::Fonts, "Fonts");
        });
        ui.separator();
        let p = &mut d.draft;
        match d.tab {
            PrefsTab::General => prefs_general(ui, p),
            PrefsTab::Colors => prefs_colors(ui, p),
            PrefsTab::Fonts => prefs_fonts(ui, p),
        }
        ui.separator();
        result = buttons(ui, &["OK", "Cancel"]);
        if escape_pressed(ui) {
            result = Some(1);
        }
    });
    match result {
        Some(0) => {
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
        }
        Some(_) => app.dialogs.prefs = None,
        None => {}
    }
}

fn prefs_general(ui: &mut Ui, p: &mut Prefs) {
    ui.label(RichText::new("Commit list display options").strong());
    Grid::new("prefs_general_list")
        .num_columns(2)
        .show(ui, |ui| {
            ui.label("Maximum graph width (lines)");
            ui.add(egui::DragValue::new(&mut p.max_graph_width).range(1..=200));
            ui.end_row();
            ui.label("Maximum graph width (% of pane)");
            ui.add(egui::DragValue::new(&mut p.max_graph_pct).range(10..=90));
            ui.end_row();
            ui.checkbox(&mut p.show_local_changes, "Show local changes");
            ui.end_row();
            ui.horizontal(|ui| {
                ui.add_space(18.0);
                ui.add_enabled(
                    p.show_local_changes,
                    egui::Checkbox::new(&mut p.show_untracked, "Including untracked files"),
                );
            });
            ui.end_row();
            ui.checkbox(
                &mut p.stage_local_changes,
                "Stage and commit from the local changes rows",
            )
            .on_hover_text(
                "Selecting a local changes row opens the staging view; \
                 otherwise it shows the changes as gitk does",
            );
            ui.end_row();
            ui.checkbox(&mut p.hide_remotes, "Hide remote refs");
            ui.end_row();
            ui.checkbox(&mut p.auto_copy, "Copy commit ID to clipboard");
            ui.end_row();
            ui.label("Length of commit ID to copy");
            ui.add(egui::DragValue::new(&mut p.autosel_len).range(1..=64));
            ui.end_row();
        });
    ui.add_space(6.0);
    ui.label(RichText::new("Diff display options").strong());
    Grid::new("prefs_general_diff")
        .num_columns(2)
        .show(ui, |ui| {
            ui.label("Tab spacing");
            ui.add(egui::DragValue::new(&mut p.tab_stop).range(1..=32));
            ui.end_row();
            ui.checkbox(&mut p.show_near_tags, "Display nearby tags/heads");
            ui.end_row();
            ui.label("Maximum # tags/heads to show");
            ui.add(egui::DragValue::new(&mut p.max_refs).range(1..=1000));
            ui.end_row();
            ui.checkbox(&mut p.limit_diffs, "Limit diffs to listed paths");
            ui.end_row();
            ui.label("External diff tool");
            ui.text_edit_singleline(&mut p.ext_diff_tool);
            ui.end_row();
            ui.label("Web browser");
            ui.add(TextEdit::singleline(&mut p.web_browser).hint_text("system default"));
            ui.end_row();
            ui.label("Date format (strftime)");
            ui.text_edit_singleline(&mut p.date_format);
            ui.end_row();
        });
    ui.add_space(6.0);
    ui.label(RichText::new("General options").strong());
    ui.horizontal(|ui| {
        ui.label("Theme:");
        let mut theme = p.theme;
        ui.radio_value(&mut theme, Theme::Light, "Light");
        ui.radio_value(&mut theme, Theme::Dark, "Dark");
        p.set_theme(theme);
    });
    if super::title_bar::available() {
        ui.checkbox(
            &mut p.own_title_bar,
            "Draw the title bar (from the next start)",
        )
        .on_hover_text("In the theme's colours: WSLg draws window frames in light colours only");
    }
}

fn prefs_colors(ui: &mut Ui, p: &mut Prefs) {
    ui.label("Colors: press to choose");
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
    Grid::new("prefs_colors").num_columns(2).show(ui, |ui| {
        for (label, color) in rows {
            ui.color_edit_button_srgba(color);
            ui.label(label);
            ui.end_row();
        }
    });
    ui.horizontal(|ui| {
        ui.label("Graph lines:");
        for lane in &mut c.lanes {
            ui.color_edit_button_srgba(lane);
        }
    });
    if ui.button("Reset to defaults").clicked() {
        p.colors = Colors::for_theme(p.theme);
    }
}

fn prefs_fonts(ui: &mut Ui, p: &mut Prefs) {
    ui.label("Font sizes (Ctrl-+ / Ctrl-- change all of them)");
    Grid::new("prefs_fonts").num_columns(2).show(ui, |ui| {
        ui.label("Main font");
        ui.add(
            egui::DragValue::new(&mut p.main_font_size)
                .range(6.0..=40.0)
                .speed(0.2),
        );
        ui.end_row();
        ui.label("Diff display font");
        ui.add(
            egui::DragValue::new(&mut p.text_font_size)
                .range(6.0..=40.0)
                .speed(0.2),
        );
        ui.end_row();
        ui.label("User interface font");
        ui.add(
            egui::DragValue::new(&mut p.ui_font_size)
                .range(6.0..=40.0)
                .speed(0.2),
        );
        ui.end_row();
    });
}

// --------------------------------------------------------------------------
// View editor

fn view_editor(app: &mut GitkApp, ctx: &Context) {
    let Some(ed) = &mut app.dialogs.view_editor else {
        return;
    };
    let title = format!("Gitk view definition -- {}", ed.draft.name);
    let mut result = None;
    window(ctx, &title).resizable(true).show(ctx, |ui| {
        let v = &mut ed.draft;
        let o = &mut v.opts;
        // Leave room for the title bar and buttons on small screens.
        let max_height = (ctx.content_rect().height() - 140.0).max(200.0);
        egui::ScrollArea::vertical()
            .max_height(max_height)
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
            .show(ui, |ui| {
            Grid::new("view_name").num_columns(2).show(ui, |ui| {
                ui.label("View Name");
                ui.text_edit_singleline(&mut v.name);
                ui.end_row();
            });
            ui.checkbox(&mut v.perm, "Remember this view");

            section(ui, "References (space separated list):");
            Grid::new("view_refs").num_columns(2).show(ui, |ui| {
                ui.label("Branches & tags:");
                ui.text_edit_singleline(&mut o.refs);
                ui.end_row();
            });
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut o.all_refs, "All refs");
                ui.checkbox(&mut o.branches, "All (local) branches");
                ui.checkbox(&mut o.tags, "All tags");
                ui.checkbox(&mut o.remotes, "All remote-tracking branches");
            });

            section(ui, "Commit Info (regular expressions):");
            Grid::new("view_info").num_columns(2).show(ui, |ui| {
                ui.label("Author:");
                ui.text_edit_singleline(&mut o.author);
                ui.end_row();
                ui.label("Committer:");
                ui.text_edit_singleline(&mut o.committer);
                ui.end_row();
                ui.label("Commit Message:");
                ui.text_edit_singleline(&mut o.message);
                ui.end_row();
            });
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut o.all_match, "Matches all Commit Info criteria");
                ui.checkbox(&mut o.invert_grep, "Matches no Commit Info criteria");
            });

            section(ui, "Changes to Files:");
            ui.horizontal(|ui| {
                ui.radio_value(&mut o.pickaxe_regex, false, "Fixed String");
                ui.radio_value(&mut o.pickaxe_regex, true, "Regular Expression");
            });
            Grid::new("view_pickaxe").num_columns(2).show(ui, |ui| {
                ui.label("Search string:");
                ui.text_edit_singleline(&mut o.pickaxe);
                ui.end_row();
            });

            section(
                ui,
                "Commit Dates (\"2 weeks ago\", \"2009-03-17 15:27:38\", \"March 17, 2009 15:27:38\"):",
            );
            Grid::new("view_dates").num_columns(2).show(ui, |ui| {
                ui.label("Since:");
                ui.text_edit_singleline(&mut o.since);
                ui.end_row();
                ui.label("Until:");
                ui.text_edit_singleline(&mut o.until);
                ui.end_row();
            });

            section(ui, "Limit and/or skip a number of revisions (positive integer):");
            Grid::new("view_limit").num_columns(2).show(ui, |ui| {
                ui.label("Number to show:");
                ui.add(TextEdit::singleline(&mut o.limit).desired_width(80.0));
                ui.end_row();
                ui.label("Number to skip:");
                ui.add(TextEdit::singleline(&mut o.skip).desired_width(80.0));
                ui.end_row();
            });

            section(ui, "Miscellaneous options:");
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut o.date_order, "Strictly sort by date");
                ui.checkbox(&mut o.left_right, "Mark branch sides");
                ui.checkbox(&mut o.first_parent, "Limit to first parent");
                ui.checkbox(&mut o.simple_history, "Simple history");
            });
            ui.label("Additional arguments to git log:");
            ui.add(TextEdit::singleline(&mut o.extra_args).desired_width(f32::INFINITY));

            section(ui, "Enter files and directories to include, one per line:");
            ui.add(
                TextEdit::multiline(&mut o.paths)
                    .desired_rows(4)
                    .desired_width(f32::INFINITY)
                    .font(egui::TextStyle::Monospace),
            );
            section(ui, "Command to generate more commits to include:");
            ui.add(TextEdit::singleline(&mut o.args_cmd).desired_width(f32::INFINITY));
        });
        result = buttons(ui, &["OK", "Apply (F5)", "Cancel"]);
        if ui.input(|i| i.key_pressed(egui::Key::F5)) {
            result = Some(1);
        }
        if escape_pressed(ui) {
            result = Some(2);
        }
    });
    match result {
        Some(r @ (0 | 1)) => {
            let Some(ed) = app.dialogs.view_editor.as_mut() else {
                return;
            };
            if ed.draft.name.trim().is_empty() {
                ed.draft.name = format!("View {}", app.views.len());
            }
            let (index, draft) = (ed.index, ed.draft.clone());
            let i = app.apply_view(index, draft);
            if r == 0 {
                app.dialogs.view_editor = None;
            } else if let Some(ed) = app.dialogs.view_editor.as_mut() {
                ed.index = Some(i);
            }
        }
        Some(_) => app.dialogs.view_editor = None,
        None => {}
    }
}

fn section(ui: &mut Ui, title: &str) {
    ui.add_space(6.0);
    ui.label(RichText::new(title).strong());
}

// --------------------------------------------------------------------------
// Help

/// People who contributed to gitk-rs, listed in the About dialog.
const CONTRIBUTORS: &[&str] = &["Claudinho 55"];

fn about_dialog(app: &mut GitkApp, ctx: &Context) {
    if !app.dialogs.about {
        return;
    }
    let mut close = false;
    window(ctx, "About gitk").show(ctx, |ui| {
        ui.vertical_centered(|ui| {
            ui.heading(format!("gitk-rs {}", env!("CARGO_PKG_VERSION")));
            ui.label("Gitk - a commit viewer for git");
            ui.add_space(6.0);
            ui.label("A Rust rewrite of gitk using egui.");
            ui.label("Copyright © 2026 Felipe Camargo");
            ui.label("Original gitk: Copyright © 2005-2016 Paul Mackerras");
            ui.label("Use and redistribute under the terms of the GNU General Public License");
            ui.add_space(8.0);
            ui.label(RichText::new("Contributors").strong());
            for name in CONTRIBUTORS {
                ui.label(*name);
            }
        });
        close = buttons(ui, &["Close"]).is_some() || escape_pressed(ui);
    });
    if close {
        app.dialogs.about = false;
    }
}

fn keys_dialog(app: &mut GitkApp, ctx: &Context) {
    if !app.dialogs.keys {
        return;
    }
    let mut close = false;
    window(ctx, "Gitk key bindings").show(ctx, |ui| {
        ui.label(RichText::new("Gitk key bindings:").strong());
        Grid::new("keys")
            .num_columns(2)
            .striped(true)
            .show(ui, |ui| {
                for line in super::keys::help_text().lines() {
                    if let Some((key, desc)) = line.split_once('\t') {
                        ui.monospace(key);
                        ui.label(desc.trim_start_matches('\t'));
                        ui.end_row();
                    }
                }
            });
        close = buttons(ui, &["Close"]).is_some() || escape_pressed(ui);
    });
    if close {
        app.dialogs.keys = false;
    }
}

// --------------------------------------------------------------------------
// Git operations

fn id_row(ui: &mut Ui, label: &str, id: Oid) {
    ui.label(label);
    let mut s = id.to_hex();
    ui.add(
        TextEdit::singleline(&mut s)
            .font(egui::TextStyle::Monospace)
            .interactive(true)
            .desired_width(330.0),
    );
    ui.end_row();
}

fn tag_dialog(app: &mut GitkApp, ctx: &Context) {
    let Some(d) = &mut app.dialogs.tag else {
        return;
    };
    let mut result = None;
    window(ctx, "Create tag").show(ctx, |ui| {
        Grid::new("tag").num_columns(2).show(ui, |ui| {
            id_row(ui, "ID:", d.id);
            ui.label("Tag name:");
            ui.text_edit_singleline(&mut d.name).request_focus_once(ui);
            ui.end_row();
            ui.label("Tag message:");
            ui.add(TextEdit::singleline(&mut d.message).hint_text("optional (annotated tag)"));
            ui.end_row();
        });
        result = buttons(ui, &["Create", "Cancel"]);
        if escape_pressed(ui) {
            result = Some(1);
        }
    });
    match result {
        Some(0) => {
            let Some(d) = app.dialogs.tag.as_ref() else {
                return;
            };
            let name = d.name.trim().to_owned();
            if name.is_empty() {
                app.error("No tag name specified".into());
                return;
            }
            if app
                .refs
                .all
                .iter()
                .any(|(r, _)| r.kind == RefKind::Tag && r.name == name)
            {
                app.error(format!("Tag \"{name}\" already exists"));
                return;
            }
            let mut args = vec!["tag".to_owned()];
            if !d.message.trim().is_empty() {
                args.extend(["-a".into(), "-m".into(), d.message.clone()]);
            }
            args.extend([name.clone(), d.id.to_hex()]);
            app.dialogs.tag = None;
            app.run_git(&format!("Creating tag {name}"), args, After::RereadRefs);
        }
        Some(_) => app.dialogs.tag = None,
        None => {}
    }
}

fn branch_dialog(app: &mut GitkApp, ctx: &Context) {
    let Some(d) = &mut app.dialogs.branch else {
        return;
    };
    let mut result = None;
    window(ctx, "Create new branch").show(ctx, |ui| {
        Grid::new("branch").num_columns(2).show(ui, |ui| {
            id_row(ui, "ID:", d.id);
            ui.label("Name:");
            ui.text_edit_singleline(&mut d.name).request_focus_once(ui);
            ui.end_row();
        });
        result = buttons(ui, &["Create", "Cancel"]);
        if escape_pressed(ui) {
            result = Some(1);
        }
    });
    match result {
        Some(0) => {
            let Some(d) = app.dialogs.branch.take() else {
                return;
            };
            let name = d.name.trim().to_owned();
            if name.is_empty() {
                app.error("Please specify a name for the new branch".into());
                app.dialogs.branch = Some(d);
            } else if app.refs.is_local_branch(&name) {
                app.dialogs.confirm = Some(Confirm::new(
                    format!("Branch '{name}' already exists. Overwrite?"),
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
        Some(_) => app.dialogs.branch = None,
        None => {}
    }
}

fn rename_dialog(app: &mut GitkApp, ctx: &Context) {
    let Some(d) = &mut app.dialogs.rename_branch else {
        return;
    };
    let mut result = None;
    window(ctx, "Rename branch").show(ctx, |ui| {
        Grid::new("rename").num_columns(2).show(ui, |ui| {
            ui.label("Old name:");
            ui.label(RichText::new(&d.old).monospace());
            ui.end_row();
            ui.label("New name:");
            ui.text_edit_singleline(&mut d.new).request_focus_once(ui);
            ui.end_row();
        });
        result = buttons(ui, &["Rename", "Cancel"]);
        if escape_pressed(ui) {
            result = Some(1);
        }
    });
    match result {
        Some(0) => {
            let Some(d) = app.dialogs.rename_branch.take() else {
                return;
            };
            let new = d.new.trim().to_owned();
            if new.is_empty() || new == d.old {
                return;
            }
            app.run_git(
                &format!("Renaming {} to {new}", d.old),
                vec!["branch".into(), "-m".into(), d.old, new],
                After::Update,
            );
        }
        Some(_) => app.dialogs.rename_branch = None,
        None => {}
    }
}

fn patch_dialog(app: &mut GitkApp, ctx: &Context) {
    let Some(d) = &mut app.dialogs.patch else {
        return;
    };
    let mut result = None;
    window(ctx, "Generate patch").show(ctx, |ui| {
        Grid::new("patch").num_columns(3).show(ui, |ui| {
            ui.label("From:");
            ui.add(
                TextEdit::singleline(&mut d.from)
                    .font(egui::TextStyle::Monospace)
                    .desired_width(330.0),
            );
            ui.label(&d.from_headline);
            ui.end_row();
            ui.label("To:");
            ui.add(
                TextEdit::singleline(&mut d.to)
                    .font(egui::TextStyle::Monospace)
                    .desired_width(330.0),
            );
            ui.label(&d.to_headline);
            ui.end_row();
        });
        if ui.button("Reverse").clicked() {
            std::mem::swap(&mut d.from, &mut d.to);
            std::mem::swap(&mut d.from_headline, &mut d.to_headline);
        }
        ui.horizontal(|ui| {
            ui.label("Output file:");
            ui.text_edit_singleline(&mut d.file);
        });
        result = buttons(ui, &["Generate", "Cancel"]);
        if escape_pressed(ui) {
            result = Some(1);
        }
    });
    match result {
        Some(0) => {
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
        Some(_) => app.dialogs.patch = None,
        None => {}
    }
}

fn write_commit_dialog(app: &mut GitkApp, ctx: &Context) {
    let Some(d) = &mut app.dialogs.write_commit else {
        return;
    };
    let mut result = None;
    window(ctx, "Write commit to file").show(ctx, |ui| {
        Grid::new("write_commit").num_columns(2).show(ui, |ui| {
            id_row(ui, "ID:", d.id);
            ui.label("Command:");
            ui.add(TextEdit::singleline(&mut d.command).desired_width(330.0));
            ui.end_row();
            ui.label("Output file:");
            ui.add(TextEdit::singleline(&mut d.file).desired_width(330.0));
            ui.end_row();
        });
        result = buttons(ui, &["Write", "Cancel"]);
        if escape_pressed(ui) {
            result = Some(1);
        }
    });
    match result {
        Some(0) => {
            let Some(d) = app.dialogs.write_commit.take() else {
                return;
            };
            let mut words = split_args(&d.command);
            if words.first().map(String::as_str) != Some("git") {
                app.error("The command must start with \"git\"".into());
                app.dialogs.write_commit = Some(d);
                return;
            }
            words.remove(0);
            app.git_to_file("Writing commit", words, Some(format!("{}\n", d.id)), d.file);
        }
        Some(_) => app.dialogs.write_commit = None,
        None => {}
    }
}

fn reset_dialog(app: &mut GitkApp, ctx: &Context) {
    let Some(d) = &mut app.dialogs.reset else {
        return;
    };
    let mut result = None;
    window(ctx, "Confirm reset").show(ctx, |ui| {
        let branch = d.branch.as_deref().unwrap_or("HEAD");
        ui.label(format!("Reset branch {branch} to {}?", d.id.short(12)));
        ui.add_space(4.0);
        ui.label("Reset type:");
        ui.radio_value(
            &mut d.mode,
            ResetMode::Soft,
            "Soft: Leave working tree and index untouched",
        );
        ui.radio_value(
            &mut d.mode,
            ResetMode::Mixed,
            "Mixed: Leave working tree untouched, reset index",
        );
        ui.radio_value(
            &mut d.mode,
            ResetMode::Hard,
            "Hard: Reset working tree and index\n(discard ALL local changes)",
        );
        result = buttons(ui, &["OK", "Cancel"]);
        if escape_pressed(ui) {
            result = Some(1);
        }
    });
    match result {
        Some(0) => {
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
        Some(_) => app.dialogs.reset = None,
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

fn refs_dialog(app: &mut GitkApp, ctx: &Context) {
    let Some(d) = &mut app.dialogs.refs else {
        return;
    };
    let title = format!("Tags and heads: {}", app.repo.display_name());
    let mut close = false;
    let mut refresh = false;
    let mut chosen = None;
    window(ctx, &title)
        .resizable(true)
        .default_height(420.0)
        .show(ctx, |ui| {
            let mut entries: Vec<(&str, RefKind, Oid)> = app
                .refs
                .all
                .iter()
                .filter(|(r, _)| matches!(r.kind, RefKind::Head | RefKind::Tag))
                .filter(|(r, _)| glob_match(&d.filter, &r.name))
                .map(|(r, id)| (r.name.as_str(), r.kind, *id))
                .collect();
            entries.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(b.0)));
            egui::ScrollArea::vertical()
                .max_height(360.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for (name, kind, id) in entries {
                        let label = match kind {
                            RefKind::Head => {
                                RichText::new(name).background_color(app.prefs.colors.head_bg)
                            }
                            _ => RichText::new(name).background_color(app.prefs.colors.tag_bg),
                        }
                        .color(app.prefs.colors.ref_fg);
                        if ui.selectable_label(false, label).clicked() {
                            chosen = Some((name.to_owned(), id));
                        }
                    }
                });
            ui.horizontal(|ui| {
                ui.label("Filter:");
                ui.text_edit_singleline(&mut d.filter);
            });
            ui.horizontal(|ui| {
                refresh = ui.button("Refresh").clicked();
                close = ui.button("Close").clicked() || escape_pressed(ui);
            });
        });
    if refresh {
        app.reread_refs();
    }
    if let Some((name, id)) = chosen
        && !app.select_id(id, true)
    {
        app.error(format!("Reference {name} is not in the current view"));
    }
    if close {
        app.dialogs.refs = None;
    }
}

// --------------------------------------------------------------------------
// Modal message boxes

fn confirm_dialog(app: &mut GitkApp, ctx: &Context) {
    let Some(c) = &app.dialogs.confirm else {
        return;
    };
    let mut result = None;
    egui::Modal::new(egui::Id::unique("gitk-confirm")).show(ctx, |ui| {
        ui.set_max_width(460.0);
        ui.label(&c.message);
        result = buttons(ui, &["OK", "Cancel"]);
        if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            result = Some(0);
        }
        if escape_pressed(ui) {
            result = Some(1);
        }
    });
    let Some(r) = result else { return };
    let Some(c) = app.dialogs.confirm.take() else {
        return;
    };
    if r != 0 {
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

fn error_dialog(app: &mut GitkApp, ctx: &Context) {
    let Some(msg) = &app.dialogs.error else {
        return;
    };
    let mut close = false;
    egui::Modal::new(egui::Id::unique("gitk-error")).show(ctx, |ui| {
        ui.set_max_width(520.0);
        ui.label(RichText::new("Error").strong());
        ui.add_space(4.0);
        ui.label(msg);
        close = buttons(ui, &["OK"]).is_some()
            || ui.input(|i| i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Escape));
    });
    if close {
        app.dialogs.error = None;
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
