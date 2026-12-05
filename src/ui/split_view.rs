//! The side-by-side diff view, as meld shows one: the old version at the
//! left, the new one at the right, and between them bands that join each
//! change to the lines replacing it. Rows that belong to neither side (the
//! commit's header, file separators, `@@` lines, merges' combined diffs)
//! span the whole width.
//!
//! Like the unified view, only the visible rows are laid out. A selection
//! stays on the side where it started, so copying gives that version's text.

use std::ops::Range;
use std::sync::Arc;

use eframe::egui::{
    self, Align2, Color32, CursorIcon, Galley, Mesh, Painter, Pos2, Rect, Sense, Shape, Stroke,
    TextFormat, Ui, pos2, text::CCursor, vec2,
};

use super::details_view::{self, Click, LinkTarget, Overlay, RowView, TextPos};
use super::hscroll::Extent;
use crate::app::{Content, GitkApp};
use crate::details::DiffFilter;
use crate::split::{Cell, Side, SplitLayout, SplitRow, inline_diff};

/// Space between a side's line numbers and its text.
const PAD: f32 = 6.0;

/// Whether the diff is shown side by side: asked for, and a diff (not a
/// file's contents or a tag) with both versions shown.
#[must_use]
pub fn active(app: &GitkApp) -> bool {
    app.prefs.side_by_side
        && app.details.filter == DiffFilter::Diff
        && matches!(
            app.details.content,
            Content::Commit(_) | Content::Between { .. } | Content::Stage(Some(_))
        )
}

/// A selection in the side-by-side view: rows are the view's, columns are
/// characters of the text shown on `side` (or of a full row).
#[derive(Debug, Clone, Copy)]
pub struct SplitSel {
    pub side: Side,
    pub anchor: TextPos,
    pub head: TextPos,
}

impl SplitSel {
    fn ordered(self) -> (TextPos, TextPos) {
        if self.anchor <= self.head {
            (self.anchor, self.head)
        } else {
            (self.head, self.anchor)
        }
    }

    fn is_empty(self) -> bool {
        self.anchor == self.head
    }
}

const SIDES: [Side; 2] = [Side::Old, Side::New];

fn index(side: Side) -> usize {
    match side {
        Side::Old => 0,
        Side::New => 1,
    }
}

fn other(side: Side) -> Side {
    match side {
        Side::Old => Side::New,
        Side::New => Side::Old,
    }
}

/// Where things are across the view.
#[derive(Debug, Clone, Copy)]
struct Geometry {
    left: f32,
    width: f32,
    /// The width of each side.
    half: f32,
    /// The width of the space between the sides.
    gutter: f32,
    /// The width of a side's line numbers.
    num_w: f32,
    h_offset: f32,
}

impl Geometry {
    fn new(view: Rect, char_w: f32, max_line_no: u32, h_offset: f32) -> Self {
        let gutter = (char_w * 2.5).max(24.0).round();
        let half = ((view.width() - gutter) / 2.0).max(0.0).floor();
        let digits = max_line_no.max(1).ilog10() + 1;
        let num_w = (digits as f32 * char_w + 10.0).round();
        Self {
            left: view.left(),
            width: view.width(),
            half,
            gutter,
            num_w,
            h_offset,
        }
    }

    fn side_x(self, side: Side) -> f32 {
        match side {
            Side::Old => self.left,
            Side::New => self.left + self.half + self.gutter,
        }
    }

    fn gutter_x(self) -> (f32, f32) {
        let x = self.left + self.half;
        (x, x + self.gutter)
    }

    /// The x range of a side's text (its line numbers are at the left).
    fn text_area(self, side: Side) -> (f32, f32) {
        let x = self.side_x(side);
        (x + self.num_w, x + self.half)
    }

    /// Where a side's text starts, scrolled.
    fn text_x(self, side: Side) -> f32 {
        self.side_x(side) + self.num_w + PAD - self.h_offset
    }

    /// The room for a side's text.
    fn text_width(self) -> f32 {
        (self.half - self.num_w - PAD - 4.0).max(0.0)
    }

    /// Where a full row's text starts, scrolled.
    fn full_x(self) -> f32 {
        self.left + 4.0 - self.h_offset
    }

    fn side_at(self, x: f32) -> Side {
        if x < self.left + self.half + self.gutter / 2.0 {
            Side::Old
        } else {
            Side::New
        }
    }
}

/// One side of a visible row.
struct CellView {
    cell: Cell,
    galley: Arc<Galley>,
    /// Part of a change (not an unchanged line).
    changed: bool,
}

/// A visible row, laid out.
enum Line {
    Full {
        row: usize,
        view: RowView,
        galley: Arc<Galley>,
    },
    Pair([Option<CellView>; 2]),
}

impl Line {
    /// The galley at `side` and where its text starts.
    fn galley(&self, side: Side, geo: Geometry) -> Option<(&Arc<Galley>, f32)> {
        match self {
            Self::Full { galley, .. } => Some((galley, geo.full_x())),
            Self::Pair(cells) => cells[index(side)]
                .as_ref()
                .map(|c| (&c.galley, geo.text_x(side))),
        }
    }

    /// The text at `side`.
    fn text(&self, side: Side) -> Option<&str> {
        match self {
            Self::Full { view, .. } => Some(&view.text),
            Self::Pair(cells) => cells[index(side)].as_ref().map(|c| c.cell.text.as_str()),
        }
    }
}

/// The colours of a side's changes.
#[derive(Debug, Clone, Copy)]
struct ChangeColors {
    text: Color32,
    /// Changed lines.
    bg: Color32,
    /// The words that changed within a line.
    strong: Color32,
    /// The band between the sides.
    band: Color32,
    /// The lines around a change.
    edge: Color32,
}

impl ChangeColors {
    fn of(app: &GitkApp, side: Side) -> Self {
        let c = &app.prefs.colors;
        let (text, bg) = match side {
            Side::Old => (c.diff_old, c.diff_old_bg),
            Side::New => (c.diff_new, c.diff_new_bg),
        };
        Self {
            text,
            bg,
            strong: bg.lerp_to_gamma(text, 0.22),
            band: bg.lerp_to_gamma(text, 0.15),
            edge: bg.lerp_to_gamma(text, 0.4),
        }
    }
}

/// Lays out the two sides of a row.
fn pair(
    app: &GitkApp,
    painter: &Painter,
    old: Option<usize>,
    new: Option<usize>,
    colors: &[ChangeColors; 2],
) -> [Option<CellView>; 2] {
    let c = &app.prefs.colors;
    let d = &app.details;
    let font = super::text_font(&app.prefs);
    let cell =
        |r: Option<usize>, side| r.and_then(|r| Some((r, Cell::of(d.doc.diff_line(r)?, side))));
    let cells = [cell(old, Side::Old), cell(new, Side::New)];
    // A replaced line: the words that changed.
    let mut inline = match &cells {
        [Some((_, a)), Some((_, b))]
            if old != new && a.changed.is_empty() && b.changed.is_empty() =>
        {
            inline_diff(&a.text, &b.text)
        }
        _ => None,
    };
    let replaced = old != new;

    let mut out = [None, None];
    for (side, entry) in SIDES.into_iter().zip(cells) {
        let Some((row, cell)) = entry else {
            continue;
        };
        let i = index(side);
        let changed = replaced || !cell.changed.is_empty();
        let mut overlays: Vec<(Range<usize>, Overlay)> = Vec::new();
        let marks = if cell.changed.is_empty() {
            inline
                .as_mut()
                .map_or_default(|m| std::mem::take(&mut m[i]))
        } else {
            cell.changed.clone()
        };
        for r in marks {
            overlays.push((r, Overlay::Background(colors[i].strong)));
        }
        let first = d.search_hits.partition_point(|(r, _)| *r < row);
        for (k, (r, range)) in d.search_hits.iter().enumerate().skip(first) {
            if *r != row {
                break;
            }
            let bg = if d.search_cur == Some(k) {
                c.current_hit_bg
            } else {
                c.found_bg
            };
            for r in cell.map(range) {
                overlays.push((r, Overlay::Background(bg)));
            }
        }
        let base = TextFormat {
            font_id: font.clone(),
            color: if changed { colors[i].text } else { c.fg },
            ..Default::default()
        };
        let job = details_view::build_job(&cell.text, &base, &overlays, c.link);
        out[i] = Some(CellView {
            galley: painter.layout_job(job),
            cell,
            changed,
        });
    }
    out
}

/// Diagonal lines over a side that has no line in a row, in content
/// coordinates so that they join up from row to row.
fn hatch(painter: &Painter, rect: Rect, content_top: f32, color: Color32) {
    const STEP: f32 = 8.0;
    let painter = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
    let stroke = Stroke::new(1.0, color);
    let (y0, y1) = (rect.top() - content_top, rect.bottom() - content_top);
    // Lines x + y = k * STEP.
    let mut k = ((rect.left() + y0) / STEP).floor() * STEP;
    while k - y1 <= rect.right() {
        painter.line_segment(
            [pos2(k - y0, rect.top()), pos2(k - y1, rect.bottom())],
            stroke,
        );
        k += STEP;
    }
}

/// The band between the sides joining a change's old lines (top to
/// `bottom[0]`) to its new ones (top to `bottom[1]`).
fn band(
    painter: &Painter,
    (x0, x1): (f32, f32),
    top: f32,
    bottom: [f32; 2],
    colors: [ChangeColors; 2],
) {
    const STEPS: u32 = 16;
    let mut mesh = Mesh::default();
    let mut curve = Vec::with_capacity(STEPS as usize + 1);
    for i in 0..=STEPS {
        let t = i as f32 / STEPS as f32;
        let s = t * t * (3.0 - 2.0 * t);
        let x = x0 + (x1 - x0) * t;
        let y = bottom[0] + (bottom[1] - bottom[0]) * s;
        let color = colors[0].band.lerp_to_gamma(colors[1].band, t);
        let k = mesh.vertices.len() as u32;
        mesh.colored_vertex(pos2(x, top), color);
        mesh.colored_vertex(pos2(x, y), color);
        if i > 0 {
            mesh.add_triangle(k - 2, k - 1, k);
            mesh.add_triangle(k - 1, k, k + 1);
        }
        curve.push(pos2(x, y));
    }
    painter.add(Shape::mesh(mesh));
    let stroke = Stroke::new(1.0, colors[0].edge.lerp_to_gamma(colors[1].edge, 0.5));
    painter.line_segment([pos2(x0, top), pos2(x1, top)], stroke);
    painter.add(Shape::line(curve, stroke));
}

/// The text of the selection.
fn selection_text(app: &GitkApp, layout: &SplitLayout, sel: SplitSel) -> String {
    let (s, e) = sel.ordered();
    let doc = &app.details.doc;
    let mut out = String::new();
    let mut first = true;
    for (k, row) in layout.rows.iter().enumerate().take(e.row + 1).skip(s.row) {
        let text = match *row {
            SplitRow::Full(r) => doc.row_text(r).into_owned(),
            row @ SplitRow::Pair { .. } => {
                match row.doc_row(sel.side).and_then(|r| doc.diff_line(r)) {
                    Some(line) => Cell::of(line, sel.side).text,
                    None => continue,
                }
            }
        };
        let from = if k == s.row {
            details_view::char_to_byte(&text, s.col)
        } else {
            0
        };
        let to = if k == e.row {
            details_view::char_to_byte(&text, e.col)
        } else {
            text.len()
        };
        if !first {
            out.push('\n');
        }
        first = false;
        out.push_str(&text[from.min(to)..to]);
    }
    out
}

/// The document rows of the selection, on its side.
fn selected_rows(layout: &SplitLayout, sel: SplitSel) -> Vec<usize> {
    let (s, e) = sel.ordered();
    let end = (e.row + 1).min(layout.rows.len());
    layout.rows[s.row.min(end)..end]
        .iter()
        .filter_map(|row| row.doc_row(sel.side))
        .collect()
}

/// The layout of the current document, built again when it changes.
fn layout(app: &mut GitkApp) -> Arc<SplitLayout> {
    let generation = app.details.doc.generation();
    let view = &mut app.details.view;
    if let Some((g, layout)) = &view.split
        && *g == generation
    {
        return Arc::clone(layout);
    }
    let layout = Arc::new(SplitLayout::build(&app.details.doc));
    view.split = Some((generation, Arc::clone(&layout)));
    view.split_sel = None;
    layout
}

pub fn document(app: &mut GitkApp, ui: &mut Ui) {
    let layout = layout(app);
    let font = super::text_font(&app.prefs);
    let (row_h, char_w) = ui
        .ctx()
        .fonts_mut(|f| (f.row_height(&font).round() + 1.0, f.glyph_width(&font, 'm')));
    let n = layout.rows.len();

    let st = &mut app.details.view;
    st.row_height = row_h;
    let mut desired = None;
    if let Some(row) = app.details.scroll_to_row.take() {
        desired = Some(layout.row_of(row) as f32 * row_h);
    }
    if let Some(rows) = app.details.scroll_by_rows.take() {
        desired = Some(st.offset + rows * row_h);
    }
    let max_offset = (row_h * n as f32 - st.view_height).max(0.0);
    let mut area = egui::ScrollArea::vertical()
        .id_salt("details-split")
        .auto_shrink([false, false]);
    if let Some(d) = desired {
        area = area.vertical_scroll_offset(d.clamp(0.0, max_offset));
    }

    let output = area.show_viewport(ui, |ui, viewport| {
        ui.set_height(row_h * n as f32);
        let content = ui.max_rect();
        let visible = Rect::from_min_size(content.min + viewport.min.to_vec2(), viewport.size());
        let geo = Geometry::new(
            visible,
            char_w,
            layout.max_line_no,
            app.details.view.h_offset,
        );
        let first = ((viewport.min.y / row_h).floor().max(0.0) as usize).min(n);
        let last = ((viewport.max.y / row_h).ceil().max(0.0) as usize).min(n);
        let y_of = |k: usize| content.top() + k as f32 * row_h;
        let painter = ui.painter().clone();
        let response = ui.interact(visible, ui.scope_id().with("doc"), Sense::click_and_drag());

        let colors = [
            ChangeColors::of(app, Side::Old),
            ChangeColors::of(app, Side::New),
        ];
        let fg = app.prefs.colors.fg;
        let dark = ui.visuals().dark_mode;
        let gutter_bg = app
            .prefs
            .colors
            .bg
            .lerp_to_gamma(fg, if dark { 0.05 } else { 0.035 });
        let number_color = fg.gamma_multiply(0.45);
        let filler = fg.gamma_multiply(if dark { 0.14 } else { 0.12 });

        let lines: Vec<(usize, Line)> = (first..last)
            .map(|k| {
                let line = match layout.rows[k] {
                    SplitRow::Full(row) => {
                        let view = details_view::row_view(app, row);
                        let galley = painter.layout_job(view.job.clone());
                        Line::Full { row, view, galley }
                    }
                    SplitRow::Pair { old, new } => {
                        Line::Pair(pair(app, &painter, old, new, &colors))
                    }
                };
                (k, line)
            })
            .collect();

        // Backgrounds and line numbers.
        let (g0, g1) = geo.gutter_x();
        for (k, line) in &lines {
            let y = y_of(*k);
            match line {
                Line::Full { view, .. } => {
                    if let Some(bg) = view.background {
                        painter.rect_filled(
                            Rect::from_min_size(pos2(geo.left, y), vec2(geo.width, row_h)),
                            0.0,
                            bg,
                        );
                    }
                }
                Line::Pair(cells) => {
                    painter.rect_filled(
                        Rect::from_x_y_ranges(g0..=g1, y..=y + row_h),
                        0.0,
                        gutter_bg,
                    );
                    for side in SIDES {
                        let i = index(side);
                        let (t0, t1) = geo.text_area(side);
                        let numbers = Rect::from_x_y_ranges(geo.side_x(side)..=t0, y..=y + row_h);
                        let text = Rect::from_x_y_ranges(t0..=t1, y..=y + row_h);
                        let Some(cv) = &cells[i] else {
                            painter.rect_filled(numbers, 0.0, gutter_bg);
                            hatch(&painter, text, content.top(), filler);
                            continue;
                        };
                        if cv.changed {
                            painter.rect_filled(text, 0.0, colors[i].bg);
                            painter.rect_filled(numbers, 0.0, colors[i].band);
                        } else {
                            painter.rect_filled(numbers, 0.0, gutter_bg);
                        }
                        if cv.cell.line_no > 0 {
                            painter.text(
                                pos2(t0 - 5.0, y + row_h / 2.0),
                                Align2::RIGHT_CENTER,
                                cv.cell.line_no.to_string(),
                                font.clone(),
                                number_color,
                            );
                        }
                    }
                }
            }
        }

        // Selection background.
        let sel = app.details.view.split_sel;
        if let Some(sel) = sel.filter(|s| !s.is_empty()) {
            let (s, e) = sel.ordered();
            let sel_color = ui.visuals().selection.bg_fill;
            for (k, line) in &lines {
                if *k < s.row || *k > e.row {
                    continue;
                }
                let Some((galley, x)) = line.galley(sel.side, geo) else {
                    continue;
                };
                let x_of = |col: usize| galley.pos_from_cursor(CCursor::new(col)).min.x;
                let x0 = x + if *k == s.row { x_of(s.col) } else { 0.0 };
                let x1 = if *k == e.row {
                    x + x_of(e.col)
                } else {
                    x + galley.size().x + char_w * 0.5
                };
                let clip = match line {
                    Line::Full { .. } => visible,
                    Line::Pair(_) => {
                        let (t0, t1) = geo.text_area(sel.side);
                        Rect::from_x_y_ranges(t0..=t1, visible.y_range())
                    }
                };
                if x1 > x0 {
                    painter
                        .with_clip_rect(clip.intersect(painter.clip_rect()))
                        .rect_filled(
                            Rect::from_min_max(pos2(x0, y_of(*k)), pos2(x1, y_of(*k) + row_h)),
                            0.0,
                            sel_color,
                        );
                }
            }
        }

        // Text.
        let clips = SIDES.map(|side| {
            let (t0, t1) = geo.text_area(side);
            painter.with_clip_rect(
                Rect::from_x_y_ranges(t0 + 1.0..=t1, visible.y_range())
                    .intersect(painter.clip_rect()),
            )
        });
        for (k, line) in &lines {
            let y = y_of(*k);
            match line {
                Line::Full { galley, .. } => {
                    let gy = y + (row_h - galley.size().y) / 2.0;
                    painter.galley(pos2(geo.full_x(), gy), galley.clone(), fg);
                }
                Line::Pair(cells) => {
                    for side in SIDES {
                        if let Some(cv) = &cells[index(side)] {
                            let gy = y + (row_h - cv.galley.size().y) / 2.0;
                            clips[index(side)].galley(
                                pos2(geo.text_x(side), gy),
                                cv.galley.clone(),
                                fg,
                            );
                        }
                    }
                }
            }
        }

        // The changes: lines around them on each side, and the bands
        // between.
        for block in layout.blocks_in(first..last) {
            let top = y_of(block.start);
            let bottoms = [y_of(block.start + block.old), y_of(block.start + block.new)];
            let band_colors = match (block.old, block.new) {
                (0, _) => [colors[1]; 2],
                (_, 0) => [colors[0]; 2],
                _ => colors,
            };
            band(&painter, (g0, g1), top, bottoms, band_colors);
            for side in SIDES {
                let i = index(side);
                let (x0, x1) = (geo.side_x(side), geo.side_x(side) + geo.half);
                let stroke = Stroke::new(1.0, band_colors[i].edge);
                painter.hline(x0..=x1, top, stroke);
                if bottoms[i] > top {
                    painter.hline(x0..=x1, bottoms[i], stroke);
                }
            }
        }

        // The staging view's hunk buttons, on the `@@` rows.
        let mut hunk_action = None;
        let mut over_button = false;
        if app.stage.active && app.stage.has_hunks() {
            let right = visible.right() - 4.0;
            for (k, line) in &lines {
                if let Line::Full { row, .. } = line {
                    let buttons =
                        super::staging::hunk_buttons(app, ui, *row, right, y_of(*k), row_h);
                    over_button |= buttons.hovered;
                    if buttons.action.is_some() {
                        hunk_action = buttons.action;
                    }
                }
            }
        }

        // Mouse.
        let line_at = |k: usize| lines.iter().find(|(r, _)| *r == k).map(|(_, l)| l);
        let row_at = |p: Pos2| {
            (((p.y - content.top()) / row_h).floor().max(0.0) as usize).min(n.saturating_sub(1))
        };
        let pos_at = |p: Pos2, side: Side| -> TextPos {
            let row = row_at(p);
            let col = line_at(row)
                .and_then(|l| l.galley(side, geo))
                .map_or(0, |(g, x)| {
                    g.cursor_from_pos(vec2(p.x - x, row_h / 2.0)).index.0
                });
            TextPos { row, col }
        };
        let link_at = |p: Pos2| -> Option<LinkTarget> {
            let Some(Line::Full { view, galley, .. }) = line_at(row_at(p)) else {
                return None;
            };
            let x = p.x - geo.full_x();
            if x > galley.size().x {
                return None;
            }
            let col = galley.cursor_from_pos(vec2(x, row_h / 2.0)).index.0;
            let byte = details_view::char_to_byte(&view.text, col);
            view.links
                .iter()
                .find(|(r, _)| r.start <= byte && byte < r.end)
                .map(|(_, t)| t.clone())
        };

        let mut click = None;
        if n > 0 {
            if over_button {
            } else if let Some(p) = response.hover_pos()
                && link_at(p).is_some()
            {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            } else if response.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::Text);
            }
            if response.drag_started_by(egui::PointerButton::Primary)
                && let Some(p) = response.interact_pointer_pos()
            {
                let origin = ui.input(|i| i.pointer.press_origin()).unwrap_or(p);
                let side = geo.side_at(origin.x);
                let at = pos_at(origin, side);
                app.details.view.split_sel = Some(SplitSel {
                    side,
                    anchor: at,
                    head: at,
                });
            }
            if response.dragged_by(egui::PointerButton::Primary)
                && let Some(p) = response.interact_pointer_pos()
            {
                if let Some(sel) = &mut app.details.view.split_sel {
                    sel.head = pos_at(p, sel.side);
                }
                // Auto-scroll while dragging past the edges.
                if p.y < visible.top() {
                    app.details.scroll_by_rows = Some(-1.0);
                } else if p.y > visible.bottom() {
                    app.details.scroll_by_rows = Some(1.0);
                }
            }
            if response.clicked()
                && let Some(p) = response.interact_pointer_pos()
            {
                app.details.view.split_sel = None;
                click = match link_at(p) {
                    Some(LinkTarget::Commit(id)) => Some(Click::Commit(id)),
                    Some(LinkTarget::Url(u)) => Some(Click::Url(u)),
                    None => None,
                };
            }
            if response.double_clicked()
                && let Some(p) = response.interact_pointer_pos()
            {
                // Select the word under the pointer.
                let side = geo.side_at(p.x);
                let at = pos_at(p, side);
                if let Some(text) = line_at(at.row).and_then(|l| l.text(side))
                    && let Some(word) = details_view::word_at(text, at.col)
                {
                    app.details.view.split_sel = Some(SplitSel {
                        side,
                        anchor: TextPos {
                            row: at.row,
                            col: word.start,
                        },
                        head: TextPos {
                            row: at.row,
                            col: word.end,
                        },
                    });
                }
            }
            if response.secondary_clicked()
                && let Some(p) = response.interact_pointer_pos()
            {
                let side = geo.side_at(p.x);
                let row = layout.rows[row_at(p)];
                app.details.view.ctx_row = row.doc_row(side).or(row.doc_row(other(side)));
            }
        }

        // Scrolling sideways: as far as the longest line of a side, or of a
        // full row.
        let text_w = geo.text_width();
        let side_need = layout.side_chars as f32 * char_w + char_w;
        let full_need = layout.full_chars as f32 * char_w + 8.0;
        let max = (side_need - text_w)
            .max(full_need - (geo.width - 8.0))
            .max(0.0);
        let mut offset = app.details.view.h_offset;
        super::hscroll::show(
            ui,
            ui.scope_id().with("hscroll"),
            visible,
            visible,
            Extent {
                content: text_w + max,
                view: text_w,
            },
            &mut offset,
        );
        app.details.view.h_offset = offset;

        (response, click, hunk_action)
    });

    let st = &mut app.details.view;
    st.offset = output.state.clamped_offset().y;
    st.view_height = output.inner_rect.height();
    let top = ((st.offset / row_h.max(1.0)) as usize).min(n.saturating_sub(1));
    app.details.visible_rows = (st.view_height / row_h.max(1.0)) as usize;
    app.diff_scrolled_to(layout.rows.get(top).map_or(0, |r| r.first_doc_row()));

    let (response, click, hunk_action) = output.inner;
    if let Some(action) = hunk_action {
        super::staging::run_hunk_action(app, action);
    }
    details_view::follow(app, ui, click);

    // Copy (Ctrl-C) when nothing else has keyboard focus.
    if let Some(sel) = app.details.view.split_sel.filter(|s| !s.is_empty())
        && !ui.ctx().egui_wants_keyboard_input()
        && ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy)))
    {
        let text = selection_text(app, &layout, sel);
        ui.ctx().copy_text(text);
    }

    super::context_menu(&response, |ui| {
        let sel = app.details.view.split_sel.filter(|s| !s.is_empty());
        let rows = sel.map(|s| selected_rows(&layout, s));
        details_view::diff_menu(app, ui, rows, |app| {
            sel.map_or_default(|s| selection_text(app, &layout, s))
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_is_ordered() {
        let a = TextPos { row: 3, col: 1 };
        let b = TextPos { row: 1, col: 9 };
        let sel = SplitSel {
            side: Side::New,
            anchor: a,
            head: b,
        };
        assert_eq!(sel.ordered(), (b, a));
        assert!(!sel.is_empty());
    }

    #[test]
    fn sides_split_the_width() {
        let view = Rect::from_min_size(pos2(10.0, 0.0), vec2(1000.0, 500.0));
        let geo = Geometry::new(view, 8.0, 1234, 0.0);
        assert_eq!(geo.side_at(10.0), Side::Old);
        assert_eq!(geo.side_at(1009.0), Side::New);
        assert!(geo.side_x(Side::New) + geo.half <= view.right());
        // Four digits of line numbers fit.
        assert!(geo.num_w >= 4.0 * 8.0);
        assert!(geo.text_x(Side::Old) > geo.side_x(Side::Old) + geo.num_w);
    }
}
