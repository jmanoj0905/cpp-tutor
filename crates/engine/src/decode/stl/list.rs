//! `viz/stl/nodeChain.ts`'s `listDecoder` and `forwardListDecoder`.

use super::node::{collect_payloads, container_ov, placeholder, real, scalar_int, walk_chain};
use super::{addr_of, find_member, find_pointer, Info};
use crate::decode::{CellId, DecodeCx};

/// `LIST_PAYLOAD_NAMES`.
const LIST_PAYLOAD: [&str; 2] = ["_M_data", "_M_storage"];
/// `FORWARD_LIST_PAYLOAD_NAMES`.
const FWD_PAYLOAD: [&str; 3] = ["_M_value", "_M_storage", "_M_data"];

/// `std::list`: from the inline sentinel `_M_node`, along `_M_next`, until
/// the chain is back at the sentinel's address.
pub fn list(cx: &mut DecodeCx, at: CellId, inf: &Info) -> bool {
    let ov = container_ov(cx, inf);
    let sentinel = find_member(cx.arena, at, "_M_node");
    let stop = sentinel.and_then(|s| addr_of(cx.arena, s));
    let head = sentinel.and_then(|s| find_pointer(cx.arena, s, "_M_next"));
    let mut nodes = std::mem::take(&mut cx.st.node_walk);
    let complete = walk_chain(cx, head, "_M_next", stop, ov, &mut nodes);
    let payloads = if complete {
        collect_payloads(cx, at, &nodes, &LIST_PAYLOAD, false, ov)
    } else {
        None
    };
    match payloads {
        Some(r) => real(cx, at, "list", inf.raw_elem, r),
        None => {
            // libstdc++ >= 5 keeps the size on the sentinel (`_M_size`).
            let count = if complete {
                Some(nodes.len() as f64)
            } else {
                scalar_int(cx, at, "_M_size")
            };
            placeholder(cx, at, "list", inf.raw_elem, count);
        }
    }
    cx.st.node_walk = nodes;
    true
}

/// `std::forward_list`: from `_M_head._M_next` along `_M_next` to null.
pub fn forward_list(cx: &mut DecodeCx, at: CellId, inf: &Info) -> bool {
    let ov = container_ov(cx, inf);
    let head = find_pointer(cx.arena, at, "_M_next");
    let mut nodes = std::mem::take(&mut cx.st.node_walk);
    let complete = walk_chain(cx, head, "_M_next", None, ov, &mut nodes);
    let payloads = if complete {
        collect_payloads(cx, at, &nodes, &FWD_PAYLOAD, false, ov)
    } else {
        None
    };
    match payloads {
        Some(r) => real(cx, at, "forward_list", inf.raw_elem, r),
        None => {
            let count = complete.then_some(nodes.len() as f64);
            placeholder(cx, at, "forward_list", inf.raw_elem, count);
        }
    }
    cx.st.node_walk = nodes;
    true
}
