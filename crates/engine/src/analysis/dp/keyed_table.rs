use super::Coord;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyedProjection {
    pub dims: Vec<usize>,
    pub coord_of_key: HashMap<String, Coord>,
    pub label_at: HashMap<String, String>,
    pub numeric: bool,
}
pub fn project_keys(keys: &[String]) -> KeyedProjection {
    let mut p = KeyedProjection::default();
    if !keys.is_empty() && keys.iter().all(|k| k.chars().all(|c| c.is_ascii_digit())) {
        let mut max = 0;
        for k in keys {
            if let Ok(n) = k.parse::<usize>() {
                max = max.max(n);
                p.coord_of_key.insert(k.clone(), vec![n as i64]);
                p.label_at.insert(n.to_string(), k.clone());
            }
        }
        p.dims = vec![max + 1];
        p.numeric = true;
        return p;
    }
    let pairs = keys
        .iter()
        .map(|k| parse_pair(k))
        .collect::<Option<Vec<_>>>();
    if let Some(pairs) = pairs.filter(|_| !keys.is_empty()) {
        let (mut rows, mut cols) = (0, 0);
        for (k, (r, c)) in keys.iter().zip(pairs) {
            rows = rows.max(r + 1);
            cols = cols.max(c + 1);
            p.coord_of_key.insert(k.clone(), vec![r as i64, c as i64]);
            p.label_at.insert(format!("{r},{c}"), k.clone());
        }
        p.dims = vec![rows, cols];
        return p;
    }
    for (i, k) in keys.iter().enumerate() {
        p.coord_of_key.insert(k.clone(), vec![i as i64]);
        p.label_at.insert(i.to_string(), k.clone());
    }
    p.dims = vec![keys.len()];
    p
}
fn parse_pair(k: &str) -> Option<(usize, usize)> {
    let s = k.trim().strip_prefix('(')?.strip_suffix(')')?;
    let (a, b) = s.split_once(',')?;
    Some((a.trim().parse().ok()?, b.trim().parse().ok()?))
}
