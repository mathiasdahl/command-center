use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::win_argv::format_windows_args;

pub const SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FavoritesFile {
    pub schema_version: u32,
    #[serde(default)]
    pub favorites: Vec<Favorite>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Favorite {
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(flatten)]
    pub kind: FavoriteKind,
    #[serde(default)]
    pub keywords: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum FavoriteKind {
    Folder {
        path: PathBuf,
    },
    Program {
        path: PathBuf,
        #[serde(default)]
        args: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cwd: Option<PathBuf>,
    },
    Url {
        url: String,
    },
    /// Windows `.lnk` file launched as-is (UWP / shell targets that do not resolve to an `.exe`).
    Shortcut {
        path: PathBuf,
    },
}

impl Favorite {
    pub fn search_text(&self) -> String {
        let mut parts = vec![self.label.clone(), self.id.clone()];
        parts.extend(self.keywords.iter().cloned());
        if let Some(desc) = &self.description {
            parts.push(desc.clone());
        }
        match &self.kind {
            FavoriteKind::Folder { path } => parts.push(path.display().to_string()),
            FavoriteKind::Program { path, .. } => parts.push(path.display().to_string()),
            FavoriteKind::Shortcut { path } => parts.push(path.display().to_string()),
            FavoriteKind::Url { url } => parts.push(url.clone()),
        }
        parts.join("\n")
    }

    pub fn subtitle(&self) -> String {
        match &self.kind {
            FavoriteKind::Folder { path } => format!("folder · {}", path.display()),
            FavoriteKind::Program { path, args, .. } => {
                let mut s = format!("program · {}", path.display());
                if !args.is_empty() {
                    s.push_str(" · ");
                    s.push_str(&format_windows_args(args));
                }
                s
            }
            FavoriteKind::Shortcut { path } => format!("shortcut · {}", path.display()),
            FavoriteKind::Url { url } => format!("url · {url}"),
        }
    }
}

pub fn config_dir() -> Result<PathBuf> {
    let dir = dirs::config_dir()
        .context("could not resolve config directory (APPDATA)")?
        .join("command-center");
    Ok(dir)
}

pub fn favorites_path() -> Result<PathBuf> {
    Ok(config_dir()?.join("favorites.toml"))
}

pub fn ensure_config_dir() -> Result<PathBuf> {
    let dir = config_dir()?;
    fs::create_dir_all(&dir).with_context(|| format!("create config dir {}", dir.display()))?;
    Ok(dir)
}

pub fn load_favorites() -> Result<FavoritesFile> {
    let path = favorites_path()?;
    if !path.exists() {
        let example = example_favorites();
        ensure_config_dir()?;
        save_favorites(&path, &example)?;
        return Ok(example);
    }
    let raw = fs::read_to_string(&path).with_context(|| format!("read {}", path.display()))?;
    let file: FavoritesFile =
        toml::from_str(&raw).with_context(|| format!("parse {}", path.display()))?;
    if file.schema_version != SCHEMA_VERSION {
        bail!(
            "unsupported schema_version {} in {} (expected {SCHEMA_VERSION})",
            file.schema_version,
            path.display()
        );
    }
    Ok(file)
}

pub fn save_favorites(path: &Path, file: &FavoritesFile) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).with_context(|| format!("create {}", parent.display()))?;
    }
    let raw = toml::to_string_pretty(file).context("serialize favorites")?;
    fs::write(path, raw).with_context(|| format!("write {}", path.display()))?;
    Ok(())
}

pub fn add_favorite(mut file: FavoritesFile, favorite: Favorite) -> Result<FavoritesFile> {
    if file.favorites.iter().any(|f| f.id == favorite.id) {
        bail!("a favorite with id {:?} already exists", favorite.id);
    }
    file.favorites.push(favorite);
    Ok(file)
}

pub fn update_favorite_program(
    id: &str,
    label: &str,
    path: PathBuf,
    args: Vec<String>,
    cwd: Option<PathBuf>,
) -> Result<()> {
    let label = label.trim();
    if label.is_empty() {
        bail!("label cannot be empty");
    }
    let path_config = favorites_path()?;
    let mut file = load_favorites()?;
    let Some(slot) = file.favorites.iter_mut().find(|f| f.id == id) else {
        bail!("no favorite with id {id:?}");
    };
    if !matches!(slot.kind, FavoriteKind::Program { .. }) {
        bail!("favorite {id:?} is not a program");
    }
    slot.label = label.to_string();
    slot.kind = FavoriteKind::Program { path, args, cwd };
    save_favorites(&path_config, &file)
}

pub fn update_favorite_shortcut(id: &str, label: &str, path: PathBuf) -> Result<()> {
    let label = label.trim();
    if label.is_empty() {
        bail!("label cannot be empty");
    }
    let path_config = favorites_path()?;
    let mut file = load_favorites()?;
    let Some(slot) = file.favorites.iter_mut().find(|f| f.id == id) else {
        bail!("no favorite with id {id:?}");
    };
    if !matches!(slot.kind, FavoriteKind::Shortcut { .. }) {
        bail!("favorite {id:?} is not a shortcut");
    }
    slot.label = label.to_string();
    slot.kind = FavoriteKind::Shortcut { path };
    save_favorites(&path_config, &file)
}

pub fn set_favorite_label(id: &str, label: &str) -> Result<()> {
    let label = label.trim();
    if label.is_empty() {
        bail!("label cannot be empty");
    }
    let path = favorites_path()?;
    let mut file = load_favorites()?;
    let Some(slot) = file.favorites.iter_mut().find(|f| f.id == id) else {
        bail!("no favorite with id {id:?}");
    };
    slot.label = label.to_string();
    save_favorites(&path, &file)
}

pub fn unique_id(file: &FavoritesFile, label: &str) -> String {
    let base = slug::slugify(label);
    let base = if base.is_empty() {
        "item".to_string()
    } else {
        base
    };
    if !file.favorites.iter().any(|f| f.id == base) {
        return base;
    }
    for n in 2..1000 {
        let candidate = format!("{base}-{n}");
        if !file.favorites.iter().any(|f| f.id == candidate) {
            return candidate;
        }
    }
    format!("{base}-{}", file.favorites.len() + 1)
}

fn example_favorites() -> FavoritesFile {
    let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
    FavoritesFile {
        schema_version: SCHEMA_VERSION,
        favorites: vec![
            Favorite {
                id: "home".into(),
                label: "Home".into(),
                description: Some("Your user profile folder".into()),
                kind: FavoriteKind::Folder {
                    path: home.clone(),
                },
                keywords: vec!["profile".into()],
            },
            Favorite {
                id: "projects".into(),
                label: "Projects".into(),
                description: Some("Project workspace".into()),
                kind: FavoriteKind::Folder {
                    path: home.join("prj"),
                },
                keywords: vec!["dev".into(), "code".into()],
            },
        ],
    }
}
