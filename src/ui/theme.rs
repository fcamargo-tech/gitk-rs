//! The look of egui's widgets (buttons, text fields, menus, dialogs) in the
//! light and dark themes. The panes' own colours (commit list, diff, file
//! list) are the preferences' [`Colors`].

use eframe::egui::style::{Selection, WidgetVisuals};
use eframe::egui::{Color32, CornerRadius, Stroke, Style, Visuals};

use crate::settings::{Colors, Theme};

/// The accent colour of Windows and VS Code: the highlighted entry of menus
/// and drop-down lists (with white text), and the dark theme's focus.
pub const ACCENT: Color32 = Color32::from_rgb(0x00, 0x78, 0xd4);

/// Actions that destroy data, and error messages.
pub const DANGER: Color32 = Color32::from_rgb(0xc4, 0x2b, 0x1c);

/// Warning messages.
pub const WARNING: Color32 = Color32::from_rgb(0xd8, 0x8c, 0x00);

/// A button filled with the accent colour: at rest, under the pointer and
/// pressed.
#[must_use]
pub fn accent_states() -> [Color32; 3] {
    [
        ACCENT,
        Color32::from_rgb(0x1a, 0x86, 0xd9),
        Color32::from_rgb(0x00, 0x67, 0xb8),
    ]
}

/// A button for an action that destroys data, in the same states.
#[must_use]
pub fn danger_states() -> [Color32; 3] {
    [
        DANGER,
        Color32::from_rgb(0xd6, 0x3c, 0x2c),
        Color32::from_rgb(0xa8, 0x24, 0x17),
    ]
}

/// Text telling what is wrong (a field's problem), readable on the theme's
/// background.
#[must_use]
pub fn danger_text(dark: bool) -> Color32 {
    if dark {
        Color32::from_rgb(0xf1, 0x70, 0x70)
    } else {
        DANGER
    }
}

/// The widget visuals of `theme`, built around the interface colours of
/// `colors`.
#[must_use]
pub fn visuals(theme: Theme, colors: &Colors) -> Visuals {
    match theme {
        Theme::Light => light(colors),
        Theme::Dark => dark(colors),
    }
}

/// gitk's look: egui's light widgets on gitk's grey interface colour.
fn light(colors: &Colors) -> Visuals {
    let mut v = Visuals::light();
    v.panel_fill = colors.ui;
    v.window_fill = colors.ui;
    v.extreme_bg_color = colors.bg;
    v.text_edit_bg_color = Some(colors.bg);
    v.faint_bg_color = colors.select_bg;
    v.hyperlink_color = colors.link;
    v
}

/// A flat dark look modelled on VS Code's default theme, Dark Modern: dark
/// grey panels, slightly lighter fields and buttons, and blue for focus and
/// selection.
fn dark(colors: &Colors) -> Visuals {
    let rgb = Color32::from_rgb;
    let text = colors.fg;
    let bright = rgb(0xff, 0xff, 0xff);
    let field = rgb(0x31, 0x31, 0x31);
    let field_border = rgb(0x3c, 0x3c, 0x3c);
    let hover = rgb(0x3c, 0x3c, 0x3c);
    let corner_radius = CornerRadius::same(3);
    let widget = |fill: Color32, border: Stroke, fg: Stroke| WidgetVisuals {
        weak_bg_fill: fill,
        bg_fill: fill,
        bg_stroke: border,
        fg_stroke: fg,
        corner_radius,
        expansion: 0.0,
    };

    let mut v = Visuals::dark();
    v.panel_fill = colors.ui;
    v.window_fill = colors.bg;
    v.window_stroke = Stroke::new(1.0, rgb(0x45, 0x45, 0x45));
    v.window_corner_radius = CornerRadius::same(6);
    v.menu_corner_radius = CornerRadius::same(5);
    v.extreme_bg_color = colors.bg;
    v.text_edit_bg_color = Some(field);
    v.faint_bg_color = rgb(0x26, 0x26, 0x26);
    v.hyperlink_color = colors.link;
    v.selection = Selection {
        bg_fill: rgb(0x26, 0x4f, 0x78),
        stroke: Stroke::new(1.0, bright),
    };
    v.widgets.noninteractive = widget(
        colors.ui,
        Stroke::new(1.0, rgb(0x2b, 0x2b, 0x2b)),
        Stroke::new(1.0, text),
    );
    v.widgets.inactive = widget(
        field,
        Stroke::new(1.0, field_border),
        Stroke::new(1.0, text),
    );
    v.widgets.hovered = widget(
        hover,
        Stroke::new(1.0, rgb(0x5a, 0x5a, 0x5a)),
        Stroke::new(1.5, bright),
    );
    v.widgets.active = widget(
        rgb(0x45, 0x49, 0x4e),
        Stroke::new(1.0, ACCENT),
        Stroke::new(2.0, bright),
    );
    v.widgets.open = widget(field, Stroke::new(1.0, ACCENT), Stroke::new(1.0, text));
    v
}

/// The style of menus, context menus and drop-down lists: egui's menu style
/// with a clearly visible highlighted entry. egui's own hover colour is a
/// light grey, almost the same as gitk's grey menus.
pub fn menu_style(style: &mut Style) {
    eframe::egui::menu::menu_style(style);
    let w = &mut style.visuals.widgets;
    for v in [&mut w.hovered, &mut w.active, &mut w.open] {
        v.weak_bg_fill = ACCENT;
        v.bg_fill = ACCENT;
        v.fg_stroke.color = Color32::WHITE;
    }
}

/// The style of the menu bar's own buttons (File, Edit...): a subtle
/// highlight under the pointer and while their menu is open.
pub fn menu_bar_style(style: &mut Style) {
    eframe::egui::menu::menu_style(style);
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
