//! `viz/stl/nodeChain.ts`'s `hashDecoder`: the `unordered_*` containers,
//! every node on one singly linked chain from `_M_before_begin._M_nxt`.

use super::node::{collect_payloads, container_ov, placeholder, real, scalar_int, walk_chain};
use super::{find_pointer, Info};
use crate::decode::{CellId, DecodeCx};

/// `HASH_PAYLOAD_NAMES`.
const HASH_PAYLOAD: [&str; 4] = ["_M_v", "_M_value", "_M_value_field", "_M_storage"];

pub fn hash(cx: &mut DecodeCx, at: CellId, inf: &Info) -> bool {
    let ov = container_ov(cx, inf);
    let expected = scalar_int(cx, at, "_M_element_count");
    if let Some(b) = find_pointer(cx.arena, at, "_M_buckets") {
        cx.st.consumed.insert(b);
    }
    let head = find_pointer(cx.arena, at, "_M_nxt");
    let mut nodes = std::mem::take(&mut cx.st.node_walk);
    let complete = walk_chain(cx, head, "_M_nxt", None, ov, &mut nodes);
    if complete && expected.is_none_or(|n| nodes.len() as f64 == n) {
        match collect_payloads(cx, at, &nodes, &HASH_PAYLOAD, inf.node_pair, ov) {
            Some(r) => real(cx, at, inf.node_kind, inf.node_elem, r),
            None => {
                let n = nodes.len() as f64;
                placeholder(cx, at, inf.node_kind, inf.node_elem, Some(n));
            }
        }
    } else {
        placeholder(cx, at, inf.node_kind, inf.node_elem, expected);
    }
    cx.st.node_walk = nodes;
    true
}
