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
    // Sparse IDs are valid map keys. Avoid turning one large key into
    // billions of empty cells. The compact projection preserves key labels.
    const MAX_CELLS: usize = 100_000;
    if !keys.is_empty()
        && keys.iter().all(|k| {
            k.bytes().all(|c| c.is_ascii_digit()) && k.parse::<usize>().is_ok_and(|i| i < MAX_CELLS)
        })
    {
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
    if let Some(pairs) = pairs.filter(|pairs| {
        let r = pairs
            .iter()
            .map(|p| p.0)
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        let c = pairs
            .iter()
            .map(|p| p.1)
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        !keys.is_empty() && r.saturating_mul(c) <= MAX_CELLS
    }) {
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
