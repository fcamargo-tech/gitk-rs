//! The menu bar: File, Edit, View, Help (as in gitk).

use eframe::egui::{self, Button, Ui};

use crate::app::GitkApp;
use crate::settings::Theme;
use crate::ui::dialogs::{PrefsDialog, RefsDialog, ViewEditor};

/// The platform's name for the command modifier in shortcut hints.
pub fn cmd_key() -> &'static str {
    if cfg!(target_os = "macos") {
        "Cmd"
    } else {
        "Ctrl"
    }
}

/// A menu entry. The shortcut is in the label's colour, as in Tk's menus, so
/// that it stays readable on the highlighted entry.
fn item(ui: &mut Ui, label: &str, shortcut: &str) -> bool {
    let clicked = ui.add(Button::new(label).right_text(shortcut)).clicked();
    if clicked {
        ui.close();
    }
    clicked
}

/// A menu entry with a radio indicator, as in Tk's menus. (egui's radio
/// buttons have no highlighted background in a menu.)
fn radio_item(ui: &mut Ui, selected: bool, label: &str) -> bool {
    let mark = if selected { "●" } else { "○" };
    item(ui, &format!("{mark}  {label}"), "")
}

pub fn show(app: &mut GitkApp, ui: &mut Ui) {
    egui::MenuBar::new()
        .style(super::theme::menu_bar_style)
        .config(egui::menu::MenuConfig::new().style(super::theme::menu_style))
        .ui(ui, |ui| {
            ui.menu_button("File", |ui| {
                if item(ui, "Update", "F5") {
                    app.update_commits();
                }
                if item(ui, "Reload", "Shift-F5") {
                    app.update_commits();
                }
                if item(ui, "Reread references", "") {
                    app.reread_refs();
                }
                if item(ui, "List references", "F2") {
                    app.dialogs.refs = Some(RefsDialog::default());
                }
                ui.separator();
                let label = if app.stage.active {
                    "Close the staging view"
                } else {
                    "Stage and commit"
                };
                if item(ui, label, "") {
                    app.toggle_staging();
                }
                if item(ui, "Start git gui", "")
                    && let Err(e) = app.repo.spawn_detached("git", ["gui"])
                {
                    app.error(format!("Error starting git gui: {e}"));
                }
                ui.separator();
                if item(ui, "Quit", &format!("{}-Q", cmd_key())) {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
            ui.menu_button("Edit", |ui| {
                if item(ui, "Preferences", "") {
                    app.dialogs.prefs = Some(PrefsDialog::new(&app.prefs));
                }
            });
            ui.menu_button("View", |ui| {
                if item(ui, "New view...", "Shift-F4") {
                    app.dialogs.view_editor = Some(ViewEditor::new_view(app.views.len()));
                }
                let editable = app.cur_view > 0;
                if ui
                    .add_enabled(editable, Button::new("Edit view...").right_text("F4"))
                    .clicked()
                {
                    ui.close();
                    app.dialogs.view_editor =
                        Some(ViewEditor::edit(app.cur_view, &app.views[app.cur_view]));
                }
                if ui
                    .add_enabled(editable, Button::new("Delete view"))
                    .clicked()
                {
                    ui.close();
                    app.delete_view();
                }
                ui.separator();
                let mut chosen = None;
                for (i, v) in app.views.iter().enumerate() {
                    if radio_item(ui, app.cur_view == i, &v.name) {
                        chosen = Some(i);
                    }
                }
                if let Some(i) = chosen {
                    app.switch_view(i);
                }
                ui.separator();
                ui.menu_button("Theme", |ui| {
                    for (theme, label) in [(Theme::Light, "Light"), (Theme::Dark, "Dark")] {
                        if radio_item(ui, app.prefs.theme == theme, label) {
                            app.prefs.set_theme(theme);
                        }
                    }
                });
            });
            ui.menu_button("Help", |ui| {
                if item(ui, "About gitk", "") {
                    app.dialogs.about = true;
                }
                if item(ui, "Key bindings", "") {
                    app.dialogs.keys = true;
                }
                if item(ui, "Check for updates...", "") {
                    app.check_for_updates();
                }
            });
            if app.window.undecorated {
                let title = format!("gitk: {}", app.repo.display_name());
                super::title_bar::rest_of_menu_bar(ui, &title);
            }
        });
}
