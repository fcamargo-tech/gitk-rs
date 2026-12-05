//! The lower-left pane: search bar, diff options and the commit details /
//! diff text (gitk's `ctext`).
//!
//! The text is drawn row by row (only visible rows are laid out), so even
//! huge diffs stay fast. Selection and copying are implemented on top.

use std::ops::Range;
use std::sync::Arc;

use eframe::egui::{
    self, Color32, CursorIcon, Key, Pos2, Rect, Sense, Stroke, TextEdit, TextFormat, Ui, pos2,
    text::{CCursor, LayoutJob},
    vec2,
};

use crate::app::{Content, GitkApp, WordDiff};
use crate::details::{DiffFilter, LineStyle, Row, Seg};
use crate::git::Oid;
use crate::git::diff::{LineKind, SpanKind};
use crate::split::SplitLayout;

use super::split_view::{self, SplitSel};

/// A position in the document: row and character (not byte) column.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct TextPos {
    pub row: usize,
    pub col: usize,
}

/// Scroll and selection state of the document view (unified or side by
/// side).
#[derive(Debug, Default)]
pub struct DocViewState {
    pub(super) offset: f32,
    pub(super) view_height: f32,
    pub(super) row_height: f32,
    selection: Option<(TextPos, TextPos)>,
    /// The document row last right-clicked.
    pub(super) ctx_row: Option<usize>,
    /// The side-by-side layout and the document generation it is for.
    pub(super) split: Option<(u64, Arc<SplitLayout>)>,
    pub(super) split_sel: Option<SplitSel>,
    /// How far the side-by-side view is scrolled sideways.
    pub(super) h_offset: f32,
}

impl DocViewState {
    pub fn clear_selection(&mut self) {
        self.selection = None;
        self.split_sel = None;
    }
}

pub fn show(app: &mut GitkApp, ui: &mut Ui) {
    search_bar(app, ui);
    options_bar(app, ui);
    ui.add_space(2.0);
    super::pane_frame(&app.prefs).show(ui, |ui| {
        if split_view::active(app) {
            split_view::document(app, ui);
        } else {
            document(app, ui);
        }
    });
}

fn search_bar(app: &mut GitkApp, ui: &mut Ui) {
    ui.horizontal(|ui| {
        if ui
            .button("Search")
            .on_hover_text("Search for the next hit in the diff view (Ctrl-S)")
            .clicked()
        {
            app.search_step(1);
        }
        let resp = ui.add(
            TextEdit::singleline(&mut app.details.search)
                .id(egui::Id::unique("gitk-diff-search"))
                .desired_width(f32::INFINITY),
        );
        if app.focus_search {
            app.focus_search = false;
            resp.request_focus();
        }
        if resp.changed() {
            app.incremental_search();
        }
        if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            app.search_step(1);
            resp.request_focus();
        }
    });
}

fn options_bar(app: &mut GitkApp, ui: &mut Ui) {
    ui.horizontal_wrapped(|ui| {
        let mut filter = app.details.filter;
        ui.radio_value(&mut filter, DiffFilter::Diff, "Diff");
        ui.radio_value(&mut filter, DiffFilter::Old, "Old version");
        ui.radio_value(&mut filter, DiffFilter::New, "New version");
        if filter != app.details.filter {
            app.set_diff_filter(filter);
        }
        ui.add_space(12.0);
        ui.label("Lines of context:");
        let resp = ui.add(egui::DragValue::new(&mut app.prefs.diff_context).range(0..=10_000));
        if resp.changed() && !resp.dragged() || resp.drag_stopped() {
            app.reload_diff();
        }
        let both = app.details.filter == DiffFilter::Diff;
        if ui
            .add_enabled(
                both,
                egui::Checkbox::new(&mut app.prefs.side_by_side, "Side by side"),
            )
            .on_hover_text("Show the old and new versions next to each other")
            .on_disabled_hover_text("Shows both versions: choose Diff")
            .changed()
        {
            // Keep the same lines in view.
            app.details.scroll_to_row = Some(app.details.top_row);
            app.details.view.clear_selection();
        }
        // Staging needs the exact line diff.
        if app.stage.active {
            return;
        }
        if ui
            .checkbox(&mut app.prefs.ignore_space, "Ignore space change")
            .changed()
        {
            app.reload_diff();
        }
        let before = app.details.word_diff;
        super::combo_box("word_diff", app.details.word_diff.label()).show_ui(ui, |ui| {
            for w in WordDiff::ALL {
                ui.selectable_value(&mut app.details.word_diff, w, w.label());
            }
        });
        if before != app.details.word_diff {
            app.reload_diff();
        }
    });
}

/// How a piece of a row is decorated.
#[derive(Debug, Clone, Copy)]
pub(super) enum Overlay {
    Color(Color32),
    Background(Color32),
    Link,
}

/// Builds the layout of one row from its base format and overlays.
pub(super) fn build_job(
    text: &str,
    base: &TextFormat,
    overlays: &[(Range<usize>, Overlay)],
    link: Color32,
) -> LayoutJob {
    let mut cuts: Vec<usize> = vec![0, text.len()];
    for (r, _) in overlays {
        cuts.push(r.start.min(text.len()));
        cuts.push(r.end.min(text.len()));
    }
    cuts.sort_unstable();
    cuts.dedup();
    let mut job = LayoutJob::default();
    for w in cuts.windows(2) {
        let (a, b) = (w[0], w[1]);
        if a >= b || !text.is_char_boundary(a) || !text.is_char_boundary(b) {
            continue;
        }
        let mut fmt = base.clone();
        for (r, o) in overlays {
            if r.start <= a && b <= r.end {
                match *o {
                    Overlay::Color(c) => fmt.color = c,
                    Overlay::Background(c) => fmt.background = c,
                    Overlay::Link => {
                        fmt.color = link;
                        fmt.underline = Stroke::new(1.0, link);
                    }
                }
            }
        }
        job.append(&text[a..b], 0.0, fmt);
    }
    if job.is_empty() {
        job.append("", 0.0, base.clone());
    }
    job
}

/// Everything needed to draw one row.
pub(super) struct RowView {
    pub(super) text: String,
    pub(super) job: LayoutJob,
    /// Full-width background.
    pub(super) background: Option<Color32>,
    /// Commit links and URLs, as byte ranges.
    pub(super) links: Vec<(Range<usize>, LinkTarget)>,
}

#[derive(Debug, Clone)]
pub(super) enum LinkTarget {
    Commit(Oid),
    Url(String),
}

pub(super) fn row_view(app: &GitkApp, row: usize) -> RowView {
    let prefs = &app.prefs;
    let c = &prefs.colors;
    let doc = &app.details.doc;
    let regular = super::text_font(prefs);
    let bold = super::text_font_bold(prefs);
    let mut base = TextFormat {
        font_id: regular,
        color: c.fg,
        ..Default::default()
    };
    let mut overlays: Vec<(Range<usize>, Overlay)> = Vec::new();
    let mut links = Vec::new();
    let mut background = None;
    let text: String;

    match doc.rows[row] {
        Row::Header(i) => {
            let line = &doc.header[i as usize];
            let mut s = String::new();
            for seg in &line.segs {
                let start = s.len();
                s.push_str(seg.text());
                let r = start..s.len();
                match seg {
                    Seg::Text(_) => {}
                    Seg::Commit(id, _) => {
                        overlays.push((r.clone(), Overlay::Link));
                        links.push((r, LinkTarget::Commit(*id)));
                    }
                    Seg::Url(u) => {
                        overlays.push((r.clone(), Overlay::Link));
                        links.push((r, LinkTarget::Url(u.clone())));
                    }
                }
            }
            match line.style {
                LineStyle::Bold => base.font_id = bold,
                LineStyle::Parent(p) => {
                    let label_end = s.find(' ').map_or(0, |i| i + 1);
                    overlays.push((0..label_end, Overlay::Color(c.merge_parent(p))));
                }
                LineStyle::Normal | LineStyle::Comment => {}
            }
            text = s;
        }
        Row::Diff(i) => {
            let line = &doc.diff.lines[i as usize];
            text = line.text.clone();
            match line.kind {
                LineKind::FileSep | LineKind::FileHeader => {
                    base.font_id = bold;
                    base.color = c.file_sep_fg;
                    background = Some(c.file_sep_bg);
                }
                LineKind::Hunk => base.color = c.hunk,
                LineKind::Removed => {
                    base.color = c.diff_old;
                    background = Some(c.diff_old_bg);
                }
                LineKind::Added | LineKind::MergeAdded => {
                    base.color = c.diff_new;
                    background = Some(c.diff_new_bg);
                }
                LineKind::MergeRemoved(p) => base.color = c.merge_parent(p),
                LineKind::Words => {
                    for (kind, r) in &line.spans {
                        match kind {
                            SpanKind::Common => {}
                            SpanKind::Removed => {
                                overlays.push((r.clone(), Overlay::Color(c.diff_old)));
                                if app.details.word_diff == WordDiff::Color {
                                    overlays.push((r.clone(), Overlay::Background(c.diff_old_bg)));
                                }
                            }
                            SpanKind::Added => {
                                overlays.push((r.clone(), Overlay::Color(c.diff_new)));
                                if app.details.word_diff == WordDiff::Color {
                                    overlays.push((r.clone(), Overlay::Background(c.diff_new_bg)));
                                }
                            }
                        }
                    }
                }
                LineKind::Context | LineKind::Meta => {}
            }
        }
    }

    // Search hits.
    let d = &app.details;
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
        overlays.push((range.clone(), Overlay::Background(bg)));
    }

    let job = build_job(&text, &base, &overlays, c.link);
    RowView {
        text,
        job,
        background,
        links,
    }
}

pub(super) fn char_to_byte(text: &str, col: usize) -> usize {
    text.char_indices().nth(col).map_or(text.len(), |(i, _)| i)
}

/// The word (letters, digits and `_`) at character `col` of `text`, as a
/// character range.
pub(super) fn word_at(text: &str, col: usize) -> Option<Range<usize>> {
    let chars: Vec<char> = text.chars().collect();
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    if !chars.get(col).is_some_and(|c| is_word(*c)) {
        return None;
    }
    let mut s = col;
    while s > 0 && is_word(chars[s - 1]) {
        s -= 1;
    }
    let mut e = col;
    while e < chars.len() && is_word(chars[e]) {
        e += 1;
    }
    Some(s..e)
}

/// The rendered text of the selection.
fn selection_text(app: &GitkApp, (a, b): (TextPos, TextPos)) -> String {
    let (start, end) = if a <= b { (a, b) } else { (b, a) };
    let doc = &app.details.doc;
    let mut out = String::new();
    for row in start.row..=end.row.min(doc.len().saturating_sub(1)) {
        let text = doc.row_text(row);
        let from = if row == start.row {
            char_to_byte(&text, start.col)
        } else {
            0
        };
        let to = if row == end.row {
            char_to_byte(&text, end.col)
        } else {
            text.len()
        };
        out.push_str(&text[from.min(to)..to]);
        if row != end.row {
            out.push('\n');
        }
    }
    out
}

#[derive(Debug)]
pub(super) enum Click {
    Commit(Oid),
    Url(String),
}

fn document(app: &mut GitkApp, ui: &mut Ui) {
    let font = super::text_font(&app.prefs);
    let (row_h, char_w) = ui
        .ctx()
        .fonts_mut(|f| (f.row_height(&font).round() + 1.0, f.glyph_width(&font, 'm')));
    let n = app.details.doc.len();

    let st = &mut app.details.view;
    st.row_height = row_h;
    let mut desired = None;
    if let Some(row) = app.details.scroll_to_row.take() {
        desired = Some(row as f32 * row_h);
    }
    if let Some(rows) = app.details.scroll_by_rows.take() {
        desired = Some(st.offset + rows * row_h);
    }
    let max_offset = (row_h * n as f32 - st.view_height).max(0.0);
    let mut area = egui::ScrollArea::both()
        .id_salt("details")
        .auto_shrink([false, false]);
    if let Some(d) = desired {
        area = area.vertical_scroll_offset(d.clamp(0.0, max_offset));
    }

    let content_w = app.details.doc.max_chars() as f32 * char_w + 2.0 * char_w;
    let output = area.show_viewport(ui, |ui, viewport| {
        ui.set_height(row_h * n as f32);
        ui.set_width(content_w.max(ui.available_width()));
        let content = ui.max_rect();
        let first = ((viewport.min.y / row_h).floor().max(0.0) as usize).min(n);
        let last = ((viewport.max.y / row_h).ceil().max(0.0) as usize).min(n);
        let left = content.left() + 4.0;
        let painter = ui.painter().clone();
        let full_w = content.width().max(viewport.width());

        let rows_rect = Rect::from_min_max(
            pos2(content.left(), content.top() + first as f32 * row_h),
            pos2(
                content.left() + full_w,
                content.top() + last.max(first + 1) as f32 * row_h,
            ),
        )
        .union(Rect::from_min_size(
            content.min + viewport.min.to_vec2(),
            viewport.size(),
        ));
        let response = ui.interact(
            rows_rect,
            ui.scope_id().with("doc"),
            Sense::click_and_drag(),
        );

        let mut views = Vec::with_capacity(last - first);
        for row in first..last {
            let y = content.top() + row as f32 * row_h;
            let v = row_view(app, row);
            if let Some(bg) = v.background {
                painter.rect_filled(
                    Rect::from_min_size(pos2(content.left(), y), vec2(full_w, row_h)),
                    0.0,
                    bg,
                );
            }
            let galley = painter.layout_job(v.job.clone());
            views.push((row, v, galley));
        }

        // Selection background.
        if let Some((a, b)) = app.details.view.selection {
            let (s, e) = if a <= b { (a, b) } else { (b, a) };
            let sel_color = ui.visuals().selection.bg_fill;
            for (row, v, galley) in &views {
                if *row < s.row || *row > e.row {
                    continue;
                }
                let y = content.top() + *row as f32 * row_h;
                let x_of = |col: usize| galley.pos_from_cursor(CCursor::new(col)).min.x;
                let sc = if *row == s.row { s.col } else { 0 };
                let x0 = left + x_of(sc);
                let x1 = if *row == e.row {
                    left + x_of(e.col)
                } else {
                    left + galley.size().x + char_w * 0.5
                };
                if x1 > x0 {
                    painter.rect_filled(
                        Rect::from_min_max(pos2(x0, y), pos2(x1, y + row_h)),
                        0.0,
                        sel_color,
                    );
                }
                let _ = v;
            }
        }

        for (row, _, galley) in &views {
            let y = content.top() + *row as f32 * row_h;
            let gy = y + (row_h - galley.size().y) / 2.0;
            painter.galley(pos2(left, gy), galley.clone(), app.prefs.colors.fg);
        }

        // The staging view's hunk buttons, at the right edge of the view.
        let mut hunk_action = None;
        let mut over_button = false;
        if app.stage.active && app.stage.has_hunks() {
            let right = content.left() + viewport.max.x - 4.0;
            for (row, ..) in &views {
                let y = content.top() + *row as f32 * row_h;
                let buttons = super::staging::hunk_buttons(app, ui, *row, right, y, row_h);
                over_button |= buttons.hovered;
                if buttons.action.is_some() {
                    hunk_action = buttons.action;
                }
            }
        }

        // Mouse: hit-testing helpers.
        let to_text_pos = |p: Pos2| -> TextPos {
            let row = (((p.y - content.top()) / row_h).floor().max(0.0) as usize)
                .min(n.saturating_sub(1));
            let col = views
                .iter()
                .find(|(r, ..)| *r == row)
                .map_or(0, |(_, _, g)| {
                    g.cursor_from_pos(vec2(p.x - left, row_h / 2.0)).index.0
                });
            TextPos { row, col }
        };
        let link_at = |p: Pos2| -> Option<LinkTarget> {
            let tp = to_text_pos(p);
            let (_, v, g) = views.iter().find(|(r, ..)| *r == tp.row)?;
            if p.x - left > g.size().x {
                return None;
            }
            let byte = char_to_byte(&v.text, tp.col);
            v.links
                .iter()
                .find(|(r, _)| r.start <= byte && byte < r.end)
                .map(|(_, t)| t.clone())
        };

        let mut click = None;
        if n > 0 {
            // (Over a hunk button, the button's cursor.)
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
                let tp = to_text_pos(origin);
                app.details.view.selection = Some((tp, tp));
            }
            if response.dragged_by(egui::PointerButton::Primary)
                && let Some(p) = response.interact_pointer_pos()
            {
                let tp = to_text_pos(p);
                if let Some((_, head)) = &mut app.details.view.selection {
                    *head = tp;
                }
                // Auto-scroll while dragging past the edges.
                let vis_top = content.top() + viewport.min.y;
                let vis_bottom = content.top() + viewport.max.y;
                if p.y < vis_top {
                    app.details.scroll_by_rows = Some(-1.0);
                } else if p.y > vis_bottom {
                    app.details.scroll_by_rows = Some(1.0);
                }
            }
            if response.clicked()
                && let Some(p) = response.interact_pointer_pos()
            {
                app.details.view.selection = None;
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
                let tp = to_text_pos(p);
                if let Some(word) = word_at(&app.details.doc.row_text(tp.row), tp.col) {
                    app.details.view.selection = Some((
                        TextPos {
                            row: tp.row,
                            col: word.start,
                        },
                        TextPos {
                            row: tp.row,
                            col: word.end,
                        },
                    ));
                }
            }
            if response.secondary_clicked()
                && let Some(p) = response.interact_pointer_pos()
            {
                app.details.view.ctx_row = Some(to_text_pos(p).row);
            }
        }
        (response, click, hunk_action)
    });

    let st = &mut app.details.view;
    st.offset = output.state.clamped_offset().y;
    st.view_height = output.inner_rect.height();
    let top_row = (st.offset / row_h.max(1.0)) as usize;
    app.details.visible_rows = (st.view_height / row_h.max(1.0)) as usize;
    app.diff_scrolled_to(top_row);

    let (response, click, hunk_action) = output.inner;
    if let Some(action) = hunk_action {
        super::staging::run_hunk_action(app, action);
    }
    follow(app, ui, click);

    // Copy (Ctrl-C) when nothing else has keyboard focus.
    if let Some(sel) = app.details.view.selection
        && sel.0 != sel.1
        && !ui.ctx().egui_wants_keyboard_input()
        && ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy)))
    {
        let text = selection_text(app, sel);
        ui.ctx().copy_text(text);
    }

    super::context_menu(&response, |ui| {
        let sel = app.details.view.selection.filter(|(a, b)| a != b);
        let rows = sel.map(|(a, b)| (a.row.min(b.row)..=a.row.max(b.row)).collect());
        diff_menu(app, ui, rows, |app| {
            sel.map_or_default(|sel| selection_text(app, sel))
        });
    });
}

/// Follows a clicked commit link or URL.
pub(super) fn follow(app: &mut GitkApp, ui: &Ui, click: Option<Click>) {
    match click {
        Some(Click::Commit(id)) => {
            if !app.select_id(id, true) {
                app.error(format!(
                    "Commit {} is not in the current view",
                    id.short(12)
                ));
            }
        }
        Some(Click::Url(url)) => open_url(app, ui, &url),
        None => {}
    }
}

fn open_url(app: &mut GitkApp, ui: &Ui, url: &str) {
    let browser = app.prefs.web_browser.trim();
    if browser.is_empty() {
        ui.ctx().open_url(egui::OpenUrl::new_tab(url));
    } else if let Err(e) = app.repo.spawn_detached(browser, [url]) {
        app.error(format!("Error starting web browser: {e}"));
    }
}

/// gitk's `diff_menu` plus copy commands. `selected` holds the document
/// rows of the selection, if there is one, and `copy` gives its text.
pub(super) fn diff_menu(
    app: &mut GitkApp,
    ui: &mut Ui,
    selected: Option<Vec<usize>>,
    copy: impl FnOnce(&GitkApp) -> String,
) {
    let row = app.details.view.ctx_row;
    let has_selection = selected.is_some();
    if app.stage.active {
        super::staging::diff_menu(app, ui, selected, row);
    }
    let is_commit = matches!(app.details.content, Content::Commit(_));
    let line = row.and_then(|r| app.details.doc.diff_line(r));
    let has_origin = is_commit
        && line.is_some_and(|l| {
            l.file.is_some()
                && matches!(
                    l.kind,
                    LineKind::Context
                        | LineKind::Removed
                        | LineKind::MergeRemoved(_)
                        | LineKind::Words
                        | LineKind::Added
                        | LineKind::MergeAdded
                )
        });
    if ui
        .add_enabled(has_origin, egui::Button::new("Show origin of this line"))
        .clicked()
    {
        ui.close();
        if let Some(r) = row {
            app.show_line_origin(r);
        }
    }
    if ui
        .add_enabled(
            has_origin,
            egui::Button::new("Run git gui blame on this line"),
        )
        .clicked()
    {
        ui.close();
        if let Some(r) = row {
            app.gui_blame_line(r);
        }
    }
    ui.separator();
    if ui
        .add_enabled(has_selection, egui::Button::new("Copy"))
        .clicked()
    {
        ui.close();
        let text = copy(app);
        ui.ctx().copy_text(text);
    }
    if ui.button("Copy all").clicked() {
        ui.close();
        let text = app.details.doc.to_text();
        ui.ctx().copy_text(text);
    }
}
