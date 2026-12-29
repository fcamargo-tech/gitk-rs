//! gitk-rs's own title bar, under WSLg.
//!
//! WSLg's window manager (Weston) draws the frames of X11 windows in its
//! own light colours, whatever the window's theme. So there, the window has
//! no frame and the menu bar doubles as the title bar, as in VS Code: it
//! shows the title and the window buttons, moves the window when dragged and
//! maximizes it when double-clicked. The window's edges resize it, and so does
//! a clear rim around it, on which gitk-rs draws the window's shadow (see
//! [`RIM`]).

use eframe::egui::{
    self, Color32, CursorIcon, Id, Order, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2,
    ViewportCommand, text::LayoutJob, viewport::ResizeDirection,
};

/// Width of a window button, as in Windows.
const BUTTON_WIDTH: f32 = 46.0;

/// Height of the title bar.
const HEIGHT: f32 = 32.0;

/// The space kept clear on each side of the title.
const TITLE_MARGIN: f32 = 12.0;

/// The space between the window's edges and the panes (where the edges
/// that resize the window are).
const CLEARANCE: f32 = 6.0;

/// The band inside the window's edges that resizes it: all the clearance.
/// (So does the rim, outside them, if there is one.)
const GRIP: f32 = CLEARANCE;

/// How far (in points) the pointer moves, with the button held, before a
/// move or a resize of the window is handed to the window manager, which
/// then keeps the button's release. Until then the press may be a click.
///
/// Under WSLg, this also keeps a resize from losing the next press. The X
/// server learns that the button went up only when the pointer enters the
/// window again, and at the end of a resize Weston makes it do so only if
/// the pointer has moved within the window since Weston took over. It has
/// not after a click on an edge, or after a resize from the left or the top
/// (the edge follows the pointer, back to where it was pressed): the X server
/// then thinks the button still down, and ignores the next press. Taken over
/// once the pointer has crossed the edge, it practically always has.
const HANDOVER: f32 = 3.0;

/// The background of the close button under the pointer, as in Windows.
const CLOSE_HOVER: Color32 = Color32::from_rgb(0xe8, 0x11, 0x23);

/// The width of the rim around the window, under WSLg: the window is that
/// much larger than it looks on each side, clear but for its shadow. A press
/// there resizes the window, as one just outside a Windows window does.
///
/// WSLg's window manager (Weston) draws a shadow around windows, and gives
/// presses on it to none: the cursor there keeps the shape it had over the
/// window's edge, and a resize started there does nothing. So the window has
/// no shadow from Weston (see [`hide_wslg_shadow`]), but its own, on the rim.
pub const RIM: f32 = 8.0;

/// The window's shadow, on the rim: darkest at the window's edge, gone at the
/// rim's.
const SHADOW: egui::Shadow = egui::Shadow {
    offset: [0, 0],
    blur: RIM as u8,
    spread: (RIM / 2.0) as u8,
    color: Color32::from_black_alpha(80),
};

/// The rim's colour, under the shadow: nearly clear, since Windows gives a
/// press on a clear pixel to the window behind.
pub const RIM_FILL: [f32; 4] = [0.0, 0.0, 0.0, 1.0 / 255.0];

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

/// Keeps the interface off the rim: egui lays it out in its content rect,
/// the window less the "safe area" insets, which this sets to the rim (none
/// while the window is maximized).
pub fn exclude_rim(raw_input: &mut egui::RawInput) {
    let maximized = raw_input
        .viewports
        .get(&raw_input.viewport_id)
        .and_then(|v| v.maximized)
        .unwrap_or(false);
    let rim = if maximized { 0.0 } else { RIM };
    raw_input.safe_area_insets = Some(egui::SafeAreaInsets(egui::epaint::MarginF32::same(rim)));
}

/// Paints the window's background, and its shadow on the rim.
pub fn paint_window(ui: &Ui) {
    let ctx = ui.ctx();
    let window = ctx.content_rect();
    let painter = ui.painter().with_clip_rect(ctx.viewport_rect());
    if !maximized(ctx) {
        painter.add(SHADOW.as_shape(window, 0));
    }
    painter.rect_filled(window, 0.0, ui.visuals().panel_fill);
}

/// Turns off WSLg's shadow around the window of `cc` (see [`RIM`]), which
/// must not show yet.
#[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
pub fn hide_wslg_shadow(cc: &eframe::CreationContext<'_>) {
    use winit::raw_window_handle::{HasWindowHandle as _, RawWindowHandle};
    let window = match cc.window_handle().map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Xlib(h)) => u32::try_from(h.window).ok(),
        Ok(RawWindowHandle::Xcb(h)) => Some(h.window.get()),
        _ => None,
    };
    let done = window
        .zip(crate::placement::x11::Desktop::connect())
        .and_then(|(window, desktop)| desktop.hide_wslg_shadow(window));
    if done.is_none() {
        log::warn!("cannot turn off WSLg's shadow around the window");
    }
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
    let window = ctx.content_rect();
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
        } else {
            hand_over(&response, ViewportCommand::StartDrag, Vec2::length);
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
    let room = (space.width() - 2.0 * TITLE_MARGIN).max(0.0);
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
    let x = title_left(bar.center().x, galley.size().x, space);
    let pos = Pos2::new(x, bar.center().y - galley.size().y / 2.0);
    ui.painter()
        .with_clip_rect(space)
        .galley(pos, galley, color);
}

/// The left end of a title `width` wide: centred on `centre` as far as
/// `space` allows, and at the start of `space` if it does not fit (even "…"
/// may not, between wide menus and the buttons of a narrow window).
fn title_left(centre: f32, width: f32, space: Rect) -> f32 {
    let first = space.min.x + TITLE_MARGIN;
    let last = space.max.x - TITLE_MARGIN - width;
    (centre - width / 2.0).min(last).max(first)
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

/// The window's outline, and its edges (and rim) that resize it (unless
/// maximized).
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
    let window = ctx.content_rect();
    ctx.layer_painter(egui::LayerId::new(
        Order::Foreground,
        Id::unique("window_border"),
    ))
    .rect_stroke(window, 0.0, Stroke::new(1.0, border), StrokeKind::Inside);

    // With the rim, if there is one.
    let outer = ctx.viewport_rect();
    let grip = GRIP + (window.min.x - outer.min.x);
    let corner = grip + GRIP;
    let (l, t, r, b) = (outer.min.x, outer.min.y, outer.max.x, outer.max.y);
    let zones = [
        (
            ResizeDirection::North,
            Rect::from_min_max(Pos2::new(l + corner, t), Pos2::new(r - corner, t + grip)),
        ),
        (
            ResizeDirection::South,
            Rect::from_min_max(Pos2::new(l + corner, b - grip), Pos2::new(r - corner, b)),
        ),
        (
            ResizeDirection::West,
            Rect::from_min_max(Pos2::new(l, t + corner), Pos2::new(l + grip, b - corner)),
        ),
        (
            ResizeDirection::East,
            Rect::from_min_max(Pos2::new(r - grip, t + corner), Pos2::new(r, b - corner)),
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
            .constrain_to(outer)
            .show(ctx, |ui| {
                let (_, response) = ui.allocate_exact_size(rect.size(), Sense::drag());
                if response.hovered() || response.dragged() {
                    ctx.set_cursor_icon(cursor(direction));
                }
                hand_over(
                    &response,
                    ViewportCommand::BeginResize(direction),
                    |moved| across(direction, moved),
                );
            });
    }
}

/// Hands the press on `response` to the window manager with `command` (a
/// move or a resize), once the primary button, pressed there and still down,
/// has moved [`HANDOVER`] points as `distance` measures the move. egui's
/// drag ends there, since the window manager keeps the release.
fn hand_over(response: &egui::Response, command: ViewportCommand, distance: impl Fn(Vec2) -> f32) {
    let ctx = &response.ctx;
    let (down, moved, pressed_at, focused) = ctx.input(|i| {
        let pointer = &i.pointer;
        (
            pointer.primary_down(),
            pointer.total_drag_delta(),
            pointer.press_start_time(),
            i.focused,
        )
    });
    let (Some(moved), Some(pressed_at)) = (moved, pressed_at) else {
        return;
    };
    if !response.is_pointer_button_down_on() || !down || distance(moved) < HANDOVER {
        return;
    }
    // egui-winit drops a move asked for while the window is inactive; a
    // press on it activates it a moment later.
    if matches!(command, ViewportCommand::StartDrag) && !focused {
        return;
    }
    // Once per press: egui has the press on this widget until the release.
    let id = response.id.with("handed_over");
    if ctx.data(|d| d.get_temp::<f64>(id)) == Some(pressed_at) {
        return;
    }
    ctx.data_mut(|d| d.insert_temp(id, pressed_at));
    ctx.send_viewport_cmd(command);
    ctx.stop_dragging();
}

/// How far `moved` goes across the edge, or corner, that resizes the window
/// in `direction`.
fn across(direction: ResizeDirection, moved: Vec2) -> f32 {
    match direction {
        ResizeDirection::East | ResizeDirection::West => moved.x.abs(),
        ResizeDirection::North | ResizeDirection::South => moved.y.abs(),
        ResizeDirection::NorthEast
        | ResizeDirection::SouthEast
        | ResizeDirection::NorthWest
        | ResizeDirection::SouthWest => moved.x.abs().max(moved.y.abs()),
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

#[cfg(test)]
mod tests {
    use super::*;

    fn insets(maximized: Option<bool>) -> egui::SafeAreaInsets {
        let mut raw_input = egui::RawInput::default();
        raw_input.viewports.insert(
            raw_input.viewport_id,
            egui::ViewportInfo {
                maximized,
                ..Default::default()
            },
        );
        exclude_rim(&mut raw_input);
        raw_input.safe_area_insets.unwrap()
    }

    #[test]
    fn the_title_is_centred_as_far_as_there_is_room() {
        let left = |centre, width, min, max| {
            let space = Rect::from_min_max(Pos2::new(min, 0.0), Pos2::new(max, HEIGHT));
            title_left(centre, width, space)
        };
        let is = |x: f32, expected: f32| (x - expected).abs() < 1e-3;
        assert!(is(left(500.0, 200.0, 150.0, 860.0), 400.0), "centred");
        assert!(is(left(300.0, 200.0, 250.0, 860.0), 262.0), "by the menus");
        assert!(
            is(left(500.0, 400.0, 150.0, 660.0), 248.0),
            "by the buttons"
        );
        // No room, not even for "…": from the start of the space.
        assert!(is(left(160.0, 9.0, 146.875, 160.0), 158.875));
    }

    #[test]
    fn the_interface_stays_off_the_rim_unless_maximized() {
        let rim = egui::SafeAreaInsets(egui::epaint::MarginF32::same(RIM));
        assert_eq!(insets(Some(false)), rim);
        assert_eq!(insets(None), rim);
        assert_eq!(insets(Some(true)), egui::SafeAreaInsets::default());
    }
}
