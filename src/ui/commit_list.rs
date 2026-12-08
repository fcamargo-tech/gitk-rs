//! The upper pane: commit graph with headlines, authors and dates in three
//! resizable columns that scroll together (gitk's three canvases).

use std::ops::Range;

use eframe::egui::{
    self, Color32, CursorIcon, FontId, Painter, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui,
    pos2, text::LayoutJob, vec2,
};

use crate::app::{After, GitkApp};
use crate::find::FindField;
use crate::git::commit::{CommitKind, Side};
use crate::git::refs::{RefKind, RefLabel};
use crate::graph::{Edge, RowGraph};
use crate::settings::{Colors, format_date};
use crate::ui::dialogs::{
    BranchDialog, Confirm, ConfirmAction, PatchDialog, ResetDialog, TagDialog,
    WorktreeBranchDialog, WriteCommitDialog,
};

/// Scroll position, column layout and context-menu target of the list.
#[derive(Debug)]
pub struct CommitListState {
    /// Where the author and date columns start, as fractions of the width.
    pub split: [f32; 2],
    /// Bring this row into view.
    pub scroll_to: Option<usize>,
    /// Scroll by this many rows.
    pub scroll_by: Option<f32>,
    /// Scroll to the top (`false`) or bottom (`true`).
    pub scroll_to_end: Option<bool>,
    offset: f32,
    /// How far the first column (graph and headlines) is scrolled sideways,
    /// for headlines wider than the column.
    h_offset: f32,
    view_height: f32,
    row_height: f32,
    reset: bool,
    ctx_row: Option<usize>,
    ctx_head: Option<String>,
}

impl Default for CommitListState {
    fn default() -> Self {
        Self {
            split: [0.5, 0.75],
            scroll_to: None,
            scroll_by: None,
            scroll_to_end: None,
            offset: 0.0,
            h_offset: 0.0,
            view_height: 0.0,
            row_height: 16.0,
            reset: false,
            ctx_row: None,
            ctx_head: None,
        }
    }
}

impl CommitListState {
    pub fn reset_scroll(&mut self) {
        self.reset = true;
        self.offset = 0.0;
        self.h_offset = 0.0;
    }

    /// Number of whole rows that fit in the view.
    #[must_use]
    pub fn rows_per_page(&self) -> usize {
        ((self.view_height / self.row_height.max(1.0)) as usize).max(1)
    }

    /// The scroll offset that brings `row` into view, following gitk's
    /// `selectline`: keep a line of context, or centre the row if it is far
    /// away.
    fn offset_for_row(&self, row: usize) -> Option<f32> {
        let h = self.row_height;
        let y = row as f32 * h;
        let top = self.offset;
        let view = self.view_height.max(h);
        let bottom = top + view;
        if y < top {
            if y + h < top - view {
                Some(y - view / 2.0)
            } else {
                Some(y - h)
            }
        } else if y + h > bottom {
            if y > bottom + view {
                Some(y - view / 2.0)
            } else {
                Some(y + 2.0 * h - view)
            }
        } else {
            None
        }
    }
}

/// What a click on a label means.
#[derive(Debug, Clone)]
enum LabelHit {
    Tag(String),
    Head(String),
}

#[derive(Debug)]
enum Action {
    Select(usize),
    ShowTag(String),
}

/// Geometry shared by all rows of a frame.
struct Layout {
    row_h: f32,
    lane_w: f32,
    graph_x0: f32,
    max_lanes: u16,
    cols: [f32; 4],
}

impl Layout {
    fn lane_x(&self, col: u16) -> f32 {
        self.graph_x0 + self.lane_w * (f32::from(col) + 0.5)
    }
}

pub fn show(app: &mut GitkApp, ui: &mut Ui) {
    let font = super::main_font(&app.prefs);
    let row_h = (ui.ctx().fonts_mut(|f| f.row_height(&font)) + 3.0).round();
    let n = app.store.len();
    let full = ui.available_rect_before_wrap();
    ui.painter().rect_filled(full, 0.0, app.prefs.colors.bg);

    let st = &mut app.list;
    st.row_height = row_h;
    let mut desired = None;
    if std::mem::take(&mut st.reset) {
        desired = Some(0.0);
    }
    if let Some(row) = st.scroll_to.take() {
        desired = st.offset_for_row(row).or(desired);
    }
    if let Some(rows) = st.scroll_by.take() {
        desired = Some(st.offset + rows * row_h);
    }
    if let Some(end) = st.scroll_to_end.take() {
        desired = Some(if end { f32::INFINITY } else { 0.0 });
    }
    let max_offset = (row_h * n as f32 - st.view_height).max(0.0);
    let mut area = egui::ScrollArea::vertical()
        .id_salt("commit_list")
        .auto_shrink([false, false]);
    if let Some(d) = desired {
        area = area.vertical_scroll_offset(d.clamp(0.0, max_offset));
    }

    let split = app.list.split;
    let h_offset = app.list.h_offset;
    let output = area.show_viewport(ui, |ui, viewport| {
        ui.set_height(row_h * n as f32);
        let content = ui.max_rect();
        let first = ((viewport.min.y / row_h).floor().max(0.0) as usize).min(n);
        let last = ((viewport.max.y / row_h).ceil().max(0.0) as usize).min(n);
        app.graph.prepare(&app.store.list, first..last);

        let w = content.width();
        let cols = [
            content.left(),
            content.left() + w * split[0],
            content.left() + w * split[1],
            content.right(),
        ];
        let lane_w = (row_h * 0.75).max(6.0);
        let pct_lanes =
            ((cols[1] - cols[0]) * app.prefs.max_graph_pct as f32 / 100.0 / lane_w) as u16;
        let layout = Layout {
            row_h,
            lane_w,
            // The first column scrolls sideways.
            graph_x0: content.left() + 3.0 - h_offset,
            max_lanes: (app.prefs.max_graph_width as u16).min(pct_lanes).max(1),
            cols,
        };

        let rows_rect = Rect::from_min_max(
            pos2(content.left(), content.top() + first as f32 * row_h),
            pos2(content.right(), content.top() + last as f32 * row_h),
        );
        let response = ui.interact(rows_rect, ui.scope_id().with("rows"), Sense::click());
        let painter = ui.painter().clone();
        let mut hits: Vec<(Rect, LabelHit)> = Vec::new();
        // The width the first column needs for the rows in view.
        let mut needed: f32 = 0.0;
        for row in first..last {
            let y = content.top() + row as f32 * row_h;
            let right = paint_row(app, &painter, &layout, row, y, &mut hits);
            needed = needed.max(right + h_offset - cols[0] + 8.0);
        }

        // A scroll bar under the first column when a headline in view is
        // wider than it.
        let visible = Rect::from_min_size(content.min + viewport.min.to_vec2(), viewport.size());
        let column = Rect::from_x_y_ranges(cols[0]..=(cols[1] - 5.0), visible.y_range());
        let mut offset = h_offset;
        super::hscroll::show(
            ui,
            ui.scope_id().with("hscroll"),
            column,
            visible,
            super::hscroll::Extent {
                content: needed,
                view: cols[1] - 2.0 - cols[0],
            },
            &mut offset,
        );
        app.list.h_offset = offset;

        let row_at = |p: Pos2| {
            let r = ((p.y - content.top()) / row_h).floor();
            (r >= 0.0 && (r as usize) < n).then_some(r as usize)
        };
        let hit_at = |p: Pos2| {
            hits.iter()
                .find(|(r, _)| r.contains(p))
                .map(|(_, h)| h.clone())
        };
        let mut action = None;
        if response.clicked()
            && let Some(p) = response.interact_pointer_pos()
        {
            action = match hit_at(p) {
                Some(LabelHit::Tag(t)) => Some(Action::ShowTag(t)),
                _ => row_at(p).map(Action::Select),
            };
        }
        if response.secondary_clicked()
            && let Some(p) = response.interact_pointer_pos()
        {
            app.list.ctx_row = row_at(p);
            app.list.ctx_head = match hit_at(p) {
                Some(LabelHit::Head(h)) => Some(h),
                _ => None,
            };
        }
        if response.hovered()
            && let Some(p) = response.hover_pos()
            && hit_at(p).is_some()
        {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        (response, action)
    });
    app.list.offset = output.state.clamped_offset().y;
    app.list.view_height = output.inner_rect.height();

    let (response, action) = output.inner;
    match action {
        Some(Action::Select(row)) => {
            if let Some(focused) = ui.memory(egui::Memory::focused) {
                ui.memory_mut(|m| m.surrender_focus(focused));
            }
            app.select_row(row, true);
        }
        Some(Action::ShowTag(tag)) => app.show_tag(tag),
        None => {}
    }
    super::context_menu(&response, |ui| {
        if app.list.ctx_head.is_some() {
            head_menu(app, ui);
        } else {
            row_menu(app, ui);
        }
    });

    column_splitters(app, ui, output.inner_rect);
}

fn column_splitters(app: &mut GitkApp, ui: &Ui, inner: Rect) {
    let color = super::separator_color(ui);
    for i in 0..2 {
        let x = inner.left() + inner.width() * app.list.split[i];
        ui.painter()
            .vline(x, inner.y_range(), Stroke::new(1.0, color));
        let handle = Rect::from_center_size(pos2(x, inner.center().y), vec2(7.0, inner.height()));
        let r = ui.interact(
            handle,
            ui.scope_id().with(("column_split", i)),
            Sense::drag(),
        );
        if r.hovered() || r.dragged() {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
        }
        if r.dragged()
            && let Some(p) = r.interact_pointer_pos()
        {
            let f = ((p.x - inner.left()) / inner.width().max(1.0)).clamp(0.1, 0.97);
            let [a, b] = &mut app.list.split;
            if i == 0 {
                *a = f.min(*b - 0.03);
            } else {
                *b = f.max(*a + 0.03);
            }
        }
    }
}

fn node_fill(colors: &Colors, kind: CommitKind, is_head: bool) -> Color32 {
    match kind {
        CommitKind::WorkTree => colors.worktree_node,
        CommitKind::Index => colors.index_node,
        CommitKind::Boundary => colors.boundary_node,
        CommitKind::Normal if is_head => colors.main_head_node,
        CommitKind::Normal => colors.node,
    }
}

fn paint_graph(painter: &Painter, colors: &Colors, layout: &Layout, g: &RowGraph, y: f32) -> Pos2 {
    let (top, mid, bot) = (y, y + layout.row_h / 2.0, y + layout.row_h);
    let stroke = |c: u8| Stroke::new(1.5, colors.lane(c));
    for e in &g.edges {
        match *e {
            Edge::Through { from, to, color } => {
                let (xf, xt) = (layout.lane_x(from), layout.lane_x(to));
                if from == to {
                    painter.line_segment([pos2(xf, top), pos2(xt, bot)], stroke(color));
                } else {
                    // Lanes only shift once the node's own lane has ended,
                    // so bend below the node: a lane passing a commit never
                    // seems to run into it.
                    painter.add(Shape::line(
                        vec![pos2(xf, top), pos2(xf, mid), pos2(xt, bot)],
                        stroke(color),
                    ));
                }
            }
            Edge::In { from, color } => {
                painter.line_segment(
                    [
                        pos2(layout.lane_x(from), top),
                        pos2(layout.lane_x(g.node), mid),
                    ],
                    stroke(color),
                );
            }
            Edge::Out { to, color } => {
                painter.line_segment(
                    [
                        pos2(layout.lane_x(g.node), mid),
                        pos2(layout.lane_x(to), bot),
                    ],
                    stroke(color),
                );
            }
        }
    }
    pos2(layout.lane_x(g.node), mid)
}

/// Lays out `text` with `highlights` given a background colour.
fn highlighted_job(
    text: &str,
    font: &FontId,
    color: Color32,
    highlights: &[Range<usize>],
    hl_bg: Color32,
) -> LayoutJob {
    let fmt = |bg: Color32| egui::TextFormat {
        font_id: font.clone(),
        color,
        background: bg,
        ..Default::default()
    };
    let mut job = LayoutJob::default();
    let mut last = 0;
    for r in highlights {
        if r.start < last || r.end > text.len() {
            continue;
        }
        job.append(&text[last..r.start], 0.0, fmt(Color32::TRANSPARENT));
        job.append(&text[r.clone()], 0.0, fmt(hl_bg));
        last = r.end;
    }
    job.append(&text[last..], 0.0, fmt(Color32::TRANSPARENT));
    job
}

/// Paints a row; returns where its headline ends.
fn paint_row(
    app: &mut GitkApp,
    painter: &Painter,
    layout: &Layout,
    row: usize,
    y: f32,
    hits: &mut Vec<(Rect, LabelHit)>,
) -> f32 {
    let colors = &app.prefs.colors;
    let commit = &app.store.list[row];
    let row_rect = Rect::from_min_max(
        pos2(layout.cols[0], y),
        pos2(layout.cols[3], y + layout.row_h),
    );
    if app.selected == Some(row) {
        painter.rect_filled(row_rect, 0.0, colors.select_bg);
    }
    let font = super::main_font(&app.prefs);
    let bold = super::main_font_bold(&app.prefs);
    let mid = y + layout.row_h / 2.0;

    let col0 = Rect::from_min_max(
        pos2(layout.cols[0], y),
        pos2(layout.cols[1] - 2.0, y + layout.row_h),
    );
    let text_painter = painter.with_clip_rect(col0.intersect(painter.clip_rect()));
    let labels: Vec<&RefLabel> = app
        .refs
        .labels(&commit.id)
        .iter()
        .filter(|l| !(app.prefs.hide_remotes && l.kind == RefKind::Remote))
        .collect();

    // Graph, clipped to its maximum width.
    let graph_right = layout.graph_x0 + layout.lane_w * f32::from(layout.max_lanes);
    let mut text_x = layout.graph_x0 + layout.lane_w;
    if let Some(g) = app.graph.get(row) {
        let clip = Rect::from_min_max(
            pos2(layout.cols[0], y),
            pos2(graph_right.min(layout.cols[1]), y + layout.row_h),
        );
        let gp = painter.with_clip_rect(clip.intersect(painter.clip_rect()));
        let node = paint_graph(&gp, colors, layout, g, y);
        text_x = layout.graph_x0 + layout.lane_w * f32::from(g.width.min(layout.max_lanes)) + 4.0;
        if !labels.is_empty() {
            // The line to the ref labels goes behind the node, as in gitk.
            text_painter.line_segment([node, pos2(text_x + 2.0, mid)], Stroke::new(1.0, colors.fg));
        }
        let r = (layout.row_h / 3.2).max(3.0);
        let fill = node_fill(colors, commit.kind, app.refs.head == Some(commit.id));
        let outline = Stroke::new(1.0, colors.node_outline);
        match commit.side {
            Some(side) => {
                // --left-right: triangles pointing to the side.
                let dx = if side == Side::Left { -r } else { r };
                let pts = vec![
                    pos2(node.x + dx, node.y),
                    pos2(node.x - dx, node.y - r),
                    pos2(node.x - dx, node.y + r),
                ];
                gp.add(Shape::convex_polygon(pts, fill, outline));
            }
            None => {
                gp.circle(node, r, fill, outline);
            }
        }
    }

    // Ref labels.
    if !labels.is_empty() {
        text_x = paint_labels(
            &text_painter,
            colors,
            &labels,
            app.refs.head_branch.as_deref(),
            &font,
            &bold,
            text_x + 2.0,
            y,
            layout.row_h,
            hits,
        );
    }

    // Headline.
    let is_match = app.find.matches(row, commit) == Some(true);
    let colors = &app.prefs.colors;
    let hl = |text: &str, field| app.find.highlight_ranges(text, field);
    let f = if is_match { &bold } else { &font };
    let galley = painter.layout_job(highlighted_job(
        &commit.headline,
        f,
        colors.fg,
        &hl(&commit.headline, FindField::Headline),
        colors.found_bg,
    ));
    let pos = pos2(text_x, mid - galley.size().y / 2.0);
    let right = pos.x + galley.size().x;
    if app.mark == Some(commit.id) {
        let r = Rect::from_min_size(pos, galley.size()).expand(1.5);
        text_painter.rect(
            r,
            0.0,
            colors.mark_bg,
            Stroke::new(1.0, colors.fg),
            StrokeKind::Outside,
        );
    }
    text_painter.galley(pos, galley, colors.fg);

    // Author and date columns.
    let column = |i: usize, text: &str, field: FindField| {
        let rect = Rect::from_min_max(
            pos2(layout.cols[i] + 4.0, y),
            pos2(layout.cols[i + 1] - 2.0, y + layout.row_h),
        );
        let p = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
        let g = painter.layout_job(highlighted_job(
            text,
            f,
            colors.fg,
            &hl(text, field),
            colors.found_bg,
        ));
        p.galley(pos2(rect.left(), mid - g.size().y / 2.0), g, colors.fg);
    };
    if !commit.is_pseudo() {
        column(1, &commit.author.full(), FindField::Author);
        let date = format_date(
            &app.prefs.date_format,
            commit.author.time,
            commit.author.tz_offset,
        );
        column(2, &date, FindField::Committer);
    }
    right
}

#[allow(clippy::too_many_arguments)]
fn paint_labels(
    painter: &Painter,
    colors: &Colors,
    labels: &[&RefLabel],
    head_branch: Option<&str>,
    font: &FontId,
    bold: &FontId,
    mut x: f32,
    y: f32,
    row_h: f32,
    hits: &mut Vec<(Rect, LabelHit)>,
) -> f32 {
    let yt = y + 1.0;
    let yb = y + row_h - 1.0;
    let mid = f32::midpoint(yt, yb);
    let delta = ((row_h - 2.0) / 2.0).floor();
    let outline = Stroke::new(1.0, colors.node_outline);

    let tags: Vec<&&RefLabel> = labels.iter().filter(|l| l.kind == RefKind::Tag).collect();
    let mut entries: Vec<(String, RefKind, Option<LabelHit>)> = Vec::new();
    if tags.len() > 3 {
        entries.push((format!("{} tags...", tags.len()), RefKind::Tag, None));
    } else {
        for t in &tags {
            entries.push((
                t.name.clone(),
                RefKind::Tag,
                Some(LabelHit::Tag(t.name.clone())),
            ));
        }
    }
    for l in labels.iter().filter(|l| l.kind != RefKind::Tag) {
        let (text, hit) = match l.kind {
            RefKind::Head => (l.name.clone(), Some(LabelHit::Head(l.name.clone()))),
            RefKind::Remote => (format!("remotes/{}", l.name), None),
            _ => (l.name.clone(), None),
        };
        entries.push((text, l.kind, hit));
    }

    for (text, kind, hit) in entries {
        let is_main = kind == RefKind::Head && Some(text.as_str()) == head_branch;
        let f = if is_main { bold } else { font };
        let galley = painter.layout_no_wrap(text.clone(), f.clone(), colors.ref_fg);
        let w = galley.size().x;
        let rect;
        if kind == RefKind::Tag {
            // A flag pointing left, like gitk's tags.
            let xl = x + delta;
            let xr = xl + w + 4.0;
            let pts = vec![
                pos2(x, mid),
                pos2(xl, yt),
                pos2(xr, yt),
                pos2(xr, yb),
                pos2(xl, yb),
            ];
            painter.add(Shape::convex_polygon(pts, colors.tag_bg, outline));
            painter.galley(
                pos2(xl + 2.0, mid - galley.size().y / 2.0),
                galley,
                colors.ref_fg,
            );
            rect = Rect::from_min_max(pos2(x, yt), pos2(xr, yb));
        } else {
            let bg = match kind {
                RefKind::Head | RefKind::Remote => colors.head_bg,
                _ => colors.other_ref_bg,
            };
            rect = Rect::from_min_max(pos2(x, yt), pos2(x + w + 6.0, yb));
            painter.rect_filled(rect, 0.0, bg);
            if kind == RefKind::Remote
                && let Some(slash) = text[8..].find('/')
            {
                let prefix = &text[..=(8 + slash)];
                let pw = painter
                    .layout_no_wrap(prefix.to_owned(), f.clone(), colors.ref_fg)
                    .size()
                    .x;
                let pr = Rect::from_min_max(rect.min, pos2(rect.left() + 3.0 + pw, rect.bottom()));
                painter.rect_filled(pr, 0.0, colors.remote_bg);
            }
            painter.rect_stroke(rect, 0.0, outline, StrokeKind::Inside);
            painter.galley(
                pos2(x + 3.0, mid - galley.size().y / 2.0),
                galley,
                colors.ref_fg,
            );
        }
        if let Some(h) = hit {
            hits.push((rect, h));
        }
        x = rect.right() + row_h * 0.5;
    }
    x
}

/// Context menu for a commit row (gitk's `rowctxmenu` / `fakerowmenu`).
fn row_menu(app: &mut GitkApp, ui: &mut Ui) {
    let Some(row) = app.list.ctx_row else {
        ui.close();
        return;
    };
    let Some(commit) = app.store.list.get(row) else {
        ui.close();
        return;
    };
    let id = commit.id;
    let fake = id.is_local_changes();
    let selected = app.selected_commit().map(|c| c.id);
    let mark = app.mark;
    let has_sel = selected.is_some_and(|s| s != id);
    let has_mark = mark.is_some_and(|m| m != id);
    let item = |ui: &mut Ui, enabled: bool, label: &str| -> bool {
        let clicked = ui.add_enabled(enabled, egui::Button::new(label)).clicked();
        if clicked {
            ui.close();
        }
        clicked
    };

    if item(ui, has_sel, "Diff this -> selected") {
        app.show_diff_between(id, selected.unwrap_or(id));
    }
    if item(ui, has_sel, "Diff selected -> this") {
        app.show_diff_between(selected.unwrap_or(id), id);
    }
    if item(ui, true, "Make patch") {
        let from = selected
            .filter(|s| *s != id)
            .or_else(|| app.store.list[row].parents.first().copied());
        let file = app.next_patch_name();
        app.dialogs.patch = Some(PatchDialog::new(&app.store, from.unwrap_or(id), id, file));
    }
    if !fake {
        if item(ui, true, "Create tag") {
            app.dialogs.tag = Some(TagDialog::new(id));
        }
        if item(ui, true, "Copy commit reference") {
            app.copy_reference(id);
        }
        if item(ui, true, "Write commit to file") {
            app.dialogs.write_commit = Some(WriteCommitDialog::new(id));
        }
        if item(ui, true, "Create new branch") {
            app.dialogs.branch = Some(BranchDialog::new(id));
        }
        if item(ui, true, "Cherry-pick this commit") {
            app.dialogs.confirm = Some(Confirm::new(
                format!(
                    "Cherry-pick commit {} onto the current branch?",
                    id.short(12)
                ),
                ConfirmAction::CherryPick(id),
            ));
        }
        if item(ui, true, "Reset HEAD branch to here") {
            app.dialogs.reset = Some(ResetDialog::new(
                &app.store,
                id,
                app.refs.head_branch.clone(),
            ));
        }
        if item(ui, true, "Mark this commit") {
            app.mark = Some(id);
        }
        if item(ui, mark.is_some(), "Return to mark")
            && let Some(m) = mark
            && !app.select_id(m, true)
        {
            app.error("The marked commit is not in this view".into());
        }
        if item(ui, has_mark, "Find descendant of this and mark") {
            app.find_common_descendant(id);
        }
        if item(ui, has_mark, "Compare with marked commit") {
            app.compare_with_mark(id);
        }
    }
    if item(ui, has_mark, "Diff this -> marked commit") {
        app.show_diff_between(id, mark.unwrap_or(id));
    }
    if item(ui, has_mark, "Diff marked commit -> this") {
        app.show_diff_between(mark.unwrap_or(id), id);
    }
    if !fake && item(ui, true, "Revert this commit") {
        app.dialogs.confirm = Some(Confirm::new(
            format!("Revert commit {}?", id.short(12)),
            ConfirmAction::Revert(id),
        ));
    }
}

/// Context menu for a branch label (gitk's `headctxmenu`).
fn head_menu(app: &mut GitkApp, ui: &mut Ui) {
    let Some(head) = app.list.ctx_head.clone() else {
        ui.close();
        return;
    };
    let current = app.refs.head_branch.as_deref() == Some(head.as_str());
    if ui
        .add_enabled(!current, egui::Button::new("Check out this branch"))
        .clicked()
    {
        ui.close();
        app.run_git(
            &format!("Checking out {head}"),
            vec!["checkout".into(), "-q".into(), head.clone()],
            After::Update,
        );
    }
    if ui.button("Rename this branch").clicked() {
        ui.close();
        app.dialogs.rename_branch = Some(crate::ui::dialogs::RenameDialog::new(head.clone()));
    }
    if ui
        .add_enabled(!current, egui::Button::new("Remove this branch"))
        .clicked()
    {
        ui.close();
        let merged = app
            .repo
            .run_text(["branch", "--merged", "HEAD", "--format=%(refname:short)"])
            .is_ok_and(|out| out.lines().any(|l| l == head));
        // git refuses to remove a branch that a worktree has checked out.
        if let Some(worktree) = app.repo.worktree_of_branch(&head).ok().flatten() {
            let changes = !worktree.missing
                && app
                    .repo
                    .worktree_has_changes(&worktree.path)
                    .unwrap_or(true);
            app.dialogs.worktree_branch = Some(WorktreeBranchDialog::new(
                head.clone(),
                !merged,
                worktree,
                changes,
            ));
        } else {
            let msg = if merged {
                format!("Remove branch {head}?")
            } else {
                format!(
                    "The commits on branch {head} aren't on any other branch.\nReally delete branch {head}?"
                )
            };
            app.dialogs.confirm = Some(Confirm::new(
                msg,
                ConfirmAction::DeleteBranch {
                    name: head.clone(),
                    force: !merged,
                },
            ));
        }
    }
    if ui.button("Copy branch name").clicked() {
        ui.close();
        ui.ctx().copy_text(head);
    }
}
