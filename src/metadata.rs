use anyhow::{Context, Result};
use regex::Regex;

/// Fetch a human-readable description for a URL (meta description, og:description, or title).
pub fn fetch_url_description(url: &str) -> Result<Option<String>> {
    let client = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .user_agent("command-center/0.1 (personal launcher)")
        .build()
        .context("build HTTP client")?;

    let resp = client
        .get(url)
        .send()
        .with_context(|| format!("GET {url}"))?
        .error_for_status()
        .with_context(|| format!("HTTP error for {url}"))?;

    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_lowercase();

    if !content_type.contains("text/html") && !content_type.is_empty() {
        return Ok(None);
    }

    let body = resp.text().with_context(|| format!("read body from {url}"))?;
    let head = extract_head(&body);

    if let Some(desc) = meta_content(&head, "description") {
        return Ok(Some(desc));
    }
    if let Some(desc) = meta_property(&head, "og:description") {
        return Ok(Some(desc));
    }
    if let Some(title) = tag_text(&head, "title") {
        return Ok(Some(title));
    }
    Ok(None)
}

fn extract_head(html: &str) -> String {
    let lower = html.to_lowercase();
    let start = lower.find("<head").unwrap_or(0);
    let slice = &html[start..];
    let end = slice
        .to_lowercase()
        .find("</head>")
        .map(|i| i + "</head>".len())
        .unwrap_or(slice.len().min(64 * 1024));
    slice[..end].to_string()
}

fn meta_content(head: &str, name: &str) -> Option<String> {
    let re = Regex::new(&format!(
        r#"(?is)<meta[^>]+name\s*=\s*["']{name}["'][^>]*content\s*=\s*["']([^"']+)["']"#
    ))
    .ok()?;
    re.captures(head)
        .and_then(|c| c.get(1))
        .map(|m| normalize_whitespace(m.as_str()))
        .filter(|s| !s.is_empty())
}

fn meta_property(head: &str, property: &str) -> Option<String> {
    let re = Regex::new(&format!(
        r#"(?is)<meta[^>]+property\s*=\s*["']{property}["'][^>]*content\s*=\s*["']([^"']+)["']"#
    ))
    .ok()?;
    re.captures(head)
        .and_then(|c| c.get(1))
        .map(|m| normalize_whitespace(m.as_str()))
        .filter(|s| !s.is_empty())
}

fn tag_text(head: &str, tag: &str) -> Option<String> {
    let re = Regex::new(&format!(r"(?is)<{tag}[^>]*>(.*?)</{tag}>")).ok()?;
    re.captures(head)
        .and_then(|c| c.get(1))
        .map(|m| normalize_whitespace(m.as_str()))
        .filter(|s| !s.is_empty())
}

fn normalize_whitespace(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_meta_description() {
        let head = r#"<meta name="description" content="Hello   world">"#;
        assert_eq!(
            meta_content(head, "description").as_deref(),
            Some("Hello world")
        );
    }
}