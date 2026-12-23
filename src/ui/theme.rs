//! Terminal semantic theme system.
//!
//! Four built-in palettes (`default`, `light`, `ansi`, `high-contrast`) plus a
//! top-priority `NO_COLOR` degradation that removes all foreground/background
//! colors while keeping modifiers. The active theme is thread-local so the
//! single UI render thread (and parallel tests) never race; `ui::draw` resolves
//! it from `settings.appearance` and restores the previous value afterwards.

use std::cell::RefCell;
use std::ffi::OsStr;

use ratatui::style::Color;
use two_face::theme::EmbeddedThemeName;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ThemeId {
    #[default]
    Default,
    Light,
    Ansi16,
    HighContrast,
}

impl ThemeId {
    pub const ALL: [ThemeId; 4] = [
        ThemeId::Default,
        ThemeId::Light,
        ThemeId::Ansi16,
        ThemeId::HighContrast,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Light => "light",
            Self::Ansi16 => "ansi",
            Self::HighContrast => "high-contrast",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value.trim() {
            "light" => Self::Light,
            "ansi" => Self::Ansi16,
            "high-contrast" => Self::HighContrast,
            _ => Self::Default,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Default => "默认深色 (default)",
            Self::Light => "浅色终端 (light)",
            Self::Ansi16 => "终端 16 色 (ansi)",
            Self::HighContrast => "高对比度 (high-contrast)",
        }
    }
}

/// Curated `two-face` embedded syntax themes for the file preview tab.
pub const SYNTAX_THEMES: [(&str, &str); 7] = [
    ("Base16OceanDark", "Base16OceanDark"),
    ("Base16OceanLight", "Base16OceanLight"),
    ("InspiredGitHub", "InspiredGitHub"),
    ("OneHalfDark", "OneHalfDark"),
    ("MonokaiExtended", "MonokaiExtended"),
    ("SolarizedDark", "SolarizedDark"),
    ("SolarizedLight", "SolarizedLight"),
];

pub fn is_known_syntax_theme(name: &str) -> bool {
    SYNTAX_THEMES.iter().any(|(id, _)| *id == name)
}

pub fn embedded_syntax_theme(name: &str) -> EmbeddedThemeName {
    match name {
        "Base16OceanLight" => EmbeddedThemeName::Base16OceanLight,
        "InspiredGitHub" => EmbeddedThemeName::InspiredGithub,
        "OneHalfDark" => EmbeddedThemeName::OneHalfDark,
        "MonokaiExtended" => EmbeddedThemeName::MonokaiExtended,
        "SolarizedDark" => EmbeddedThemeName::SolarizedDark,
        "SolarizedLight" => EmbeddedThemeName::SolarizedLight,
        _ => EmbeddedThemeName::Base16OceanDark,
    }
}

/// Semantic color tokens consumed by the core UI modules.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Theme {
    pub id: ThemeId,
    pub no_color: bool,
    pub fg: Color,
    pub muted: Color,
    pub dim: Color,
    pub accent: Color,
    pub accent_bright: Color,
    pub success: Color,
    pub success_bright: Color,
    pub warning: Color,
    pub danger: Color,
    pub attention: Color,
    pub info: Color,
    pub blue: Color,
    pub heading: Color,
    pub notification: Color,
    pub on_accent: Color,
    pub on_selected: Color,
    pub hover_bg: Color,
    pub hover_fg: Color,
    pub selected_bg: Color,
    pub tab_inactive_bg: Color,
    pub code_bg: Color,
    pub code_fg: Color,
    pub table_header_bg: Color,
    pub autocomplete_bg: Color,
    pub info_bar_bg: Color,
    pub jump_bg: Color,
    pub search_match_bg: Color,
    pub search_match_fg: Color,
    pub search_active_bg: Color,
    pub search_active_fg: Color,
    pub diff_add_bg: Color,
    pub diff_remove_bg: Color,
    pub diff_hunk_bg: Color,
    pub link: Color,
    pub quote: Color,
    pub focus_border: Color,
    pub focus_title_bg: Color,
    pub focus_title_fg: Color,
    pub insert_border: Color,
    pub insert_title_bg: Color,
    pub insert_title_fg: Color,
    pub cursor_bg: Color,
    pub cursor_fg: Color,
    pub input_cursor_bg: Color,
    pub input_cursor_fg: Color,
}

impl Default for Theme {
    fn default() -> Self {
        Self::palette(ThemeId::Default)
    }
}

impl Theme {
    pub fn resolve(id: ThemeId, no_color: bool) -> Self {
        if no_color {
            Self::no_color(id)
        } else {
            Self::palette(id)
        }
    }

    pub fn resolve_from_settings(appearance: &crate::settings::AppearanceSettings) -> Self {
        Self::resolve(ThemeId::parse(&appearance.theme), no_color_env())
    }

    fn no_color(id: ThemeId) -> Self {
        Self {
            id,
            no_color: true,
            fg: Color::Reset,
            muted: Color::Reset,
            dim: Color::Reset,
            accent: Color::Reset,
            accent_bright: Color::Reset,
            success: Color::Reset,
            success_bright: Color::Reset,
            warning: Color::Reset,
            danger: Color::Reset,
            attention: Color::Reset,
            info: Color::Reset,
            blue: Color::Reset,
            heading: Color::Reset,
            notification: Color::Reset,
            on_accent: Color::Reset,
            on_selected: Color::Reset,
            hover_bg: Color::Reset,
            hover_fg: Color::Reset,
            selected_bg: Color::Reset,
            tab_inactive_bg: Color::Reset,
            code_bg: Color::Reset,
            code_fg: Color::Reset,
            table_header_bg: Color::Reset,
            autocomplete_bg: Color::Reset,
            info_bar_bg: Color::Reset,
            jump_bg: Color::Reset,
            search_match_bg: Color::Reset,
            search_match_fg: Color::Reset,
            search_active_bg: Color::Reset,
            search_active_fg: Color::Reset,
            diff_add_bg: Color::Reset,
            diff_remove_bg: Color::Reset,
            diff_hunk_bg: Color::Reset,
            link: Color::Reset,
            quote: Color::Reset,
            focus_border: Color::Reset,
            focus_title_bg: Color::Reset,
            focus_title_fg: Color::Reset,
            insert_border: Color::Reset,
            insert_title_bg: Color::Reset,
            insert_title_fg: Color::Reset,
            cursor_bg: Color::Reset,
            cursor_fg: Color::Reset,
            input_cursor_bg: Color::Reset,
            input_cursor_fg: Color::Reset,
        }
    }

    fn palette(id: ThemeId) -> Self {
        match id {
            ThemeId::Default => Self {
                id,
                no_color: false,
                fg: Color::White,
                muted: Color::Gray,
                dim: Color::DarkGray,
                accent: Color::Cyan,
                accent_bright: Color::LightCyan,
                success: Color::Green,
                success_bright: Color::LightGreen,
                warning: Color::Yellow,
                danger: Color::Red,
                attention: Color::Magenta,
                info: Color::LightBlue,
                blue: Color::Blue,
                heading: Color::LightYellow,
                notification: Color::LightYellow,
                on_accent: Color::Black,
                on_selected: Color::White,
                hover_bg: Color::Rgb(58, 72, 110),
                hover_fg: Color::White,
                selected_bg: Color::Rgb(28, 48, 88),
                tab_inactive_bg: Color::Rgb(36, 40, 59),
                code_bg: Color::Rgb(38, 40, 50),
                code_fg: Color::White,
                table_header_bg: Color::Rgb(45, 47, 58),
                autocomplete_bg: Color::Rgb(36, 56, 84),
                info_bar_bg: Color::Rgb(30, 34, 48),
                jump_bg: Color::Rgb(35, 62, 88),
                search_match_bg: Color::Rgb(110, 90, 20),
                search_match_fg: Color::White,
                search_active_bg: Color::Yellow,
                search_active_fg: Color::Black,
                diff_add_bg: Color::Rgb(16, 48, 26),
                diff_remove_bg: Color::Rgb(58, 20, 24),
                diff_hunk_bg: Color::Rgb(24, 38, 56),
                link: Color::LightBlue,
                quote: Color::Gray,
                focus_border: Color::LightCyan,
                focus_title_bg: Color::Cyan,
                focus_title_fg: Color::Black,
                insert_border: Color::LightGreen,
                insert_title_bg: Color::Green,
                insert_title_fg: Color::Black,
                cursor_bg: Color::Cyan,
                cursor_fg: Color::Black,
                input_cursor_bg: Color::White,
                input_cursor_fg: Color::Black,
            },
            ThemeId::Light => Self {
                id,
                no_color: false,
                fg: Color::Reset,
                muted: Color::Rgb(90, 90, 90),
                dim: Color::Rgb(120, 120, 120),
                accent: Color::Rgb(0, 90, 160),
                accent_bright: Color::Rgb(0, 60, 140),
                success: Color::Rgb(0, 120, 50),
                success_bright: Color::Rgb(0, 100, 40),
                warning: Color::Rgb(170, 95, 0),
                danger: Color::Rgb(180, 30, 30),
                attention: Color::Rgb(140, 40, 140),
                info: Color::Rgb(0, 90, 180),
                blue: Color::Rgb(0, 90, 180),
                heading: Color::Rgb(150, 90, 0),
                notification: Color::Rgb(150, 90, 0),
                on_accent: Color::White,
                on_selected: Color::Black,
                hover_bg: Color::Rgb(182, 204, 232),
                hover_fg: Color::Black,
                selected_bg: Color::Rgb(160, 184, 214),
                tab_inactive_bg: Color::Rgb(228, 232, 240),
                code_bg: Color::Rgb(235, 238, 243),
                code_fg: Color::Rgb(30, 30, 30),
                table_header_bg: Color::Rgb(220, 225, 235),
                autocomplete_bg: Color::Rgb(210, 228, 248),
                info_bar_bg: Color::Rgb(232, 236, 244),
                jump_bg: Color::Rgb(255, 240, 170),
                search_match_bg: Color::Rgb(255, 235, 150),
                search_match_fg: Color::Black,
                search_active_bg: Color::Rgb(255, 215, 0),
                search_active_fg: Color::Black,
                diff_add_bg: Color::Rgb(215, 245, 220),
                diff_remove_bg: Color::Rgb(255, 220, 220),
                diff_hunk_bg: Color::Rgb(220, 235, 255),
                link: Color::Rgb(0, 90, 180),
                quote: Color::Rgb(100, 100, 100),
                focus_border: Color::Rgb(0, 60, 140),
                focus_title_bg: Color::Rgb(0, 90, 160),
                focus_title_fg: Color::White,
                insert_border: Color::Rgb(0, 100, 40),
                insert_title_bg: Color::Rgb(0, 120, 50),
                insert_title_fg: Color::White,
                cursor_bg: Color::Rgb(0, 90, 160),
                cursor_fg: Color::White,
                input_cursor_bg: Color::Rgb(40, 40, 40),
                input_cursor_fg: Color::White,
            },
            ThemeId::Ansi16 => Self {
                id,
                no_color: false,
                fg: Color::White,
                muted: Color::Gray,
                dim: Color::DarkGray,
                accent: Color::Cyan,
                accent_bright: Color::LightCyan,
                success: Color::Green,
                success_bright: Color::LightGreen,
                warning: Color::Yellow,
                danger: Color::Red,
                attention: Color::Magenta,
                info: Color::LightBlue,
                blue: Color::Blue,
                heading: Color::LightYellow,
                notification: Color::LightYellow,
                on_accent: Color::Black,
                on_selected: Color::White,
                hover_bg: Color::DarkGray,
                hover_fg: Color::White,
                selected_bg: Color::Blue,
                tab_inactive_bg: Color::DarkGray,
                code_bg: Color::DarkGray,
                code_fg: Color::White,
                table_header_bg: Color::DarkGray,
                autocomplete_bg: Color::Blue,
                info_bar_bg: Color::DarkGray,
                jump_bg: Color::Blue,
                search_match_bg: Color::Yellow,
                search_match_fg: Color::Black,
                search_active_bg: Color::Yellow,
                search_active_fg: Color::Black,
                diff_add_bg: Color::Reset,
                diff_remove_bg: Color::Reset,
                diff_hunk_bg: Color::Reset,
                link: Color::LightBlue,
                quote: Color::Gray,
                focus_border: Color::LightCyan,
                focus_title_bg: Color::Cyan,
                focus_title_fg: Color::Black,
                insert_border: Color::LightGreen,
                insert_title_bg: Color::Green,
                insert_title_fg: Color::Black,
                cursor_bg: Color::Cyan,
                cursor_fg: Color::Black,
                input_cursor_bg: Color::White,
                input_cursor_fg: Color::Black,
            },
            ThemeId::HighContrast => Self {
                id,
                no_color: false,
                fg: Color::White,
                muted: Color::Gray,
                dim: Color::Gray,
                accent: Color::LightCyan,
                accent_bright: Color::Cyan,
                success: Color::LightGreen,
                success_bright: Color::Green,
                warning: Color::LightYellow,
                danger: Color::LightRed,
                attention: Color::LightMagenta,
                info: Color::LightBlue,
                blue: Color::Blue,
                heading: Color::LightYellow,
                notification: Color::LightYellow,
                on_accent: Color::Black,
                on_selected: Color::White,
                hover_bg: Color::Rgb(0, 74, 134),
                hover_fg: Color::White,
                selected_bg: Color::Rgb(0, 60, 110),
                tab_inactive_bg: Color::Rgb(45, 45, 60),
                code_bg: Color::Rgb(25, 25, 35),
                code_fg: Color::White,
                table_header_bg: Color::Rgb(40, 50, 90),
                autocomplete_bg: Color::Rgb(0, 60, 110),
                info_bar_bg: Color::Rgb(20, 20, 30),
                jump_bg: Color::Rgb(100, 80, 0),
                search_match_bg: Color::Rgb(140, 110, 0),
                search_match_fg: Color::Black,
                search_active_bg: Color::Yellow,
                search_active_fg: Color::Black,
                diff_add_bg: Color::Rgb(0, 70, 0),
                diff_remove_bg: Color::Rgb(100, 0, 0),
                diff_hunk_bg: Color::Rgb(0, 50, 100),
                link: Color::LightBlue,
                quote: Color::Gray,
                focus_border: Color::LightCyan,
                focus_title_bg: Color::Cyan,
                focus_title_fg: Color::Black,
                insert_border: Color::LightGreen,
                insert_title_bg: Color::Green,
                insert_title_fg: Color::Black,
                cursor_bg: Color::Cyan,
                cursor_fg: Color::Black,
                input_cursor_bg: Color::Yellow,
                input_cursor_fg: Color::Black,
            },
        }
    }
}

/// `NO_COLOR` is active when the environment variable is present and non-empty.
pub fn no_color_value(value: Option<&OsStr>) -> bool {
    value.is_some_and(|value| !value.is_empty())
}

pub fn no_color_env() -> bool {
    // Unit tests must stay deterministic even when the developer shell exports
    // NO_COLOR (the pure helper and `Theme::resolve(.., true)` cover the logic).
    if cfg!(test) {
        return false;
    }
    no_color_value(std::env::var_os("NO_COLOR").as_deref())
}

thread_local! {
    static ACTIVE_THEME: RefCell<Theme> = RefCell::new(Theme::default());
}

pub fn active() -> Theme {
    ACTIVE_THEME.with(|cell| *cell.borrow())
}

pub fn set_active(theme: Theme) {
    ACTIVE_THEME.with(|cell| {
        *cell.borrow_mut() = theme;
    });
}

struct ActiveGuard {
    previous: Theme,
}

impl Drop for ActiveGuard {
    fn drop(&mut self) {
        set_active(self.previous);
    }
}

/// Run `f` with `theme` active, restoring the previous theme afterwards
/// (including on panic). Used by `ui::draw` and rendering tests.
pub fn with_active_theme<R>(theme: Theme, f: impl FnOnce() -> R) -> R {
    let previous = ACTIVE_THEME.with(|cell| cell.replace(theme));
    let _guard = ActiveGuard { previous };
    f()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_no_colors(theme: Theme) {
        let fields = [
            theme.fg,
            theme.muted,
            theme.dim,
            theme.accent,
            theme.accent_bright,
            theme.success,
            theme.success_bright,
            theme.warning,
            theme.danger,
            theme.attention,
            theme.info,
            theme.blue,
            theme.heading,
            theme.notification,
            theme.on_accent,
            theme.on_selected,
            theme.hover_bg,
            theme.hover_fg,
            theme.selected_bg,
            theme.tab_inactive_bg,
            theme.code_bg,
            theme.code_fg,
            theme.table_header_bg,
            theme.autocomplete_bg,
            theme.info_bar_bg,
            theme.jump_bg,
            theme.search_match_bg,
            theme.search_match_fg,
            theme.search_active_bg,
            theme.search_active_fg,
            theme.diff_add_bg,
            theme.diff_remove_bg,
            theme.diff_hunk_bg,
            theme.link,
            theme.quote,
            theme.focus_border,
            theme.focus_title_bg,
            theme.focus_title_fg,
            theme.insert_border,
            theme.insert_title_bg,
            theme.insert_title_fg,
            theme.cursor_bg,
            theme.cursor_fg,
            theme.input_cursor_bg,
            theme.input_cursor_fg,
        ];
        assert!(
            fields.iter().all(|color| *color == Color::Reset),
            "NO_COLOR theme must not emit colors: {fields:?}"
        );
    }

    #[test]
    fn ids_parse_and_label_roundtrip() {
        for id in ThemeId::ALL {
            assert_eq!(ThemeId::parse(id.as_str()), id);
            assert!(!id.label().is_empty());
        }
        assert_eq!(ThemeId::parse("unknown"), ThemeId::Default);
    }

    #[test]
    fn each_palette_is_distinct_and_semantic_tokens_differ() {
        let mut seen = Vec::new();
        for id in ThemeId::ALL {
            let theme = Theme::resolve(id, false);
            assert!(!theme.no_color);
            assert!(!seen.contains(&theme));
            assert!(theme.accent != theme.danger);
            seen.push(theme);
        }
        let ansi = Theme::resolve(ThemeId::Ansi16, false);
        // ANSI 16 palette must avoid RGB colors.
        for color in [
            ansi.fg,
            ansi.muted,
            ansi.dim,
            ansi.accent,
            ansi.success,
            ansi.warning,
            ansi.danger,
            ansi.attention,
            ansi.info,
            ansi.link,
            ansi.hover_bg,
            ansi.selected_bg,
            ansi.code_bg,
            ansi.table_header_bg,
            ansi.info_bar_bg,
            ansi.jump_bg,
            ansi.search_match_bg,
            ansi.search_active_bg,
            ansi.focus_border,
            ansi.focus_title_bg,
            ansi.insert_border,
            ansi.insert_title_bg,
            ansi.cursor_bg,
            ansi.input_cursor_bg,
        ] {
            assert!(
                !matches!(color, Color::Rgb(..)),
                "ANSI theme used RGB: {color:?}"
            );
        }
    }

    #[test]
    fn no_color_overrides_every_palette() {
        for id in ThemeId::ALL {
            let theme = Theme::resolve(id, true);
            assert!(theme.no_color);
            assert_eq!(theme.id, id);
            assert_no_colors(theme);
        }
    }

    #[test]
    fn no_color_value_requires_presence_and_non_empty() {
        assert!(!no_color_value(None));
        assert!(!no_color_value(Some(OsStr::new(""))));
        assert!(no_color_value(Some(OsStr::new("1"))));
        assert!(no_color_value(Some(OsStr::new("anything"))));
    }

    #[test]
    fn syntax_theme_names_resolve_to_embedded_variants() {
        assert_eq!(
            embedded_syntax_theme("Base16OceanDark"),
            EmbeddedThemeName::Base16OceanDark
        );
        assert_eq!(
            embedded_syntax_theme("SolarizedLight"),
            EmbeddedThemeName::SolarizedLight
        );
        assert_eq!(
            embedded_syntax_theme("OneHalfDark"),
            EmbeddedThemeName::OneHalfDark
        );
        assert_eq!(
            embedded_syntax_theme("unknown"),
            EmbeddedThemeName::Base16OceanDark
        );
        for (id, label) in SYNTAX_THEMES {
            assert!(is_known_syntax_theme(id));
            assert!(!label.is_empty());
        }
    }

    #[test]
    fn with_active_theme_restores_previous_theme() {
        let previous = active();
        let light = Theme::resolve(ThemeId::Light, false);
        let observed = with_active_theme(light, active);
        assert_eq!(observed, light);
        assert_eq!(active(), previous);
    }

    fn relative_luminance(color: Color) -> f64 {
        let (r, g, b) = match color {
            Color::Rgb(r, g, b) => (r, g, b),
            Color::Black => (0, 0, 0),
            Color::White => (255, 255, 255),
            other => panic!("expected RGB or black/white color, got {other:?}"),
        };
        let channel = |value: u8| {
            let value = f64::from(value) / 255.0;
            if value <= 0.04045 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b)
    }

    fn contrast_ratio(a: Color, b: Color) -> f64 {
        let a = relative_luminance(a);
        let b = relative_luminance(b);
        let (lighter, darker) = if a >= b { (a, b) } else { (b, a) };
        (lighter + 0.05) / (darker + 0.05)
    }

    #[test]
    fn selected_palette_is_deeper_and_keeps_text_readable() {
        for id in [ThemeId::Default, ThemeId::Light, ThemeId::HighContrast] {
            let theme = Theme::resolve(id, false);
            let ratio = contrast_ratio(theme.selected_bg, theme.on_selected);
            assert!(
                ratio >= 7.0,
                "{id:?} selected text contrast too low: {ratio:.2}"
            );
            assert!(
                relative_luminance(theme.selected_bg) < relative_luminance(theme.hover_bg),
                "{id:?} selected background must be deeper than hover background"
            );
            assert!(
                relative_luminance(theme.selected_bg) > 0.02,
                "{id:?} selected background is indistinguishable from a black terminal"
            );
        }
        let ansi = Theme::resolve(ThemeId::Ansi16, false);
        assert_eq!(ansi.selected_bg, Color::Blue);
        assert_eq!(ansi.on_selected, Color::White);
        assert_ne!(ansi.selected_bg, ansi.hover_fg);
    }

    #[test]
    fn hover_palette_is_deeper_and_keeps_text_readable() {
        for (id, expected_hover) in [
            (ThemeId::Default, Color::Rgb(58, 72, 110)),
            (ThemeId::Light, Color::Rgb(182, 204, 232)),
            (ThemeId::HighContrast, Color::Rgb(0, 74, 134)),
        ] {
            let theme = Theme::resolve(id, false);
            assert_eq!(theme.hover_bg, expected_hover, "{id:?} hover token");
            let text_ratio = contrast_ratio(theme.hover_bg, theme.hover_fg);
            assert!(
                text_ratio >= 7.0,
                "{id:?} hover text contrast too low: {text_ratio:.2}"
            );
            let separation = contrast_ratio(theme.hover_bg, theme.selected_bg);
            assert!(
                separation >= 1.2,
                "{id:?} hover background must stay distinct from selection: {separation:.2}"
            );
            assert!(
                relative_luminance(theme.selected_bg) < relative_luminance(theme.hover_bg),
                "{id:?} selection must stay stronger than hover"
            );
        }
        let ansi = Theme::resolve(ThemeId::Ansi16, false);
        assert_eq!(ansi.hover_bg, Color::DarkGray);
        assert_eq!(ansi.hover_fg, Color::White);
        assert_ne!(ansi.hover_bg, ansi.selected_bg);
        let no_color = Theme::resolve(ThemeId::Default, true);
        assert_eq!(no_color.hover_bg, Color::Reset);
        assert_eq!(no_color.hover_fg, Color::Reset);
    }
}
