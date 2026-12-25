use super::model::{array_env, int_env};
use super::{eval_index_expr, match_bracket, subscript_occurrences, Coord, DpCandidate};
use crate::model::{Cell, VisualMemory};
use crate::session::Session;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DpOperand {
    pub text: String,
    pub value: Option<i64>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DpProvenance {
    pub lhs: String,
    pub assign: String,
    pub rhs: String,
    pub op: Option<String>,
    pub operands: Vec<DpOperand>,
    pub written: String,
    pub winner: Option<usize>,
    pub base_case: bool,
}

pub fn split_operands(rhs: &str) -> (Option<String>, Vec<String>) {
    if let Some((name, inner)) = find_call(rhs) {
        return (Some(name), split_top(inner, ','));
    }
    if let Some((a, b)) = split_ternary(rhs) {
        return (Some("ternary".into()), vec![a, b]);
    }
    (None, vec![rhs.trim().to_owned()])
}

pub fn pick_winner(op: Option<&str>, operands: &[DpOperand], written: &str) -> Option<usize> {
    let live = operands
        .iter()
        .enumerate()
        .filter_map(|(i, o)| o.value.map(|v| (i, v)))
        .collect::<Vec<_>>();
    if live.len() < 2 {
        return None;
    }
    match op? {
        "max" | "min" => {
            let mut best = live[0];
            for &current in &live[1..] {
                if (op == Some("max") && current.1 > best.1)
                    || (op == Some("min") && current.1 < best.1)
                {
                    best = current;
                }
            }
            Some(best.0)
        }
        "ternary" => {
            let written = written.trim().parse::<i64>().ok()?;
            live.iter()
                .find(|(_, value)| *value == written)
                .map(|(i, _)| *i)
        }
        _ => None,
    }
}

pub fn split_assignment(text: &str, name: &str) -> Option<(String, String)> {
    let bytes = text.as_bytes();
    let mut depth = 0i32;
    for i in 0..bytes.len() {
        match bytes[i] {
            b'(' | b'[' => depth += 1,
            b')' | b']' => depth -= 1,
            b'=' if depth == 0
                && bytes.get(i + 1) != Some(&b'=')
                && !b"=<>!".contains(&bytes.get(i.wrapping_sub(1)).copied().unwrap_or(0)) =>
            {
                let compound = i > 0 && b"+-*/%|&^".contains(&bytes[i - 1]);
                let lhs = text[..if compound { i - 1 } else { i }].trim();
                if !lhs_targets(lhs, name) {
                    return None;
                }
                let rhs = text[i + 1..].trim().trim_end_matches(';').trim().to_owned();
                let assign = if compound {
                    format!("{}=", bytes[i - 1] as char)
                } else {
                    "=".into()
                };
                return Some((assign, rhs));
            }
            _ => {}
        }
    }
    None
}

fn lhs_targets(lhs: &str, name: &str) -> bool {
    // A loop header or a condition may precede the assignment on this
    // source line. Only count whole identifiers, excluding member access.
    lhs.trim_end().ends_with(']') && !subscript_occurrences(lhs, name).is_empty()
}

pub fn explain_write(
    s: &Session,
    candidate: &DpCandidate,
    coord: &Coord,
    write_step: usize,
) -> Option<DpProvenance> {
    if write_step == 0 || write_step >= s.rows() {
        return None;
    }
    let prev = write_step - 1;
    let lines = s.source().lines().map(str::to_owned).collect::<Vec<_>>();
    let statements = super::reassemble_statements(&lines);
    let text = super::statement_at_exec_line(&lines, &statements, s.row(prev).line);
    let (assign, raw_rhs) = split_assignment(&text, &candidate.name)?;
    let env = int_env(s, prev);
    let mut prev_arena = crate::model::CellArena::default();
    let prev_mem = s.model_at(prev, &mut prev_arena);
    let arrays = array_env(&prev_mem, s, prev);
    let mut at_arena = crate::model::CellArena::default();
    let at_mem = s.model_at(write_step, &mut at_arena);
    let written = written_value(candidate, coord, &at_mem);
    let (op, parts) = split_operands(&raw_rhs);
    let operands = parts
        .iter()
        .map(|part| DpOperand {
            text: resolve_subscripts(part, &candidate.name, &env, &arrays),
            value: eval_index_expr(part, &env, &arrays),
        })
        .collect::<Vec<_>>();
    let rhs = resolve_subscripts(&raw_rhs, &candidate.name, &env, &arrays);
    let base_case = subscript_occurrences(&raw_rhs, &candidate.name).is_empty()
        && operands.iter().all(|o| o.value.is_some());
    let lhs = keyed_lhs(candidate, coord).unwrap_or_else(|| {
        format!(
            "{}[{}]",
            candidate.name,
            coord
                .iter()
                .map(i64::to_string)
                .collect::<Vec<_>>()
                .join("][")
        )
    });
    let winner = pick_winner(op.as_deref(), &operands, &written);
    Some(DpProvenance {
        lhs,
        assign,
        rhs,
        op,
        operands,
        written,
        winner,
        base_case,
    })
}

fn written_value(candidate: &DpCandidate, coord: &Coord, mem: &VisualMemory) -> String {
    let Some(table) = find_cell(mem, &candidate.cell_id) else {
        return String::new();
    };
    if let Some(keyed) = &candidate.keyed {
        let key = keyed
            .projection
            .coord_of_key
            .iter()
            .find(|(_, c)| *c == coord)
            .map(|(k, _)| k);
        return key
            .and_then(|k| super::project_pairs(table, mem).get(k).cloned())
            .unwrap_or_default();
    }
    let Some(leaf) = leaf_at(table, coord, mem) else {
        return String::new();
    };
    mem.cells.get(leaf.display_value).to_owned()
}

fn keyed_lhs(candidate: &DpCandidate, coord: &Coord) -> Option<String> {
    let keyed = candidate.keyed.as_ref()?;
    let key = keyed
        .projection
        .coord_of_key
        .iter()
        .find(|(_, c)| *c == coord)
        .map(|(k, _)| k)?;
    Some(format!("{}[{}]", candidate.name, key))
}

fn find_cell<'a>(mem: &'a VisualMemory, id: &str) -> Option<&'a Cell> {
    let mut roots = (mem.globals.start..mem.globals.start + mem.globals.len).collect::<Vec<_>>();
    for frame in &mem.frames {
        roots.extend(frame.cells.start..frame.cells.start + frame.cells.len);
    }
    roots.extend(mem.heap.start..mem.heap.start + mem.heap.len);
    roots
        .into_iter()
        .find_map(|root| find_cell_at(mem, root, id))
}
fn find_cell_at<'a>(mem: &'a VisualMemory, index: u32, id: &str) -> Option<&'a Cell> {
    let cell = mem.cells.cell(index);
    if mem.cells.get(cell.id) == id {
        return Some(cell);
    }
    cell.children
        .and_then(|r| r.indices().find_map(|i| find_cell_at(mem, i as u32, id)))
}
fn leaf_at<'a>(mut cell: &'a Cell, coord: &[i64], mem: &'a VisualMemory) -> Option<&'a Cell> {
    for &index in coord {
        cell = mem
            .cells
            .cells(cell.children?)
            .get(usize::try_from(index).ok()?)?;
    }
    Some(cell)
}

fn resolve_subscripts(
    text: &str,
    name: &str,
    env: &HashMapEnv,
    arrays: &super::ArrayEnv,
) -> String {
    let mut out = String::new();
    let mut pos = 0;
    while pos < text.len() {
        let Some(relative) = text[pos..].find(name) else {
            out.push_str(&text[pos..]);
            break;
        };
        let start = pos + relative;
        let end_name = start + name.len();
        let before_ok = start == 0
            || !text.as_bytes()[start - 1].is_ascii_alphanumeric()
                && text.as_bytes()[start - 1] != b'_'
                && text.as_bytes()[start - 1] != b'.';
        let after_ok = text
            .as_bytes()
            .get(end_name)
            .is_some_and(|b| *b == b'[' || *b == b' ');
        if !before_ok || !after_ok {
            out.push_str(&text[pos..end_name]);
            pos = end_name;
            continue;
        }
        let mut bracket = end_name;
        while text.as_bytes().get(bracket) == Some(&b' ') {
            bracket += 1;
        }
        if text.as_bytes().get(bracket) != Some(&b'[') {
            out.push_str(&text[pos..end_name]);
            pos = end_name;
            continue;
        }
        out.push_str(&text[pos..start]);
        out.push_str(name);
        let mut chain_pos = bracket;
        while text.as_bytes().get(chain_pos) == Some(&b'[') {
            let Some(close) = match_bracket(text, chain_pos) else {
                break;
            };
            let expr = text[chain_pos + 1..close].trim();
            let value = eval_index_expr(expr, env, arrays)
                .map(|n| n.to_string())
                .unwrap_or_else(|| expr.to_owned());
            out.push('[');
            out.push_str(&value);
            out.push(']');
            chain_pos = close + 1;
            // Spaces belong to the chain only when another subscript follows.
            let next = chain_pos + text[chain_pos..].len() - text[chain_pos..].trim_start().len();
            if text.as_bytes().get(next) == Some(&b'[') {
                chain_pos = next;
            }
        }
        pos = chain_pos;
    }
    out
}
type HashMapEnv = std::collections::HashMap<String, i64>;

fn find_call(src: &str) -> Option<(String, &str)> {
    for (i, _) in src.match_indices(|c: char| c.is_ascii_alphabetic() || c == '_') {
        if i > 0
            && (src.as_bytes()[i - 1].is_ascii_alphanumeric()
                || src.as_bytes()[i - 1] == b'_'
                || src.as_bytes()[i - 1] == b'.')
        {
            continue;
        }
        let suffix = &src[i..];
        let name = if suffix.starts_with("std::max") {
            "max"
        } else if suffix.starts_with("std::min") {
            "min"
        } else if suffix.starts_with("max") {
            "max"
        } else if suffix.starts_with("min") {
            "min"
        } else {
            continue;
        };
        let name_end = i + if suffix.starts_with("std::") { 8 } else { 3 };
        let mut open = name_end;
        while src.as_bytes().get(open) == Some(&b' ') {
            open += 1;
        }
        if src.as_bytes().get(open) != Some(&b'(') || depth_at(src, i) != 0 {
            continue;
        }
        let close = matching(src, open, '(', ')')?;
        return Some((name.into(), &src[open + 1..close]));
    }
    None
}
fn split_ternary(src: &str) -> Option<(String, String)> {
    let q = (0..src.len()).find(|&i| src.as_bytes()[i] == b'?' && depth_at(src, i) == 0)?;
    for i in q + 1..src.len() {
        if src.as_bytes()[i] == b':' && depth_at(src, i) == 0 {
            if src.as_bytes().get(i + 1) == Some(&b':')
                || src.as_bytes().get(i.wrapping_sub(1)) == Some(&b':')
            {
                continue;
            }
            return Some((src[q + 1..i].trim().into(), src[i + 1..].trim().into()));
        }
    }
    None
}
fn split_top(src: &str, sep: char) -> Vec<String> {
    let mut out = Vec::new();
    let mut start = 0;
    for (i, c) in src.char_indices() {
        if c == sep && depth_at(src, i) == 0 {
            out.push(src[start..i].trim().into());
            start = i + 1;
        }
    }
    out.push(src[start..].trim().into());
    out
}
fn depth_at(src: &str, index: usize) -> i32 {
    let mut depth = 0;
    for c in src[..index].chars() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth -= 1,
            _ => {}
        }
    }
    depth
}
fn matching(src: &str, open: usize, left: char, right: char) -> Option<usize> {
    let mut depth = 0;
    for (i, c) in src.char_indices().skip_while(|(i, _)| *i < open) {
        if c == left {
            depth += 1
        } else if c == right {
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
    fn substituted_statement_keeps_the_source_spacing() {
        let env: HashMapEnv = [("i".into(), 3), ("j".into(), 2)].into();
        let arrays = super::super::ArrayEnv::new();
        let r = |text| resolve_subscripts(text, "dp", &env, &arrays);
        assert_eq!(r("dp[i-3] + 1"), "dp[0] + 1");
        assert_eq!(r("dp[i][j] * dp[j]"), "dp[3][2] * dp[2]");
        assert_eq!(r("dp[i] [j] + 1"), "dp[3][2] + 1");
        assert_eq!(r("dp[i]+1"), "dp[3]+1");
    }
}
