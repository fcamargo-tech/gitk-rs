//! The egui user interface. The layout follows gitk:
//!
//! ```text
//! ┌ File Edit View Help ─────────────────────────────────────────────┐
//! │ graph + headline              │ author          │ date           │
//! │ ...                           │                 │                │
//! │ Commit ID: [.........] ← →  Row 1 / 345   [status / progress]    │
//! │ Find ↓ ↑ commit [containing: ▾] [..........] [Exact ▾][All ▾]    │
//! ├──────────────────────────────────────────────┬───────────────────┤
//! │ Search [.............]                       │ (•) Patch ( ) Tree│
//! │ (•)Diff ( )Old ( )New  Lines of context [3] … │ Comments          │
//! │ Author: ...                                  │ src/main.rs       │
//! │ ---------- src/main.rs ----------            │ ...               │
//! └──────────────────────────────────────────────┴───────────────────┘
//! ```

pub mod commit_list;
pub mod details_view;
pub mod dialogs;
pub mod files;
pub mod keys;
pub mod menu;
pub mod toolbar;

use std::hash::{Hash as _, Hasher as _};
use std::sync::Arc;

use eframe::egui::{self, Color32, FontData, FontDefinitions, FontFamily, FontId, TextStyle};

use crate::app::GitkApp;
use crate::settings::{Prefs, Theme};

/// Font family names registered by [`install_fonts`].
const BOLD: &str = "gitk-bold";
const MONO_BOLD: &str = "gitk-mono-bold";

/// Registers the bundled `DejaVu` fonts (regular and bold, proportional and
/// monospace), keeping egui's defaults as fallbacks (emoji, symbols, CJK...).
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let data: [(&str, &'static [u8]); 4] = [
        (
            "DejaVuSans",
            include_bytes!("../../assets/fonts/DejaVuSans.ttf"),
        ),
        (
            "DejaVuSans-Bold",
            include_bytes!("../../assets/fonts/DejaVuSans-Bold.ttf"),
        ),
        (
            "DejaVuSansMono",
            include_bytes!("../../assets/fonts/DejaVuSansMono.ttf"),
        ),
        (
            "DejaVuSansMono-Bold",
            include_bytes!("../../assets/fonts/DejaVuSansMono-Bold.ttf"),
        ),
    ];
    for (name, bytes) in data {
        fonts
            .font_data
            .insert(name.to_owned(), Arc::new(FontData::from_static(bytes)));
    }
    let prop = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let mono = fonts
        .families
        .get(&FontFamily::Monospace)
        .cloned()
        .unwrap_or_default();
    let with = |first: &[&str], rest: &[String]| -> Vec<String> {
        first
            .iter()
            .map(|s| (*s).to_owned())
            .chain(rest.iter().cloned())
            .collect()
    };
    fonts
        .families
        .insert(FontFamily::Proportional, with(&["DejaVuSans"], &prop));
    fonts
        .families
        .insert(FontFamily::Monospace, with(&["DejaVuSansMono"], &mono));
    fonts.families.insert(
        FontFamily::Name(BOLD.into()),
        with(&["DejaVuSans-Bold", "DejaVuSans"], &prop),
    );
    fonts.families.insert(
        FontFamily::Name(MONO_BOLD.into()),
        with(&["DejaVuSansMono-Bold", "DejaVuSansMono"], &mono),
    );
    ctx.set_fonts(fonts);
}

/// gitk's "mainfont": the commit list.
#[must_use]
pub fn main_font(prefs: &Prefs) -> FontId {
    FontId::proportional(prefs.main_font_size)
}

#[must_use]
pub fn main_font_bold(prefs: &Prefs) -> FontId {
    FontId::new(prefs.main_font_size, FontFamily::Name(BOLD.into()))
}

/// gitk's "textfont": the details pane.
#[must_use]
pub fn text_font(prefs: &Prefs) -> FontId {
    FontId::monospace(prefs.text_font_size)
}

#[must_use]
pub fn text_font_bold(prefs: &Prefs) -> FontId {
    FontId::new(prefs.text_font_size, FontFamily::Name(MONO_BOLD.into()))
}

/// Applies fonts sizes, theme and colours from the preferences when they
/// change.
fn apply_style(app: &mut GitkApp, ctx: &egui::Context) {
    let mut h = std::hash::DefaultHasher::new();
    app.prefs.ui_font_size.to_bits().hash(&mut h);
    app.prefs.text_font_size.to_bits().hash(&mut h);
    (app.prefs.theme as u8).hash(&mut h);
    let c = &app.prefs.colors;
    for col in [c.ui, c.bg, c.fg, c.select_bg] {
        col.to_array().hash(&mut h);
    }
    let key = h.finish();
    if app.style_key == Some(key) {
        return;
    }
    app.style_key = Some(key);

    let (theme, egui_theme) = match app.prefs.theme {
        Theme::Light => (egui::ThemePreference::Light, egui::Theme::Light),
        Theme::Dark => (egui::ThemePreference::Dark, egui::Theme::Dark),
    };
    ctx.set_theme(theme);
    let ui_size = app.prefs.ui_font_size;
    let text_size = app.prefs.text_font_size;
    let colors = app.prefs.colors.clone();
    ctx.all_styles_mut(|style| {
        style.text_styles = [
            (TextStyle::Small, FontId::proportional(ui_size * 0.85)),
            (TextStyle::Body, FontId::proportional(ui_size)),
            (TextStyle::Button, FontId::proportional(ui_size)),
            (TextStyle::Heading, FontId::proportional(ui_size * 1.3)),
            (TextStyle::Monospace, FontId::monospace(text_size)),
        ]
        .into();
        style.spacing.item_spacing = egui::vec2(6.0, 4.0);
        style.spacing.button_padding = egui::vec2(6.0, 2.0);
    });
    ctx.style_mut_of(egui_theme, |style| {
        let v = &mut style.visuals;
        v.panel_fill = colors.ui;
        v.window_fill = colors.ui;
        v.extreme_bg_color = colors.bg;
        v.text_edit_bg_color = Some(colors.bg);
        v.override_text_color = None;
        v.faint_bg_color = colors.select_bg;
    });
}

/// Background of the highlighted entry in menus and drop-down lists (white
/// text), the accent colour of Windows and VS Code.
const MENU_HIGHLIGHT: Color32 = Color32::from_rgb(0x00, 0x78, 0xd4);

/// The style of menus, context menus and drop-down lists: egui's menu style
/// with a clearly visible highlighted entry. egui's own hover colour is a
/// light grey, almost the same as gitk's grey menus.
pub fn menu_style(style: &mut egui::Style) {
    egui::menu::menu_style(style);
    let w = &mut style.visuals.widgets;
    for v in [&mut w.hovered, &mut w.active, &mut w.open] {
        v.weak_bg_fill = MENU_HIGHLIGHT;
        v.bg_fill = MENU_HIGHLIGHT;
        v.fg_stroke.color = Color32::WHITE;
    }
}

/// The style of the menu bar's own buttons (File, Edit...): a subtle
/// highlight under the pointer and while their menu is open.
fn menu_bar_style(style: &mut egui::Style) {
    egui::menu::menu_style(style);
    let fill = if style.visuals.dark_mode {
        Color32::from_rgb(0x2e, 0x30, 0x31)
    } else {
        Color32::from_gray(0xc4)
    };
    let w = &mut style.visuals.widgets;
    for v in [&mut w.hovered, &mut w.active, &mut w.open] {
        v.weak_bg_fill = fill;
        v.bg_fill = fill;
    }
}

/// Shows a context menu (in [`menu_style`]) when `response` is
/// secondary-clicked.
pub fn context_menu(response: &egui::Response, add_contents: impl FnOnce(&mut egui::Ui)) {
    egui::Popup::context_menu(response)
        .style(menu_style)
        .show(add_contents);
}

/// A drop-down list whose popup is in [`menu_style`].
pub fn combo_box<'a>(id_salt: &str, selected_text: &'a str) -> egui::ComboBox<'a> {
    egui::ComboBox::from_id_salt(id_salt)
        .selected_text(selected_text)
        .popup_style(menu_style.into())
}

/// Paints a full-width background so a pane matches gitk's white canvases.
fn pane_frame(prefs: &Prefs) -> egui::Frame {
    egui::Frame::new().fill(prefs.colors.bg)
}

/// A subtle separator colour for the current theme.
fn separator_color(ui: &egui::Ui) -> Color32 {
    ui.visuals().widgets.noninteractive.bg_stroke.color
}

impl eframe::App for GitkApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.process_messages();
        let ctx = ui.ctx().clone();
        apply_style(self, &ctx);
        keys::handle(self, &ctx);

        let total = ui.available_rect_before_wrap();
        egui::Panel::top("menu_bar").show(ui, |ui| menu::show(self, ui));
        egui::Panel::top("upper")
            .resizable(true)
            .default_size(total.height() * 0.45)
            .min_size(120.0)
            .frame(egui::Frame::new().fill(self.prefs.colors.ui))
            .show(ui, |ui| {
                egui::Panel::bottom("find_bar")
                    .show_separator_line(false)
                    .show(ui, |ui| toolbar::find_bar(self, ui));
                egui::Panel::bottom("commit_bar")
                    .show_separator_line(false)
                    .show(ui, |ui| toolbar::commit_bar(self, ui));
                egui::CentralPanel::no_frame().show(ui, |ui| commit_list::show(self, ui));
            });
        egui::Panel::right("file_list")
            .resizable(true)
            .default_size(total.width() * 0.3)
            .min_size(120.0)
            .show(ui, |ui| files::show(self, ui));
        egui::CentralPanel::default().show(ui, |ui| details_view::show(self, ui));

        dialogs::show(self, &ctx);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        self.save_state(storage);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.cleanup();
    }
}
