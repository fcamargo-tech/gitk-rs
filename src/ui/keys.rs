//! Keyboard bindings, following gitk's (see Help → Key bindings).

use eframe::egui::{self, Context, Key, Modifiers};

use crate::app::GitkApp;
use crate::ui::dialogs::{RefsDialog, ViewEditor};
use crate::ui::toolbar::{FIND_ENTRY, SHA_ENTRY};

/// The text shown by Help → Key bindings.
pub fn help_text() -> String {
    let m = super::menu::cmd_key();
    format!(
        "\
<{m}-Q>\t\tQuit
<{m}-W>\t\tClose window
<Home>\t\tMove to first commit
<End>\t\tMove to last commit
<Up>, p, k\tMove up one commit
<Down>, n, j\tMove down one commit
<Left>, z, h\tGo back in history list
<Right>, x, l\tGo forward in history list
<{m}-n>\t\tGo to n-th parent of current commit in history list
<PageUp>\tMove up one page in commit list
<PageDown>\tMove down one page in commit list
<{m}-Home>\tScroll to top of commit list
<{m}-End>\tScroll to bottom of commit list
<{m}-Up>\tScroll commit list up one line
<{m}-Down>\tScroll commit list down one line
<{m}-PageUp>\tScroll commit list up one page
<{m}-PageDown>\tScroll commit list down one page
<Shift-Up>\tFind backwards (upwards, later commits)
<Shift-Down>\tFind forwards (downwards, earlier commits)
<Delete>, b\tScroll diff view up one page
<Backspace>\tScroll diff view up one page
<Space>\t\tScroll diff view down one page
u\t\tScroll diff view up 18 lines
d\t\tScroll diff view down 18 lines
<{m}-F>\t\tFind
<{m}-G>\t\tMove to next find hit
<Return>\tMove to next find hit
g\t\tGo to commit
/\t\tFocus the search box
?\t\tMove to previous find hit
f\t\tScroll diff view to next file
<{m}-S>\t\tSearch for next hit in diff view
<{m}-R>\t\tSearch for previous hit in diff view
<{m}-KP+>\tIncrease font size
<{m}-plus>\tIncrease font size
<{m}-KP->\tDecrease font size
<{m}-minus>\tDecrease font size
<F5>\t\tUpdate

In the staging view (select a local-changes row):
<Up>\t\tShow the previous changed file
<Down>\t\tShow the next changed file
<{m}-T>\t\tStage the file shown
<{m}-U>\t\tUnstage the file shown
<{m}-Enter>\tCommit
"
    )
}

const NONE: Modifiers = Modifiers::NONE;
const SHIFT: Modifiers = Modifiers::SHIFT;
const CMD: Modifiers = Modifiers::COMMAND;

/// A single-key binding's action; the argument is the diff view page size.
type Action = fn(&mut GitkApp, f32);

fn press(ctx: &Context, mods: Modifiers, key: Key) -> bool {
    ctx.input_mut(|i| i.consume_key(mods, key))
}

/// Changes all font sizes by `delta` points (Ctrl-+ / Ctrl--).
fn change_font_size(app: &mut GitkApp, delta: f32) {
    let p = &mut app.prefs;
    for size in [
        &mut p.main_font_size,
        &mut p.text_font_size,
        &mut p.ui_font_size,
    ] {
        *size = (*size + delta).clamp(6.0, 40.0);
    }
}

pub fn handle(app: &mut GitkApp, ctx: &Context) {
    // Modal dialogs own the keyboard.
    if app.dialogs.is_modal_open() {
        return;
    }

    // Bindings that work everywhere.
    if press(ctx, CMD, Key::Q) || press(ctx, CMD, Key::W) {
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }
    // Update (F5) and Reload (Shift-F5) both re-read refs and reload. (In
    // the view editor, F5 applies the view.)
    if app.dialogs.view_editor.is_none()
        && (press(ctx, SHIFT, Key::F5) || press(ctx, NONE, Key::F5))
    {
        app.update_commits();
    }
    if press(ctx, NONE, Key::F2) {
        app.dialogs.refs = Some(RefsDialog::default());
    }
    if press(ctx, SHIFT, Key::F4) {
        app.dialogs.view_editor = Some(ViewEditor::new_view(app.views.len()));
    } else if press(ctx, NONE, Key::F4) {
        app.dialogs.view_editor = Some(if app.cur_view > 0 {
            ViewEditor::edit(app.cur_view, &app.views[app.cur_view])
        } else {
            ViewEditor::new_view(app.views.len())
        });
    }
    if press(ctx, CMD, Key::F) {
        if app.find.query.is_empty() {
            app.focus_find = true;
        } else {
            app.find_next(1);
        }
    }
    if press(ctx, CMD, Key::G) {
        app.find_next(1);
    }
    if press(ctx, CMD, Key::S) {
        app.search_step(1);
    }
    if press(ctx, CMD, Key::R) {
        app.search_step(-1);
    }
    if press(ctx, CMD, Key::Plus) || press(ctx, CMD, Key::Equals) {
        change_font_size(app, 1.0);
    }
    if press(ctx, CMD, Key::Minus) {
        change_font_size(app, -1.0);
    }
    for (n, key) in [
        Key::Num1,
        Key::Num2,
        Key::Num3,
        Key::Num4,
        Key::Num5,
        Key::Num6,
        Key::Num7,
        Key::Num8,
        Key::Num9,
    ]
    .into_iter()
    .enumerate()
    {
        if press(ctx, CMD, key) {
            app.go_to_parent(n + 1);
        }
    }

    // Commit-list scrolling with the command modifier.
    let page = app.list.rows_per_page() as f32;
    if press(ctx, CMD, Key::Home) {
        app.list.scroll_to_end = Some(false);
    }
    if press(ctx, CMD, Key::End) {
        app.list.scroll_to_end = Some(true);
    }
    if press(ctx, CMD, Key::ArrowUp) {
        app.list.scroll_by = Some(-1.0);
    }
    if press(ctx, CMD, Key::ArrowDown) {
        app.list.scroll_by = Some(1.0);
    }
    if press(ctx, CMD, Key::PageUp) {
        app.list.scroll_by = Some(-page);
    }
    if press(ctx, CMD, Key::PageDown) {
        app.list.scroll_by = Some(page);
    }

    // Arrow keys also work while the find or commit-id entries have focus,
    // as in gitk; other text fields keep them.
    let focused = ctx.memory(egui::Memory::focused);
    let in_entry = ctx.egui_wants_keyboard_input();
    let nav_ok = !in_entry
        || focused
            .is_some_and(|f| f == egui::Id::unique(FIND_ENTRY) || f == egui::Id::unique(SHA_ENTRY));
    if nav_ok {
        // In the staging view, Up and Down go through its files (p, n, j
        // and k still move in the commit list).
        let step = |app: &mut GitkApp, delta: isize| {
            if app.stage.active {
                app.select_stage_file_relative(delta);
            } else {
                app.select_relative(delta);
            }
        };
        if press(ctx, SHIFT, Key::ArrowUp) {
            app.find_next(-1);
        } else if press(ctx, NONE, Key::ArrowUp) {
            step(app, -1);
        }
        if press(ctx, SHIFT, Key::ArrowDown) {
            app.find_next(1);
        } else if press(ctx, NONE, Key::ArrowDown) {
            step(app, 1);
        }
        if press(ctx, NONE, Key::PageUp) {
            app.list.scroll_by = Some(-page);
            app.select_relative(-(page as isize));
        }
        if press(ctx, NONE, Key::PageDown) {
            app.list.scroll_by = Some(page);
            app.select_relative(page as isize);
        }
    }
    if in_entry {
        return;
    }

    // Single-key bindings (not while typing).
    let diff_page = app.details.visible_rows.max(1) as f32;
    let bindings: &[(Key, Action)] = &[
        (Key::Home, |a, _| a.select_row(0, true)),
        (Key::End, |a, _| {
            let last = a.store.len().saturating_sub(1);
            a.select_row(last, true);
        }),
        (Key::P, |a, _| a.select_relative(-1)),
        (Key::K, |a, _| a.select_relative(-1)),
        (Key::N, |a, _| a.select_relative(1)),
        (Key::J, |a, _| a.select_relative(1)),
        (Key::ArrowLeft, |a, _| a.go_back()),
        (Key::Z, |a, _| a.go_back()),
        (Key::H, |a, _| a.go_back()),
        (Key::ArrowRight, |a, _| a.go_forward()),
        (Key::X, |a, _| a.go_forward()),
        (Key::L, |a, _| a.go_forward()),
        (Key::Delete, |a, p| a.details.scroll_by_rows = Some(-p)),
        (Key::Backspace, |a, p| a.details.scroll_by_rows = Some(-p)),
        (Key::Space, |a, p| a.details.scroll_by_rows = Some(p)),
        (Key::U, |a, _| a.details.scroll_by_rows = Some(-18.0)),
        (Key::D, |a, _| a.details.scroll_by_rows = Some(18.0)),
        (Key::B, |a, _| a.next_file(-1)),
        (Key::F, |a, _| a.next_file(1)),
        (Key::G, |a, _| {
            a.sha_entry.clear();
            a.focus_sha = true;
        }),
        (Key::Slash, |a, _| a.focus_find = true),
        (Key::Enter, |a, _| a.find_next(1)),
    ];
    for (key, action) in bindings {
        if press(ctx, NONE, *key) {
            action(app, diff_page);
        }
    }
    // '?' is typed with Shift on most layouts; match the text event.
    let question = ctx.input_mut(|i| {
        let pos = i
            .events
            .iter()
            .position(|e| matches!(e, egui::Event::Text(t) if t == "?"));
        pos.map(|p| i.events.remove(p)).is_some()
    });
    if question {
        app.find_next(-1);
    }
}
