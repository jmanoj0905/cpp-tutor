use crate::jsonv::Json;
use engine::{analysis::graph::graph_at, Session};
use serde_json::Value;

pub fn export(s: &Session) -> Json {
    Json::Arr(
        (0..s.rows())
            .map(|step| {
                graph_at(s, step)
                    .map(|mut scene| {
                        scene.overlays.fingers.sort_by(|a, b| a.0.cmp(&b.0));
                        scene.overlays.order.sort_by(|a, b| a.0.cmp(&b.0));
                        scene.dist.sort_by(|a, b| a.0.cmp(&b.0));
                        scene.overlays.visited.sort();
                        scene.overlays.frontier.sort();
                        scene.overlays.detached.sort();
                        scene.overlays.flashed.sort();
                        to_json(serde_json::to_value(scene).unwrap_or(Value::Null))
                    })
                    .unwrap_or(Json::Null)
            })
            .collect(),
    )
}
fn to_json(v: Value) -> Json {
    match v {
        Value::Null => Json::Null,
        Value::Bool(b) => Json::Bool(b),
        Value::Number(n) => Json::Num(n.as_f64().unwrap_or(0.0)),
        Value::String(s) => Json::Str(s),
        Value::Array(a) => Json::Arr(a.into_iter().map(to_json).collect()),
        Value::Object(o) => Json::Obj(o.into_iter().map(|(k, v)| (k, to_json(v))).collect()),
    }
}
