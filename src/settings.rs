//! User preferences (gitk's Edit → Preferences), persisted between sessions.

use eframe::egui::Color32;
use serde::{Deserialize, Serialize};

/// Light or dark appearance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Theme {
    #[default]
    Light,
    Dark,
}

/// Every colour gitk lets you configure, plus the graph palette.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Colors {
    pub ui: Color32,
    pub bg: Color32,
    pub fg: Color32,
    pub diff_old: Color32,
    pub diff_old_bg: Color32,
    pub diff_new: Color32,
    pub diff_new_bg: Color32,
    pub hunk: Color32,
    pub mark_bg: Color32,
    pub select_bg: Color32,
    pub found_bg: Color32,
    pub current_hit_bg: Color32,
    pub file_sep_bg: Color32,
    pub file_sep_fg: Color32,
    pub link: Color32,
    pub head_bg: Color32,
    pub remote_bg: Color32,
    pub tag_bg: Color32,
    pub other_ref_bg: Color32,
    pub ref_fg: Color32,
    pub node: Color32,
    pub node_outline: Color32,
    pub main_head_node: Color32,
    pub worktree_node: Color32,
    pub index_node: Color32,
    pub boundary_node: Color32,
    /// Lane colours, cycled through by the graph layout.
    pub lanes: Vec<Color32>,
    /// Colours of the parents in a combined (merge) diff.
    pub merge: Vec<Color32>,
}

impl Colors {
    /// gitk's default (light) colours.
    #[must_use]
    pub fn light() -> Self {
        let rgb = Color32::from_rgb;
        Self {
            ui: rgb(0xd9, 0xd9, 0xd9),
            bg: Color32::WHITE,
            fg: Color32::BLACK,
            diff_old: rgb(0xc3, 0x00, 0x00),
            diff_old_bg: rgb(0xff, 0xf3, 0xf3),
            diff_new: rgb(0x00, 0x98, 0x00),
            diff_new_bg: rgb(0xf0, 0xff, 0xf0),
            hunk: rgb(0x00, 0x00, 0xff),
            mark_bg: rgb(0xe0, 0xe0, 0xff),
            select_bg: rgb(0xd9, 0xd9, 0xd9),
            found_bg: rgb(0xff, 0xff, 0x00),
            current_hit_bg: rgb(0xff, 0xa5, 0x00),
            file_sep_bg: rgb(0xaa, 0xaa, 0xaa),
            file_sep_fg: Color32::BLACK,
            link: rgb(0x00, 0x00, 0xff),
            head_bg: rgb(0x00, 0xff, 0x00),
            remote_bg: rgb(0xff, 0xdd, 0xaa),
            tag_bg: rgb(0xff, 0xff, 0x00),
            other_ref_bg: rgb(0xdd, 0xdd, 0xff),
            ref_fg: Color32::BLACK,
            node: rgb(0x00, 0x00, 0xff),
            node_outline: Color32::BLACK,
            main_head_node: rgb(0xff, 0xff, 0x00),
            worktree_node: rgb(0xff, 0x00, 0x00),
            index_node: rgb(0x00, 0xff, 0x00),
            boundary_node: rgb(0xbe, 0xbe, 0xbe),
            lanes: vec![
                rgb(0x00, 0xd0, 0x00),
                rgb(0xff, 0x00, 0x00),
                rgb(0x00, 0x00, 0xff),
                rgb(0xff, 0x00, 0xff),
                rgb(0xa9, 0xa9, 0xa9),
                rgb(0xa5, 0x2a, 0x2a),
                rgb(0xff, 0xa5, 0x00),
            ],
            merge: vec![
                rgb(0xff, 0x00, 0x00),
                rgb(0x00, 0x00, 0xff),
                rgb(0x00, 0xc0, 0x00),
                rgb(0x80, 0x00, 0x80),
                rgb(0xa5, 0x2a, 0x2a),
                rgb(0x00, 0x90, 0x90),
                rgb(0xff, 0x00, 0xff),
                rgb(0x80, 0x80, 0x00),
            ],
        }
    }

    /// A dark palette modelled on VS Code's default theme, Dark Modern: its
    /// editor and side bar greys, list selection, find highlights and diff
    /// backgrounds, with the graph in the colours of VS Code's source control
    /// graph.
    #[must_use]
    pub fn dark() -> Self {
        let rgb = Color32::from_rgb;
        Self {
            ui: rgb(0x18, 0x18, 0x18),
            bg: rgb(0x1f, 0x1f, 0x1f),
            fg: rgb(0xcc, 0xcc, 0xcc),
            diff_old: rgb(0xf4, 0x87, 0x71),
            diff_old_bg: rgb(0x4b, 0x1d, 0x1d),
            diff_new: rgb(0x89, 0xd1, 0x85),
            diff_new_bg: rgb(0x2a, 0x3d, 0x26),
            hunk: rgb(0x56, 0x9c, 0xd6),
            mark_bg: rgb(0x37, 0x37, 0x3d),
            select_bg: rgb(0x04, 0x39, 0x5e),
            found_bg: rgb(0x62, 0x33, 0x15),
            current_hit_bg: rgb(0x9e, 0x6a, 0x03),
            file_sep_bg: rgb(0x2d, 0x2d, 0x30),
            file_sep_fg: rgb(0xe7, 0xe7, 0xe7),
            link: rgb(0x4d, 0xaa, 0xfc),
            head_bg: rgb(0x73, 0xc9, 0x91),
            remote_bg: rgb(0xce, 0x91, 0x78),
            tag_bg: rgb(0xdc, 0xdc, 0xaa),
            other_ref_bg: rgb(0x9c, 0xdc, 0xfe),
            ref_fg: rgb(0x1f, 0x1f, 0x1f),
            node: rgb(0x37, 0x94, 0xff),
            node_outline: rgb(0x1f, 0x1f, 0x1f),
            main_head_node: rgb(0xff, 0xcc, 0x00),
            worktree_node: rgb(0xf1, 0x4c, 0x4c),
            index_node: rgb(0x23, 0xd1, 0x8b),
            boundary_node: rgb(0x6e, 0x76, 0x81),
            lanes: vec![
                rgb(0x37, 0x94, 0xff),
                rgb(0xff, 0xb0, 0x00),
                rgb(0xdc, 0x26, 0x7f),
                rgb(0x40, 0xb0, 0xa6),
                rgb(0xb6, 0x6d, 0xff),
                rgb(0xce, 0x91, 0x78),
                rgb(0x9d, 0x9d, 0x9d),
            ],
            merge: vec![
                rgb(0xf1, 0x4c, 0x4c),
                rgb(0x3b, 0x8e, 0xea),
                rgb(0x23, 0xd1, 0x8b),
                rgb(0xd6, 0x70, 0xd6),
                rgb(0xce, 0x91, 0x78),
                rgb(0x29, 0xb8, 0xdb),
                rgb(0xf5, 0xf5, 0x43),
                rgb(0xb5, 0xce, 0xa8),
            ],
        }
    }

    #[must_use]
    pub fn for_theme(theme: Theme) -> Self {
        match theme {
            Theme::Light => Self::light(),
            Theme::Dark => Self::dark(),
        }
    }

    /// Colour of graph lane `i`.
    #[must_use]
    pub fn lane(&self, i: u8) -> Color32 {
        if self.lanes.is_empty() {
            return self.fg;
        }
        self.lanes[usize::from(i) % self.lanes.len()]
    }

    /// Colour for parent `i` of a merge diff.
    #[must_use]
    pub fn merge_parent(&self, i: u8) -> Color32 {
        self.merge
            .get(usize::from(i))
            .copied()
            .unwrap_or(Color32::DARK_GRAY)
    }
}

impl Default for Colors {
    fn default() -> Self {
        Self::light()
    }
}

/// All preferences. Field names follow gitk's config variables.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    // Commit list display options
    pub max_graph_width: u32,
    pub max_graph_pct: u32,
    pub show_local_changes: bool,
    /// Untracked files count as local changes (and show in their diff).
    pub show_untracked: bool,
    /// Selecting a local-changes row opens the staging view, instead of
    /// showing the changes as gitk does.
    pub stage_local_changes: bool,
    pub hide_remotes: bool,
    pub auto_copy: bool,
    pub autosel_len: usize,
    // Diff display options
    pub tab_stop: usize,
    pub show_near_tags: bool,
    pub max_refs: usize,
    pub limit_diffs: bool,
    pub ext_diff_tool: String,
    pub web_browser: String,
    pub date_format: String,
    // Appearance
    pub theme: Theme,
    pub colors: Colors,
    pub main_font_size: f32,
    pub text_font_size: f32,
    pub ui_font_size: f32,
    /// Under WSLg, gitk-rs draws the window's title bar (WSLg's ignores the
    /// theme). Read when gitk-rs starts.
    pub own_title_bar: bool,
    // Remembered state of the diff toolbar
    pub diff_context: u32,
    pub ignore_space: bool,
    /// Show diffs side by side (old version at the left, new at the right).
    pub side_by_side: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            max_graph_width: 16,
            max_graph_pct: 50,
            show_local_changes: true,
            show_untracked: true,
            stage_local_changes: true,
            hide_remotes: false,
            auto_copy: false,
            autosel_len: 40,
            tab_stop: 8,
            show_near_tags: true,
            max_refs: 20,
            limit_diffs: true,
            ext_diff_tool: "meld".into(),
            web_browser: String::new(),
            date_format: "%Y-%m-%d %H:%M:%S".into(),
            theme: Theme::Light,
            colors: Colors::light(),
            main_font_size: 13.0,
            text_font_size: 13.0,
            ui_font_size: 13.0,
            own_title_bar: true,
            diff_context: 3,
            ignore_space: false,
            side_by_side: false,
        }
    }
}

impl Prefs {
    /// Switches to `theme` and its default colours.
    pub fn set_theme(&mut self, theme: Theme) {
        if self.theme != theme {
            self.theme = theme;
            self.colors = Colors::for_theme(theme);
        }
    }

    /// Key under which the preferences are stored.
    pub const STORAGE_KEY: &'static str = "gitk-rs/prefs";

    /// Clamps values that would make the UI unusable (e.g. from a hand-edited
    /// or outdated settings file).
    pub fn sanitize(&mut self) {
        self.main_font_size = self.main_font_size.clamp(6.0, 40.0);
        self.text_font_size = self.text_font_size.clamp(6.0, 40.0);
        self.ui_font_size = self.ui_font_size.clamp(6.0, 40.0);
        self.tab_stop = self.tab_stop.clamp(1, 32);
        self.max_graph_pct = self.max_graph_pct.clamp(10, 90);
        self.max_graph_width = self.max_graph_width.clamp(1, 200);
        self.autosel_len = self.autosel_len.clamp(1, 64);
        if self.colors.lanes.is_empty() {
            self.colors.lanes = Colors::for_theme(self.theme).lanes;
        }
        // gitk-rs 0.2 had a plainer dark palette (interface #2b2b2b on
        // #1e1e1e); move its users to the current one.
        if self.theme == Theme::Dark
            && self.colors.ui == Color32::from_rgb(0x2b, 0x2b, 0x2b)
            && self.colors.bg == Color32::from_rgb(0x1e, 0x1e, 0x1e)
        {
            self.colors = Colors::dark();
        }
        if self.date_format.trim().is_empty() {
            self.date_format = Self::default().date_format;
        }
    }
}

/// Formats a commit timestamp with a strftime-style format, in local time
/// unless the format asks for a zone (`%z`/`%Z`), in which case the commit's
/// own offset is used — the same rule gitk applies.
#[must_use]
pub fn format_date(format: &str, time: i64, tz_offset: i32) -> String {
    use jiff::tz::{Offset, TimeZone};
    let Ok(ts) = jiff::Timestamp::from_second(time) else {
        return String::new();
    };
    let tz = if format.contains("%z") || format.contains("%Z") {
        Offset::from_seconds(tz_offset).map_or(TimeZone::UTC, Offset::to_time_zone)
    } else {
        TimeZone::system()
    };
    let zdt = ts.to_zoned_datetime(tz);
    jiff::fmt::strtime::format(format, &zdt).unwrap_or_else(|_| zdt.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn date_with_offset() {
        // 2009-02-13 23:31:30 UTC
        let s = format_date("%Y-%m-%d %H:%M:%S %z", 1_234_567_890, 3600);
        assert_eq!(s, "2009-02-14 00:31:30 +0100");
    }

    #[test]
    fn old_dark_palette_is_replaced() {
        let mut prefs = Prefs {
            theme: Theme::Dark,
            ..Prefs::default()
        };
        prefs.colors.ui = Color32::from_rgb(0x2b, 0x2b, 0x2b);
        prefs.colors.bg = Color32::from_rgb(0x1e, 0x1e, 0x1e);
        prefs.sanitize();
        assert_eq!(prefs.colors, Colors::dark());

        let mut light = Prefs::default();
        light.sanitize();
        assert_eq!(light.colors, Colors::light());
    }

    #[test]
    fn bad_format_does_not_panic() {
        let s = format_date("%Q%", 0, 0);
        assert_ne!(s, "");
    }
}
