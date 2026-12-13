use crate::jsonv::Json;
use engine::{
    analysis::shapes::shapes_at,
    json::JsonWriter,
    model::{write_memory_json, CellArena},
    Session,
};
use serde_json::Value;

pub fn export(s: &Session) -> Json {
    let mut out = Vec::with_capacity(s.rows());
    let mut arena = CellArena::default();
    let mut writer = JsonWriter::new();
    for step in 0..s.rows() {
        let mem = s.model_at(step, &mut arena);
        writer.clear();
        write_memory_json(&mem, &mut writer);
        let root: Value = serde_json::from_str(writer.as_str()).unwrap_or(Value::Null);
        let mut shapes = serde_json::to_value(shapes_at(s, step)).unwrap_or(Value::Null);
        if let Some(items) = shapes.as_array_mut() {
            for shape in items {
                if let Some(nodes) = shape.get_mut("nodes").and_then(Value::as_array_mut) {
                    for node in nodes {
                        let id = node.get("id").and_then(Value::as_str).unwrap_or("");
                        if let Some(cell) = find_cell(&root, id) {
                            let mut cell = if cell["kind"] == "array"
                                && cell["children"].as_array().is_some_and(|v| v.len() == 1)
                                && cell["address"] == cell["children"][0]["address"]
                            {
                                cell["children"][0].clone()
                            } else {
                                cell.clone()
                            };
                            cell["id"] = Value::String(id.to_owned());
                            node.as_object_mut().unwrap().insert("cell".into(), cell);
                        }
                    }
                }
            }
        }
        out.push(to_json(shapes));
        arena = mem.into_arena();
    }
    Json::Arr(out)
}
fn find_cell<'a>(root: &'a Value, id: &str) -> Option<&'a Value> {
    fn visit<'a>(v: &'a Value, id: &str) -> Option<&'a Value> {
        if v.get("id").and_then(Value::as_str) == Some(id) {
            return Some(v);
        }
        match v {
            Value::Array(a) => a.iter().find_map(|x| visit(x, id)),
            Value::Object(o) => o.values().find_map(|x| visit(x, id)),
            _ => None,
        }
    }
    visit(root, id)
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
