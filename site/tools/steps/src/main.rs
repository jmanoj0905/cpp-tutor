//! Records a program and prints every step as the app's Memory view shows it,
//! with the output so far, the call tree and what each table entry was worked
//! out from. `tools/record.mjs` turns this into the site's recordings.

use engine::analysis::{calls, indices::marks_at};
use engine::model::{Addr, Cell, CellArena, CellRange, PointerState, Str, VisualMemory};
use engine::Session;
use runner::{record_with, Lang, Limits};
use serde_json::{json, Map, Value};
use std::path::Path;

fn main() {
    let file = std::env::args().nth(1).expect("usage: steps <file.cpp>");
    let source = std::fs::read_to_string(&file).expect("the program can be read");
    let lang = Lang::from_path(Path::new(&file));
    let recording = record_with(&source, lang, "", &Limits::raised()).expect("Docker records it");
    if let Some(e) = &recording.compile_error {
        panic!("{file} does not compile: {}", e.message);
    }
    let s = Session::open(&recording).expect("the log can be read");
    let steps: Vec<Value> = (0..s.rows()).map(|i| step(&s, i)).collect();
    println!(
        "{}",
        json!({ "source": source, "steps": steps, "calls": call_tree(&s), "tables": tables(&s) })
    );
}

fn step(s: &Session, i: usize) -> Value {
    let row = s.row(i);
    let mut arena = CellArena::default();
    let m = s.memory_page(i, 0..usize::MAX, &[], &mut arena);
    let frames: Vec<Value> = m
        .frames
        .iter()
        .enumerate()
        .map(|(depth, f)| {
            json!({
                "id": text(&m, f.id),
                "name": text(&m, f.name),
                "params": s.parameter_names(i, depth),
                "cells": cells(s, &m, f.cells),
            })
        })
        .collect();
    let marks: Vec<Value> = marks_at(s, i, &m)
        .iter()
        .map(|k| {
            json!({
                "array": text(&m, m.cells.cell(k.array).id),
                "first": k.first, "second": k.second, "cell": k.cell,
            })
        })
        .collect();
    let error = s.error_at(i).and_then(engine::ub::diagnose).map(|d| {
        json!({
            "title": d.title, "detail": d.detail, "meaning": d.meaning, "why": d.why,
            "size": d.access_size, "address": d.address, "stopped": layout::panels::UB_STOPPED,
        })
    });
    json!({
        "line": row.line,
        "event": format!("{:?}", row.event),
        "out": s.stdout_at(i),
        "frames": frames,
        "globals": cells(s, &m, m.globals),
        "heap": cells(s, &m, m.heap),
        "marks": marks,
        "error": error,
    })
}

fn text(m: &VisualMemory, s: Str) -> &str {
    m.cells.get(s)
}

fn address(m: &VisualMemory, a: Option<Addr>) -> Value {
    match a {
        Some(Addr::Num(n)) => json!(format!("{n:#x}")),
        Some(Addr::Text(t)) => json!(text(m, t)),
        None => Value::Null,
    }
}

fn cells(s: &Session, m: &VisualMemory, r: CellRange) -> Vec<Value> {
    m.cells.cells(r).iter().map(|c| cell(s, m, c)).collect()
}

fn cell(s: &Session, m: &VisualMemory, c: &Cell) -> Value {
    let mut o = Map::new();
    let mut put = |k: &str, v: Value| {
        if !v.is_null() && v != json!("") && v != json!(false) {
            o.insert(k.into(), v);
        }
    };
    put("id", json!(text(m, c.id)));
    put("name", json!(text(m, c.name)));
    put("kind", json!(c.kind.as_str()));
    put("address", address(m, c.address));
    let ty = if c.pointer_type.is_empty() {
        c.ty.map(|t| text(m, t))
    } else {
        Some(text(m, c.pointer_type))
    };
    put("type", json!(ty));
    put("container", json!(c.container_kind.map(|k| text(m, k))));
    put("value", json!(text(m, c.display_value)));
    put("param", json!(c.is_param));
    put("reference", json!(c.is_reference));
    put("detail", json!(text(m, c.detail)));
    put("at", address(m, c.target_address));
    match c.pointer {
        PointerState::None => {}
        PointerState::Null => put("points", json!("null")),
        PointerState::Unknown => put("points", json!("unknown")),
        PointerState::Unnamed => put("points", json!("unnamed")),
        PointerState::OnePast => put("points", json!("past")),
        PointerState::Freed { raw } => {
            put("points", json!("freed"));
            put("freed", json!(s.event_step(raw).map(|i| i + 1)));
        }
        PointerState::Target(i) => {
            put("points", json!("cell"));
            put("target", json!(text(m, m.cells.cell(i).id)));
        }
    }
    if let Some(r) = c.children {
        put("children", json!(cells(s, m, r)));
    }
    Value::Object(o)
}

fn call_tree(s: &Session) -> Vec<Value> {
    let tree = s.call_tree();
    let mut out = Vec::new();
    for root in &tree.roots {
        add_call(root, None, &mut out);
    }
    out
}

fn add_call(n: &calls::CallTreeNode, parent: Option<usize>, out: &mut Vec<Value>) {
    let id = out.len();
    out.push(json!({
        "parent": parent,
        "label": calls::call_label(n),
        "done": calls::final_label(n),
        "enter": n.enter_step,
        "exit": n.exit_step,
    }));
    for c in &n.children {
        add_call(c, Some(id), out);
    }
}

fn tables(s: &Session) -> Vec<Value> {
    let dp = s.dp();
    dp.dp_candidates()
        .iter()
        .map(|c| {
            let from: Map<String, Value> = dp
                .cone(s, c)
                .iter()
                .map(|(k, e)| (k.clone(), json!(e.operands)))
                .collect();
            let writes: Vec<Value> = c.writes.iter().map(|w| json!([w.step, w.coord])).collect();
            json!({ "id": c.cell_id, "name": c.name, "dims": c.dims, "writes": writes, "from": from })
        })
        .collect()
}
