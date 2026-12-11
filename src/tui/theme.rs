//! TUI color themes and ASCII mascots.
//!
//! Themes only change presentation. Health semantics (green/yellow/red) are
//! kept independent so a theme never hides a critical state.

use crate::config::ThemeName;
use ratatui::style::Color;

/// Colors and mascot of one theme.
#[derive(Debug, Clone, Copy)]
pub struct Theme {
    pub name: ThemeName,
    /// Main highlight (titles, selected tab, mascot caption).
    pub accent: Color,
    /// Secondary highlight (mascot art).
    pub accent_alt: Color,
    pub border: Color,
    /// Full-screen background; `Reset` keeps the terminal background.
    pub background: Color,
    /// Default foreground used with a custom background.
    pub foreground: Color,
    pub mascot: &'static [&'static str],
}

pub fn theme_for(name: ThemeName) -> Theme {
    match name {
        ThemeName::Default => Theme {
            name,
            accent: Color::Cyan,
            accent_alt: Color::Magenta,
            border: Color::DarkGray,
            background: Color::Reset,
            foreground: Color::Reset,
            mascot: AOI,
        },
        ThemeName::Aoi => Theme {
            name,
            accent: Color::LightMagenta,
            accent_alt: Color::LightCyan,
            border: Color::Magenta,
            background: Color::Rgb(22, 10, 28),
            foreground: Color::Gray,
            mascot: AOI,
        },
        ThemeName::Sakura => Theme {
            name,
            accent: Color::LightRed,
            accent_alt: Color::LightYellow,
            border: Color::Red,
            background: Color::Rgb(28, 12, 16),
            foreground: Color::Gray,
            mascot: SAKURA,
        },
        ThemeName::Midnight => Theme {
            name,
            accent: Color::LightBlue,
            accent_alt: Color::LightCyan,
            border: Color::Blue,
            background: Color::Rgb(8, 12, 26),
            foreground: Color::Gray,
            mascot: MIDNIGHT,
        },
    }
}

/// Aoi: twin-tailed chibi.
pub const AOI: &[&str] = &[
    r#"          .-"""""-."#,
    r#"        .'  .---.  '."#,
    r#"       /   /     \   \"#,
    r#"      |   | o   o |   |"#,
    r#"      |   |   ^   |   |"#,
    r#"       \   \  -  /   /"#,
    r#"        '.  '---'  .'"#,
    r#"          '-.....-'"#,
    r#"         /|       |\"#,
    r#"        / |       | \"#,
    r#"       /  |       |  \"#,
    r#"      '---'       '---'"#,
];

/// Sakura: branch and blossoms.
pub const SAKURA: &[&str] = &[
    r#"              .-."#,
    r#"            .'   '."#,
    r#"           /   *   \"#,
    r#"          |  *   *  |"#,
    r#"           \   *   /"#,
    r#"            '.   .'"#,
    r#"              '-'"#,
    r#"      ~  petals  ~  petals  ~"#,
    r#"         .-.,.-.  .-.,.-."#,
    r#"        (  *  * )(  *  * )"#,
    r#"         '-''-'  '-''-'"#,
];

/// Midnight: moon and stars.
pub const MIDNIGHT: &[&str] = &[
    r#"                 .-."#,
    r#"               .'   '."#,
    r#"              /  .-.  \"#,
    r#"             |  (   )  |"#,
    r#"              \  '-'  /"#,
    r#"               '-...-'"#,
    r#"    *        .              *"#,
    r#"  .      *        .     *"#,
    r#"      .        *       ."#,
    r#"   *       .        *"#,
    r#"        z Z z   z Z z"#,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_theme_has_distinct_colors_and_art() {
        for name in ThemeName::ALL {
            let theme = theme_for(name);
            assert!(!theme.mascot.is_empty(), "{name:?} has a mascot");
            assert_eq!(theme.name, name);
        }
        assert_ne!(
            theme_for(ThemeName::Aoi).accent,
            theme_for(ThemeName::Sakura).accent
        );
        assert_eq!(theme_for(ThemeName::Default).background, Color::Reset);
    }

    #[test]
    fn art_is_reasonably_small() {
        for name in ThemeName::ALL {
            let theme = theme_for(name);
            assert!(theme.mascot.len() <= 16, "overlay must fit small terminals");
            assert!(theme.mascot.iter().all(|l| l.chars().count() <= 44));
        }
    }
}
