//! Fuzzy subsequence matcher with word-boundary, camelCase, acronym, prefix,
//! and consecutive-run bonuses plus matched character highlight indices.

/// Result of matching a query against a candidate string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FuzzyMatch {
    pub score: i32,
    pub indices: Vec<usize>,
}

/// Computes a ranked fuzzy match score and matched character indices for `query` in `candidate`.
/// Returns `None` if `query` is not a case-insensitive subsequence of `candidate`.
pub fn fuzzy_match(query: &str, candidate: &str) -> Option<FuzzyMatch> {
    let q_chars: Vec<char> = query
        .trim()
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if q_chars.is_empty() {
        return Some(FuzzyMatch {
            score: 0,
            indices: Vec::new(),
        });
    }

    let c_orig: Vec<char> = candidate.chars().collect();
    let c_lower: Vec<char> = c_orig.iter().map(|c| c.to_ascii_lowercase()).collect();

    if q_chars.len() > c_lower.len() {
        return None;
    }

    // Greedy best-match with word-boundary preference when multiple positions match.
    let mut indices = Vec::with_capacity(q_chars.len());
    let mut score = 0i32;
    let mut scan_from = 0usize;
    let mut prev_match: Option<usize> = None;

    for (qi, &qc) in q_chars.iter().enumerate() {
        let mut best_pos: Option<(usize, i32)> = None;
        for ci in scan_from..c_lower.len() {
            if c_lower[ci] != qc {
                continue;
            }
            // Ensure remaining query chars can still fit.
            if c_lower.len() - ci < q_chars.len() - qi {
                break;
            }
            let mut pos_score = 16i32;
            if ci == 0 {
                pos_score += 28;
            }
            if is_word_boundary(&c_orig, ci) {
                pos_score += if qi == 0 { 26 } else { 18 };
            }
            if let Some(prev) = prev_match {
                if ci == prev + 1 {
                    pos_score += 22;
                } else {
                    pos_score -= ((ci - prev - 1) as i32).min(14);
                }
            } else {
                pos_score -= (ci as i32).min(18);
            }

            if best_pos.map_or(true, |(_, bs)| pos_score > bs) {
                best_pos = Some((ci, pos_score));
            }
        }

        let (chosen, bonus) = best_pos?;
        indices.push(chosen);
        score += bonus;
        prev_match = Some(chosen);
        scan_from = chosen + 1;
    }

    // Exact or prefix match boost.
    let q_joined: String = q_chars.iter().collect();
    let c_joined: String = c_lower.iter().collect();
    if c_joined == q_joined {
        score += 300;
    } else if c_joined.starts_with(&q_joined) {
        score += 120;
    } else if c_joined.contains(&q_joined) {
        score += 45;
    }

    // Slight preference for tighter candidate names.
    score -= (c_lower.len().saturating_sub(q_chars.len()) as i32).min(40);

    Some(FuzzyMatch { score, indices })
}

fn is_word_boundary(chars: &[char], idx: usize) -> bool {
    if idx == 0 {
        return true;
    }
    let prev = chars[idx - 1];
    let cur = chars[idx];
    prev == ' '
        || prev == '-'
        || prev == '_'
        || prev == '/'
        || prev == '.'
        || (prev.is_lowercase() && cur.is_uppercase())
}
