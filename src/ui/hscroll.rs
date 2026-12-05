//! A horizontal scroll bar for views that paint their rows themselves inside
//! a vertical `ScrollArea` (the commit list's first column, the side-by-side
//! diff). It shows only while the content is wider than the view: thin
//! until the pointer is over it, like egui's own scroll bars.

use eframe::egui::{CursorIcon, Id, Rect, Sense, Ui, pos2};

/// The width of the content and of the view, and how far the content is
/// scrolled.
#[derive(Debug, Clone, Copy)]
pub struct Extent {
    pub content: f32,
    pub view: f32,
}

impl Extent {
    /// The largest offset.
    #[must_use]
    pub fn max_offset(self) -> f32 {
        (self.content - self.view).max(0.0)
    }
}

/// Scrolls `offset` with horizontal wheel or touchpad movement (and
/// Shift-wheel) over `area`, and shows the scroll bar along the bottom of
/// `view` while the content does not fit. Returns whether `offset` changed.
pub fn show(ui: &mut Ui, id: Id, view: Rect, area: Rect, extent: Extent, offset: &mut f32) -> bool {
    let before = *offset;
    let max = extent.max_offset();
    if max <= 0.0 || view.width() < 20.0 {
        *offset = 0.0;
        return before != 0.0;
    }
    *offset = offset.clamp(0.0, max);

    if ui.rect_contains_pointer(area) {
        let dx = ui.input(|i| i.smooth_scroll_delta.x);
        if dx != 0.0 {
            *offset = (*offset - dx).clamp(0.0, max);
            ui.input_mut(|i| i.smooth_scroll_delta.x = 0.0);
        }
    }

    let style = &ui.spacing().scroll;
    let full = style.bar_width.max(8.0);
    let track = Rect::from_min_max(pos2(view.left(), view.bottom() - full), view.right_bottom());
    let handle_w = (track.width() * extent.view / extent.content)
        .max(style.handle_min_length.max(24.0))
        .min(track.width());
    let room = (track.width() - handle_w).max(1.0);
    let handle_left = |offset: f32| track.left() + offset / max * room;

    let response = ui.interact(track, id, Sense::click_and_drag());
    let grab_id = id.with("grab");
    if response.drag_started()
        && let Some(p) = response.interact_pointer_pos()
    {
        let left = handle_left(*offset);
        // Grabbing the handle keeps it under the pointer; pressing beside it
        // brings its middle there.
        let grab = if (left..=left + handle_w).contains(&p.x) {
            p.x - left
        } else {
            handle_w / 2.0
        };
        ui.data_mut(|d| d.insert_temp(grab_id, grab));
    }
    if response.dragged()
        && let Some(p) = response.interact_pointer_pos()
    {
        let grab = ui
            .data(|d| d.get_temp::<f32>(grab_id))
            .unwrap_or(handle_w / 2.0);
        *offset = ((p.x - grab - track.left()) / room * max).clamp(0.0, max);
    } else if response.clicked()
        && let Some(p) = response.interact_pointer_pos()
    {
        let left = handle_left(*offset);
        if p.x < left {
            *offset = (*offset - extent.view).max(0.0);
        } else if p.x > left + handle_w {
            *offset = (*offset + extent.view).min(max);
        }
    }

    // Thin while idle, full width under the pointer.
    let active = response.hovered() || response.dragged();
    let thickness = if active { full } else { 4.0 };
    let bar = Rect::from_min_max(
        pos2(track.left(), track.bottom() - thickness),
        track.right_bottom(),
    );
    let visuals = ui.visuals();
    let widgets = &visuals.widgets;
    let (handle_color, opacity) = if response.dragged() {
        (widgets.active.fg_stroke.color, 0.75)
    } else if active {
        (widgets.hovered.fg_stroke.color, 0.55)
    } else {
        (widgets.inactive.fg_stroke.color, 0.4)
    };
    let painter = ui.painter();
    if active {
        painter.rect_filled(bar, 3, visuals.extreme_bg_color.gamma_multiply(0.7));
    }
    let left = handle_left(*offset);
    let handle = Rect::from_min_max(pos2(left, bar.top()), pos2(left + handle_w, bar.bottom()));
    painter.rect_filled(handle, 3, handle_color.gamma_multiply(opacity));
    if active {
        ui.ctx().set_cursor_icon(CursorIcon::Default);
    }

    let changed = (*offset - before).abs() > f32::EPSILON;
    if changed {
        ui.ctx().request_repaint();
    }
    changed
}
