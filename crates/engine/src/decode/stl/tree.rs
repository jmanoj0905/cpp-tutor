//! `viz/stl/nodeChain.ts`'s `treeDecoder`: `map`, `set`, `multimap` and
//! `multiset`, the red-black tree walked in order from `_M_header`'s root.

use super::node::{collect_payloads, container_ov, placeholder, real, scalar_int, walk_tree};
use super::{find_member, find_pointer, Info};
use crate::decode::{CellId, DecodeCx};

/// `TREE_PAYLOAD_NAMES`.
const TREE_PAYLOAD: [&str; 2] = ["_M_value_field", "_M_storage"];

pub fn tree(cx: &mut DecodeCx, at: CellId, inf: &Info) -> bool {
    let ov = container_ov(cx, inf);
    let count = scalar_int(cx, at, "_M_node_count");
    let header = find_member(cx.arena, at, "_M_header");
    let root = header.and_then(|h| find_pointer(cx.arena, h, "_M_parent"));
    // A count past `u32` can never equal a walk's length.
    let expected = count.map(|n| {
        if n <= u32::MAX as f64 {
            n as u32
        } else {
            u32::MAX
        }
    });
    let mut nodes = std::mem::take(&mut cx.st.node_walk);
    let complete = walk_tree(cx, root, expected, ov, &mut nodes);
    let payloads = if complete {
        collect_payloads(cx, at, &nodes, &TREE_PAYLOAD, inf.node_pair, ov)
    } else {
        None
    };
    match payloads {
        Some(r) => real(cx, at, inf.node_kind, inf.node_elem, r),
        None => placeholder(cx, at, inf.node_kind, inf.node_elem, count),
    }
    cx.st.node_walk = nodes;
    true
}
