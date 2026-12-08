use std::path::{Path, PathBuf};

/// Next path match when the user presses Tab (`cycle` 0 = first match).
pub fn tab_complete(input: &str, cycle: usize) -> Option<String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }
    if is_url_like(trimmed) {
        return None;
    }

    let expanded = expand_home(PathBuf::from(trimmed));
    let (dir, partial) = split_dir_partial(&expanded);
    let dir = if dir.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        dir
    };

    let Ok(read_dir) = std::fs::read_dir(&dir) else {
        return None;
    };

    let partial_lower = partial.to_lowercase();
    let mut names: Vec<String> = read_dir
        .filter_map(Result::ok)
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            if partial.is_empty() || name.to_lowercase().starts_with(&partial_lower) {
                Some(name)
            } else {
                None
            }
        })
        .collect();
    names.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()));
    names.dedup();

    let Some(name) = names.get(cycle % names.len()) else {
        return None;
    };

    let mut completed = dir.join(name);
    if completed.is_dir() {
        if !completed.as_os_str().to_string_lossy().ends_with('\\') {
            completed.push("");
        }
    }

    Some(path_to_input_string(&completed, trimmed))
}

fn path_to_input_string(completed: &Path, original_input: &str) -> String {
    let s = completed.display().to_string();
    if original_input.starts_with('~') {
        if let Some(stripped) = s.strip_prefix(&dirs::home_dir().unwrap_or_default().display().to_string()) {
            return format!("~{stripped}");
        }
    }
    s
}

fn split_dir_partial(path: &Path) -> (PathBuf, String) {
    let s = path.to_string_lossy();
    let ends_with_sep = s.ends_with('\\') || s.ends_with('/');
    if ends_with_sep {
        return (path.to_path_buf(), String::new());
    }
    let parent = path.parent().map(Path::to_path_buf).unwrap_or_default();
    let partial = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    (parent, partial)
}

fn expand_home(path: PathBuf) -> PathBuf {
    let s = path.to_string_lossy();
    if s == "~" {
        return dirs::home_dir().unwrap_or(path);
    }
    if let Some(rest) = s.strip_prefix("~/").or_else(|| s.strip_prefix("~\\")) {
        if let Some(home) = dirs::home_dir() {
            return home.join(rest);
        }
    }
    path
}

fn is_url_like(s: &str) -> bool {
    let s = s.trim();
    s.starts_with("http://")
        || s.starts_with("https://")
        || (s.contains('.') && !s.contains('\\') && !s.contains(':') && s.len() < 120)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completes_home_with_tilde() {
        if let Some(home) = dirs::home_dir() {
            let input = "~";
            let result = tab_complete(input, 0);
            assert!(result.is_some());
            let r = result.unwrap();
            assert!(r.contains(home.file_name().unwrap().to_string_lossy().as_ref()) || r.len() > 1);
        }
    }
}