//! How everyday code reads: what lights up when something changes.
mod common;
use common::{step_on, Shown};
use engine::diff::changed;
use engine::model::VisualMemory;
use engine::Session;

fn session() -> Session {
    common::session("readable", include_str!("data/readable.cpp"))
}
/// What is lit under the variable at the step on `marker`: the paths of
/// cells and, with a `*`, of headers.
fn lit(s: &Session, marker: &str, name: &str) -> Vec<String> {
    let step = step_on(s, marker);
    let before = Shown::step(s, step - 1).0;
    let now = Shown::step(s, step);
    let c = changed(Some(&before), &now.0);
    fn walk(
        m: &VisualMemory,
        c: &engine::diff::ChangedSet,
        i: u32,
        path: String,
        out: &mut Vec<String>,
    ) {
        if c.cells.contains(&i) {
            out.push(path.clone())
        }
        if c.headers.contains(&i) {
            out.push(format!("{path}*"))
        }
        for j in m.cells.cell(i).children.unwrap_or_default().indices() {
            let name = m.cells.get(m.cells.cell(j as u32).name);
            walk(m, c, j as u32, format!("{path}.{name}"), out)
        }
    }
    let mut out = Vec::new();
    walk(&now.0, &c, now.find(name).unwrap(), name.into(), &mut out);
    out
}

#[test]
fn what_only_moved_inside_a_set_does_not_light_up() {
    let s = session();
    assert_eq!(lit(&s, "// inserted", "seen"), ["seen*", "seen.[1]"]);
}

#[test]
fn a_new_map_entry_lights_up_whole_and_a_new_value_alone() {
    let s = session();
    let new: Vec<String> = [
        "*",
        ".[1].key.[0]",
        ".[1].key.[1]",
        ".[1].key.[2]",
        ".[1].value",
    ]
    .iter()
    .map(|p| format!("ages{p}"))
    .collect();
    assert_eq!(lit(&s, "// mapped", "ages"), new);
    assert_eq!(lit(&s, "// aged", "ages"), ["ages.[2]*", "ages.[2].value"]);
}

#[test]
fn a_push_onto_a_heap_lights_up_the_new_item() {
    let s = session();
    // (3, 3) goes to the front and (5, 1) down.
    assert_eq!(
        lit(&s, "// heaped", "heap"),
        ["heap*", "heap.[0].first", "heap.[0].second"]
    );
}

#[test]
fn a_replaced_string_lights_up_whole_and_a_set_letter_alone() {
    let s = session();
    let whole: Vec<String> = std::iter::once("word*".to_owned())
        .chain((0..4).map(|i| format!("word.[{i}]")))
        .collect();
    assert_eq!(lit(&s, "// replaced", "word"), whole);
    assert_eq!(lit(&s, "// lettered", "word"), ["word*", "word.[0]"]);
}

#[test]
fn a_global_top_marks_a_global_stack_in_every_function() {
    let s = session();
    let marks = |marker: &str| {
        let step = step_on(&s, marker);
        let m = Shown::step(&s, step).0;
        let of = engine::analysis::indices::marks_at(&s, step, &m);
        let show = |x: &engine::analysis::indices::Marks| {
            (
                m.cells.get(m.cells.cell(x.array).name).to_owned(),
                x.first.clone(),
            )
        };
        of.iter().map(show).collect::<Vec<_>>()
    };
    // Before the first push it is at -1.
    assert_eq!(marks("// push"), [("pile".into(), vec![])]);
    assert_eq!(
        marks("// pushed"),
        [("pile".into(), vec![("top".into(), 1)])]
    );
}
