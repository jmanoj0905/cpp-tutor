//! Compare the web app's whole-trace analyses with the selected engine ports.
//! No Rust analysis is available initially. Missing ports must never pass by
//! comparing an empty result with an empty reference.

use super::{compare_memory, Case, CaseResult, MemVerdict, Options, Verdict};
use crate::jsonv::{self, Json};
use crate::record::{record, Lang};
use engine::Session;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Calls,
    Shapes,
    Graph,
    Heap,
    Dp,
}

impl Kind {
    pub const ALL: [Self; 5] = [Self::Calls, Self::Shapes, Self::Graph, Self::Heap, Self::Dp];

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.name() == s)
    }

    fn name(self) -> &'static str {
        match self {
            Self::Calls => "calls",
            Self::Shapes => "shapes",
            Self::Graph => "graph",
            Self::Heap => "heap",
            Self::Dp => "dp",
        }
    }

    // Each port supplies a serializer for its own section, using the same
    // session for every analysis of a recording. Per-step ports return an
    // array in visible step order, including explicit null graph scenes.
    fn exporter(self) -> Option<fn(&Session) -> Json> {
        match self {
            Self::Calls | Self::Shapes | Self::Graph | Self::Heap | Self::Dp => None,
        }
    }

    fn reference(self, golden: &Json) -> Result<Json, String> {
        let field = match self {
            Self::Calls => "callTree",
            Self::Dp => "dp",
            Self::Heap => "heapTrees",
            Self::Graph => "graph",
            Self::Shapes => "shapes",
        };
        if matches!(self, Self::Calls | Self::Dp) {
            return golden
                .get(field)
                .cloned()
                .ok_or_else(|| format!("missing {field}"));
        }
        let steps = golden
            .get("steps")
            .and_then(Json::as_arr)
            .ok_or("missing steps")?;
        steps
            .iter()
            .enumerate()
            .map(|(i, step)| {
                step.get(field)
                    .cloned()
                    .ok_or_else(|| format!("missing steps[{i}].{field}"))
            })
            .collect::<Result<Vec<_>, _>>()
            .map(Json::Arr)
    }
}

pub(super) fn names(kinds: &[Kind]) -> String {
    kinds
        .iter()
        .map(|k| k.name())
        .collect::<Vec<_>>()
        .join(", ")
}

// Only these fields are Maps in the TypeScript models. Other arrays, including
// DP coordinate pairs and traversal histories, are semantically ordered.
fn sort_maps(value: &mut Json) {
    match value {
        Json::Obj(fields) => {
            for (field, child) in fields {
                if matches!(
                    field.as_str(),
                    "order" | "fingers" | "dist" | "readSteps" | "cone" | "coordOfKey" | "labelAt"
                ) {
                    if let Json::Arr(entries) = child {
                        fn key(entry: &Json) -> Option<&str> {
                            entry
                                .as_arr()
                                .and_then(|a| a.first())
                                .and_then(Json::as_str)
                        }
                        entries.sort_by(|a, b| key(a).cmp(&key(b)));
                    }
                }
                sort_maps(child);
            }
        }
        Json::Arr(items) => items.iter_mut().for_each(sort_maps),
        _ => {}
    }
}

/// Compare a single engine section to its matching section of the full TS export.
pub fn compare(kind: Kind, golden: &Json, actual: Option<Json>) -> CaseResult {
    let mut expected = match kind.reference(golden) {
        Ok(section) => section,
        Err(e) => return CaseResult::fail(format!("invalid golden: {e}")),
    };
    let Some(mut actual) = actual else {
        let mut result = CaseResult::fail(format!("unimplemented: {}", kind.name()));
        result.unimplemented.push(kind);
        return result;
    };
    sort_maps(&mut expected);
    sort_maps(&mut actual);
    let mut result = CaseResult::fail(String::new());
    result.old_len = expected.as_arr().map_or(1, <[Json]>::len);
    result.new_len = actual.as_arr().map_or(1, <[Json]>::len);
    let (verdict, paths) = match compare_memory(&expected, &actual) {
        MemVerdict::Same => (Verdict::Ok, Vec::new()),
        MemVerdict::Improvement(paths) => (Verdict::Improvement, paths),
        MemVerdict::Diff(paths) => (Verdict::Diff, paths),
    };
    result.verdict = verdict;
    if !paths.is_empty() {
        result.note = format!("{}: {}", kind.name(), paths.join(", "));
        if verdict == Verdict::Improvement {
            result.improvements.push((0, paths));
        } else {
            result.mem_diffs.push((0, paths));
        }
    }
    result
}

pub(super) fn run_case(case: &Case, cache: &Path, opts: &Options) -> Result<CaseResult, String> {
    let file = format!("{}.json", case.key());
    let path = cache.join("goldens/analyses").join(&file);
    let golden = std::fs::read_to_string(&path)
        .map_err(|e| e.to_string())
        .and_then(|s| jsonv::parse(&s))
        .map_err(|e| format!("golden {}: {e}", path.display()))?;
    let mut session = None;
    let mut sections = Vec::new();
    let mut notes = Vec::new();
    let mut combined = CaseResult::fail(String::new());
    combined.verdict = Verdict::Ok;
    for &kind in &opts.analyses {
        let actual = if let Some(export) = kind.exporter() {
            if session.is_none() {
                let rec = record(&case.source, Lang::Cpp, &case.stdin)
                    .map_err(|e| format!("record: {e}"))?;
                session = Some(Session::open(&rec).map_err(|e| format!("engine: {e}"))?);
            }
            let value = export(session.as_ref().unwrap());
            if opts.dump {
                sections.push((kind.name().to_owned(), value.clone()));
            }
            Some(value)
        } else {
            None
        };
        let r = compare(kind, &golden, actual);
        if r.verdict == Verdict::Fail && r.unimplemented.is_empty() {
            return Err(r.note);
        }
        combined.verdict = combined.verdict.max(r.verdict);
        combined.old_len += r.old_len;
        combined.new_len += r.new_len;
        combined.unimplemented.extend(r.unimplemented);
        combined.improvements.extend(r.improvements);
        combined.mem_diffs.extend(r.mem_diffs);
        if !r.note.is_empty() {
            notes.push(r.note);
        }
    }
    if !sections.is_empty() {
        let dir = cache.join("engine/analyses");
        std::fs::create_dir_all(&dir)
            .and_then(|_| std::fs::write(dir.join(file), Json::Obj(sections).to_text()))
            .map_err(|e| format!("dump: {e}"))?;
    }
    combined.note = notes.join("; ");
    Ok(combined)
}
