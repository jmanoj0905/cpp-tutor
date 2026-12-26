//! The hand-written JSON writer and the visual model's JSON shape.

use engine::json::JsonWriter;
use engine::model::ids::write_cell_id;
use engine::model::{
    write_memory_json, Addr, CellArena, Kind, Link, Raw, Source, VisualFrame, VisualMemory,
};

#[test]
fn json_writer_escapes_and_nests() {
    let mut w = JsonWriter::new();
    w.begin_object();
    w.key("s");
    w.string("q\"b\\s/\0\n\t\r\u{8}\u{c}\u{1f}é→😀");
    w.key("a");
    w.begin_array();
    w.begin_array();
    w.u64(1);
    w.i64(-2);
    w.end_array();
    w.begin_array();
    w.end_array();
    w.begin_object();
    w.end_object();
    w.null();
    w.bool(true);
    w.f64(1.5);
    w.f64(f64::NAN);
    w.end_array();
    w.key("k\"");
    w.raw("[\"C_DATA\",\"0x10\",\"int\",3]");
    w.end_object();
    assert_eq!(
        w.as_str(),
        "{\"s\":\"q\\\"b\\\\s/\\u0000\\n\\t\\r\\b\\f\\u001fé→😀\",\
         \"a\":[[1,-2],[],{},null,true,1.5,null],\
         \"k\\\"\":[\"C_DATA\",\"0x10\",\"int\",3]}"
    );
    // Reusable: clear keeps the buffer, resets the nesting state.
    w.clear();
    w.begin_array();
    w.string("x");
    w.end_array();
    assert_eq!(w.as_str(), "[\"x\"]");
}

#[test]
fn cell_ids_match_to_cell_id() {
    // toCellId: `${source}-${prefix}-${name}` with every run of
    // [^a-zA-Z0-9_-] replaced by one '-'.
    let mut s = String::new();
    write_cell_id(&mut s, Source::Stack, "fib(int)_0x1FFF000A90_1", "n");
    assert_eq!(s, "stack-fib-int-_0x1FFF000A90_1-n");
    s.clear();
    write_cell_id(&mut s, Source::Heap, "heap-v", "[1]");
    assert_eq!(s, "heap-heap-v--1-");
    s.clear();
    write_cell_id(&mut s, Source::Global, "globals", "x (static 0x4011A0)");
    assert_eq!(s, "global-globals-x-static-0x4011A0-");
}

#[test]
fn memory_json_has_the_normalize_memory_shape() {
    let mut a = CellArena::default();
    let globals = a.alloc(1);
    let id = a.str("global-globals-g");
    let name = a.str("g");
    let ty = a.intern("int");
    let dv = a.str("7");
    let c = a.cell_mut(globals.start);
    c.id = id;
    c.name = name;
    c.source = Source::Global;
    c.kind = Kind::Scalar;
    c.address = Some(Addr::Num(0x4011a0));
    c.ty = Some(ty);
    c.display_value = dv;
    c.raw = Raw::Int(7);
    let frame_cells = a.alloc(1);
    let pid = a.str("stack-main-p");
    let pname = a.str("p");
    let pdv = a.str("-> 0x4011A0");
    let gid = a.str("global-globals-g");
    let p = a.cell_mut(frame_cells.start);
    p.id = pid;
    p.name = pname;
    p.source = Source::Stack;
    p.kind = Kind::Reference;
    p.address = None;
    p.ty = None;
    p.display_value = pdv;
    p.raw = Raw::Null;
    p.target_address = Some(Addr::Num(0x4011a0));
    p.target_id = Some(gid);
    p.unresolved = Some(false);
    let fid = a.str("main_0x10_0");
    let fname = a.str("main");
    let heap = a.alloc(0);
    let m = VisualMemory {
        globals,
        frames: vec![VisualFrame {
            id: fid,
            name: fname,
            cells: frame_cells,
        }],
        heap,
        links: vec![Link {
            from_id: pid,
            from_name: pname,
            to_id: gid,
            target_address: Addr::Num(0x4011a0),
        }],
        cells: a,
        ..Default::default()
    };
    let mut w = JsonWriter::new();
    write_memory_json(&m, &mut w);
    assert_eq!(
        w.as_str(),
        "{\"globals\":[{\"id\":\"global-globals-g\",\"name\":\"g\",\"source\":\"global\",\
         \"kind\":\"scalar\",\"address\":\"0x4011A0\",\"type\":\"int\",\"displayValue\":\"7\",\
         \"rawValue\":7}],\
         \"frames\":[{\"id\":\"main_0x10_0\",\"name\":\"main\",\"cells\":[{\"id\":\"stack-main-p\",\
         \"name\":\"p\",\"source\":\"stack\",\"kind\":\"reference\",\"address\":null,\"type\":null,\
         \"displayValue\":\"-> 0x4011A0\",\"rawValue\":null,\"targetAddress\":\"0x4011A0\",\
         \"targetId\":\"global-globals-g\",\"unresolved\":false}]}],\
         \"heap\":[],\
         \"links\":[{\"fromId\":\"stack-main-p\",\"fromName\":\"p\",\"toId\":\"global-globals-g\",\
         \"targetAddress\":\"0x4011A0\"}]}"
    );
}

/// The word-at-a-time escape scan finds every escape at every offset,
/// next to ASCII, multi-byte characters and bytes near the thresholds.
#[test]
fn escapes_match_a_byte_by_byte_writer() {
    fn naive(s: &str) -> String {
        let mut o = String::from("\"");
        for c in s.chars() {
            match c {
                '"' => o.push_str("\\\""),
                '\\' => o.push_str("\\\\"),
                '\n' => o.push_str("\\n"),
                '\r' => o.push_str("\\r"),
                '\t' => o.push_str("\\t"),
                '\u{8}' => o.push_str("\\b"),
                '\u{c}' => o.push_str("\\f"),
                c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
                c => o.push(c),
            }
        }
        o.push('"');
        o
    }
    let pieces = [
        "a", "Z", " ", "!", "#", "[", "]", "\u{7f}", "é", "→", "\"", "\\", "\0", "\u{1f}", "\n",
    ];
    for len in 0..24 {
        for (k, special) in pieces.iter().enumerate() {
            for at in 0..=len {
                let mut s = String::new();
                for i in 0..len {
                    if i == at {
                        s.push_str(special);
                    }
                    s.push_str(pieces[(i + k) % 10]);
                }
                let mut w = JsonWriter::new();
                w.string(&s);
                assert_eq!(w.as_str(), naive(&s), "{s:?}");
            }
        }
    }
}
