//! The one design of every dialog: a header with the title (after an icon,
//! for messages) and a close button, the content, and a footer band with the
//! buttons.
//!
//! ```text
//! ╭──────────────────────────────────────────────╮
//! │ (?) Title                                 ✕  │
//! │                                              │
//! │ content                                      │
//! │                                              │
//! ├──────────────────────────────────────────────┤
//! │ [Reverse]                 [Cancel] [ Create ]│
//! ╰──────────────────────────────────────────────╯
//! ```
//!
//! The buttons are in the platform's order. At the right of the footer are
//! the dialog's actions, its main action (highlighted) at the outer end and
//! Cancel next to it. On Windows, the main action comes first. Actions on
//! the content itself (Reverse, Refresh, Reset to defaults...) are at the
//! left. Enter chooses the main action (unless it destroys data), and Escape
//! or the close button cancels.
//!
//! Dialogs that ask for something are modal: they dim the window and keep
//! the keyboard. Tool windows (List references, the view editor, the key
//! bindings) stay open beside the main window.

use eframe::egui::{
    self, Align, Align2, Color32, Context, CornerRadius, FontFamily, FontId, Frame, Id, Key,
    Layout, Margin, Modifiers, Response, RichText, Sense, Stroke, Ui, UiBuilder, pos2, vec2,
};

use super::theme;

/// The corner radius of dialogs.
const RADIUS: u8 = 8;
/// The left and right margin of the header, content and footer.
const SIDE: i8 = 18;

/// How wide a dialog is (at the default font size; it grows with the font).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Width {
    /// Messages and confirmations.
    Narrow,
    /// Short forms.
    Normal,
    /// Forms with long fields, and the preferences.
    Wide,
}

impl Width {
    fn points(self, style: &egui::Style) -> f32 {
        let base = match self {
            Self::Narrow => 400.0,
            Self::Normal => 480.0,
            Self::Wide => 620.0,
        };
        let font = egui::TextStyle::Body.resolve(style).size;
        (base * font / 13.0).round()
    }
}

/// The icon before the title of a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Question,
    Warning,
    Error,
}

/// What a button does, which sets its look.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// The main action: highlighted, and Enter chooses it.
    Primary,
    /// A main action that destroys data: red, and only a click chooses it.
    Destructive,
    /// Any other action.
    Normal,
}

/// A button of the footer.
#[derive(Debug)]
pub struct Button<A> {
    label: String,
    action: Option<A>,
    role: Role,
    enabled: bool,
    hint: Option<String>,
    disabled_hint: Option<String>,
    /// At the left of the footer.
    leading: bool,
}

impl<A> Button<A> {
    pub fn enabled(&mut self, enabled: bool) -> &mut Self {
        self.enabled = enabled;
        self
    }

    /// The tooltip.
    pub fn hint(&mut self, text: impl Into<String>) -> &mut Self {
        self.hint = Some(text.into());
        self
    }

    /// The tooltip while the button is disabled: why it is.
    pub fn disabled_hint(&mut self, text: impl Into<String>) -> &mut Self {
        self.disabled_hint = Some(text.into());
        self
    }
}

/// The footer's buttons, which the content of a dialog lists.
#[derive(Debug)]
pub struct Footer<A> {
    buttons: Vec<Button<A>>,
}

impl<A> Default for Footer<A> {
    fn default() -> Self {
        Self {
            buttons: Vec::new(),
        }
    }
}

impl<A> Footer<A> {
    fn push(
        &mut self,
        label: String,
        action: Option<A>,
        role: Role,
        leading: bool,
    ) -> &mut Button<A> {
        self.buttons.push(Button {
            label,
            action,
            role,
            enabled: true,
            hint: None,
            disabled_hint: None,
            leading,
        });
        let last = self.buttons.len() - 1;
        &mut self.buttons[last]
    }

    /// The main action.
    pub fn primary(&mut self, label: impl Into<String>, action: A) -> &mut Button<A> {
        self.push(label.into(), Some(action), Role::Primary, false)
    }

    /// The main action, when it destroys data (discarding changes, a hard
    /// reset...).
    pub fn destructive(&mut self, label: impl Into<String>, action: A) -> &mut Button<A> {
        self.push(label.into(), Some(action), Role::Destructive, false)
    }

    /// Another action of the dialog, beside the main one.
    pub fn secondary(&mut self, label: impl Into<String>, action: A) -> &mut Button<A> {
        self.push(label.into(), Some(action), Role::Normal, false)
    }

    /// An action on the content itself, at the left of the footer.
    pub fn leading(&mut self, label: impl Into<String>, action: A) -> &mut Button<A> {
        self.push(label.into(), Some(action), Role::Normal, true)
    }

    /// The button that closes the dialog without doing anything ("Cancel",
    /// or "Close" in a dialog that only shows something).
    pub fn cancel(&mut self, label: impl Into<String>) -> &mut Button<A> {
        self.push(label.into(), None, Role::Normal, false)
    }

    /// The order of the buttons at the right, from left to right.
    fn trailing(&self) -> Vec<&Button<A>> {
        let mut main: Vec<&Button<A>> = self.buttons.iter().filter(|b| !b.leading).collect();
        // Cancel next to the main action, which is at the outer end (or,
        // on Windows, first).
        main.sort_by_key(|b| match (b.role, b.action.is_some()) {
            (Role::Normal, true) => 0,
            (Role::Normal, false) => 1,
            _ => 2,
        });
        if cfg!(windows) {
            let (main_actions, rest): (Vec<_>, Vec<_>) =
                main.into_iter().partition(|b| b.role != Role::Normal);
            main = main_actions;
            // OK, Cancel, then the other actions.
            let (cancel, others): (Vec<_>, Vec<_>) =
                rest.into_iter().partition(|b| b.action.is_none());
            main.extend(cancel);
            main.extend(others);
        }
        main
    }
}

/// How a dialog was answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome<A> {
    /// A button (or Enter, for the main action).
    Action(A),
    /// Cancel, the close button or Escape.
    Cancel,
}

/// A dialog, shown with [`Dialog::show`] in every frame it is open.
#[derive(Debug)]
pub struct Dialog<'a> {
    id: Id,
    title: &'a str,
    icon: Option<Icon>,
    width: Width,
    modal: bool,
    /// The default height, for dialogs whose size the user can change.
    resizable: Option<f32>,
}

impl<'a> Dialog<'a> {
    /// A dialog that keeps the keyboard and the mouse until answered.
    #[must_use]
    pub fn modal(id: &str, title: &'a str) -> Self {
        Self {
            id: Id::unique(("gitk-dialog", id)),
            title,
            icon: None,
            width: Width::Normal,
            modal: true,
            resizable: None,
        }
    }

    /// A window that stays open beside the main window.
    #[must_use]
    pub fn tool(id: &str, title: &'a str) -> Self {
        Self {
            modal: false,
            ..Self::modal(id, title)
        }
    }

    #[must_use]
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    #[must_use]
    pub fn width(mut self, width: Width) -> Self {
        self.width = width;
        self
    }

    /// The user can change the size; the content fills it.
    #[must_use]
    pub fn resizable(mut self, default_height: f32) -> Self {
        self.resizable = Some(default_height);
        self
    }

    /// Shows the dialog. `content` adds the content and lists the footer's
    /// buttons. Returns what the user chose this frame.
    pub fn show<A: Clone>(
        self,
        ctx: &Context,
        content: impl FnOnce(&mut Ui, &mut Footer<A>),
    ) -> Option<Outcome<A>> {
        let style = ctx.global_style();
        let colors = Palette::of(&style.visuals);
        let frame = Frame::new()
            .fill(colors.body)
            .stroke(style.visuals.window_stroke)
            .corner_radius(RADIUS)
            .shadow(style.visuals.window_shadow);
        let mut chrome = None;
        let (keys, layer) = if self.modal {
            let response = egui::Modal::new(self.id)
                .frame(frame)
                .backdrop_color(colors.backdrop)
                .show(ctx, |ui| chrome = Some(self.chrome(ui, &colors, content)));
            (
                response.is_top_modal && !response.any_popup_open,
                response.response.layer_id,
            )
        } else {
            let screen = ctx.content_rect();
            let mut window = egui::Window::new(self.title)
                .id(self.id)
                .title_bar(false)
                .frame(frame)
                .pivot(Align2::CENTER_CENTER)
                .default_pos(screen.center())
                .constrain(true);
            window = match self.resizable {
                Some(height) => window
                    .resizable(true)
                    .default_size(vec2(self.width.points(&style), height))
                    .min_size(vec2(320.0, 200.0)),
                None => window.resizable(false),
            };
            let response = window.show(ctx, |ui| chrome = Some(self.chrome(ui, &colors, content)));
            let layer = response.map_or(egui::LayerId::background(), |r| r.response.layer_id);
            let top = ctx.top_layer_id() == Some(layer)
                && ctx.memory(egui::Memory::top_modal_layer).is_none()
                && !egui::Popup::is_any_open(ctx);
            (top, layer)
        };
        let chrome = chrome?;
        if chrome.outcome.is_some() || !keys {
            return chrome.outcome;
        }
        // The keyboard. A tool window has it while one of its fields has
        // the focus (or nothing has).
        let focused = ctx.memory(egui::Memory::focused);
        let focus_inside = match focused {
            None => true,
            Some(id) => ctx.read_response(id).is_some_and(|r| r.layer_id == layer),
        };
        if !self.modal && !focus_inside {
            return None;
        }
        let press = |key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        if press(Key::Escape) {
            return Some(Outcome::Cancel);
        }
        // Enter in a multi-line field starts a new line, and on a focused
        // button it presses that button.
        if !chrome.enter_taken
            && !chrome.button_focused
            && (self.modal || focused.is_some())
            && let Some(action) = chrome.default
            && press(Key::Enter)
        {
            return Some(Outcome::Action(action));
        }
        None
    }

    fn chrome<A: Clone>(
        &self,
        ui: &mut Ui,
        colors: &Palette,
        content: impl FnOnce(&mut Ui, &mut Footer<A>),
    ) -> Chrome<A> {
        form_style(ui, colors);
        if self.resizable.is_none() {
            ui.set_width(self.width.points(ui.style()));
        }
        let closed = header(ui, self.title, self.icon);
        let margin = Margin {
            left: SIDE,
            right: SIDE,
            top: 4,
            bottom: 16,
        };
        let enter_key = enter_key_id();
        ui.data_mut(|d| d.remove_temp::<bool>(enter_key));
        // The forms of a dialog line up: their labels take the width of the
        // widest one (measured in the previous frame).
        let labels_key = self.id.with("label-width");
        let labels = ui.data(|d| d.get_temp::<f32>(labels_key)).unwrap_or(0.0);
        ui.data_mut(|d| {
            d.insert_temp(
                labels_id(),
                Labels {
                    width: labels,
                    widest: 0.0,
                },
            );
        });
        let chrome = self.body_and_footer(ui, colors, closed, margin, enter_key, content);
        let widest = ui
            .data(|d| d.get_temp::<Labels>(labels_id()))
            .map_or(0.0, |l| l.widest);
        if (widest - labels).abs() > 0.1 {
            ui.data_mut(|d| d.insert_temp(labels_key, widest));
            ui.ctx().request_repaint();
        }
        chrome
    }

    fn body_and_footer<A: Clone>(
        &self,
        ui: &mut Ui,
        colors: &Palette,
        closed: bool,
        margin: Margin,
        enter_key: Id,
        content: impl FnOnce(&mut Ui, &mut Footer<A>),
    ) -> Chrome<A> {
        let mut footer = Footer::default();
        if self.resizable.is_some() {
            // Fill the window: the footer at the bottom, the content above
            // it (as tall as the footer was in the previous frame). Neither
            // may reach past the window, which would grow to hold them,
            // and again in the next frame.
            let footer_key = self.id.with("footer-height");
            let footer_h = ui.data(|d| d.get_temp::<f32>(footer_key)).unwrap_or(52.0);
            let area = ui.available_rect_before_wrap();
            let mut body = area;
            body.max.y = (area.max.y - footer_h).max(area.min.y + 40.0);
            let mut body_ui = ui.new_child(UiBuilder::new().max_rect(body));
            Frame::NONE.inner_margin(margin).show(&mut body_ui, |ui| {
                ui.set_min_size(ui.available_size());
                content(ui, &mut footer);
            });
            let mut footer_ui = ui.new_child(
                UiBuilder::new()
                    .max_rect(area)
                    .layout(Layout::bottom_up(Align::Min)),
            );
            let shown = footer_band(&mut footer_ui, colors, &footer);
            // Content that does not fit makes the window larger, once.
            ui.advance_cursor_after_rect(area.union(body_ui.min_rect()));
            if (shown.height - footer_h).abs() > 0.5 {
                ui.data_mut(|d| d.insert_temp(footer_key, shown.height));
                ui.ctx().request_repaint();
            }
            Chrome::new(closed, ui, enter_key, &footer, shown)
        } else {
            Frame::NONE
                .inner_margin(margin)
                .show(ui, |ui| content(ui, &mut footer));
            let shown = footer_band(ui, colors, &footer);
            Chrome::new(closed, ui, enter_key, &footer, shown)
        }
    }
}

/// What happened in the dialog's frame.
struct Chrome<A> {
    outcome: Option<Outcome<A>>,
    /// The main action, for Enter.
    default: Option<A>,
    button_focused: bool,
    enter_taken: bool,
}

impl<A: Clone> Chrome<A> {
    fn new(closed: bool, ui: &Ui, enter_key: Id, footer: &Footer<A>, shown: Shown<A>) -> Self {
        let outcome = if closed {
            Some(Outcome::Cancel)
        } else {
            shown.clicked
        };
        let default = footer
            .buttons
            .iter()
            .find(|b| b.role == Role::Primary && b.enabled)
            .and_then(|b| b.action.clone());
        Self {
            outcome,
            default,
            button_focused: shown.focused,
            enter_taken: ui.data(|d| d.get_temp::<bool>(enter_key)).unwrap_or(false),
        }
    }
}

fn enter_key_id() -> Id {
    Id::unique("gitk-dialog-enter-taken")
}

/// Call when a multi-line field of a dialog has the focus: Enter starts a
/// new line in it instead of choosing the main action.
pub fn enter_inserts_newline(ui: &Ui, field: &Response) {
    if field.has_focus() {
        ui.data_mut(|d| d.insert_temp(enter_key_id(), true));
    }
}

/// The colours of dialogs, from the theme's.
struct Palette {
    body: Color32,
    footer: Color32,
    border: Color32,
    backdrop: Color32,
    dark: bool,
}

impl Palette {
    fn of(visuals: &egui::Visuals) -> Self {
        if visuals.dark_mode {
            Self {
                body: visuals.window_fill,
                footer: visuals.panel_fill,
                border: visuals.window_stroke.color,
                backdrop: Color32::from_black_alpha(110),
                dark: true,
            }
        } else {
            // A white page with a grey band of buttons, as on Windows 11 and
            // in GNOME; gitk's grey is the band's.
            let body = visuals.extreme_bg_color;
            Self {
                body,
                footer: body.lerp_to_gamma(visuals.panel_fill, 0.45),
                border: visuals.widgets.noninteractive.bg_stroke.color,
                backdrop: Color32::from_black_alpha(70),
                dark: false,
            }
        }
    }
}

/// The look of fields and buttons on a dialog: framed, so that white fields
/// show on the white page of the light theme.
fn form_style(ui: &mut Ui, colors: &Palette) {
    if colors.dark {
        return;
    }
    let border = Stroke::new(1.0, Color32::from_gray(0xbc));
    let w = &mut ui.visuals_mut().widgets;
    w.inactive.bg_stroke = border;
    w.inactive.weak_bg_fill = Color32::from_gray(0xf3);
    w.inactive.bg_fill = Color32::from_gray(0xf3);
    w.hovered.weak_bg_fill = Color32::from_gray(0xe8);
    w.hovered.bg_fill = Color32::from_gray(0xe8);
    w.hovered.bg_stroke = Stroke::new(1.0, Color32::from_gray(0x9a));
    for v in [&mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
        v.corner_radius = CornerRadius::same(4);
    }
}

/// The title row; returns whether the close button was clicked.
fn header(ui: &mut Ui, title: &str, icon: Option<Icon>) -> bool {
    let mut closed = false;
    Frame::NONE
        .inner_margin(Margin {
            left: SIDE,
            right: 10,
            top: 12,
            bottom: 10,
        })
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let size = egui::TextStyle::Body.resolve(ui.style()).size;
                if let Some(icon) = icon {
                    icon_badge(ui, icon, (size * 1.6).round());
                    ui.add_space(4.0);
                }
                let font = FontId::new((size * 1.15).round(), FontFamily::Name(super::BOLD.into()));
                let color = ui.visuals().strong_text_color();
                ui.add(
                    egui::Label::new(RichText::new(title).font(font).color(color))
                        .selectable(false),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    closed = close_button(ui).clicked();
                });
            });
        });
    closed
}

/// A round badge with a symbol, coloured by the kind of message.
fn icon_badge(ui: &mut Ui, icon: Icon, size: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    let (fill, glyph) = match icon {
        Icon::Question => (theme::ACCENT, "?"),
        Icon::Warning => (theme::WARNING, "!"),
        Icon::Error => (theme::DANGER, "!"),
    };
    let painter = ui.painter();
    painter.circle_filled(rect.center(), size / 2.0, fill);
    let font = FontId::new(size * 0.62, FontFamily::Name(super::BOLD.into()));
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        glyph,
        font,
        Color32::WHITE,
    );
}

/// The ✕ at the right of the header.
fn close_button(ui: &mut Ui) -> Response {
    let side = ui.spacing().interact_size.y + 2.0;
    let (rect, response) = ui.allocate_exact_size(vec2(side, side), Sense::click());
    let response = response.on_hover_text("Close (Esc)");
    let visuals = ui.style().interact(&response);
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, 4, ui.visuals().widgets.hovered.weak_bg_fill);
    }
    let c = rect.center();
    let r = side * 0.18;
    let stroke = Stroke::new(1.3, visuals.fg_stroke.color);
    ui.painter()
        .line_segment([pos2(c.x - r, c.y - r), pos2(c.x + r, c.y + r)], stroke);
    ui.painter()
        .line_segment([pos2(c.x - r, c.y + r), pos2(c.x + r, c.y - r)], stroke);
    response
}

/// What the footer did.
struct Shown<A> {
    clicked: Option<Outcome<A>>,
    /// A button has the keyboard focus.
    focused: bool,
    height: f32,
}

fn footer_band<A: Clone>(ui: &mut Ui, colors: &Palette, footer: &Footer<A>) -> Shown<A> {
    let mut clicked = None;
    let mut focused = false;
    let r = RADIUS - 1;
    let response = Frame::new()
        .fill(colors.footer)
        .corner_radius(CornerRadius {
            nw: 0,
            ne: 0,
            sw: r,
            se: r,
        })
        .inner_margin(Margin::symmetric(SIDE, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let mut add = |ui: &mut Ui, b: &Button<A>| {
                    let resp = footer_button(ui, b);
                    focused |= resp.has_focus();
                    if resp.clicked() {
                        clicked = Some(match &b.action {
                            Some(a) => Outcome::Action(a.clone()),
                            None => Outcome::Cancel,
                        });
                    }
                };
                for b in footer.buttons.iter().filter(|b| b.leading) {
                    add(ui, b);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    for b in footer.trailing().into_iter().rev() {
                        add(ui, b);
                    }
                });
            });
        })
        .response;
    let rect = response.rect;
    ui.painter()
        .hline(rect.x_range(), rect.top(), Stroke::new(1.0, colors.border));
    Shown {
        clicked,
        focused,
        height: rect.height(),
    }
}

fn footer_button<A>(ui: &mut Ui, b: &Button<A>) -> Response {
    let min = vec2(
        (ui.spacing().interact_size.x * 1.6).max(84.0),
        ui.spacing().interact_size.y + 8.0,
    );
    let response = ui
        .scope(|ui| {
            ui.spacing_mut().button_padding = vec2(14.0, 4.0);
            let filled = match b.role {
                Role::Primary => Some(theme::accent_states()),
                Role::Destructive => Some(theme::danger_states()),
                Role::Normal => None,
            };
            if let Some([rest, hover, pressed]) = filled {
                let w = &mut ui.visuals_mut().widgets;
                for (v, fill) in [
                    (&mut w.inactive, rest),
                    (&mut w.hovered, hover),
                    (&mut w.active, pressed),
                ] {
                    v.weak_bg_fill = fill;
                    v.bg_fill = fill;
                    v.bg_stroke = Stroke::new(1.0, fill);
                    v.fg_stroke.color = Color32::WHITE;
                }
            }
            ui.add_enabled(b.enabled, egui::Button::new(b.label.as_str()).min_size(min))
        })
        .inner;
    let response = match &b.hint {
        Some(hint) => response.on_hover_text(hint),
        None => response,
    };
    match &b.disabled_hint {
        Some(hint) => response.on_disabled_hover_text(hint),
        None => response,
    }
}

// --------------------------------------------------------------------------
// Pieces of dialog content

/// The width of the labels of a dialog's forms.
#[derive(Debug, Clone, Copy)]
struct Labels {
    /// The width of the label column.
    width: f32,
    /// The widest label of this frame.
    widest: f32,
}

fn labels_id() -> Id {
    Id::unique("gitk-dialog-labels")
}

/// The space between a form's labels and its fields.
const LABEL_GAP: f32 = 14.0;

/// A form: labels in a column at the left, fields filling the rest. All
/// forms of a dialog have their fields at the same place.
pub fn form(ui: &mut Ui, id: &str, add_rows: impl FnOnce(&mut Ui)) {
    let labels = ui.data(|d| d.get_temp::<Labels>(labels_id()));
    egui::Grid::new(("gitk-form", id))
        .num_columns(2)
        .spacing([LABEL_GAP, 10.0])
        .min_col_width(labels.map_or(0.0, |l| l.width))
        .show(ui, add_rows);
}

/// The label of a form row.
pub fn label(ui: &mut Ui, text: &str) {
    let width = ui
        .add(egui::Label::new(text).selectable(false))
        .rect
        .width();
    ui.data_mut(|d| {
        if let Some(mut labels) = d.get_temp::<Labels>(labels_id()) {
            labels.widest = labels.widest.max(width);
            d.insert_temp(labels_id(), labels);
        }
    });
}

/// Content under a form's fields (a group of check boxes, say), lined up
/// with them.
pub fn indented(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    let labels = ui.data(|d| d.get_temp::<Labels>(labels_id()));
    ui.horizontal(|ui| {
        ui.add_space(labels.map_or(0.0, |l| l.width) + LABEL_GAP - ui.spacing().item_spacing.x);
        ui.vertical(add);
    });
}

/// A scroll area for a dialog's long content, with room for its scroll bar
/// at the right.
pub fn scroll(ui: &mut Ui, max_height: Option<f32>, add: impl FnOnce(&mut Ui)) {
    let mut area = egui::ScrollArea::vertical().auto_shrink([false, max_height.is_some()]);
    if let Some(h) = max_height {
        area = area.max_height(h);
    }
    area.show(ui, |ui| {
        Frame::NONE
            .inner_margin(Margin {
                right: 14,
                ..Margin::ZERO
            })
            .show(ui, add);
    });
}

/// A section heading.
pub fn section(ui: &mut Ui, title: &str) {
    ui.add_space(8.0);
    ui.add(egui::Label::new(RichText::new(title).strong()).selectable(false));
    ui.add_space(2.0);
}

/// An explanation under a field, in the weak text colour.
pub fn note(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).small().weak());
}

/// What is wrong with a field.
pub fn problem(ui: &mut Ui, text: &str) {
    ui.label(
        RichText::new(text)
            .small()
            .color(theme::danger_text(ui.visuals().dark_mode)),
    );
}

/// A commit id (or any other value to read and copy), in a framed
/// read-only field.
pub fn value(ui: &mut Ui, text: &str) {
    let mut s = text.to_owned();
    ui.add(
        egui::TextEdit::singleline(&mut s)
            .font(egui::TextStyle::Monospace)
            .desired_width(f32::INFINITY),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(footer: &Footer<u8>) -> Vec<&str> {
        footer.trailing().iter().map(|b| b.label.as_str()).collect()
    }

    #[test]
    fn main_action_is_at_the_outer_end() {
        let mut f = Footer::default();
        f.primary("OK", 0);
        f.cancel("Cancel");
        f.secondary("Apply", 1);
        f.leading("Reset", 2);
        if cfg!(windows) {
            assert_eq!(labels(&f), ["OK", "Cancel", "Apply"]);
        } else {
            assert_eq!(labels(&f), ["Apply", "Cancel", "OK"]);
        }
    }
}
