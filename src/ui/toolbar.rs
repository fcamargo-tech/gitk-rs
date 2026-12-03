//! The two bars at the bottom of the upper pane.

use eframe::egui::{self, Align, Key, Layout, RichText, TextEdit, Ui};

use crate::app::GitkApp;
use crate::find::{FindField, FindType, MatchMode};

/// Ids of the entries that keep arrow-key navigation working while focused.
pub const SHA_ENTRY: &str = "gitk-sha-entry";
pub const FIND_ENTRY: &str = "gitk-find-entry";

/// "Commit ID: [....] ← →  Row n / m  status  progress".
pub fn commit_bar(app: &mut GitkApp, ui: &mut Ui) {
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        ui.label("Commit ID:");
        let mono = super::text_font(&app.prefs);
        let width = ui.ctx().fonts_mut(|f| f.glyph_width(&mono, '0')) * 42.0;
        let resp = ui.add(
            TextEdit::singleline(&mut app.sha_entry)
                .id(egui::Id::unique(SHA_ENTRY))
                .font(mono)
                .desired_width(width),
        );
        if app.focus_sha {
            app.focus_sha = false;
            resp.request_focus();
        }
        if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            app.goto_commit();
        }

        if ui
            .add_enabled(app.can_go_back(), egui::Button::new(" ← "))
            .on_hover_text("Go back in history (Left, z, h)")
            .clicked()
        {
            app.go_back();
        }
        if ui
            .add_enabled(app.can_go_forward(), egui::Button::new(" → "))
            .on_hover_text("Go forward in history (Right, x, l)")
            .clicked()
        {
            app.go_forward();
        }

        ui.add_space(8.0);
        ui.label("Row");
        let row = app.selected.map_or_default(|r| (r + 1).to_string());
        sunken(ui, &row, 60.0, Align::Max);
        ui.label("/");
        sunken(ui, &app.store.len().to_string(), 60.0, Align::Max);

        ui.add_space(8.0);
        let spinner = if app.loading { 120.0 } else { 0.0 };
        let width = (ui.available_width() - spinner).max(150.0);
        sunken(ui, &app.status, width, Align::Min);
        if app.loading {
            ui.add(egui::Spinner::new());
            ui.label(RichText::new(format!("{} commits", app.store.len())).weak());
        }
    });
}

/// A read-only, framed value of fixed width like gitk's sunken labels.
fn sunken(ui: &mut Ui, text: &str, width: f32, align: Align) {
    const PAD: f32 = 4.0;
    let height = ui.spacing().interact_size.y;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
    let visuals = ui.visuals();
    let painter = ui.painter_at(rect);
    painter.rect(
        rect,
        0.0,
        visuals.extreme_bg_color,
        visuals.widgets.noninteractive.bg_stroke,
        egui::StrokeKind::Inside,
    );
    let font = egui::TextStyle::Body.resolve(ui.style());
    let galley = painter.layout_no_wrap(text.to_owned(), font, visuals.text_color());
    let x = match align {
        Align::Max => rect.right() - PAD - galley.size().x,
        Align::Center => rect.center().x - galley.size().x / 2.0,
        Align::Min => rect.left() + PAD,
    };
    let y = rect.center().y - galley.size().y / 2.0;
    painter.galley(egui::pos2(x, y), galley, visuals.text_color());
}

/// "Find ↓ ↑ commit [type ▾] [....................] [Exact ▾] [All fields ▾]".
pub fn find_bar(app: &mut GitkApp, ui: &mut Ui) {
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        ui.label("Find");
        if ui
            .button(" ↓ ")
            .on_hover_text("Find next (downwards, earlier commits)")
            .clicked()
        {
            app.find_next(1);
        }
        if ui
            .button(" ↑ ")
            .on_hover_text("Find previous (upwards, later commits)")
            .clicked()
        {
            app.find_next(-1);
        }
        ui.label("commit");

        let mut changed = false;
        let before = app.find.kind;
        egui::ComboBox::from_id_salt("find_type")
            .selected_text(app.find.kind.label())
            .show_ui(ui, |ui| {
                for t in FindType::ALL {
                    ui.selectable_value(&mut app.find.kind, t, t.label());
                }
            });
        changed |= before != app.find.kind;

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let containing = app.find.kind == FindType::Containing;
            ui.add_enabled_ui(containing, |ui| {
                let before = app.find.field;
                egui::ComboBox::from_id_salt("find_field")
                    .selected_text(app.find.field.label())
                    .show_ui(ui, |ui| {
                        for f in FindField::ALL {
                            ui.selectable_value(&mut app.find.field, f, f.label());
                        }
                    });
                changed |= before != app.find.field;
                let before = app.find.mode;
                egui::ComboBox::from_id_salt("find_mode")
                    .selected_text(app.find.mode.label())
                    .show_ui(ui, |ui| {
                        for m in MatchMode::ALL {
                            ui.selectable_value(&mut app.find.mode, m, m.label());
                        }
                    });
                changed |= before != app.find.mode;
            });

            let mut edit = TextEdit::singleline(&mut app.find.query)
                .id(egui::Id::unique(FIND_ENTRY))
                .desired_width(ui.available_width());
            if let Some(err) = &app.find.error {
                edit = edit.text_color(ui.visuals().error_fg_color);
                let _ = err;
            }
            let resp = ui.add(edit);
            if app.focus_find {
                app.focus_find = false;
                resp.request_focus();
            }
            if let Some(err) = &app.find.error {
                resp.clone().on_hover_text(err.clone());
            }
            changed |= resp.changed();
            if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                if changed {
                    app.find_changed();
                    changed = false;
                }
                app.find_next(1);
                resp.request_focus();
            }
        });
        if changed {
            app.find_changed();
        }
    });
    ui.add_space(2.0);
}
