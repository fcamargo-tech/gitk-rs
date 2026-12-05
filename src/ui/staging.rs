//! The staging view's panes: the unstaged and staged files (lower right),
//! the commit message editor (below the diff), and the hunk and line
//! commands of the diff.

use std::collections::HashSet;

use eframe::egui::{
    self, Align, Button, Color32, FontId, Key, Layout, Modifiers, RichText, Sense, TextEdit, Ui,
    vec2,
};

use crate::app::{GitkApp, PatchRow};
use crate::git::stage::{Change, Side};

/// The unstaged and staged files, one above the other.
pub fn file_lists(app: &mut GitkApp, ui: &mut Ui) {
    let half = (ui.available_height() / 2.0).max(80.0);
    egui::Panel::bottom("staged_files")
        .resizable(true)
        .default_size(half)
        .min_size(60.0)
        .show_separator_line(false)
        .show(ui, |ui| section(app, ui, Side::Staged));
    egui::CentralPanel::no_frame().show(ui, |ui| section(app, ui, Side::Unstaged));
}

fn section(app: &mut GitkApp, ui: &mut Ui, side: Side) {
    let entries = app.stage.status.list(side).to_vec();
    let busy = app.stage.busy;
    ui.horizontal(|ui| {
        let title = match side {
            Side::Unstaged => "Unstaged changes",
            Side::Staged if app.stage.amend => "Staged changes (amending)",
            Side::Staged => "Staged changes",
        };
        ui.label(RichText::new(format!("{title} ({})", entries.len())).strong());
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let (label, tip) = match side {
                Side::Unstaged => ("Stage all", "Stage every file listed here"),
                Side::Staged => ("Unstage all", "Unstage every file listed here"),
            };
            if ui
                .add_enabled(!busy && !entries.is_empty(), Button::new(label).small())
                .on_hover_text(tip)
                .clicked()
            {
                let paths = entries.iter().map(|e| e.path.clone()).collect();
                app.toggle_files(side, paths);
            }
        });
    });
    ui.add_space(2.0);
    let font = super::main_font(&app.prefs);
    super::pane_frame(&app.prefs).show(ui, |ui| {
        ui.set_min_size(ui.available_size());
        egui::ScrollArea::both()
            .id_salt(("stage_files", side == Side::Staged))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                let mut show = None;
                let mut toggle = None;
                for e in &entries {
                    let selected = app.stage.file.as_ref() == Some(&(side, e.path.clone()));
                    let text = match &e.old_path {
                        Some(old) => format!("{old} → {}", e.path),
                        None => e.path.clone(),
                    };
                    let resp = change_row(
                        ui,
                        e.change.letter(),
                        change_color(app, e.change),
                        &text,
                        &font,
                        app.prefs.colors.fg,
                        selected,
                        app.prefs.colors.select_bg,
                    )
                    .on_hover_text(format!(
                        "{} — double-click to {}",
                        e.change.describe(),
                        match side {
                            Side::Unstaged => "stage",
                            Side::Staged => "unstage",
                        }
                    ));
                    if selected && app.stage.reveal_file {
                        app.stage.reveal_file = false;
                        resp.scroll_to_me(None);
                    }
                    if resp.double_clicked() {
                        toggle = Some(e.path.clone());
                    } else if resp.clicked() {
                        show = Some(e.path.clone());
                    }
                    super::context_menu(&resp, |ui| file_menu(app, ui, side, e));
                }
                if let Some(path) = toggle {
                    app.toggle_files(side, vec![path]);
                } else if let Some(path) = show {
                    app.show_stage_file(side, path, false);
                }
            });
    });
}

fn change_color(app: &GitkApp, change: Change) -> Color32 {
    let c = &app.prefs.colors;
    match change {
        Change::Added | Change::Untracked => c.diff_new,
        Change::Deleted | Change::Unmerged => c.diff_old,
        _ => c.hunk,
    }
}

/// A full-width row: a status letter in its colour, then the path.
#[allow(clippy::too_many_arguments)]
fn change_row(
    ui: &mut Ui,
    letter: char,
    letter_color: Color32,
    text: &str,
    font: &FontId,
    fg: Color32,
    highlighted: bool,
    bg: Color32,
) -> egui::Response {
    let painter = ui.painter();
    let letter = painter.layout_no_wrap(letter.to_string(), font.clone(), letter_color);
    let galley = painter.layout_no_wrap(text.to_owned(), font.clone(), fg);
    let indent = font.size * 1.4;
    let size = vec2(
        ui.available_width().max(indent + galley.size().x + 6.0),
        galley.size().y + 2.0,
    );
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    if highlighted {
        ui.painter().rect_filled(rect, 0.0, bg);
    } else if resp.hovered() {
        ui.painter().rect_filled(rect, 0.0, bg.gamma_multiply(0.5));
    }
    ui.painter()
        .galley(rect.min + vec2(4.0, 1.0), letter, letter_color);
    ui.painter()
        .galley(rect.min + vec2(indent, 1.0), galley, fg);
    resp
}

fn file_menu(app: &mut GitkApp, ui: &mut Ui, side: Side, e: &crate::git::stage::Entry) {
    let busy = app.stage.busy;
    let label = match side {
        Side::Unstaged if e.change == Change::Unmerged => "Mark as resolved",
        Side::Unstaged => "Stage",
        Side::Staged => "Unstage",
    };
    if ui.add_enabled(!busy, Button::new(label)).clicked() {
        ui.close();
        app.toggle_files(side, vec![e.path.clone()]);
    }
    if side == Side::Unstaged
        && ui
            .add_enabled(
                !busy && e.change != Change::Unmerged,
                Button::new("Discard changes…"),
            )
            .clicked()
    {
        ui.close();
        app.discard_files(vec![e.path.clone()]);
    }
    ui.separator();
    if ui.button("Copy path").clicked() {
        ui.close();
        ui.ctx().copy_text(e.path.clone());
    }
}

/// The commit message editor and its buttons.
pub fn commit_panel(app: &mut GitkApp, ui: &mut Ui) {
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new("Commit message").strong());
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let mut amend = app.stage.amend;
            if ui
                .add_enabled(
                    !app.stage.busy,
                    egui::Checkbox::new(&mut amend, "Amend last commit"),
                )
                .on_hover_text("Change the last commit instead of making a new one")
                .changed()
            {
                app.set_amend(amend);
            }
        });
    });
    let buttons_h = ui.spacing().interact_size.y + 8.0;
    let font = super::text_font(&app.prefs);
    let editor_h = (ui.available_height() - buttons_h).max(40.0);
    egui::ScrollArea::vertical()
        .id_salt("commit_message")
        .max_height(editor_h)
        .min_scrolled_height(editor_h)
        .show(ui, |ui| {
            let resp = ui.add_sized(
                vec2(ui.available_width(), editor_h),
                TextEdit::multiline(&mut app.stage.message)
                    .id(egui::Id::unique("gitk-commit-message"))
                    .font(font)
                    .hint_text("A one-line summary, a blank line, then the details"),
            );
            if resp.changed() {
                app.stage.notice = None;
            }
        });
    ui.horizontal(|ui| {
        let note = match &app.stage.notice {
            Some(notice) => notice.clone(),
            None => format!("Author: {}", app.stage.author),
        };
        ui.label(RichText::new(note).weak());
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let cmd = super::menu::cmd_key();
            let label = if app.stage.amend { "Amend" } else { "Commit" };
            if ui
                .add_enabled(app.can_commit(), Button::new(label))
                .on_hover_text(format!("{cmd}-Enter"))
                .on_disabled_hover_text(commit_hint(app))
                .clicked()
            {
                app.commit();
            }
            if ui
                .button("Sign off")
                .on_hover_text("Add a Signed-off-by line")
                .clicked()
            {
                app.sign_off();
            }
            if ui
                .add_enabled(!app.stage.busy, Button::new("Rescan"))
                .on_hover_text("Read the changes again (F5)")
                .clicked()
            {
                app.stage_rescan();
            }
        });
    });
}

/// Why the commit button is disabled.
fn commit_hint(app: &GitkApp) -> &'static str {
    if app
        .stage
        .status
        .unstaged
        .iter()
        .any(|e| e.change == Change::Unmerged)
    {
        "Resolve the conflicts first (stage the files to mark them resolved)"
    } else if app.stage.status.staged.is_empty() && !app.stage.amend {
        "Stage some changes first"
    } else if app.stage.message.trim().is_empty() {
        "Write a commit message first"
    } else {
        "Busy"
    }
}

/// Key bindings of the staging view: Ctrl-Enter commits, Ctrl-T stages and
/// Ctrl-U unstages the file shown (as in git gui).
pub fn keys(app: &mut GitkApp, ctx: &egui::Context) {
    if !app.stage.active || app.dialogs.is_modal_open() {
        return;
    }
    let press = |key| ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, key));
    if press(Key::Enter) {
        app.commit();
    }
    let file = app.stage.file.clone();
    if press(Key::T)
        && let Some((Side::Unstaged, path)) = &file
    {
        app.toggle_files(Side::Unstaged, vec![path.clone()]);
    }
    if press(Key::U)
        && let Some((Side::Staged, path)) = &file
    {
        app.toggle_files(Side::Staged, vec![path.clone()]);
    }
}

/// What a click on the diff's staging buttons or menu asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HunkAction {
    /// Stage (unstaged file) or unstage (staged file) a hunk.
    Toggle(usize),
    Discard(usize),
}

/// What the pointer did with a hunk's buttons.
#[derive(Debug, Default)]
pub struct HunkButtons {
    pub action: Option<HunkAction>,
    /// The pointer is over one of them (so the diff's text cursor is not
    /// shown).
    pub hovered: bool,
}

/// The buttons on a hunk's `@@` line, at the right edge of the view.
pub fn hunk_buttons(
    app: &GitkApp,
    ui: &mut Ui,
    row: usize,
    right: f32,
    y: f32,
    row_h: f32,
) -> HunkButtons {
    let Some(PatchRow::Hunk(h)) = app.patch_row(row) else {
        return HunkButtons::default();
    };
    let Some((side, _)) = app.stage.file.as_ref() else {
        return HunkButtons::default();
    };
    let enabled = !app.stage.busy;
    let mut action = None;
    let mut hovered = false;
    let mut x = right;
    let mut button = |ui: &mut Ui, label: &str, tip: &str, act: HunkAction| {
        let font = egui::TextStyle::Small.resolve(ui.style());
        let w = ui
            .fonts_mut(|f| f.layout_no_wrap(label.to_owned(), font, Color32::WHITE))
            .size()
            .x
            + 12.0;
        x -= w + 4.0;
        let rect = egui::Rect::from_min_size(egui::pos2(x, y + 1.0), vec2(w, row_h - 2.0));
        let mut resp = ui
            .put(rect, Button::new(RichText::new(label).small()))
            .on_hover_text(tip);
        hovered |= resp.hovered();
        if enabled {
            resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        }
        if enabled && resp.clicked() {
            action = Some(act);
        }
    };
    match side {
        Side::Unstaged => {
            button(
                ui,
                "Discard hunk",
                "Throw away this hunk's changes",
                HunkAction::Discard(h),
            );
            button(
                ui,
                "Stage hunk",
                "Add this hunk to the next commit",
                HunkAction::Toggle(h),
            );
        }
        Side::Staged => button(
            ui,
            "Unstage hunk",
            "Take this hunk out of the next commit",
            HunkAction::Toggle(h),
        ),
    }
    HunkButtons { action, hovered }
}

pub fn run_hunk_action(app: &mut GitkApp, action: HunkAction) {
    let none = HashSet::new();
    match action {
        HunkAction::Toggle(h) => app.apply_lines(&none, Some(h)),
        HunkAction::Discard(h) => app.discard_lines(&none, Some(h)),
    }
}

/// The staging entries of the diff's context menu: for the selected lines
/// (or else the line clicked) and its hunk.
pub fn diff_menu(app: &mut GitkApp, ui: &mut Ui, rows: Option<Vec<usize>>, clicked: Option<usize>) {
    let Some(side) = app.stage.file.as_ref().map(|(s, _)| *s) else {
        return;
    };
    if !app.stage.has_hunks() {
        ui.label(RichText::new("This file can only be staged as a whole").weak());
        ui.separator();
        return;
    }
    let lines = match (rows, clicked) {
        (Some(rows), _) => app.patch_lines(rows),
        (None, Some(r)) => app.patch_lines([r]),
        (None, None) => HashSet::new(),
    };
    let lines: HashSet<(usize, usize)> = lines
        .into_iter()
        .filter(|&(h, l)| app.stage.patch.is_change(h, l))
        .collect();
    let hunk = clicked.and_then(|r| match app.patch_row(r)? {
        PatchRow::Hunk(h) | PatchRow::Line(h, _) => Some(h),
    });
    let busy = app.stage.busy;
    let n = lines.len();
    let noun = if n == 1 { "line" } else { "lines" };
    let (verb, hunk_verb) = match side {
        Side::Unstaged => ("Stage", "Stage hunk"),
        Side::Staged => ("Unstage", "Unstage hunk"),
    };
    if ui
        .add_enabled(!busy && n > 0, Button::new(format!("{verb} {n} {noun}")))
        .clicked()
    {
        ui.close();
        app.apply_lines(&lines, None);
    }
    if ui
        .add_enabled(!busy && hunk.is_some(), Button::new(hunk_verb))
        .clicked()
    {
        ui.close();
        if let Some(h) = hunk {
            run_hunk_action(app, HunkAction::Toggle(h));
        }
    }
    if side == Side::Unstaged {
        if ui
            .add_enabled(!busy && n > 0, Button::new(format!("Discard {n} {noun}…")))
            .clicked()
        {
            ui.close();
            app.discard_lines(&lines, None);
        }
        if ui
            .add_enabled(!busy && hunk.is_some(), Button::new("Discard hunk…"))
            .clicked()
        {
            ui.close();
            if let Some(h) = hunk {
                run_hunk_action(app, HunkAction::Discard(h));
            }
        }
    }
    ui.separator();
}
