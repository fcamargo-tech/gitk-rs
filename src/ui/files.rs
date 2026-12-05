//! The lower-right pane: files of the selected commit (Patch) or its whole
//! tree (Tree).

use eframe::egui::{self, Color32, FontId, Sense, Ui, vec2};

use crate::app::{FileListMode, GitkApp};

pub fn show(app: &mut GitkApp, ui: &mut Ui) {
    ui.horizontal(|ui| {
        let mut mode = app.files.mode;
        ui.radio_value(&mut mode, FileListMode::Patch, "Patch");
        ui.radio_value(&mut mode, FileListMode::Tree, "Tree");
        if mode != app.files.mode {
            app.set_file_list_mode(mode);
        }
    });
    ui.add_space(2.0);
    super::pane_frame(&app.prefs).show(ui, |ui| {
        ui.set_min_size(ui.available_size());
        egui::ScrollArea::both()
            .id_salt("file_list")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                match app.files.mode {
                    FileListMode::Patch => patch_list(app, ui),
                    FileListMode::Tree => tree_list(app, ui),
                }
            });
    });
}

/// One clickable full-width row; returns its response.
fn entry(
    ui: &mut Ui,
    text: &str,
    font: &FontId,
    fg: Color32,
    highlighted: bool,
    bg: Color32,
) -> egui::Response {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font.clone(), fg);
    let size = vec2(
        ui.available_width().max(galley.size().x + 6.0),
        galley.size().y + 2.0,
    );
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    if highlighted {
        ui.painter().rect_filled(rect, 0.0, bg);
    } else if resp.hovered() {
        ui.painter().rect_filled(rect, 0.0, bg.gamma_multiply(0.5));
    }
    ui.painter().galley(rect.min + vec2(3.0, 1.0), galley, fg);
    resp
}

/// Scrolls the list to the highlighted entry once a key moved it there.
fn reveal(app: &mut GitkApp, resp: &egui::Response) {
    if std::mem::take(&mut app.files.reveal) {
        resp.scroll_to_me(None);
    }
}

fn patch_list(app: &mut GitkApp, ui: &mut Ui) {
    let font = super::main_font(&app.prefs);
    let fg = app.prefs.colors.fg;
    let sel_bg = app.prefs.colors.select_bg;
    // One entry is highlighted: the file at the top of the diff, as in gitk.
    let highlighted = app.highlighted_file();
    let names: Vec<String> = app
        .details
        .doc
        .diff
        .files
        .iter()
        .map(|f| f.path.clone())
        .collect();

    let resp = entry(ui, "Comments", &font, fg, highlighted.is_none(), sel_bg);
    if highlighted.is_none() {
        reveal(app, &resp);
    }
    if resp.clicked() {
        app.scroll_to_file(None);
    }
    let mut clicked = None;
    for (i, name) in names.iter().enumerate() {
        let resp = entry(ui, name, &font, fg, highlighted == Some(i), sel_bg);
        if highlighted == Some(i) {
            reveal(app, &resp);
        }
        if resp.clicked() {
            clicked = Some(i);
        }
        super::context_menu(&resp, |ui| file_menu(app, ui, name, true));
    }
    if let Some(i) = clicked {
        app.scroll_to_file(Some(i));
    }
}

fn tree_list(app: &mut GitkApp, ui: &mut Ui) {
    let font = super::main_font(&app.prefs);
    let fg = app.prefs.colors.fg;
    let sel_bg = app.prefs.colors.select_bg;
    let indent = font.size * 1.2;
    let mut toggle = None;
    let mut open_file = None;
    let entries = app.files.tree.clone();
    let mut hidden_below: Option<usize> = None;
    for e in &entries {
        if let Some(depth) = hidden_below {
            if e.depth > depth {
                continue;
            }
            hidden_below = None;
        }
        let name = e.path.rsplit('/').next().unwrap_or(&e.path);
        let open = e.is_dir && app.files.open_dirs.contains(&e.path);
        let label = if e.is_dir {
            format!("{} {name}/", if open { "▾" } else { "▸" })
        } else {
            format!("   {name}")
        };
        let selected = app.files.selected.as_deref() == Some(e.path.as_str());
        let resp = ui
            .horizontal(|ui| {
                ui.add_space(indent * e.depth as f32);
                entry(ui, &label, &font, fg, selected, sel_bg)
            })
            .inner;
        if selected {
            reveal(app, &resp);
        }
        if resp.clicked() {
            if e.is_dir {
                toggle = Some(e.path.clone());
            } else {
                open_file = Some(e.path.clone());
            }
        }
        if !e.is_dir {
            super::context_menu(&resp, |ui| file_menu(app, ui, &e.path, false));
        }
        if e.is_dir && !open {
            hidden_below = Some(e.depth);
        }
    }
    if let Some(dir) = toggle
        && !app.files.open_dirs.remove(&dir)
    {
        app.files.open_dirs.insert(dir);
    }
    if let Some(path) = open_file {
        app.show_file(path);
    }
}

/// gitk's `flist_menu`.
fn file_menu(app: &mut GitkApp, ui: &mut Ui, path: &str, in_patch: bool) {
    if ui.button("Highlight this too").clicked() {
        ui.close();
        app.highlight_path(path, false);
    }
    if ui.button("Highlight this only").clicked() {
        ui.close();
        app.highlight_path(path, true);
    }
    if ui
        .add_enabled(in_patch, egui::Button::new("External diff"))
        .clicked()
    {
        ui.close();
        app.external_diff(path);
    }
    if ui.button("Blame parent commit").clicked() {
        ui.close();
        app.blame_parent(path);
    }
    if ui.button("Copy path").clicked() {
        ui.close();
        ui.ctx().copy_text(path.to_owned());
    }
}
