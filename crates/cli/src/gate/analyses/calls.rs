//! Call-tree section serializer for the golden analysis gate.

use crate::jsonv::Json;
use engine::{
    analysis::calls::{CallArgument, CallTreeNode},
    Session,
};

pub fn export(s: &Session) -> Json {
    let tree = s.call_tree();
    Json::Obj(vec![
        (
            "roots".into(),
            Json::Arr(tree.roots.iter().map(|n| node(n)).collect()),
        ),
        (
            "nodes".into(),
            Json::Arr(tree.nodes.iter().map(|n| node(n)).collect()),
        ),
        ("hasRecursion".into(), Json::Bool(tree.has_recursion)),
    ])
}

fn node(n: &CallTreeNode) -> Json {
    Json::Obj(vec![
        ("id".into(), Json::Num(n.id as f64)),
        ("funcName".into(), Json::Str(n.func_name.clone())),
        ("label".into(), Json::Str(n.label.clone())),
        (
            "args".into(),
            Json::Arr(n.args.iter().map(argument).collect()),
        ),
        ("address".into(), Json::Str(n.address.clone())),
        ("enterStep".into(), Json::Num(n.enter_step as f64)),
        (
            "exitStep".into(),
            n.exit_step.map_or(Json::Null, |v| Json::Num(v as f64)),
        ),
        (
            "returnValue".into(),
            n.return_value.clone().map_or(Json::Null, Json::Str),
        ),
        ("depth".into(), Json::Num(n.depth as f64)),
        (
            "children".into(),
            Json::Arr(n.children.iter().map(|child| node(child)).collect()),
        ),
    ])
}

fn argument(a: &CallArgument) -> Json {
    Json::Obj(vec![
        ("name".into(), Json::Str(a.name.clone())),
        ("value".into(), Json::Str(a.value.clone())),
    ])
}
