//! What a call was given, in the call tree.
mod common;
use engine::analysis::calls::{call_label, CallTreeNode};

fn calls() -> Vec<std::sync::Arc<CallTreeNode>> {
    let s = common::session("arguments", include_str!("data/arguments.cpp"));
    s.call_tree().nodes.clone()
}
fn labels(calls: &[std::sync::Arc<CallTreeNode>], name: &str) -> Vec<String> {
    let of = calls.iter().filter(|c| c.func_name == name);
    of.map(|c| call_label(c)).collect()
}

#[test]
fn what_is_passed_along_reads_as_its_name() {
    let c = calls();
    assert_eq!(
        labels(&c, "pay"),
        [
            "pay(coins, 3, dp)",
            "pay(coins, 1, dp)",
            "pay(coins, -1, dp)"
        ]
    );
}

#[test]
fn a_node_reads_as_what_it_holds() {
    let c = calls();
    assert_eq!(
        labels(&c, "length"),
        ["length({10})", "length({20})", "length(null)"]
    );
}

#[test]
fn values_read_as_the_program_writes_them() {
    let c = calls();
    assert_eq!(
        labels(&c, "scalars"),
        ["scalars('x', 2.5, true, 7, -3, 200)"]
    );
    assert_eq!(
        labels(&c, "objects"),
        ["objects({3, 4}, g, a, \"hi\", {3, 4})"]
    );
    assert_eq!(
        labels(&c, "lists"),
        ["lists([1, 2, 3, …], [0.5], \"hi\", [])"]
    );
}

#[test]
fn a_long_label_keeps_what_differs() {
    let c = calls();
    assert_eq!(labels(&c, "put"), ["put(…, \"a \\\"rather\\\" l…\", 4)"]);
}

#[test]
fn the_detail_says_more_than_the_label() {
    let c = calls();
    let args = |name: &str| {
        let c = c.iter().find(|c| c.func_name == name).unwrap();
        let of = c.args.iter().map(|a| format!("{} = {}", a.name, a.value));
        of.collect::<Vec<_>>()
    };
    let pay = args("pay");
    assert_eq!(pay[..2], ["coins = [1, 2, 5]", "amount = 3"]);
    assert_eq!(args("lists")[0], "v = [1, 2, 3, 4, 5, 6]");
    assert!(args("length")[0].starts_with("head = 0x"));
}
