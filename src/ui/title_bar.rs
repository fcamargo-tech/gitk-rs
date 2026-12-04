//! gitk-rs's own title bar, under WSLg.
//!
//! WSLg's window manager (Weston) draws the frames of X11 windows in its
//! own light colours, whatever the window's theme. So there, the window has
//! no frame and the menu bar doubles as the title bar, as in VS Code: it
//! shows the title and the window buttons, moves the window when dragged and
//! maximizes it when double-clicked. The window's edges resize it.

use eframe::egui::{
    self, Color32, CursorIcon, Id, Order, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2,
    ViewportCommand, text::LayoutJob, viewport::ResizeDirection,
};

/// Width of a window button, as in Windows.
const BUTTON_WIDTH: f32 = 46.0;

/// Height of the title bar.
const HEIGHT: f32 = 32.0;

/// The band along the window's edges that resizes it.
const GRIP: f32 = 5.0;

/// The space between the window's edges and the panes (where the edges
/// that resize the window are).
const CLEARANCE: f32 = 6.0;

/// The background of the close button under the pointer, as in Windows.
const CLOSE_HOVER: Color32 = Color32::from_rgb(0xe8, 0x11, 0x23);

/// Whether gitk-rs can draw the title bar on this platform: under WSLg,
/// with X11.
#[must_use]
pub fn available() -> bool {
    #[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
    return crate::backend::is_wslg() && crate::backend::uses_x11();
    #[cfg(not(all(unix, not(target_vendor = "apple"), not(target_os = "android"))))]
    false
}

/// Environment variable that forces the title bar: `own` (gitk-rs's, on
/// any platform) or `system`.
pub const ENV_VAR: &str = "GITK_RS_TITLE_BAR";

/// Whether gitk-rs draws the title bar: as [`ENV_VAR`] says, else where
/// [`available`] unless the preference (`pref`) says not to.
#[must_use]
pub fn wanted(pref: impl FnOnce() -> bool) -> bool {
    match std::env::var(ENV_VAR).ok().as_deref().map(str::trim) {
        Some("own") => true,
        Some("system") => false,
        _ => available() && pref(),
    }
}

fn maximized(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.viewport().maximized.unwrap_or(false))
}

/// The menu bar's frame: [`HEIGHT`] tall, the menus clear of the window's
/// left edge, and the window buttons against its right edge.
pub fn frame(style: &egui::Style) -> egui::Frame {
    let row = style.spacing.interact_size.y;
    let pad = ((HEIGHT - row) / 2.0).round().clamp(0.0, 20.0) as i8;
    egui::Frame::new()
        .fill(style.visuals.panel_fill)
        .inner_margin(egui::Margin {
            left: CLEARANCE as i8 + 2,
            right: 0,
            top: pad,
            bottom: pad,
        })
}

/// The area of the panes: `rect` (below the menu bar) clear of the
/// window's left, right and bottom edges.
#[must_use]
pub fn inset(rect: Rect) -> Rect {
    Rect::from_min_max(
        Pos2::new(rect.min.x + CLEARANCE, rect.min.y),
        Pos2::new(rect.max.x - CLEARANCE, rect.max.y - CLEARANCE),
    )
}

/// The rest of the menu bar, after the menus: the title, the area that moves
/// the window and the window buttons.
pub fn rest_of_menu_bar(ui: &mut Ui, title: &str) {
    let ctx = ui.ctx().clone();
    let maximized = maximized(&ctx);
    let rest = ui.available_rect_before_wrap();
    // The whole bar, beyond the menu bar's margins.
    let window = ctx.viewport_rect();
    let bar = Rect::from_min_max(
        Pos2::new(rest.min.x, window.min.y),
        Pos2::new(window.max.x, window.min.y + HEIGHT),
    );
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(bar));
    ui.set_clip_rect(bar);
    let ui = &mut ui;
    let buttons = Rect::from_min_max(
        Pos2::new(bar.max.x - 3.0 * BUTTON_WIDTH, bar.min.y),
        bar.max,
    );
    let drag = Rect::from_min_max(
        Pos2::new(rest.min.x, bar.min.y),
        Pos2::new(buttons.min.x, bar.max.y),
    );

    if drag.width() > 0.0 {
        let response = ui.interact(drag, Id::unique("title_bar_drag"), Sense::click_and_drag());
        if response.double_clicked() {
            ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
        } else if response.drag_started_by(egui::PointerButton::Primary) {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        let whole = Rect::from_min_max(Pos2::new(window.min.x, bar.min.y), bar.max);
        paint_title(ui, title, whole, drag);
    }

    let commands = [
        (Glyph::Minimize, ViewportCommand::Minimized(true)),
        if maximized {
            (Glyph::Restore, ViewportCommand::Maximized(false))
        } else {
            (Glyph::Maximize, ViewportCommand::Maximized(true))
        },
        (Glyph::Close, ViewportCommand::Close),
    ];
    for (i, (glyph, command)) in commands.into_iter().enumerate() {
        let rect = Rect::from_min_size(
            Pos2::new(buttons.min.x + i as f32 * BUTTON_WIDTH, bar.min.y),
            Vec2::new(BUTTON_WIDTH, bar.height()),
        );
        if window_button(ui, rect, glyph) {
            ctx.send_viewport_cmd(command);
        }
    }
}

/// The title, centred in the window if there is room, else in the space
/// left; shortened with "…" if needed. Dimmed while the window is inactive.
fn paint_title(ui: &Ui, title: &str, bar: Rect, space: Rect) {
    let room = (space.width() - 24.0).max(0.0);
    let visuals = ui.visuals();
    let focused = ui.ctx().input(|i| i.viewport().focused.unwrap_or(true));
    let color = if focused {
        visuals.text_color()
    } else {
        visuals.weak_text_color()
    };
    let font = egui::TextStyle::Body.resolve(ui.style());
    let mut job = LayoutJob::simple_singleline(title.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(room);
    let galley = ui.painter().layout_job(job);
    let width = galley.size().x;
    let x = (bar.center().x - width / 2.0).clamp(
        space.min.x + 12.0,
        (space.max.x - 12.0 - width).max(space.min.x),
    );
    let pos = Pos2::new(x, bar.center().y - galley.size().y / 2.0);
    ui.painter()
        .with_clip_rect(space)
        .galley(pos, galley, color);
}

#[derive(Clone, Copy)]
enum Glyph {
    Minimize,
    Maximize,
    Restore,
    Close,
}

/// A window button; true when clicked.
fn window_button(ui: &mut Ui, rect: Rect, glyph: Glyph) -> bool {
    let response = ui.interact(
        rect,
        Id::unique(("title_bar_button", glyph as u8)),
        Sense::click(),
    );
    let visuals = ui.visuals();
    let mut color = visuals.text_color();
    if response.hovered() {
        let fill = if matches!(glyph, Glyph::Close) {
            color = Color32::WHITE;
            CLOSE_HOVER
        } else {
            visuals.text_color().gamma_multiply(0.15)
        };
        ui.painter().rect_filled(rect, 0.0, fill);
    }
    let painter = ui.painter();
    let stroke = Stroke::new(1.0, color);
    let c = Pos2::new(
        painter.round_to_pixel_center(rect.center().x),
        painter.round_to_pixel_center(rect.center().y),
    );
    let r = 5.0;
    match glyph {
        Glyph::Minimize => {
            painter.line_segment([c + Vec2::new(-r, 0.0), c + Vec2::new(r, 0.0)], stroke);
        }
        Glyph::Maximize => {
            let square = Rect::from_center_size(c, Vec2::splat(2.0 * r));
            painter.rect_stroke(square, 0.0, stroke, StrokeKind::Middle);
        }
        Glyph::Restore => {
            let front =
                Rect::from_min_size(c + Vec2::new(-r, -r + 2.0), Vec2::splat(2.0 * r - 2.0));
            painter.rect_stroke(front, 0.0, stroke, StrokeKind::Middle);
            // The window behind: its top and right edges.
            let (left, top, right, bottom) = (c.x - r + 2.0, c.y - r, c.x + r, c.y + r - 2.0);
            painter.line_segment([Pos2::new(left, top), Pos2::new(right, top)], stroke);
            painter.line_segment([Pos2::new(right, top), Pos2::new(right, bottom)], stroke);
        }
        Glyph::Close => {
            painter.line_segment([c + Vec2::new(-r, -r), c + Vec2::new(r, r)], stroke);
            painter.line_segment([c + Vec2::new(-r, r), c + Vec2::new(r, -r)], stroke);
        }
    }
    response.clicked()
}

/// The window's outline, and its edges that resize it (unless maximized).
pub fn window_edges(ctx: &egui::Context, dark: bool) {
    if maximized(ctx) {
        return;
    }
    let focused = ctx.input(|i| i.viewport().focused.unwrap_or(true));
    let border = match (dark, focused) {
        (true, true) => Color32::from_gray(0x5c),
        (true, false) => Color32::from_gray(0x42),
        (false, true) => Color32::from_gray(0x70),
        (false, false) => Color32::from_gray(0xa6),
    };
    let screen = ctx.viewport_rect();
    ctx.layer_painter(egui::LayerId::new(
        Order::Foreground,
        Id::unique("window_border"),
    ))
    .rect_stroke(screen, 0.0, Stroke::new(1.0, border), StrokeKind::Inside);

    let (l, t, r, b) = (screen.min.x, screen.min.y, screen.max.x, screen.max.y);
    let corner = 2.0 * GRIP;
    let zones = [
        (
            ResizeDirection::North,
            Rect::from_min_max(Pos2::new(l + corner, t), Pos2::new(r - corner, t + GRIP)),
        ),
        (
            ResizeDirection::South,
            Rect::from_min_max(Pos2::new(l + corner, b - GRIP), Pos2::new(r - corner, b)),
        ),
        (
            ResizeDirection::West,
            Rect::from_min_max(Pos2::new(l, t + corner), Pos2::new(l + GRIP, b - corner)),
        ),
        (
            ResizeDirection::East,
            Rect::from_min_max(Pos2::new(r - GRIP, t + corner), Pos2::new(r, b - corner)),
        ),
        (
            ResizeDirection::NorthWest,
            Rect::from_min_size(Pos2::new(l, t), Vec2::splat(corner)),
        ),
        (
            ResizeDirection::NorthEast,
            Rect::from_min_size(Pos2::new(r - corner, t), Vec2::splat(corner)),
        ),
        (
            ResizeDirection::SouthWest,
            Rect::from_min_size(Pos2::new(l, b - corner), Vec2::splat(corner)),
        ),
        (
            ResizeDirection::SouthEast,
            Rect::from_min_size(Pos2::new(r - corner, b - corner), Vec2::splat(corner)),
        ),
    ];
    for (i, (direction, rect)) in zones.into_iter().enumerate() {
        // An area above everything, so that the widgets underneath do not
        // get the press.
        egui::Area::new(Id::unique(("window_edge", i)))
            .order(Order::Foreground)
            .fixed_pos(rect.min)
            .show(ctx, |ui| {
                let (_, response) = ui.allocate_exact_size(rect.size(), Sense::drag());
                let response = response.on_hover_cursor(cursor(direction));
                if response.drag_started_by(egui::PointerButton::Primary) {
                    ctx.send_viewport_cmd(ViewportCommand::BeginResize(direction));
                }
            });
    }
}

fn cursor(direction: ResizeDirection) -> CursorIcon {
    match direction {
        ResizeDirection::North => CursorIcon::ResizeNorth,
        ResizeDirection::South => CursorIcon::ResizeSouth,
        ResizeDirection::East => CursorIcon::ResizeEast,
        ResizeDirection::West => CursorIcon::ResizeWest,
        ResizeDirection::NorthEast => CursorIcon::ResizeNorthEast,
        ResizeDirection::SouthEast => CursorIcon::ResizeSouthEast,
        ResizeDirection::NorthWest => CursorIcon::ResizeNorthWest,
        ResizeDirection::SouthWest => CursorIcon::ResizeSouthWest,
    }
}
