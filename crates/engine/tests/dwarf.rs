//! DWARF model tests against real recordings in `tests/data` (see `regen.sh`).
//! The executables are GCC 13 arm64 PIEs; Valgrind maps them at 0x4000000.

use engine::dwarf::{eval_location, seed_segments, DwarfModel, FuncId, LocExpr, Op, Regs, Type};
use engine::{Access, MemoryView, Trace};
use flate2::read::GzDecoder;
use std::io::Read;
use std::path::PathBuf;
use tracelog::{Arch, LogWriter};

/// Valgrind 3.28's load address for a PIE main executable on arm64.
const VG_ARM64_PIE_BASE: u64 = 0x400_0000;

/// `tests/data/<file>.gz`, decompressed.
fn data(file: &str) -> Vec<u8> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(format!("{file}.gz"));
    let gz = std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    let mut out = Vec::new();
    GzDecoder::new(&gz[..])
        .read_to_end(&mut out)
        .unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    out
}

fn model(name: &str) -> DwarfModel {
    DwarfModel::load(&data(&format!("{name}.exe"))).unwrap()
}

fn func(m: &DwarfModel, name: &str) -> FuncId {
    (0..m.funcs().len() as u32)
        .map(FuncId)
        .find(|&f| m.name(m.func(f).name) == name)
        .unwrap_or_else(|| panic!("no function {name}"))
}

/// (name, offset, type name) of each field of `t`.
fn fields(m: &DwarfModel, t: engine::dwarf::TypeId) -> Vec<(String, u64, String)> {
    m.fields_of(t)
        .iter()
        .map(|f| {
            (
                m.name(f.name).to_string(),
                f.offset,
                m.type_name(f.ty).to_string(),
            )
        })
        .collect()
}

fn regs(t: &Trace, i: usize) -> Regs {
    let s = t.step(i);
    Regs {
        arch: t.arch(),
        pc: s.ip,
        sp: s.sp,
        fp: s.fp,
        cfa: None,
        saved: None,
    }
}

fn read_u64(mem: &MemoryView, addr: u64) -> (u64, Access) {
    let mut b = [0u8; 8];
    let a = mem.read(addr, &mut b);
    (u64::from_le_bytes(b), a)
}

fn read_i32(mem: &MemoryView, addr: u64) -> (i32, Access) {
    let mut b = [0u8; 4];
    let a = mem.read(addr, &mut b);
    (i32::from_le_bytes(b), a)
}

/// A recording's model rebased to its run, its seed image, and its log.
struct Run {
    m: DwarfModel,
    seed: engine::dwarf::SeedImage,
    log: Vec<u8>,
}

fn run(name: &str) -> Run {
    let exe = data(&format!("{name}.exe"));
    let log = data(&format!("{name}.tlog"));
    let mut m = DwarfModel::load(&exe).unwrap();
    let (header_base, ips): (u64, Vec<u64>) = {
        let t = Trace::index(&log).unwrap();
        (
            t.load_base(),
            (0..t.len().min(64)).map(|i| t.step(i).ip).collect(),
        )
    };
    // The recorder supplies the base; inference must agree with it.
    assert_eq!(header_base, VG_ARM64_PIE_BASE);
    let bias = m.resolve_load_bias(header_base, &ips).expect("load bias");
    m.set_load_bias(bias);
    let seed = seed_segments(&exe, bias).unwrap();
    Run { m, seed, log }
}

impl Run {
    fn trace(&self) -> Trace<'_> {
        Trace::index_with_seed(&self.log, &self.seed.segments()).unwrap()
    }
    /// Address of `var` in function `f` at step `i`.
    fn addr_of(&self, t: &Trace, i: usize, f: FuncId, var: &str) -> Option<u64> {
        let r = regs(t, i);
        let v = self
            .m
            .vars_in_scope(f, r.pc)
            .find(|v| self.m.name(v.name) == var)?;
        eval_location(&v.loc, &r, &self.m.func(f).frame_base, &t.seek(i))
    }
}

// ---- types ----

#[test]
fn struct_fields_and_offsets() {
    let m = model("dwarf_types");
    let p = m.find_type("Point").unwrap();
    match m.ty(p) {
        Type::Struct { size, is_union, .. } => {
            assert_eq!(*size, 16);
            assert!(!is_union);
        }
        t => panic!("Point is {t:?}"),
    }
    assert_eq!(m.type_name(p), "Point");
    let want = [("tag", 0, "char"), ("x", 4, "int"), ("y", 8, "double")];
    let got = fields(&m, p);
    assert_eq!(got.len(), want.len());
    for ((n, o, t), (wn, wo, wt)) in got.iter().zip(want) {
        assert_eq!((n.as_str(), *o, t.as_str()), (wn, wo, wt));
    }
    // A base class is a subobject field at its offset.
    let d = m.find_type("Derived").unwrap();
    let got = fields(&m, d);
    assert_eq!(got[0], ("<anon_field>".into(), 0, "Base".into()));
    assert_eq!(got[1], ("w".into(), 8, "double".into()));
    assert_eq!(got[2], ("n".into(), 16, "Num".into()));
}

#[test]
fn vector_has_base_subobject() {
    let m = model("dwarf_types");
    let v = m
        .find_type("std::vector<int, std::allocator<int> >")
        .unwrap();
    assert_eq!(m.type_name(v), "vector<int, std::allocator<int> >");
    assert!(matches!(m.ty(v), Type::Struct { size: 24, .. }));
    let base = m
        .fields_of(v)
        .iter()
        .find(|f| m.name(f.name) == "<anon_field>")
        .unwrap();
    assert_eq!(base.offset, 0);
    assert_eq!(
        m.type_name(base.ty),
        "_Vector_base<int, std::allocator<int> >"
    );
    // `_M_impl` inside the base, as the decoders will walk it.
    let imp = m
        .fields_of(base.ty)
        .iter()
        .find(|f| m.name(f.name) == "_M_impl")
        .unwrap();
    assert_eq!(m.type_name(imp.ty), "_Vector_impl");
}

#[test]
fn find_type_ignores_spaces() {
    let m = model("dwarf_types");
    let a = m
        .find_type("std::vector<int, std::allocator<int> >")
        .unwrap();
    assert_eq!(m.find_type("std::vector<int,std::allocator<int>>"), Some(a));
    assert_eq!(
        m.find_type(" std :: vector < int , std::allocator<int> > "),
        Some(a)
    );
    assert_eq!(m.find_type("vector<int, std::allocator<int> >"), Some(a));
    assert_eq!(m.find_type("no_such_type"), None);
}

#[test]
fn template_args_from_dwarf() {
    let m = model("dwarf_types");
    let v = m
        .find_type("std::vector<int, std::allocator<int> >")
        .unwrap();
    let names: Vec<&str> = m.template_args(v).iter().map(|&t| m.type_name(t)).collect();
    assert_eq!(names, ["int", "allocator<int>"]);
    assert!(m.template_args(m.find_type("Point").unwrap()).is_empty());
}

#[test]
fn union_members_at_zero() {
    let m = model("dwarf_types");
    let u = m.find_type("Num").unwrap();
    assert!(matches!(
        m.ty(u),
        Type::Struct {
            is_union: true,
            size: 4,
            ..
        }
    ));
    let got = fields(&m, u);
    let names: Vec<_> = got.iter().map(|f| (f.0.as_str(), f.1)).collect();
    assert_eq!(names, [("i", 0), ("f", 0), ("c", 0)]);
    let c = m.fields_of(u)[2].ty;
    match m.ty(c) {
        Type::Array { dims, .. } => assert_eq!(dims.as_slice(), &[4]),
        t => panic!("c is {t:?}"),
    }
}

#[test]
fn string_keeps_sso_union() {
    let m = model("dwarf_types");
    let s = m.find_type("std::string").unwrap();
    assert!(matches!(m.ty(s), Type::Typedef { .. }));
    let s = m.strip_typedefs(s);
    assert_eq!(
        m.type_name(s),
        "basic_string<char, std::char_traits<char>, std::allocator<char> >"
    );
    let anon = m
        .fields_of(s)
        .iter()
        .find(|f| m.type_name(f.ty) == "<anonymous>")
        .expect("anonymous SSO union");
    assert_eq!(m.name(anon.name), "<anon_field>");
    assert!(matches!(m.ty(anon.ty), Type::Struct { is_union: true, .. }));
    let buf: Vec<_> = fields(&m, anon.ty).into_iter().map(|f| f.0).collect();
    assert!(buf.contains(&"_M_local_buf".to_string()), "{buf:?}");
}

#[test]
fn pointer_and_qualifier_names() {
    let m = model("loops_returns");
    let int = m.find_type("int").unwrap();
    assert!(matches!(m.ty(int), Type::Base { size: 4, .. }));
    let m = model("ptr_literals");
    let f = func(&m, "main");
    let lo = m.func(f).lo;
    let s = m
        .vars_in_scope(f, lo)
        .find(|v| m.name(v.name) == "s")
        .unwrap();
    // The old pipeline labels every pointer C_DATA "pointer".
    assert_eq!(m.type_name(s.ty), "pointer");
    match m.ty(s.ty) {
        Type::Pointer { target, size: 8 } => {
            assert!(matches!(m.ty(*target), Type::Qual { .. }));
            assert_eq!(m.type_name(*target), "char");
        }
        t => panic!("s is {t:?}"),
    }
}

// ---- scopes ----

#[test]
fn params_flagged() {
    let m = model("loops_returns");
    let sq = func(&m, "sq");
    let lo = m.func(sq).lo;
    let vars: Vec<_> = m.vars_in_scope(sq, lo).collect();
    assert_eq!(vars.len(), 1);
    assert_eq!(m.name(vars[0].name), "x");
    assert!(vars[0].is_param && !vars[0].is_static);
    assert_eq!(m.type_name(vars[0].ty), "int");
    let main = func(&m, "main");
    for v in m.vars_in_scope(main, m.func(main).lo) {
        assert!(!v.is_param, "{}", m.name(v.name));
    }
    assert_eq!(m.function_at(lo), Some(sq));
    assert_eq!(m.function_at(m.func(main).hi - 4), Some(main));
    assert_eq!(m.function_at(m.func(main).hi), None);
}

#[test]
fn lexical_block_vars_only_in_their_range() {
    let m = model("loops_returns");
    let main = func(&m, "main");
    let (lo, hi) = (m.func(main).lo, m.func(main).hi);
    let has_i = |pc| m.vars_in_scope(main, pc).any(|v| m.name(v.name) == "i");
    let inside = (lo..hi).step_by(4).filter(|&pc| has_i(pc)).count();
    assert!(inside > 0 && inside < ((hi - lo) / 4) as usize, "{inside}");
    assert!(!has_i(lo));
    // Function-level vars are visible throughout.
    assert!((lo..hi)
        .step_by(4)
        .all(|pc| m.vars_in_scope(main, pc).any(|v| m.name(v.name) == "s")));
}

#[test]
fn static_local_flagged() {
    let m = model("statics_globals");
    let tick = func(&m, "tick");
    let calls = m
        .vars_in_scope(tick, m.func(tick).lo)
        .find(|v| m.name(v.name) == "calls")
        .unwrap();
    assert!(calls.is_static && !calls.is_param);
    assert!(matches!(&calls.loc, LocExpr::Ops(ops) if matches!(ops[..], [Op::Addr(_)])));
    let main = func(&m, "main");
    let label = m
        .vars_in_scope(main, m.func(main).lo)
        .find(|v| m.name(v.name) == "label")
        .unwrap();
    assert!(label.is_static);
    let globals: Vec<&str> = m.globals().iter().map(|g| m.name(g.name)).collect();
    assert!(
        globals.contains(&"counter") && globals.contains(&"ratio"),
        "{globals:?}"
    );
    assert!(
        !globals.contains(&"calls") && !globals.contains(&"label"),
        "{globals:?}"
    );
}

// ---- load bias, seeds and locations ----

#[test]
fn pie_load_bias_from_first_steps() {
    let m = model("loops_returns");
    assert!(m.is_pie());
    let log = data("loops_returns.tlog");
    let t = Trace::index(&log).unwrap();
    assert_eq!(t.arch(), Arch::Arm64);
    let ips: Vec<u64> = (0..t.len()).map(|i| t.step(i).ip).collect();
    assert_eq!(m.infer_load_bias(&ips), Some(VG_ARM64_PIE_BASE));
    // Not only from a function entry: starting mid-function works too.
    assert_eq!(m.infer_load_bias(&ips[1..]), Some(VG_ARM64_PIE_BASE));
    // The header's base wins; a missing (0) base falls back to inference.
    assert_eq!(t.load_base(), VG_ARM64_PIE_BASE);
    assert_eq!(
        m.resolve_load_bias(t.load_base(), &[]),
        Some(VG_ARM64_PIE_BASE)
    );
    assert_eq!(m.resolve_load_bias(0, &ips), Some(VG_ARM64_PIE_BASE));
    // Any page-aligned base (amd64 Valgrind uses 0x108000).
    let moved: Vec<u64> = ips
        .iter()
        .map(|ip| ip - VG_ARM64_PIE_BASE + 0x10_8000)
        .collect();
    assert_eq!(m.infer_load_bias(&moved), Some(0x10_8000));
    assert_eq!(m.infer_load_bias(&[]), None);
}

#[test]
fn rebase_moves_functions_to_runtime_addresses() {
    let r = run("loops_returns");
    assert_eq!(r.m.load_bias(), VG_ARM64_PIE_BASE);
    let t = r.trace();
    let main = func(&r.m, "main");
    assert_eq!(r.m.function_at(t.step(0).ip), Some(main));
    assert_eq!(r.m.func(main).lo, t.step(0).ip);
    // Setting the bias is absolute, not cumulative.
    let mut m = model("loops_returns");
    m.set_load_bias(0x1000);
    m.set_load_bias(VG_ARM64_PIE_BASE);
    assert_eq!(m.function_at(t.step(0).ip), Some(func(&m, "main")));
}

#[test]
fn param_value_from_memory() {
    let r = run("loops_returns");
    let t = r.trace();
    let sq = func(&r.m, "sq");
    // x's value at the last step of each call to sq.
    let mut got = Vec::new();
    for i in 0..t.len() {
        let in_sq = r.m.function_at(t.step(i).ip) == Some(sq);
        let next_in_sq = i + 1 < t.len() && r.m.function_at(t.step(i + 1).ip) == Some(sq);
        if in_sq && !next_in_sq {
            let a = r.addr_of(&t, i, sq, "x").unwrap();
            got.push(read_i32(&t.seek(i), a).0);
        }
    }
    assert_eq!(got, [0, 1, 2]);
}

#[test]
fn static_local_and_global_values() {
    let r = run("statics_globals");
    let t = r.trace();
    let end = t.len() - 1;
    let mem = t.seek(end);
    let tick = func(&r.m, "tick");
    let calls =
        r.m.vars_in_scope(tick, r.m.func(tick).lo)
            .find(|v| r.m.name(v.name) == "calls")
            .unwrap();
    let a = eval_location(&calls.loc, &regs(&t, end), &LocExpr::None, &mem).unwrap();
    assert_eq!(read_i32(&mem, a), (3, Access::Ok));
    let counter =
        r.m.globals()
            .iter()
            .find(|g| r.m.name(g.name) == "counter")
            .unwrap();
    let a = eval_location(&counter.loc, &regs(&t, end), &LocExpr::None, &mem).unwrap();
    assert_eq!(read_i32(&mem, a), (6, Access::Ok));
    let ratio =
        r.m.globals()
            .iter()
            .find(|g| r.m.name(g.name) == "ratio")
            .unwrap();
    let a = eval_location(&ratio.loc, &regs(&t, end), &LocExpr::None, &mem).unwrap();
    assert_eq!(f64::from_bits(read_u64(&mem, a).0), 0.5);
}

/// A log with no steps: `seek(0)` is the seed image alone.
fn seed_only_log() -> Vec<u8> {
    LogWriter::new(Vec::new(), Arch::Arm64, 0, "./usercode.exe")
        .unwrap()
        .into_inner()
}

#[test]
fn seeds_relocate_pointers_into_rodata() {
    let r = run("statics_globals");
    let log = seed_only_log();
    let t = Trace::index_with_seed(&log, &r.seed.segments()).unwrap();
    let mem = t.seek(0);
    let main = func(&r.m, "main");
    let label =
        r.m.vars_in_scope(main, r.m.func(main).lo)
            .find(|v| r.m.name(v.name) == "label")
            .unwrap();
    let rg = Regs {
        arch: Arch::Arm64,
        pc: 0,
        sp: 0,
        fp: 0,
        cfa: None,
        saved: None,
    };
    let slot = eval_location(&label.loc, &rg, &LocExpr::None, &mem).unwrap();
    let (p, a) = read_u64(&mem, slot);
    assert_eq!(a, Access::Ok);
    // R_AARCH64_RELATIVE applied: the pointer is a runtime address.
    let mut s = [0u8; 3];
    assert_eq!(mem.read(p, &mut s), Access::Ok, "label = {p:#x}");
    assert_eq!(&s, b"go\0");
    // .bss is seeded as defined zeros.
    let tick = func(&r.m, "tick");
    let calls =
        r.m.vars_in_scope(tick, r.m.func(tick).lo)
            .find(|v| r.m.name(v.name) == "calls")
            .unwrap();
    let a = eval_location(&calls.loc, &rg, &LocExpr::None, &mem).unwrap();
    assert_eq!(read_i32(&mem, a), (0, Access::Ok));
}

#[test]
fn string_literal_readable_only_with_seeds() {
    let r = run("ptr_literals");
    let t = r.trace();
    let end = t.len() - 1;
    let main = func(&r.m, "main");
    let slot = r.addr_of(&t, end, main, "s").unwrap();
    let mem = t.seek(end);
    let (p, a) = read_u64(&mem, slot);
    assert_eq!(a, Access::Ok);
    let mut s = [0u8; 6];
    assert_eq!(mem.read(p, &mut s), Access::Ok);
    assert_eq!(&s, b"hello\0");
    let bare = Trace::index(&r.log).unwrap();
    assert_eq!(bare.seek(end).read(p, &mut s), Access::Unmapped);
}

#[test]
fn by_value_class_param_follows_hidden_reference() {
    let r = run("dwarf_types");
    let total = func(&r.m, "total");
    let v =
        r.m.vars_in_scope(total, r.m.func(total).lo)
            .find(|v| r.m.name(v.name) == "v")
            .unwrap();
    assert!(v.is_param);
    assert!(matches!(&v.loc, LocExpr::Ops(ops) if matches!(ops[..], [Op::Fbreg(_), Op::Deref])));
    let t = r.trace();
    let last = (0..t.len())
        .rev()
        .find(|&i| r.m.function_at(t.step(i).ip) == Some(total))
        .unwrap();
    let a = r.addr_of(&t, last, total, "v").unwrap();
    let mem = t.seek(last);
    let (start, _) = read_u64(&mem, a);
    let (finish, _) = read_u64(&mem, a + 8);
    assert_eq!(finish - start, 12);
    let vals: Vec<i32> = (0..3).map(|k| read_i32(&mem, start + 4 * k).0).collect();
    assert_eq!(vals, [1, 2, 3]);
}

#[test]
fn heap_pointers_resolve_from_stack_slots() {
    let r = run("heap_interior");
    let t = r.trace();
    let main = func(&r.m, "main");
    let end = (0..t.len())
        .rev()
        .find(|&i| r.m.function_at(t.step(i).ip) == Some(main))
        .unwrap();
    let mem = t.seek(end);
    let ptr = |n: &str| read_u64(&mem, r.addr_of(&t, end, main, n).unwrap()).0;
    let (a, mid, end_p) = (ptr("a"), ptr("mid"), ptr("end"));
    assert_eq!((mid - a, end_p - a), (12, 24));
    // `a` is the base of the (now freed) new[] block.
    let block = mem.allocation_at(a).expect("block");
    assert_eq!((block.base, block.size, block.live), (a, 24, false));
}

#[test]
fn ambiguous_load_bias_is_refused() {
    // dwarf_types' .text is denser than a page, so from a mid-function ip a
    // one-page shift explains the ips as well as the real bias.
    let m = model("dwarf_types");
    let log = data("dwarf_types.tlog");
    let t = Trace::index(&log).unwrap();
    let ips: Vec<u64> = (0..t.len().min(64)).map(|i| t.step(i).ip).collect();
    assert_eq!(m.infer_load_bias(&ips[1..]), None);
    // The header's base settles it.
    assert_eq!(
        m.resolve_load_bias(t.load_base(), &ips[1..]),
        Some(VG_ARM64_PIE_BASE)
    );
}

#[test]
fn block_scope_static_without_range_stays_visible() {
    let m = model("dwarf_types");
    let main = func(&m, "main");
    let f = m.func(main);
    // `{ static int seen = 4; }` has no code, so GCC gives its lexical block
    // no address range; the static belongs to the enclosing scope.
    let seen = m
        .vars_in_scope(main, f.lo)
        .find(|v| m.name(v.name) == "seen")
        .expect("block-scope static `seen` in main's scope");
    assert!(seen.is_static && !seen.is_param);
}

#[test]
fn seeds_skip_loader_metadata() {
    let exe = data("statics_globals.exe");
    let seed = seed_segments(&exe, VG_ARM64_PIE_BASE).unwrap();
    let log = seed_only_log();
    let t = Trace::index_with_seed(&log, &seed.segments()).unwrap();
    let mem = t.seek(0);
    // The ELF header / .dynsym / .rela.dyn / .eh_frame live in the first
    // page and are not seeded; the program's data is.
    let mut b = [0u8; 4];
    assert_eq!(mem.read(VG_ARM64_PIE_BASE, &mut b), Access::Unmapped);
    let obj = object_sections(&exe);
    for (name, addr) in obj {
        let want = [
            ".rodata",
            ".data",
            ".bss",
            ".got",
            ".init_array",
            ".fini_array",
        ]
        .iter()
        .any(|p| name.starts_with(p));
        let got = mem.read(VG_ARM64_PIE_BASE + addr, &mut b[..1]) != Access::Unmapped;
        assert_eq!(got, want, "{name} at {addr:#x}");
    }
}

/// (name, address) of every allocated, non-executable ELF64 section.
fn object_sections(elf: &[u8]) -> Vec<(String, u64)> {
    let u16_at = |o: usize| u16::from_le_bytes(elf[o..o + 2].try_into().unwrap()) as usize;
    let u32_at = |o: usize| u32::from_le_bytes(elf[o..o + 4].try_into().unwrap());
    let u64_at = |o: usize| u64::from_le_bytes(elf[o..o + 8].try_into().unwrap());
    let (shoff, shentsize, shnum, shstrndx) = (
        u64_at(0x28) as usize,
        u16_at(0x3a),
        u16_at(0x3c),
        u16_at(0x3e),
    );
    let sh = |i: usize| shoff + i * shentsize;
    let strtab = u64_at(sh(shstrndx) + 0x18) as usize;
    (0..shnum)
        .filter_map(|i| {
            let h = sh(i);
            let flags = u64_at(h + 8);
            let (addr, size) = (u64_at(h + 0x10), u64_at(h + 0x20));
            // SHF_ALLOC set, SHF_EXECINSTR and SHF_TLS clear, non-empty.
            if flags & 2 == 0 || flags & 0x404 != 0 || size == 0 {
                return None;
            }
            let n = strtab + u32_at(h) as usize;
            let end = n + elf[n..].iter().position(|&c| c == 0).unwrap();
            Some((String::from_utf8_lossy(&elf[n..end]).into_owned(), addr))
        })
        .collect()
}
