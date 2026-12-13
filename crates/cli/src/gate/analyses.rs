//! Compare the web app's whole-trace analyses with the selected engine ports.

mod calls;
mod dp;
mod graph;
mod heap;
mod shapes;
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
            Self::Heap => Some(heap::export),
            Self::Calls => Some(calls::export),
            Self::Shapes => Some(shapes::export),
            Self::Graph => Some(graph::export),
            Self::Dp => Some(dp::export),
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
    let expected = match kind.reference(golden) {
        Ok(section) => section,
        Err(e) => return CaseResult::fail(format!("invalid golden: {e}")),
    };
    let Some(actual) = actual else {
        let mut result = CaseResult::fail(format!("unimplemented: {}", kind.name()));
        result.unimplemented.push(kind);
        return result;
    };
    compare_sections(kind, expected, actual)
}

fn compare_sections(kind: Kind, mut expected: Json, mut actual: Json) -> CaseResult {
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
        result.note = format!(
            "{}: {}",
            kind.name(),
            paths
                .iter()
                .take(12)
                .cloned()
                .collect::<Vec<_>>()
                .join(", ")
        );
        if verdict == Verdict::Improvement {
            result.improvements.push((0, paths));
        } else {
            result.mem_diffs.push((0, paths));
        }
    }
    result
}

/// Only use the existing phase 2 alignment when every gap is accounted for.
/// This never matches steps by their analysis result (which would hide bugs).
pub fn compare_aligned(
    kind: Kind,
    golden: &Json,
    actual: Json,
    alignment: &super::StepCompare,
) -> CaseResult {
    if alignment.unclassified().next().is_some() || alignment.pairs.is_empty() {
        return compare(kind, golden, Some(actual));
    }
    let mut expected = match kind.reference(golden) {
        Ok(section) => section,
        Err(e) => return CaseResult::fail(e),
    };
    let mut actual = actual;
    if let Err(e) = align_section(kind, &mut expected, &mut actual, &alignment.pairs) {
        return CaseResult::fail(e);
    }
    compare_sections(kind, expected, actual)
}

fn align_section(
    kind: Kind,
    old: &mut Json,
    new: &mut Json,
    pairs: &[(usize, usize)],
) -> Result<(), String> {
    // Reference all step numbers to the same execution points. A classified
    // extra prologue/epilogue is adjacent to the next surviving stop.
    fn remap(v: &mut Json, indices: &[usize], key: &str) {
        match v {
            Json::Num(n)
                if matches!(
                    key,
                    "enterStep" | "exitStep" | "step" | "writeStep" | "maxWriteStep" | "readSteps"
                ) && *n >= 0.0 =>
            {
                *n = indices.partition_point(|i| *i < *n as usize) as f64;
            }
            Json::Obj(entries) => {
                for (k, child) in entries {
                    remap(child, indices, k);
                }
            }
            Json::Arr(items) => {
                for child in items {
                    remap(child, indices, key);
                }
            }
            _ => {}
        }
    }
    fn retain_rows(v: &mut Json, indices: &[usize]) -> Result<(), String> {
        let rows = v.as_arr_mut().ok_or("expected per-step array")?;
        if indices.last().is_some_and(|&i| i >= rows.len()) {
            return Err("analysis has fewer rows than its trace".into());
        }
        let mut i = 0;
        rows.retain(|_| {
            let keep = indices.binary_search(&i).is_ok();
            i += 1;
            keep
        });
        Ok(())
    }
    let (left, right): (Vec<usize>, Vec<usize>) = pairs.iter().copied().unzip();
    for (value, indices) in [(old, left), (new, right)] {
        match kind {
            Kind::Graph | Kind::Shapes | Kind::Heap => retain_rows(value, &indices)?,
            Kind::Calls => remap(value, &indices, ""),
            Kind::Dp => {
                if let Some(candidates) = value.get_mut("perCandidate").and_then(Json::as_arr_mut) {
                    for c in candidates {
                        if let Some(views) = c.get_mut("views") {
                            retain_rows(views, &indices)?;
                        }
                    }
                }
                remap(value, &indices, "");
            }
        }
    }
    Ok(())
}

fn read_json(path: &Path) -> Result<Json, String> {
    std::fs::read_to_string(path)
        .map_err(|e| e.to_string())
        .and_then(|s| jsonv::parse(&s))
        .map_err(|e| format!("golden {}: {e}", path.display()))
}

// A frontend compile-error trace has one exception row and no runtime state.
fn empty_section(kind: Kind) -> Json {
    jsonv::parse(match kind {
        Kind::Calls => r#"{"roots":[],"nodes":[],"hasRecursion":false}"#,
        Kind::Graph => "[null]",
        Kind::Shapes | Kind::Heap => "[[]]",
        Kind::Dp => r#"{"candidates":[],"perCandidate":[]}"#,
    })
    .unwrap()
}

pub(super) fn run_case(case: &Case, cache: &Path, opts: &Options) -> Result<CaseResult, String> {
    let file = format!("{}.json", case.key());
    let golden = read_json(&cache.join("goldens/analyses").join(&file))?;
    for kind in &opts.analyses {
        kind.reference(&golden)
            .map_err(|e| format!("invalid golden: {e}"))?;
    }
    let visual_path = cache.join("goldens").join(&file);
    let mut combined = CaseResult::fail(String::new());
    combined.verdict = Verdict::Ok;
    let mut session = None;
    if opts.analyses.iter().any(|k| k.exporter().is_some()) {
        let rec =
            record(&case.source, Lang::Cpp, &case.stdin).map_err(|e| format!("record: {e}"))?;
        let reference = read_json(&visual_path)?;
        let observed = if let Some(error) = &rec.compile_error {
            super::compile_error_golden(error.line, &error.message)
        } else {
            let exe = std::fs::read(&rec.exe).map_err(|e| e.to_string())?;
            let log = std::fs::read(&rec.log).map_err(|e| e.to_string())?;
            session = Some(Session::open(&rec).map_err(|e| format!("engine: {e}"))?);
            super::run_engine(&exe, &log, &case.source, rec.end_error.as_deref())?.golden
        };
        let actual = jsonv::parse(&observed)?;
        if opts.dump {
            // Separate, explicitly diagnostic inputs for running both ports on
            // the same recorder. The original references are never overwritten.
            let params = Json::Arr(
                (0..session.as_ref().map_or(0, Session::rows))
                    .map(|i| {
                        let s = session.as_ref().unwrap();
                        Json::Arr(
                            (0..s.row(i).frames.len())
                                .map(|depth| {
                                    Json::Arr(
                                        s.parameter_names(i, depth)
                                            .into_iter()
                                            .map(Json::Str)
                                            .collect(),
                                    )
                                })
                                .collect(),
                        )
                    })
                    .collect(),
            );
            let dir = cache.join("engine/analysis-inputs");
            let input = Json::Obj(vec![
                ("source".into(), Json::Str(case.source.clone())),
                ("params".into(), params),
                ("trace".into(), actual.clone()),
            ]);
            std::fs::create_dir_all(&dir)
                .and_then(|_| std::fs::write(dir.join(&file), input.to_text()))
                .map_err(|e| format!("analysis inputs: {e}"))?;
        }
        let timeline = super::compare_goldens(&reference, &actual, true);
        if session.is_none() && timeline.verdict != Verdict::Ok {
            return Err("unexpected compile error in analysis recording".into());
        }
        if golden
            .get("steps")
            .and_then(Json::as_arr)
            .map(<[Json]>::len)
            != Some(timeline.old_len)
        {
            return Err("analysis and visual references disagree on trace length; regenerate both with the same overrides".into());
        }
        combined.old_len = timeline.old_len;
        combined.new_len = timeline.new_len;
        combined.steps = timeline.steps;
    }
    let mut notes = Vec::new();
    let mut sections = Vec::new();
    for &kind in &opts.analyses {
        let actual = kind.exporter().map(|export| match &session {
            Some(s) => export(s),
            None => empty_section(kind),
        });
        if let Some(value) = &actual {
            let check_len = |a: &Json| -> Result<(), String> {
                if a.as_arr().map(<[Json]>::len) != Some(combined.new_len) {
                    return Err(format!("{} length differs from recording", kind.name()));
                }
                Ok(())
            };
            match kind {
                Kind::Graph | Kind::Shapes | Kind::Heap => check_len(value)?,
                Kind::Dp => {
                    for c in value
                        .get("perCandidate")
                        .and_then(Json::as_arr)
                        .unwrap_or_default()
                    {
                        check_len(c.get("views").ok_or("missing DP views")?)?;
                    }
                }
                Kind::Calls => {}
            }
        }
        if opts.dump {
            if let Some(value) = &actual {
                sections.push((kind.name().to_owned(), value.clone()));
            }
        }
        let r = match actual {
            Some(value) if !combined.steps.exact() => {
                compare_aligned(kind, &golden, value, &combined.steps)
            }
            other => compare(kind, &golden, other),
        };
        if r.verdict == Verdict::Fail && r.unimplemented.is_empty() {
            return Err(r.note);
        }
        combined.verdict = combined.verdict.max(r.verdict);
        combined.unimplemented.extend(r.unimplemented);
        combined.improvements.extend(r.improvements);
        combined.mem_diffs.extend(r.mem_diffs);
        if !r.note.is_empty() {
            notes.push(r.note);
        }
    }
    if !sections.is_empty() {
        sections.push((
            "alignment".into(),
            Json::Arr(
                combined
                    .steps
                    .pairs
                    .iter()
                    .map(|&(a, b)| Json::Arr(vec![Json::Num(a as f64), Json::Num(b as f64)]))
                    .collect(),
            ),
        ));
        let dir = cache.join("engine/analyses");
        std::fs::create_dir_all(&dir)
            .and_then(|_| std::fs::write(dir.join(file), Json::Obj(sections).to_text()))
            .map_err(|e| format!("dump: {e}"))?;
    }
    if !combined.steps.exact() && combined.steps.unclassified().next().is_none() {
        combined.verdict = combined.verdict.max(Verdict::Classified);
    }
    let unclassified = combined.steps.unclassified().count();
    if unclassified > 0 {
        notes.push(format!(
            "{unclassified} unexplained timeline differences (compared without alignment)"
        ));
        combined.verdict = combined.verdict.max(Verdict::Diff);
    }
    combined.note = notes.join("; ");
    Ok(combined)
}
