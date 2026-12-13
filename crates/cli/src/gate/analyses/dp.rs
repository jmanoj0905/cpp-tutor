//! DP section serializer for the analysis golden gate.
use crate::jsonv::{self, Json};
use engine::analysis::dp::DpCandidate;
use engine::Session;
use serde_json::{json, Value};

pub fn export(s: &Session) -> Json {
    let analysis = s.dp();
    let candidates: Vec<Value> = analysis
        .dp_candidates()
        .iter()
        .map(candidate_value)
        .collect();
    let per_candidate: Vec<Value> = analysis.dp_candidates().iter().map(|candidate| {
        let reads = analysis.read_steps(s, candidate);
        let cone = analysis.cone(s, candidate);
        let views = (0..s.rows()).map(|step| serde_json::to_value(analysis.dp_view(s, candidate, step)).unwrap()).collect::<Vec<_>>();
        json!({ "id": candidate.cell_id, "readSteps": map_entries(&reads), "cone": map_entries(&cone), "views": views })
    }).collect();
    let mut value = json!({ "candidates": candidates, "perCandidate": per_candidate });
    normalize_candidate_maps(&mut value);
    jsonv::parse(&value.to_string()).expect("DP analysis JSON")
}

fn candidate_value(candidate: &DpCandidate) -> Value {
    let mut value = serde_json::to_value(candidate).expect("DP candidate JSON");
    normalize_candidate_maps(&mut value);
    value
}

fn map_entries<T: serde::Serialize>(map: &std::collections::HashMap<String, T>) -> Vec<Value> {
    let mut entries = map.iter().collect::<Vec<_>>();
    entries.sort_by(|a, b| a.0.cmp(b.0));
    entries.into_iter().map(|(k, v)| json!([k, v])).collect()
}

fn normalize_candidate_maps(value: &mut Value) {
    match value {
        Value::Object(fields) => {
            for (name, child) in fields {
                if matches!(name.as_str(), "coordOfKey" | "labelAt") {
                    if let Value::Object(map) = child {
                        let mut entries = map
                            .iter()
                            .map(|(k, v)| (k.clone(), v.clone()))
                            .collect::<Vec<_>>();
                        entries.sort_by(|a, b| a.0.cmp(&b.0));
                        *child =
                            Value::Array(entries.into_iter().map(|(k, v)| json!([k, v])).collect());
                    }
                } else {
                    normalize_candidate_maps(child);
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(normalize_candidate_maps),
        _ => {}
    }
}
