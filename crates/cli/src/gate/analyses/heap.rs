use engine::{
    analysis::heap_tree::heap_trees,
    json::JsonWriter,
    model::{write_cell, CellArena},
    Session,
};
use jsonv::Json;

pub fn export(s: &Session) -> Json {
    let mut out = JsonWriter::new();
    out.begin_array();
    let mut arena = CellArena::default();
    for step in 0..s.rows() {
        let m = s.model_at(step, &mut arena);
        out.begin_array();
        for (_, layout) in heap_trees(&m) {
            out.begin_object();
            out.key("nodes");
            out.begin_array();
            for n in layout.nodes {
                out.begin_object();
                out.key("cell");
                write_cell(&m.cells, m.cells.cell(n.cell as u32), &mut out);
                out.key("index");
                out.u64(n.index as u64);
                out.key("row");
                out.u64(n.row as u64);
                out.key("col");
                out.f64(n.col);
                out.end_object();
            }
            out.end_array();
            out.key("edges");
            out.raw(&serde_json::to_string(&layout.edges).unwrap());
            out.key("rows");
            out.u64(layout.rows as u64);
            out.end_object();
        }
        out.end_array();
        arena = m.into_arena();
    }
    out.end_array();
    jsonv::parse(out.as_str()).expect("heap tree JSON")
}
