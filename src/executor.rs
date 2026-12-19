use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};

use crate::config::{Favorite, FavoriteKind, favorites_path};

/// How to open a folder favorite when the user cycles with Tab in the TUI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FolderOpenAs {
    #[default]
    Explorer,
    Cmd,
    PowerShell,
    Wsl,
}

impl FolderOpenAs {
    pub const ALL: [FolderOpenAs; 4] = [
        FolderOpenAs::Explorer,
        FolderOpenAs::Cmd,
        FolderOpenAs::PowerShell,
        FolderOpenAs::Wsl,
    ];

    pub fn label(self) -> &'static str {
        match self {
            FolderOpenAs::Explorer => "Explorer",
            FolderOpenAs::Cmd => "cmd.exe",
            FolderOpenAs::PowerShell => "PowerShell",
            FolderOpenAs::Wsl => "WSL",
        }
    }

    pub fn next(self) -> Self {
        let i = Self::ALL.iter().position(|m| *m == self).unwrap_or(0);
        Self::ALL[(i + 1) % Self::ALL.len()]
    }

    pub fn prev(self) -> Self {
        let i = Self::ALL.iter().position(|m| *m == self).unwrap_or(0);
        Self::ALL[(i + Self::ALL.len() - 1) % Self::ALL.len()]
    }
}

/// Open `favorites.toml` in Notepad on Windows, or the system default handler elsewhere.
pub fn open_favorites_in_editor() -> Result<String> {
    let path = favorites_path()?;
    open_config_in_notepad(&path)?;
    #[cfg(windows)]
    let via = "Notepad";
    #[cfg(not(windows))]
    let via = "default app";
    Ok(format!("Opened {} in {via}", path.display()))
}

fn open_config_in_notepad(path: &Path) -> Result<()> {
    #[cfg(windows)]
    {
        Command::new("notepad.exe")
            .arg(path)
            .spawn()
            .context("failed to start Notepad")?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        Command::new("xdg-open")
            .arg(path)
            .spawn()
            .context("failed to open favorites.toml")?;
        Ok(())
    }
}

pub fn run_favorite(favorite: &Favorite, folder_open: FolderOpenAs) -> Result<String> {
    let detail = match &favorite.kind {
        FavoriteKind::Folder { path } => {
            open_folder(path, folder_open)?;
            format!(" ({})", folder_open.label())
        }
        FavoriteKind::Url { url } => {
            open_url(url)?;
            String::new()
        }
        FavoriteKind::Program { path, args, cwd } => {
            run_program(path, args, cwd.as_ref())?;
            String::new()
        }
        FavoriteKind::Shortcut { path } => {
            open_shortcut(path)?;
            String::new()
        }
    };
    Ok(format!("Launched: {}{detail}", favorite.label))
}

pub fn open_folder(path: &Path, mode: FolderOpenAs) -> Result<()> {
    if !path.exists() {
        bail!("folder does not exist: {}", path.display());
    }
    #[cfg(windows)]
    {
        open_folder_windows(path, mode)
    }
    #[cfg(not(windows))]
    {
        let _ = mode;
        Command::new("xdg-open")
            .arg(path)
            .spawn()
            .context("failed to open folder")?;
        Ok(())
    }
}

#[cfg(windows)]
fn open_folder_windows(path: &Path, mode: FolderOpenAs) -> Result<()> {
    let path_str = path.to_string_lossy();
    match mode {
        FolderOpenAs::Explorer => {
            Command::new("explorer")
                .arg(path)
                .spawn()
                .context("failed to open folder in Explorer")?;
        }
        FolderOpenAs::Cmd => {
            // `start` opens a new console; spawning cmd directly attaches to CC's terminal.
            start_in_dir(path_str.as_ref(), "cmd.exe", &["/K"])
                .context("failed to open cmd.exe in folder")?;
        }
        FolderOpenAs::PowerShell => {
            start_in_dir(path_str.as_ref(), "powershell.exe", &["-NoExit", "-NoLogo"])
                .context("failed to open PowerShell in folder")?;
        }
        FolderOpenAs::Wsl => {
            open_folder_wsl(path)?;
        }
    }
    Ok(())
}

/// Run `start "" /D <dir> <program> …` so the shell opens in a new window (Explorer-style).
#[cfg(windows)]
fn start_in_dir(dir: &str, program: &str, program_args: &[&str]) -> Result<()> {
    let mut args = vec!["/C", "start", "", "/D", dir, program];
    args.extend(program_args);
    Command::new("cmd")
        .args(args)
        .spawn()
        .context("cmd start failed")?;
    Ok(())
}

#[cfg(windows)]
fn open_folder_wsl(path: &Path) -> Result<()> {
    let path_str = path.to_string_lossy();
    if try_wsl_cd_windows_path(&path_str).is_ok() {
        return Ok(());
    }
    let wsl_path = windows_path_to_wsl(path)?;
    let shell_cmd = format!(
        "cd '{}' && exec \"${{SHELL:-/bin/bash}}\"",
        escape_bash_single(&wsl_path)
    );
    start_in_dir(
        path_str.as_ref(),
        "wsl.exe",
        &["-e", "bash", "-lc", &shell_cmd],
    )
    .context("failed to open WSL in folder")?;
    Ok(())
}

/// `wsl --cd` accepts Windows paths on current WSL; cheap first attempt.
#[cfg(windows)]
fn try_wsl_cd_windows_path(path_str: &str) -> Result<()> {
    start_in_dir(
        path_str,
        "wsl.exe",
        &[
            "--cd",
            path_str,
            "-e",
            "bash",
            "-lc",
            "exec \"${SHELL:-/bin/bash}\"",
        ],
    )
    .context("wsl --cd failed")?;
    Ok(())
}

#[cfg(windows)]
fn escape_bash_single(s: &str) -> String {
    s.replace('\'', "'\\''")
}

/// `C:\dev\foo` → `/mnt/c/dev/foo`; UNC `\\server\share` → `//server/share`.
#[cfg(windows)]
pub fn windows_path_to_wsl(path: &Path) -> Result<String> {
    let mut s = path.to_string_lossy().into_owned();
    if let Some(rest) = s.strip_prefix(r"\\?\") {
        s = rest.to_string();
    }
    if let Some(rest) = s.strip_prefix(r"\\") {
        return Ok(format!("//{}", rest.replace('\\', "/")));
    }
    let chars: Vec<char> = s.chars().collect();
    if chars.len() >= 2 && chars[1] == ':' {
        let drive = chars[0].to_ascii_lowercase();
        let rest: String = chars[2..].iter().collect();
        let rest = rest.replace('\\', "/");
        let rest = rest.strip_prefix('/').unwrap_or(rest.as_str());
        return Ok(format!("/mnt/{drive}/{rest}"));
    }
    bail!("not a Windows drive path: {s}");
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

/// Launch a `.lnk` via the shell (Store / UWP shortcuts that do not resolve to an `.exe`).
#[cfg(windows)]
fn open_shortcut(lnk: &Path) -> Result<()> {
    if !lnk.exists() {
        bail!("shortcut not found: {}", lnk.display());
    }
    let lnk_str = lnk.to_string_lossy();
    let work_dir = lnk
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| ".".into());
    Command::new("cmd")
        .args(["/C", "start", "", "/D", work_dir.as_str(), lnk_str.as_ref()])
        .spawn()
        .context("failed to open shortcut")?;
    Ok(())
}

#[cfg(not(windows))]
fn open_shortcut(_lnk: &Path) -> Result<()> {
    bail!("shortcut favorites are only supported on Windows");
}

fn run_program(path: &Path, args: &[String], cwd: Option<&PathBuf>) -> Result<()> {
    if !path.exists() {
        bail!("program not found: {}", path.display());
    }
    #[cfg(windows)]
    {
        run_program_windows(path, args, cwd)
    }
    #[cfg(not(windows))]
    {
        let mut cmd = Command::new(path);
        cmd.args(args);
        if let Some(cwd) = cwd {
            cmd.current_dir(cwd);
        }
        cmd.spawn()
            .with_context(|| format!("failed to start {}", path.display()))?;
        Ok(())
    }
}

/// Console-subsystem programs (e.g. `emacs -nw`) must not attach to CC's terminal.
#[cfg(windows)]
fn run_program_windows(path: &Path, args: &[String], cwd: Option<&PathBuf>) -> Result<()> {
    let path_str = path.to_string_lossy();
    let work_dir = cwd
        .cloned()
        .or_else(|| path.parent().map(Path::to_path_buf))
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| ".".into());

    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    start_in_dir(work_dir.as_str(), path_str.as_ref(), &arg_refs)
        .with_context(|| format!("failed to start {}", path.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    #[cfg(windows)]
    fn wsl_path_drive() {
        let p = PathBuf::from(r"C:\Users\mathias\prj");
        assert_eq!(
            windows_path_to_wsl(&p).unwrap(),
            "/mnt/c/Users/mathias/prj"
        );
    }

    #[test]
    #[cfg(windows)]
    fn wsl_path_unc() {
        let p = PathBuf::from(r"\\server\share\dir");
        assert_eq!(
            windows_path_to_wsl(&p).unwrap(),
            "//server/share/dir"
        );
    }
}