use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail};
use ratatui::style::{Color, Modifier, Style};
use serde::{Deserialize, Serialize};

use crate::config::{config_dir, ensure_config_dir};

/// Semantic colors for the dashboard TUI (ratatui `Style` helpers).
#[derive(Debug, Clone)]
pub struct Theme {
    pub border: Color,
    pub muted: Color,
    pub launch_prefix: Color,
    pub add_prefix: Color,
    pub rename_prefix: Color,
    pub edit_prefix: Color,
    pub warning: Color,
    pub match_highlight: Color,
    pub list_highlight: Style,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default = "default_theme_name")]
    pub theme: String,
}

fn default_theme_name() -> String {
    "dark".into()
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: default_theme_name(),
        }
    }
}

pub fn settings_path() -> Result<std::path::PathBuf> {
    Ok(config_dir()?.join("settings.toml"))
}

pub fn load_settings() -> Result<Settings> {
    let path = settings_path()?;
    if !path.exists() {
        let settings = Settings::default();
        ensure_config_dir()?;
        save_settings(&path, &settings)?;
        return Ok(settings);
    }
    let raw = fs::read_to_string(&path).with_context(|| format!("read {}", path.display()))?;
    let settings: Settings =
        toml::from_str(&raw).with_context(|| format!("parse {}", path.display()))?;
    Ok(settings)
}

pub fn save_settings(path: &Path, settings: &Settings) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).with_context(|| format!("create {}", parent.display()))?;
    }
    let raw = toml::to_string_pretty(settings).context("serialize settings")?;
    fs::write(path, raw).with_context(|| format!("write {}", path.display()))?;
    Ok(())
}

/// Built-in theme ids (`settings.toml`, `--theme`, `:theme`). Order is **Ctrl+T** cycle order.
pub const THEME_IDS: &[&str] = &[
    "dark",
    "light",
    "dracula",
    "gruvbox",
    "retro-orange",
    "retro-green",
];

pub fn resolve_theme(name: &str) -> Result<Theme> {
    match name.trim().to_ascii_lowercase().as_str() {
        "dark" => Ok(Theme::dark()),
        "light" => Ok(Theme::light()),
        "dracula" => Ok(Theme::dracula()),
        "gruvbox" => Ok(Theme::gruvbox()),
        "retro-orange" => Ok(Theme::retro_orange()),
        "retro-green" => Ok(Theme::retro_green()),
        other => bail!(
            "unknown theme {other:?} (try: {})",
            THEME_IDS.join(", ")
        ),
    }
}

pub fn cycle_theme_id(current: &str) -> &'static str {
    let current = current.trim().to_ascii_lowercase();
    let pos = THEME_IDS
        .iter()
        .position(|id| *id == current.as_str())
        .unwrap_or(0);
    THEME_IDS[(pos + 1) % THEME_IDS.len()]
}

pub fn load_theme_selection(cli_override: Option<&str>) -> Result<(String, Theme)> {
    let name = if let Some(ov) = cli_override.map(str::trim).filter(|s| !s.is_empty()) {
        ov.to_string()
    } else {
        load_settings()?.theme
    };
    let theme = resolve_theme(&name)?;
    Ok((name, theme))
}

pub fn persist_theme_choice(name: &str) -> Result<()> {
    let name = name.trim().to_ascii_lowercase();
    resolve_theme(&name)?;
    let path = settings_path()?;
    let mut settings = load_settings().unwrap_or_default();
    settings.theme = name;
    save_settings(&path, &settings)
}

fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color::Rgb(r, g, b)
}

impl Theme {
    pub fn dark() -> Self {
        Self {
            border: Color::DarkGray,
            muted: Color::DarkGray,
            launch_prefix: Color::Cyan,
            add_prefix: Color::Green,
            rename_prefix: Color::Yellow,
            edit_prefix: Color::Magenta,
            warning: Color::Yellow,
            match_highlight: Color::Yellow,
            list_highlight: Style::default()
                .bg(rgb(40, 40, 60))
                .add_modifier(Modifier::BOLD),
        }
    }

    pub fn light() -> Self {
        Self {
            border: Color::Gray,
            muted: Color::DarkGray,
            launch_prefix: Color::Blue,
            add_prefix: Color::Green,
            rename_prefix: rgb(140, 90, 0),
            edit_prefix: Color::Magenta,
            warning: rgb(160, 80, 0),
            match_highlight: Color::Blue,
            list_highlight: Style::default()
                .bg(rgb(210, 225, 245))
                .fg(Color::Black)
                .add_modifier(Modifier::BOLD),
        }
    }

    /// Dracula-inspired palette (adapted for CC’s semantic slots, not a full terminal theme).
    pub fn dracula() -> Self {
        Self {
            border: rgb(98, 114, 164),
            muted: rgb(98, 114, 164),
            launch_prefix: rgb(139, 233, 253),
            add_prefix: rgb(80, 250, 123),
            rename_prefix: rgb(255, 184, 108),
            edit_prefix: rgb(255, 121, 198),
            warning: rgb(255, 184, 108),
            match_highlight: rgb(241, 250, 140),
            list_highlight: Style::default()
                .bg(rgb(68, 71, 90))
                .fg(rgb(248, 248, 242))
                .add_modifier(Modifier::BOLD),
        }
    }

    /// Gruvbox Dark-inspired palette.
    pub fn gruvbox() -> Self {
        Self {
            border: rgb(102, 92, 84),
            muted: rgb(146, 131, 116),
            launch_prefix: rgb(131, 165, 152),
            add_prefix: rgb(184, 187, 38),
            rename_prefix: rgb(250, 189, 47),
            edit_prefix: rgb(211, 134, 155),
            warning: rgb(254, 128, 25),
            match_highlight: rgb(250, 189, 47),
            list_highlight: Style::default()
                .bg(rgb(80, 73, 69))
                .fg(rgb(235, 219, 178))
                .add_modifier(Modifier::BOLD),
        }
    }

    /// Amber phosphor CRT-style palette (warm orange on dark brown).
    pub fn retro_orange() -> Self {
        Self {
            border: rgb(140, 90, 35),
            muted: rgb(120, 75, 30),
            launch_prefix: rgb(255, 183, 77),
            add_prefix: rgb(220, 200, 100),
            rename_prefix: rgb(255, 145, 50),
            edit_prefix: rgb(255, 210, 130),
            warning: rgb(255, 110, 40),
            match_highlight: rgb(255, 220, 120),
            list_highlight: Style::default()
                .bg(rgb(55, 32, 8))
                .fg(rgb(255, 191, 0))
                .add_modifier(Modifier::BOLD),
        }
    }

    /// Green phosphor terminal-style palette (classic monitor glow).
    pub fn retro_green() -> Self {
        Self {
            border: rgb(0, 110, 45),
            muted: rgb(0, 85, 35),
            launch_prefix: rgb(57, 255, 20),
            add_prefix: rgb(120, 255, 120),
            rename_prefix: rgb(180, 255, 100),
            edit_prefix: rgb(100, 255, 180),
            warning: rgb(200, 255, 80),
            match_highlight: rgb(80, 255, 80),
            list_highlight: Style::default()
                .bg(rgb(0, 42, 18))
                .fg(rgb(51, 255, 51))
                .add_modifier(Modifier::BOLD),
        }
    }

    pub fn block<'a>(
        &self,
        title: impl Into<std::borrow::Cow<'a, str>>,
    ) -> ratatui::widgets::Block<'a> {
        use ratatui::widgets::{Block, Borders};
        Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(self.border))
            .title(title.into())
    }

    pub fn match_style(&self) -> Style {
        Style::default()
            .fg(self.match_highlight)
            .add_modifier(Modifier::BOLD)
    }

    pub fn muted_style(&self) -> Style {
        Style::default().fg(self.muted)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_builtin_themes() {
        for id in THEME_IDS {
            resolve_theme(id).unwrap();
        }
        resolve_theme("DRACULA").unwrap();
        assert!(resolve_theme("neon").is_err());
    }

    #[test]
    fn cycle_through_all() {
        let mut id = THEME_IDS[0];
        for _ in 0..THEME_IDS.len() {
            id = cycle_theme_id(id);
        }
        assert_eq!(id, THEME_IDS[0]);
    }
}