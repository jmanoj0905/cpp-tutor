use crate::analysis::dp::expr::{eval_with, ArrayEnv, Maps, Names};
use std::collections::HashMap;
pub type Coord = Vec<i64>;

pub fn subscript_occurrences(text: &str, name: &str) -> Vec<Vec<String>> {
    if name.is_empty() {
        return vec![];
    }
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i + name.len() <= bytes.len() {
        if bytes[i] & 0b1100_0000 != 0b1000_0000
            && text[i..].starts_with(name)
            && (i == 0
                || !(bytes[i - 1].is_ascii_alphanumeric()
                    || bytes[i - 1] == b'_'
                    || bytes[i - 1] == b'.'))
        {
            let mut p = i + name.len();
            while p < bytes.len() && bytes[p].is_ascii_whitespace() {
                p += 1;
            }
            if p < bytes.len() && bytes[p] == b'[' {
                let mut indices = Vec::new();
                while p < bytes.len() && bytes[p] == b'[' {
                    if let Some(end) = match_bracket(text, p) {
                        indices.push(text[p + 1..end].trim().to_owned());
                        p = end + 1;
                        while p < bytes.len() && bytes[p].is_ascii_whitespace() {
                            p += 1;
                        }
                    } else {
                        break;
                    }
                }
                if !indices.is_empty() {
                    out.push(indices);
                    i = p;
                    continue;
                }
            }
        }
        i += 1;
    }
    out
}

pub fn count_subscripts(text: &str, name: &str) -> usize {
    subscript_occurrences(text, name).len()
}

pub fn resolve_occurrences(
    text: &str,
    name: &str,
    env: &HashMap<String, i64>,
    arrays: &ArrayEnv,
) -> Vec<Coord> {
    coordinates(&subscript_occurrences(text, name), &Maps(env, arrays))
}

/// The occurrences ([`subscript_occurrences`]) whose every index has a value.
pub(super) fn coordinates(occurrences: &[Vec<String>], names: &dyn Names) -> Vec<Coord> {
    occurrences
        .iter()
        .filter_map(|idx| idx.iter().map(|e| eval_with(e, names)).collect())
        .collect()
}

pub fn is_assignment_lhs(text: &str, name: &str) -> bool {
    let t = text.trim_start();
    let Some(after) = t.strip_prefix(name) else {
        return false;
    };
    if after
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
    {
        return false;
    }
    let bytes = t.as_bytes();
    let mut p = name.len();
    while p < bytes.len() && bytes[p].is_ascii_whitespace() {
        p += 1;
    }
    if p >= bytes.len() || bytes[p] != b'[' {
        return false;
    }
    while p < bytes.len() && bytes[p] == b'[' {
        let Some(close) = match_bracket(t, p) else {
            return false;
        };
        p = close + 1;
        while p < bytes.len() && bytes[p].is_ascii_whitespace() {
            p += 1;
        }
    }
    bytes.get(p) == Some(&b'=') && bytes.get(p + 1) != Some(&b'=')
}

pub fn match_bracket(text: &str, open: usize) -> Option<usize> {
    let b = text.as_bytes();
    let mut depth = 0;
    for (i, c) in b.iter().enumerate().skip(open) {
        if *c == b'[' {
            depth += 1
        } else if *c == b']' {
            depth -= 1;
            if depth == 0 {
                return Some(i);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn finds_balanced_and_resolves() {
        let text = "dp[i][j] = dp[i - 1][j] + memo2[i];";
        assert_eq!(
            subscript_occurrences(text, "dp"),
            vec![vec!["i", "j"], vec!["i - 1", "j"]]
        );
        let e = HashMap::from([("i".into(), 2), ("j".into(), 3)]);
        assert_eq!(
            resolve_occurrences(text, "dp", &e, &ArrayEnv::new()),
            vec![vec![2, 3], vec![1, 3]]
        );
    }
    #[test]
    fn lhs_excludes_comparison() {
        assert!(is_assignment_lhs("dp[i][j] = x;", "dp"));
        assert!(!is_assignment_lhs("dp[i] == x", "dp"));
        assert!(!is_assignment_lhs("x = dp[i]", "dp"));
    }
}
