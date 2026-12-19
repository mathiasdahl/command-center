use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::config::{
    Favorite, FavoriteKind, add_favorite, favorites_path, load_favorites, save_favorites,
    unique_id,
};
use crate::metadata::fetch_url_description;

pub struct CreateOptions {
    pub label: Option<String>,
    pub description: Option<String>,
    /// When adding a URL, fetch page metadata unless `description` is set.
    pub fetch_url_meta: bool,
}

impl Default for CreateOptions {
    fn default() -> Self {
        Self {
            label: None,
            description: None,
            fetch_url_meta: true,
        }
    }
}

#[derive(Debug, Clone)]
pub struct AddPreview {
    pub kind_label: &'static str,
    pub label: String,
    pub target: String,
    pub description: Option<String>,
}

/// Normalize text from paste / drag-and-drop on Windows terminals.
pub fn normalize_pasted(text: &str) -> String {
    let mut s = text.trim().to_string();
    if s.starts_with('"') && s.ends_with('"') && s.len() >= 2 {
        s = s[1..s.len() - 1].to_string();
    } else if s.starts_with('\'') && s.ends_with('\'') && s.len() >= 2 {
        s = s[1..s.len() - 1].to_string();
    }
    if let Some(first) = s.lines().find(|l| !l.trim().is_empty()) {
        s = first.trim().to_string();
    }
    s
}

pub fn looks_like_add_target(text: &str) -> bool {
    let s = normalize_pasted(text);
    if s.is_empty() {
        return false;
    }
    if is_url(&s) || url_needs_scheme(&s) {
        return true;
    }
    let path = PathBuf::from(&s);
    if path.exists() {
        return true;
    }
    s.ends_with(".lnk") || s.contains('\\') || s.contains(':')
}

pub fn preview(raw: &str) -> Result<AddPreview> {
    let favorite = build_favorite(
        raw,
        &CreateOptions {
            fetch_url_meta: false,
            ..CreateOptions::default()
        },
    )?;
    Ok(preview_from_favorite(&favorite))
}

pub fn preview_from_favorite(favorite: &Favorite) -> AddPreview {
    let (kind_label, target) = match &favorite.kind {
        FavoriteKind::Folder { path } => ("folder", path.display().to_string()),
        FavoriteKind::Program { path, .. } => ("program", path.display().to_string()),
        FavoriteKind::Shortcut { path } => ("shortcut", path.display().to_string()),
        FavoriteKind::Url { url } => ("url", url.clone()),
    };
    AddPreview {
        kind_label,
        label: favorite.label.clone(),
        target,
        description: favorite.description.clone(),
    }
}

pub fn create_and_save(raw: &str, opts: CreateOptions) -> Result<Favorite> {
    let mut favorite = build_favorite(raw, &opts)?;
    persist_favorite(&mut favorite)
}

pub fn persist_favorite(favorite: &mut Favorite) -> Result<Favorite> {
    let path = favorites_path()?;
    let file = load_favorites()?;
    if favorite.id.is_empty() {
        favorite.id = unique_id(&file, &favorite.label);
    }
    let updated = add_favorite(file, favorite.clone())?;
    save_favorites(&path, &updated)?;
    Ok(favorite.clone())
}

fn build_favorite(raw: &str, opts: &CreateOptions) -> Result<Favorite> {
    let s = normalize_pasted(raw);
    if s.is_empty() {
        bail!("nothing to add");
    }

    if is_url(&s) || url_needs_scheme(&s) {
        return build_url_favorite(&s, opts);
    }

    let path = resolve_filesystem_path(&s)?;
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")) {
        return build_from_shortcut(&path, opts);
    }

    let path =
        resolve_existing_path(&path).with_context(|| format!("path {}", path.display()))?;

    let label = opts
        .label
        .clone()
        .unwrap_or_else(|| default_label_from_path(&path));

    if path.is_dir() {
        return Ok(Favorite {
            id: String::new(),
            label,
            description: opts.description.clone(),
            kind: FavoriteKind::Folder { path },
            keywords: vec![],
        });
    }

    if path.is_file() {
        return Ok(Favorite {
            id: String::new(),
            label,
            description: opts.description.clone(),
            kind: FavoriteKind::Program {
                path,
                args: vec![],
                cwd: None,
            },
            keywords: vec![],
        });
    }

    bail!("not a file, folder, or URL: {s}");
}

fn build_url_favorite(raw: &str, opts: &CreateOptions) -> Result<Favorite> {
    let url = normalize_url(raw)?;
    let label = opts
        .label
        .clone()
        .unwrap_or_else(|| default_label_from_url(&url));
    let description = match &opts.description {
        Some(d) => Some(d.clone()),
        None if opts.fetch_url_meta => fetch_url_description(&url).unwrap_or(None),
        None => None,
    };
    Ok(Favorite {
        id: String::new(),
        label,
        description,
        kind: FavoriteKind::Url { url },
        keywords: vec![],
    })
}

#[cfg(windows)]
fn build_from_shortcut(lnk_path: &Path, opts: &CreateOptions) -> Result<Favorite> {
    if let Ok(favorite) = try_resolve_shortcut_to_favorite(lnk_path, opts) {
        return Ok(favorite);
    }
    build_shortcut_favorite(lnk_path, opts)
}

#[cfg(windows)]
fn try_resolve_shortcut_to_favorite(lnk_path: &Path, opts: &CreateOptions) -> Result<Favorite> {
    use lnk::ShellLink;
    use lnk::encoding::WINDOWS_1252;

    let link = ShellLink::open(lnk_path, WINDOWS_1252)
        .with_context(|| format!("read shortcut {}", lnk_path.display()))?;
    let target = link
        .link_target()
        .with_context(|| format!("shortcut has no target: {}", lnk_path.display()))?;
    let mut path = PathBuf::from(strip_extended_path_prefix(&target));
    if !path.exists() {
        bail!("shortcut target does not exist: {}", path.display());
    }
    path = resolve_existing_path(&path).with_context(|| format!("{target}"))?;

    let label = opts.label.clone().unwrap_or_else(|| {
        lnk_path
            .file_stem()
            .and_then(|s| s.to_str())
            .map(String::from)
            .or_else(|| link.string_data().name_string().clone())
            .unwrap_or_else(|| default_label_from_path(&path))
    });

    let args = link
        .string_data()
        .command_line_arguments()
        .as_ref()
        .map(|a| parse_windows_args(a))
        .unwrap_or_default();

    let cwd = link
        .string_data()
        .working_dir()
        .as_ref()
        .map(|d| PathBuf::from(strip_extended_path_prefix(d)));

    let kind = if path.is_dir() {
        FavoriteKind::Folder { path }
    } else {
        FavoriteKind::Program {
            path,
            args,
            cwd,
        }
    };

    Ok(Favorite {
        id: String::new(),
        label,
        description: opts.description.clone(),
        kind,
        keywords: vec![],
    })
}

#[cfg(windows)]
fn build_shortcut_favorite(lnk_path: &Path, opts: &CreateOptions) -> Result<Favorite> {
    let path = resolve_existing_path(lnk_path)
        .with_context(|| format!("shortcut {}", lnk_path.display()))?;
    if !path.is_file() {
        bail!("not a shortcut file: {}", path.display());
    }
    if !path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
    {
        bail!("not a .lnk file: {}", path.display());
    }
    let label = opts.label.clone().unwrap_or_else(|| {
        path.file_stem()
            .and_then(|s| s.to_str())
            .map(String::from)
            .unwrap_or_else(|| default_label_from_path(&path))
    });
    Ok(Favorite {
        id: String::new(),
        label,
        description: opts.description.clone(),
        kind: FavoriteKind::Shortcut { path },
        keywords: vec![],
    })
}

#[cfg(not(windows))]
fn build_from_shortcut(_lnk_path: &Path, _opts: &CreateOptions) -> Result<Favorite> {
    bail!(".lnk shortcuts are only supported on Windows");
}

fn resolve_filesystem_path(s: &str) -> Result<PathBuf> {
    let path = PathBuf::from(s);
    if path.exists() {
        return Ok(path);
    }
    let expanded = expand_windows_env(s);
    if expanded.exists() {
        return Ok(expanded);
    }
    Ok(path)
}

fn expand_windows_env(s: &str) -> PathBuf {
    if !s.contains('%') {
        return PathBuf::from(s);
    }
    let mut out = String::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '%' {
            let mut var = String::new();
            for inner in chars.by_ref() {
                if inner == '%' {
                    break;
                }
                var.push(inner);
            }
            let repl = std::env::var(&var).unwrap_or_default();
            out.push_str(&repl);
        } else {
            out.push(c);
        }
    }
    PathBuf::from(out)
}

/// Resolve `.` / `..` and symlinks when possible. Windows App Execution Aliases
/// (e.g. `WindowsApps\wt.exe`) are reparse points that exist but often cannot be
/// canonicalized (OS error 1920); keep the original path in that case.
fn resolve_existing_path(path: &Path) -> Result<PathBuf> {
    match path.canonicalize() {
        Ok(p) => Ok(p),
        Err(_) if path.exists() => Ok(path.to_path_buf()),
        Err(e) => Err(e.into()),
    }
}

fn strip_extended_path_prefix(s: &str) -> String {
    s.strip_prefix(r"\\?\")
        .unwrap_or(s)
        .to_string()
}

/// Display program args in the edit prompt (Windows quoting rules).
pub fn format_windows_args(args: &[String]) -> String {
    crate::win_argv::format_windows_args(args)
}

pub fn parse_windows_args(s: &str) -> Vec<String> {
    crate::win_argv::parse_windows_args(s)
}

/// Resolve a Windows `.lnk` path for saving a shortcut favorite.
pub fn resolve_shortcut_path(s: &str) -> Result<PathBuf> {
    let path = resolve_filesystem_path(s.trim())?;
    let path =
        resolve_existing_path(&path).with_context(|| format!("shortcut path {}", s.trim()))?;
    if !path.is_file() {
        bail!("not a file: {}", path.display());
    }
    if !path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
    {
        bail!("not a .lnk shortcut: {}", path.display());
    }
    Ok(path)
}

/// Resolve and normalize an executable path for saving a program favorite.
pub fn resolve_program_executable(s: &str) -> Result<PathBuf> {
    let path = resolve_filesystem_path(s.trim())?;
    let path = resolve_existing_path(&path).with_context(|| format!("program path {}", s.trim()))?;
    if !path.is_file() {
        bail!("not a file: {}", path.display());
    }
    Ok(path)
}

/// Resolve an optional working directory; empty input means none.
pub fn resolve_program_cwd(s: &str) -> Result<Option<PathBuf>> {
    let s = s.trim();
    if s.is_empty() {
        return Ok(None);
    }
    let path = resolve_filesystem_path(s)?;
    let path = resolve_existing_path(&path).with_context(|| format!("working directory {s}"))?;
    if !path.is_dir() {
        bail!("not a folder: {}", path.display());
    }
    Ok(Some(path))
}

fn is_url(s: &str) -> bool {
    s.starts_with("http://") || s.starts_with("https://")
}

fn url_needs_scheme(s: &str) -> bool {
    !s.contains('\\')
        && !s.contains(':')
        && (s.starts_with("www.")
            || s.contains(".com")
            || s.contains(".org")
            || s.contains(".net")
            || s.contains(".io"))
}

fn normalize_url(url: &str) -> Result<String> {
    let url = url.trim();
    if is_url(url) {
        Ok(url.to_string())
    } else {
        Ok(format!("https://{url}"))
    }
}

fn default_label_from_path(path: &Path) -> String {
    path.file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Favorite")
        .to_string()
}

fn default_label_from_url(url: &str) -> String {
    url.trim_start_matches("https://")
        .trim_start_matches("http://")
        .split('/')
        .next()
        .unwrap_or("Site")
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(windows)]
    fn shortcut_to_windows_apps_exe_resolves() {
        let lnk = PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default())
            .join("OneDrive/Desktop/Emacs 30.2 WSL WT - Desktop.lnk");
        if !lnk.exists() {
            return;
        }
        assert!(preview(lnk.to_str().unwrap()).is_ok());
    }

    #[test]
    #[cfg(windows)]
    fn windows_apps_alias_survives_resolve() {
        let wt = PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default())
            .join("Microsoft/WindowsApps/wt.exe");
        if !wt.exists() {
            return;
        }
        assert!(resolve_existing_path(&wt).is_ok());
    }
}