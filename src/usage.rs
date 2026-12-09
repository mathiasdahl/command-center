use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::config::{self, Favorite};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FavoriteUsage {
    pub count: u32,
    pub last_used_secs: u64,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct UsageFile {
    #[serde(default)]
    pub by_id: HashMap<String, FavoriteUsage>,
}

pub struct UsageStore {
    path: PathBuf,
    data: UsageFile,
}

impl UsageStore {
    pub fn load() -> Result<Self> {
        let path = usage_path()?;
        let data = if path.exists() {
            let raw = fs::read_to_string(&path)
                .with_context(|| format!("read {}", path.display()))?;
            serde_json::from_str(&raw).with_context(|| format!("parse {}", path.display()))?
        } else {
            UsageFile::default()
        };
        Ok(Self { path, data })
    }

    pub fn record_launch(&mut self, favorite_id: &str) -> Result<()> {
        let now = now_secs();
        let entry = self.data.by_id.entry(favorite_id.to_string()).or_default();
        entry.count = entry.count.saturating_add(1);
        entry.last_used_secs = now;
        self.save()
    }

    pub fn frecency_score(&self, favorite_id: &str) -> f64 {
        match self.data.by_id.get(favorite_id) {
            None => 0.0,
            Some(u) => frecency(u.count, u.last_used_secs, now_secs()),
        }
    }

    /// Indices into `favorites`, highest frecency first; stable label order for ties.
    pub fn sort_indices_by_frecency(&self, favorites: &[Favorite]) -> Vec<usize> {
        let mut indices: Vec<usize> = (0..favorites.len()).collect();
        indices.sort_by(|&a, &b| {
            let sa = self.frecency_score(&favorites[a].id);
            let sb = self.frecency_score(&favorites[b].id);
            sb.partial_cmp(&sa)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| favorites[a].label.cmp(&favorites[b].label))
        });
        indices
    }

    fn save(&self) -> Result<()> {
        config::ensure_config_dir()?;
        let raw = serde_json::to_string_pretty(&self.data).context("serialize usage")?;
        fs::write(&self.path, raw).with_context(|| format!("write {}", self.path.display()))?;
        Ok(())
    }
}

pub fn usage_path() -> Result<PathBuf> {
    Ok(config::config_dir()?.join("usage.json"))
}

/// Launch-frequency score with exponential recency decay (Alfred-style).
pub fn frecency(count: u32, last_used_secs: u64, now_secs: u64) -> f64 {
    let count = count.max(1) as f64;
    let age_hours = now_secs.saturating_sub(last_used_secs) as f64 / 3600.0;
    count / (age_hours + 2.0).powf(1.2)
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_beats_old_at_same_count() {
        let now = 10_000_000;
        let recent = frecency(5, now - 3600, now);
        let old = frecency(5, now - 3600 * 24 * 30, now);
        assert!(recent > old);
    }

    #[test]
    fn frequent_beats_rare_when_recent() {
        let now = 10_000_000;
        let frequent = frecency(20, now - 60, now);
        let rare = frecency(1, now - 60, now);
        assert!(frequent > rare);
    }
}