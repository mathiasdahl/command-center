use std::path::PathBuf;

use anyhow::{Result, bail};

use crate::add::{
    format_windows_args, parse_windows_args, resolve_program_cwd, resolve_program_executable,
    resolve_shortcut_path,
};
use crate::config::{Favorite, FavoriteKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaunchEditKind {
    Program,
    Shortcut,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProgramEditField {
    Label,
    Path,
    Args,
    Cwd,
}

impl ProgramEditField {
    pub fn label(self) -> &'static str {
        match self {
            Self::Label => "label",
            Self::Path => "path",
            Self::Args => "args",
            Self::Cwd => "cwd",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Self::Label => "display name in the list",
            Self::Path => "executable (.exe or launcher)",
            Self::Args => "command-line args (optional, quote if needed)",
            Self::Cwd => "start in folder (empty = none)",
        }
    }

    pub fn next(self, delta: isize, kind: LaunchEditKind) -> Self {
        match kind {
            LaunchEditKind::Program => {
                const FIELDS: [ProgramEditField; 4] = [
                    ProgramEditField::Label,
                    ProgramEditField::Path,
                    ProgramEditField::Args,
                    ProgramEditField::Cwd,
                ];
                let i = FIELDS.iter().position(|f| *f == self).unwrap_or(0) as isize;
                let len = FIELDS.len() as isize;
                let j = (i + delta).rem_euclid(len) as usize;
                FIELDS[j]
            }
            LaunchEditKind::Shortcut => {
                const FIELDS: [ProgramEditField; 2] =
                    [ProgramEditField::Label, ProgramEditField::Path];
                let i = FIELDS.iter().position(|f| *f == self).unwrap_or(0) as isize;
                let len = FIELDS.len() as isize;
                let j = (i + delta).rem_euclid(len) as usize;
                FIELDS[j]
            }
        }
    }

    pub fn hint_for(self, kind: LaunchEditKind) -> &'static str {
        if matches!(kind, LaunchEditKind::Shortcut) && matches!(self, Self::Path) {
            return "path to .lnk shortcut file";
        }
        self.hint()
    }

    pub fn fields_for(kind: LaunchEditKind) -> &'static [ProgramEditField] {
        match kind {
            LaunchEditKind::Program => &[
                ProgramEditField::Label,
                ProgramEditField::Path,
                ProgramEditField::Args,
                ProgramEditField::Cwd,
            ],
            LaunchEditKind::Shortcut => &[ProgramEditField::Label, ProgramEditField::Path],
        }
    }

    pub fn uses_path_completion(self) -> bool {
        matches!(self, Self::Path | Self::Cwd)
    }
}

#[derive(Clone, Debug)]
pub struct ProgramEditDraft {
    pub label: String,
    pub path: String,
    pub args: String,
    pub cwd: String,
}

impl ProgramEditDraft {
    pub fn from_favorite(favorite: &Favorite) -> Option<(Self, LaunchEditKind)> {
        match &favorite.kind {
            FavoriteKind::Program { path, args, cwd } => Some((
                Self {
                    label: favorite.label.clone(),
                    path: path.display().to_string(),
                    args: format_windows_args(args),
                    cwd: cwd
                        .as_ref()
                        .map(|p| p.display().to_string())
                        .unwrap_or_default(),
                },
                LaunchEditKind::Program,
            )),
            FavoriteKind::Shortcut { path } => Some((
                Self {
                    label: favorite.label.clone(),
                    path: path.display().to_string(),
                    args: String::new(),
                    cwd: String::new(),
                },
                LaunchEditKind::Shortcut,
            )),
            _ => None,
        }
    }

    pub fn field_value(&self, field: ProgramEditField) -> &str {
        match field {
            ProgramEditField::Label => &self.label,
            ProgramEditField::Path => &self.path,
            ProgramEditField::Args => &self.args,
            ProgramEditField::Cwd => &self.cwd,
        }
    }

    pub fn set_field(&mut self, field: ProgramEditField, value: String) {
        match field {
            ProgramEditField::Label => self.label = value,
            ProgramEditField::Path => self.path = value,
            ProgramEditField::Args => self.args = value,
            ProgramEditField::Cwd => self.cwd = value,
        }
    }

    pub fn validate(&self, kind: LaunchEditKind) -> Result<ValidatedLaunch> {
        let label = self.label.trim();
        if label.is_empty() {
            bail!("label cannot be empty");
        }
        match kind {
            LaunchEditKind::Program => {
                let path = resolve_program_executable(&self.path)?;
                let args = parse_windows_args(&self.args);
                let cwd = resolve_program_cwd(&self.cwd)?;
                Ok(ValidatedLaunch::Program {
                    label: label.to_string(),
                    path,
                    args,
                    cwd,
                })
            }
            LaunchEditKind::Shortcut => {
                let path = resolve_shortcut_path(&self.path)?;
                Ok(ValidatedLaunch::Shortcut {
                    label: label.to_string(),
                    path,
                })
            }
        }
    }
}

pub enum ValidatedLaunch {
    Program {
        label: String,
        path: PathBuf,
        args: Vec<String>,
        cwd: Option<PathBuf>,
    },
    Shortcut {
        label: String,
        path: PathBuf,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::FavoriteKind;

    #[test]
    fn draft_round_trip_args_format() {
        let favorite = Favorite {
            id: "x".into(),
            label: "App".into(),
            description: None,
            kind: FavoriteKind::Program {
                path: PathBuf::from(r"C:\app.exe"),
                args: vec!["--foo".into(), "bar baz".into()],
                cwd: None,
            },
            keywords: vec![],
        };
        let (draft, _) = ProgramEditDraft::from_favorite(&favorite).unwrap();
        assert_eq!(draft.args, r#"--foo "bar baz""#);
        assert_eq!(
            crate::add::parse_windows_args(&draft.args),
            vec!["--foo".to_string(), "bar baz".to_string()]
        );
    }
}