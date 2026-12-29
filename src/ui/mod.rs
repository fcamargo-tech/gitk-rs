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
pub mod dialog;
pub mod dialogs;
pub mod files;
pub mod hscroll;
pub mod keys;
pub mod menu;
pub mod split_view;
pub mod staging;
pub mod theme;
pub mod title_bar;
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

/// The window's icon: the 128-pixel one of those installed for the desktop.
/// `None` if this build has none, as a checkout without Git LFS has the
/// icon's LFS pointer file instead of the picture.
#[must_use]
pub fn window_icon() -> Option<egui::IconData> {
    let png = include_bytes!("../../assets/icons/hicolor/128x128/apps/gitk-rs.png");
    eframe::icon_data::from_png_bytes(png)
        .inspect_err(|e| log::info!("no window icon: {e}"))
        .ok()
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

/// Seconds after the start by which Windows has shown the window.
#[cfg(windows)]
const WINDOW_THEME_SETTLES: f64 = 1.5;

/// Gives the window frame the `theme`, where the platform draws it in the
/// window's theme (Windows, Wayland, some X11 window managers; see
/// `title_bar` for WSLg).
fn set_window_theme(theme: Theme, ctx: &egui::Context) {
    ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(match theme {
        Theme::Light => egui::SystemTheme::Light,
        Theme::Dark => egui::SystemTheme::Dark,
    }));
}

/// Applies fonts sizes, theme and colours from the preferences when they
/// change.
fn apply_style(app: &mut GitkApp, ctx: &egui::Context) {
    let mut h = std::hash::DefaultHasher::new();
    app.prefs.ui_font_size.to_bits().hash(&mut h);
    app.prefs.text_font_size.to_bits().hash(&mut h);
    (app.prefs.theme as u8).hash(&mut h);
    let c = &app.prefs.colors;
    for col in [c.ui, c.bg, c.fg, c.select_bg, c.link] {
        col.to_array().hash(&mut h);
    }
    let key = h.finish();
    // On Windows, the title bar takes Windows' theme again as the window
    // shows, at a moment that varies: so it gets the window's on every frame
    // of the first moments. (winit also gives it Windows' theme on each
    // WM_SETTINGCHANGE, as after a change to the PATH. The window's theme
    // then only half returns, with dark text on the dark bar, so the title
    // bar is left in Windows' theme then.)
    #[cfg(windows)]
    if ctx.input(|i| i.time) < WINDOW_THEME_SETTLES {
        set_window_theme(app.prefs.theme, ctx);
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    }
    if app.style_key == Some(key) {
        return;
    }
    app.style_key = Some(key);

    let (theme, egui_theme) = match app.prefs.theme {
        Theme::Light => (egui::ThemePreference::Light, egui::Theme::Light),
        Theme::Dark => (egui::ThemePreference::Dark, egui::Theme::Dark),
    };
    ctx.set_theme(theme);
    set_window_theme(app.prefs.theme, ctx);
    let ui_size = app.prefs.ui_font_size;
    let text_size = app.prefs.text_font_size;
    let visuals = theme::visuals(app.prefs.theme, &app.prefs.colors);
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
        // No animations, as in gitk. Each animation frame redraws the whole
        // window (and under WSLg sends it to Windows): fading scroll bars
        // alone took a dozen or more frames whenever the pointer entered
        // the window or its size changed, which made resizing stutter.
        style.animation_time = 0.0;
    });
    ctx.style_mut_of(egui_theme, |style| style.visuals = visuals);
}

/// Shows a context menu (in [`theme::menu_style`]) when `response` is
/// secondary-clicked.
pub fn context_menu(response: &egui::Response, add_contents: impl FnOnce(&mut egui::Ui)) {
    egui::Popup::context_menu(response)
        .style(theme::menu_style)
        .show(add_contents);
}

/// A drop-down list whose popup is in [`theme::menu_style`].
pub fn combo_box<'a>(id_salt: &str, selected_text: &'a str) -> egui::ComboBox<'a> {
    egui::ComboBox::from_id_salt(id_salt)
        .selected_text(selected_text)
        .popup_style(theme::menu_style.into())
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
        staging::keys(self, &ctx);
        keys::handle(self, &ctx);

        // (Not inside `ctx.input`: egui's context lock is not reentrant.)
        let pixels_per_point = ctx.pixels_per_point();
        let viewport = ctx.input(|i| i.viewport().clone());
        if let Some(pos) = self.window.misplaced(&viewport, pixels_per_point) {
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos));
        }
        if self.window.min_size_outdated(&viewport) {
            ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(
                crate::placement::MIN_SIZE.into(),
            ));
        }
        if self.window.maximize_now(&viewport) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
        } else if self.window.maximizing() {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
        self.window.observe_window(&viewport, pixels_per_point);
        if self.window.hide_on_close && viewport.close_requested() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        }
        // egui's root `Ui` covers the rim too.
        let mut inside_rim;
        let ui = if self.window.rim {
            title_bar::paint_window(ui);
            let window = ctx.content_rect();
            inside_rim = ui.new_child(egui::UiBuilder::new().max_rect(window));
            inside_rim.set_clip_rect(window);
            &mut inside_rim
        } else {
            ui
        };
        let total = ui.available_rect_before_wrap();
        // The panes keep their share of the window when its size changes.
        let forced = self.window.pane_sizes(total.size());
        let mut menu_bar = egui::Panel::top("menu_bar");
        if self.window.undecorated {
            menu_bar = menu_bar.frame(title_bar::frame(ui.style()));
        }
        menu_bar.show(ui, |ui| menu::show(self, ui));
        if self.window.undecorated && viewport.maximized != Some(true) {
            // Clear of the window's edges, which resize it.
            let body = title_bar::inset(ui.available_rect_before_wrap());
            ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
                panes(self, ui, total, forced);
            });
        } else {
            panes(self, ui, total, forced);
        }
        dialogs::show(self, &ctx);
        if self.window.undecorated {
            title_bar::window_edges(&ctx, ui.visuals().dark_mode);
        }
        // The window shows once this first frame is painted.
        #[cfg(any(unix, windows))]
        if std::mem::take(&mut self.report_ready) {
            crate::detach::report_ready();
        }
    }

    /// The interface colour, under the panes (around them when gitk-rs
    /// draws the title bar), or the rim's, the window's being painted on it.
    /// eframe's default is nearly black.
    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        if self.window.rim {
            title_bar::RIM_FILL
        } else {
            visuals.panel_fill.to_normalized_gamma_f32()
        }
    }

    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        if self.window.rim {
            title_bar::exclude_rim(raw_input);
        }
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        self.save_state(storage);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.cleanup();
        crate::app::exit_soon();
    }
}

/// The panes below the menu bar. `total`: the window's area, of which the
/// panes keep their share (`forced`, when it changed).
fn panes(app: &mut GitkApp, ui: &mut egui::Ui, total: egui::Rect, forced: Option<(f32, f32)>) {
    let mut upper = egui::Panel::top("upper")
        .resizable(true)
        .default_size(total.height() * 0.45)
        .min_size(120.0)
        .frame(egui::Frame::new().fill(app.prefs.colors.ui));
    let mut files = egui::Panel::right("file_list")
        .resizable(true)
        .default_size(total.width() * 0.3)
        .min_size(120.0);
    if let Some((height, width)) = forced {
        upper = upper.exact_size(height);
        files = files.exact_size(width);
    }
    let upper_height = upper
        .show(ui, |ui| {
            egui::Panel::bottom("find_bar")
                .show_separator_line(false)
                .show(ui, |ui| toolbar::find_bar(app, ui));
            egui::Panel::bottom("commit_bar")
                .show_separator_line(false)
                .show(ui, |ui| toolbar::commit_bar(app, ui));
            egui::CentralPanel::no_frame().show(ui, |ui| commit_list::show(app, ui));
        })
        .response
        .rect
        .height();
    let files_width = files
        .show(ui, |ui| {
            if app.stage.active {
                staging::file_lists(app, ui);
            } else {
                files::show(app, ui);
            }
        })
        .response
        .rect
        .width();
    if forced.is_none() {
        app.window
            .observe_panes(total.size(), upper_height, files_width);
    }
    if app.stage.active {
        egui::Panel::bottom("commit_panel")
            .resizable(true)
            .default_size(total.height() * 0.2)
            .min_size(110.0)
            .show(ui, |ui| staging::commit_panel(app, ui));
    }
    // The bottom margin of the side panels, so that the diff ends level
    // with the file list.
    let details = egui::Frame::central_panel(ui.style()).inner_margin(egui::Margin {
        bottom: 2,
        ..egui::Margin::same(8)
    });
    egui::CentralPanel::default()
        .frame(details)
        .show(ui, |ui| details_view::show(app, ui));
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_window_icon_is_a_picture() {
        // It is not if the checkout lacks Git LFS (see `window_icon`).
        let icon = super::window_icon().expect("the icon is a PNG: is Git LFS installed?");
        assert_eq!((icon.width, icon.height), (128, 128));
    }
}
