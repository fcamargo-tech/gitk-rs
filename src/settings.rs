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

    /// A dark palette in the same spirit.
    #[must_use]
    pub fn dark() -> Self {
        let rgb = Color32::from_rgb;
        Self {
            ui: rgb(0x2b, 0x2b, 0x2b),
            bg: rgb(0x1e, 0x1e, 0x1e),
            fg: rgb(0xdd, 0xdd, 0xdd),
            diff_old: rgb(0xff, 0x7b, 0x72),
            diff_old_bg: rgb(0x3c, 0x1f, 0x1f),
            diff_new: rgb(0x7e, 0xe7, 0x87),
            diff_new_bg: rgb(0x1a, 0x36, 0x22),
            hunk: rgb(0x79, 0xc0, 0xff),
            mark_bg: rgb(0x33, 0x33, 0x66),
            select_bg: rgb(0x44, 0x4b, 0x5a),
            found_bg: rgb(0x80, 0x70, 0x00),
            current_hit_bg: rgb(0xb0, 0x60, 0x00),
            file_sep_bg: rgb(0x50, 0x50, 0x50),
            file_sep_fg: rgb(0xf0, 0xf0, 0xf0),
            link: rgb(0x6c, 0xb6, 0xff),
            head_bg: rgb(0x2e, 0xa0, 0x43),
            remote_bg: rgb(0xb0, 0x7a, 0x3a),
            tag_bg: rgb(0xc9, 0xb1, 0x1e),
            other_ref_bg: rgb(0x6a, 0x6a, 0xa8),
            ref_fg: Color32::BLACK,
            node: rgb(0x58, 0xa6, 0xff),
            node_outline: rgb(0xdd, 0xdd, 0xdd),
            main_head_node: rgb(0xff, 0xff, 0x00),
            worktree_node: rgb(0xff, 0x44, 0x44),
            index_node: rgb(0x00, 0xe0, 0x00),
            boundary_node: rgb(0x80, 0x80, 0x80),
            lanes: vec![
                rgb(0x3f, 0xd0, 0x5a),
                rgb(0xff, 0x5c, 0x5c),
                rgb(0x58, 0xa6, 0xff),
                rgb(0xe0, 0x6c, 0xe0),
                rgb(0xa0, 0xa0, 0xa0),
                rgb(0xd0, 0x8a, 0x50),
                rgb(0xff, 0xb3, 0x40),
            ],
            merge: vec![
                rgb(0xff, 0x6b, 0x6b),
                rgb(0x6b, 0xb5, 0xff),
                rgb(0x5b, 0xe0, 0x5b),
                rgb(0xc0, 0x80, 0xff),
                rgb(0xd0, 0x8a, 0x50),
                rgb(0x40, 0xd0, 0xd0),
                rgb(0xff, 0x70, 0xff),
                rgb(0xc0, 0xc0, 0x40),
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
    // Remembered state of the diff toolbar
    pub diff_context: u32,
    pub ignore_space: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            max_graph_width: 16,
            max_graph_pct: 50,
            show_local_changes: true,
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
            diff_context: 3,
            ignore_space: false,
        }
    }
}

impl Prefs {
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
    fn bad_format_does_not_panic() {
        let s = format_date("%Q%", 0, 0);
        assert_ne!(s, "");
    }
}
