use std::path::PathBuf;
use std::process::Command;

use anyhow::{Context, Result, bail};

use crate::config::{Favorite, FavoriteKind};

pub fn run_favorite(favorite: &Favorite) -> Result<String> {
    match &favorite.kind {
        FavoriteKind::Folder { path } => open_folder(path),
        FavoriteKind::Url { url } => open_url(url),
        FavoriteKind::Program { path, args, cwd } => run_program(path, args, cwd.as_ref()),
    }
    .map(|_| format!("Launched: {}", favorite.label))
}

#[cfg(windows)]
fn open_folder(path: &std::path::Path) -> Result<()> {
    if !path.exists() {
        bail!("folder does not exist: {}", path.display());
    }
    Command::new("explorer")
        .arg(path)
        .spawn()
        .context("failed to open folder in Explorer")?;
    Ok(())
}

#[cfg(not(windows))]
fn open_folder(path: &std::path::Path) -> Result<()> {
    if !path.exists() {
        bail!("folder does not exist: {}", path.display());
    }
    Command::new("xdg-open")
        .arg(path)
        .spawn()
        .context("failed to open folder")?;
    Ok(())
}

#[cfg(windows)]
fn open_url(url: &str) -> Result<()> {
    Command::new("cmd")
        .args(["/C", "start", "", url])
        .spawn()
        .context("failed to open URL in default browser")?;
    Ok(())
}

#[cfg(not(windows))]
fn open_url(url: &str) -> Result<()> {
    Command::new("xdg-open")
        .arg(url)
        .spawn()
        .context("failed to open URL")?;
    Ok(())
}

fn run_program(path: &std::path::Path, args: &[String], cwd: Option<&PathBuf>) -> Result<()> {
    if !path.exists() {
        bail!("program not found: {}", path.display());
    }
    let mut cmd = Command::new(path);
    cmd.args(args);
    if let Some(cwd) = cwd {
        cmd.current_dir(cwd);
    }
    cmd.spawn()
        .with_context(|| format!("failed to start {}", path.display()))?;
    Ok(())
}