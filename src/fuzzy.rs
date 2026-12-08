use nucleo_matcher::pattern::{AtomKind, CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Matcher, Utf32Str};

pub struct MatchResult {
    pub index: usize,
    pub score: u32,
    pub indices: Vec<u32>,
}

pub fn fuzzy_match(haystacks: &[String], needle: &str, limit: usize) -> Vec<MatchResult> {
    if needle.is_empty() {
        return haystacks
            .iter()
            .enumerate()
            .take(limit)
            .map(|(index, _)| MatchResult {
                index,
                score: 0,
                indices: vec![],
            })
            .collect();
    }

    let mut matcher = Matcher::new(nucleo_matcher::Config::DEFAULT);
    let pattern = Pattern::new(
        needle,
        CaseMatching::default(),
        Normalization::default(),
        AtomKind::Fuzzy,
    );

    let mut scored: Vec<MatchResult> = haystacks
        .iter()
        .enumerate()
        .filter_map(|(index, hay)| {
            let mut hay_buf = Vec::new();
            let hay_utf32 = Utf32Str::new(hay, &mut hay_buf);
            let mut indices = Vec::new();
            let score = pattern.indices(hay_utf32, &mut matcher, &mut indices)?;
            if score > 0 {
                Some(MatchResult {
                    index,
                    score,
                    indices,
                })
            } else {
                None
            }
        })
        .collect();

    scored.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.index.cmp(&b.index)));
    scored.truncate(limit);
    scored
}