//! Base and enum values: the old printer's `Te_TyBase` / `Te_TyEnum`
//! output, then `decodeMemoryValue`'s `C_DATA` scalar branch.
//!
//! - signed: 1 byte as a one-character JSON string (`"\\0"` for NUL), 2/4/8
//!   bytes as `%d`/`%ld`; unsigned (also `bool`, `char` on arm64,
//!   `char16_t`/`char32_t`): `%u`/`%lu`; floats as `%f` (six decimals),
//!   which JSON then reads back as a number; enums as `%d` of the four bytes
//!   at the address (`%ld` for eight-byte enums), named `anonymous enum`
//!   when unnamed.
//! - a variable of type `void` (or a heap byte behind a `void*`) is one
//!   unsigned byte named `void byte`.
//! - the display: `true`/`false` for a `bool` 0/1, a quoted glyph or escape
//!   for a plain `char` code (`'x'`, `'\0'`), JavaScript's `String(n)` for a
//!   number (so integers beyond 2^53 round as they do in the browser), the
//!   string itself otherwise.
//!
//! The `type` shown is the outermost typedef's name, else the type's own.

use super::{push_addr, push_js_number, push_json_str, DecodeCx, Decoder, Defined, Registry};
use crate::dwarf::{DwarfModel, Type, TypeId};
use crate::model::{Addr, Kind, Raw, Str};

pub struct ScalarDecoder;

const DW_ATE_FLOAT: u8 = 0x04;
const DW_ATE_SIGNED: u8 = 0x05;
const DW_ATE_SIGNED_CHAR: u8 = 0x06;
/// Our own: `char` where it is signed, as on amd64. It is a letter, or a
/// number, as the unsigned `char` of arm64 is; only `signed char` is not.
const PLAIN_CHAR: u8 = 0xff;

/// `enc` of the base type `core`, telling `char` from `signed char`.
fn encoding(m: &DwarfModel, core: TypeId, enc: u8) -> u8 {
    match enc {
        DW_ATE_SIGNED_CHAR if m.type_name(core) == "char" => PLAIN_CHAR,
        _ => enc,
    }
}

/// A decoded leaf value.
#[derive(Debug, Clone, Copy)]
enum Val {
    Int(i64),
    UInt(u64),
    Float(f64),
    /// A float the printer could not print (`******` became `null`).
    Null,
    /// A signed one-byte value, printed as a JSON string.
    Char(u8),
}

impl Decoder for ScalarDecoder {
    fn matches(&self, m: &DwarfModel, ty: TypeId) -> bool {
        matches!(
            m.ty(m.strip_typedefs(ty)),
            Type::Base { .. } | Type::Enum { .. } | Type::Void
        )
    }

    fn plain(&self, _: &Registry, _: &DwarfModel, _: TypeId) -> bool {
        true
    }

    fn decode(&self, cx: &mut DecodeCx, at: u32, addr: u64, ty: TypeId, name: &str) {
        let l = Leaf::of(cx.model, ty);
        cx.begin(at, name);
        let (ty_s, ty_q) = cx.type_strs(ty, l.shown);
        {
            let c = cx.arena.cell_mut(at);
            c.kind = Kind::Scalar;
            c.address = Some(Addr::Num(addr));
            c.ty = Some(ty_s);
        }
        l.value(cx, at, addr, ty_q);
    }
}

/// A number whose shown text is a function of its own bytes alone, so that
/// a cell can follow its memory without the step being decoded again (see
/// [`crate::reads`]). Characters are not: their arrays show them as text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Number {
    pub size: u8,
    enc: u8,
    bool_: bool,
}

impl Number {
    /// Shows the value now in `mem` at `addr` in cell `at`. The raw value is
    /// dropped.
    pub fn show(
        self,
        mem: &crate::memory::MemoryView,
        a: &mut crate::model::CellArena,
        at: u32,
        addr: u64,
    ) {
        let mut buf = [0u8; 16];
        let m = a.mark();
        match Defined::from(mem.read(addr, &mut buf[..self.size as usize])) {
            Defined::NoAccess => a.push("<UNALLOCATED>"),
            Defined::Uninit => a.push("<UNINITIALIZED>"),
            Defined::Value => {
                let val = leaf(&buf, self.size.into(), self.enc);
                push_shown(a.text_mut(), if self.bool_ { "bool" } else { "" }, val);
            }
        }
        let text = a.since(m);
        let c = a.cell_mut(at);
        c.display_value = text;
        c.raw = Raw::Null;
    }
}

/// What a scalar's type decides about its value, once per type.
#[derive(Clone, Copy)]
struct Leaf<'m> {
    shown: &'m str,
    size: u64,
    enc: u8,
    is_enum: bool,
    signed: bool,
}

impl<'m> Leaf<'m> {
    fn of(m: &'m DwarfModel, ty: TypeId) -> Leaf<'m> {
        let core = m.strip_typedefs(ty);
        let mut shown = m.type_name(ty);
        let (size, enc, is_enum) = match m.ty(core) {
            Type::Base { size, enc, .. } => (*size, encoding(m, core, *enc), false),
            Type::Enum { size, .. } => {
                if shown == "<anonymous>" {
                    shown = "anonymous enum";
                }
                (*size, 0, true)
            }
            // Te_TyVoid masquerades as a one-byte unsigned "void byte".
            _ => {
                shown = "void byte";
                (1, 0, false)
            }
        };
        Leaf {
            shown,
            size,
            enc,
            is_enum,
            signed: is_enum && is_signed(m, core),
        }
    }

    /// The value part of cell `at` (begun, with kind, address and type).
    fn value(self, cx: &mut DecodeCx, at: u32, addr: u64, ty_q: Str) {
        let Leaf {
            shown,
            size,
            enc,
            is_enum,
            signed,
        } = self;
        let mut buf = [0u8; 16];
        let n = (size as usize).min(16);
        if cx.mem.log.is_some() && !is_enum && (shown == "bool" || size > 1) && shown != "char" {
            cx.mem.note(|l| {
                l.number(
                    addr,
                    Number {
                        size: n as u8,
                        enc,
                        bool_: shown == "bool",
                    },
                )
            });
        }
        let val = match cx.check(addr, &mut buf[..n]) {
            Defined::NoAccess => return text_value(cx, at, addr, ty_q, "<UNALLOCATED>"),
            Defined::Uninit => return text_value(cx, at, addr, ty_q, "<UNINITIALIZED>"),
            Defined::Value => {
                if is_enum {
                    let unused = 64 - 8 * size.clamp(1, 8) as u32;
                    let raw = u64::from_le_bytes(buf[..8].try_into().unwrap()) << unused;
                    if signed {
                        Val::Int((raw as i64) >> unused)
                    } else {
                        Val::UInt(raw >> unused)
                    }
                } else {
                    leaf(&buf, size, enc)
                }
            }
        };
        finish(cx, at, addr, shown, ty_q, val);
    }
}

/// [`ScalarDecoder`] over the `n` elements of a heap block at `base`
/// (stride `es`) into the cells from `first`, as `[i]` with their ids left
/// for `pointer::fill_heap_ids` (see `pointer::decode_block`): the type's
/// decision and strings are taken once for the run.
pub(crate) fn decode_heap_run(
    cx: &mut DecodeCx,
    first: u32,
    base: u64,
    es: u64,
    n: u64,
    ty: TypeId,
) {
    let l = Leaf::of(cx.model, ty);
    let (ty_s, ty_q) = cx.type_strs(ty, l.shown);
    let source = cx.source;
    let type_id = cx.model.strip_typedefs(ty).0;
    for i in 0..n {
        let at = first + i as u32;
        let addr = base + i * es;
        let name = cx.index_str(i);
        *cx.arena.cell_mut(at) = crate::model::Cell {
            name,
            source,
            type_id,
            kind: Kind::Scalar,
            address: Some(Addr::Num(addr)),
            ty: Some(ty_s),
            ..crate::model::Cell::default()
        };
        l.value(cx, at, addr, ty_q);
    }
}

fn leaf(b: &[u8; 16], size: u64, enc: u8) -> Val {
    let u = |n: usize| -> u64 {
        let mut w = [0u8; 8];
        w[..n].copy_from_slice(&b[..n]);
        u64::from_le_bytes(w)
    };
    match enc {
        DW_ATE_FLOAT => match size {
            4 => Val::Float(f32::from_le_bytes(b[..4].try_into().unwrap()) as f64),
            8 => Val::Float(f64::from_le_bytes(b[..8].try_into().unwrap())),
            _ => Val::Null,
        },
        DW_ATE_SIGNED | DW_ATE_SIGNED_CHAR => match size {
            1 => Val::Char(b[0]),
            2 => Val::Int(u(2) as u16 as i16 as i64),
            4 => Val::Int(u(4) as u32 as i32 as i64),
            _ => Val::Int(u(8) as i64),
        },
        PLAIN_CHAR => Val::Int(i64::from(b[0] as i8)),
        // unsigned, unsigned char, boolean, UTF, and the "void byte"
        _ => match size {
            1 | 2 | 4 => Val::UInt(u(size as usize)),
            _ => Val::UInt(u(8)),
        },
    }
}

/// `printf("%f")` read back by `JSON.parse`; `None` for the non-finite
/// values the printer wrote as `******` (`null`).
fn printf_f(v: f64) -> Option<f64> {
    use std::fmt::Write as _;
    if !v.is_finite() {
        return None;
    }
    // Small magnitudes fit a stack buffer; `%f` of a huge value has up to
    // 309 integer digits, which rounding at six decimals cannot change.
    if v.abs() >= 1e15 {
        return Some(v);
    }
    let mut s = super::StackBuf::<48>::new();
    let _ = write!(s, "{v:.6}");
    s.as_str().parse().ok()
}

/// A `<UNALLOCATED>` / `<UNINITIALIZED>` scalar.
pub(crate) fn text_value(cx: &mut DecodeCx, at: u32, addr: u64, ty_q: Str, text: &str) {
    let dv = cx.arena.intern(text);
    let m = cx.arena.mark();
    {
        let t = cx.arena.text_mut();
        t.push_str("[\"C_DATA\",\"");
        push_addr(t, addr);
        t.push_str("\",");
    }
    cx.arena.push_copy(ty_q);
    {
        let t = cx.arena.text_mut();
        t.push(',');
        push_json_str(t, text);
        t.push(']');
    }
    let raw = cx.arena.since(m);
    let c = cx.arena.cell_mut(at);
    c.kind = Kind::Scalar;
    c.display_value = dv;
    c.raw = Raw::Json(raw);
}

fn finish(cx: &mut DecodeCx, at: u32, addr: u64, ty: &str, ty_q: Str, val: Val) {
    // rawValue
    let m = cx.arena.mark();
    {
        let t = cx.arena.text_mut();
        t.push_str("[\"C_DATA\",\"");
        push_addr(t, addr);
        t.push_str("\",");
    }
    cx.arena.push_copy(ty_q);
    cx.arena.push(",");
    let v0 = cx.arena.mark();
    push_val(cx.arena.text_mut(), val);
    let v1 = cx.arena.mark();
    cx.arena.push("]");
    let raw = cx.arena.since(m);
    // An integer shows as JSON wrote it: share the text.
    let plain = matches!(val, Val::Int(_) | Val::UInt(_));
    if plain && ty != "bool" && ty != "char" {
        let dv = cx.arena.span(v0, v1);
        let c = cx.arena.cell_mut(at);
        c.kind = Kind::Scalar;
        c.display_value = dv;
        c.raw = Raw::Json(raw);
        return;
    }
    // displayValue (`formatScalar`)
    let m = cx.arena.mark();
    push_shown(cx.arena.text_mut(), ty, val);
    let dv = cx.arena.since(m);
    let c = cx.arena.cell_mut(at);
    c.kind = Kind::Scalar;
    c.display_value = dv;
    c.raw = Raw::Json(raw);
}

/// `formatScalar`: `val` of the type shown as `ty`, as a cell shows it.
fn push_shown(t: &mut String, ty: &str, val: Val) {
    match val {
        Val::Null => t.push_str("null"),
        Val::Char(b) => t.push_str(char_string(b).as_str()),
        Val::Float(f) => match printf_f(f) {
            Some(f) => push_js_number(t, f),
            None => t.push_str("null"),
        },
        Val::Int(_) | Val::UInt(_) => {
            let n = match val {
                Val::Int(i) => i as f64,
                Val::UInt(u) => u as f64,
                _ => 0.0,
            };
            if ty == "bool" && (n == 0.0 || n == 1.0) {
                t.push_str(if n == 1.0 { "true" } else { "false" });
            } else if ty == "char" {
                push_char(t, n);
            } else {
                push_int(t, val);
            }
        }
    }
}

/// The JSON the printer wrote for `val`, as `JSON.stringify` re-emits it.
fn push_val(t: &mut String, val: Val) {
    match val {
        Val::Null => t.push_str("null"),
        Val::Char(b) => push_json_str(t, char_string(b).as_str()),
        Val::Float(f) => match printf_f(f) {
            Some(f) => push_js_number(t, f),
            None => t.push_str("null"),
        },
        Val::Int(i) => super::push_i64(t, i),
        Val::UInt(u) => super::push_u64(t, u),
    }
}

fn push_int(t: &mut String, val: Val) {
    match val {
        Val::Int(i) => super::push_i64(t, i),
        Val::UInt(u) => super::push_u64(t, u),
        _ => {}
    }
}

/// Whether the values of an enum or an integer type can be negative.
fn is_signed(m: &DwarfModel, ty: TypeId) -> bool {
    match m.ty(m.strip_typedefs(ty)) {
        Type::Base { enc, .. } => matches!(*enc, DW_ATE_SIGNED | DW_ATE_SIGNED_CHAR),
        Type::Enum { under, .. } if *under != ty => is_signed(m, *under),
        _ => true,
    }
}

/// A bit field: `n` bits from bit `from` of the byte at `addr`.
pub(super) fn decode_bits(
    cx: &mut DecodeCx,
    at: u32,
    addr: u64,
    ty: TypeId,
    name: &str,
    (from, n): (u8, u8),
) {
    let l = Leaf::of(cx.model, ty);
    cx.begin(at, name);
    let (ty_s, ty_q) = cx.type_strs(ty, l.shown);
    {
        let c = cx.arena.cell_mut(at);
        c.kind = Kind::Scalar;
        c.address = Some(Addr::Num(addr));
        c.ty = Some(ty_s);
    }
    let mut buf = [0u8; 16];
    let bytes = (from as usize + n as usize).div_ceil(8);
    match cx.check(addr, &mut buf[..bytes]) {
        Defined::NoAccess => text_value(cx, at, addr, ty_q, "<UNALLOCATED>"),
        Defined::Uninit => text_value(cx, at, addr, ty_q, "<UNINITIALIZED>"),
        Defined::Value => {
            let unused = 64 - n as u32;
            let raw = ((u128::from_le_bytes(buf) >> from) as u64) << unused;
            let val = if is_signed(cx.model, ty) {
                Val::Int((raw as i64) >> unused)
            } else {
                Val::UInt(raw >> unused)
            };
            finish(cx, at, addr, l.shown, ty_q, val);
        }
    }
}

/// The printer's one-character string for a signed byte: `\0` for NUL.
struct CharStr([u8; 4], usize);

impl CharStr {
    fn as_str(&self) -> &str {
        std::str::from_utf8(&self.0[..self.1]).unwrap_or("\u{fffd}")
    }
}

fn char_string(b: u8) -> CharStr {
    if b == 0 {
        return CharStr([b'\\', b'0', 0, 0], 2);
    }
    let c = if b < 0x80 { b as char } else { '\u{fffd}' };
    let mut buf = [0u8; 4];
    let n = c.encode_utf8(&mut buf).len();
    CharStr(buf, n)
}

/// `formatChar`: escapes for 0, 9, 10, 13; printable ASCII quoted; the
/// number otherwise.
fn push_char(t: &mut String, code: f64) {
    let esc = match code as i64 {
        0 => Some("\\0"),
        9 => Some("\\t"),
        10 => Some("\\n"),
        13 => Some("\\r"),
        _ => None,
    };
    if let Some(e) = esc {
        t.push('\'');
        t.push_str(e);
        t.push('\'');
    } else if (32.0..=126.0).contains(&code) {
        t.push('\'');
        t.push(code as u8 as char);
        t.push('\'');
    } else {
        push_js_number(t, code);
    }
}

/// A number, letter or enum in memory, as a cell shows it; `None` when it is
/// not set, or `ty` is something else.
pub(crate) fn scalar_text(
    m: &DwarfModel,
    mem: &crate::memory::MemoryView,
    ty: TypeId,
    addr: u64,
) -> Option<String> {
    let core = m.strip_typedefs(ty);
    let (size, enc) = match m.ty(core) {
        Type::Base { size, enc, .. } if (1..=8).contains(size) => (*size, encoding(m, core, *enc)),
        Type::Enum { size, .. } if (1..=8).contains(size) => (*size, 0),
        _ => return None,
    };
    let mut b = [0; 16];
    if mem.read(addr, &mut b[..size as usize]) != crate::memory::Access::Ok {
        return None;
    }
    if enc == 0 {
        return returned_value(m, ty, u64::from_le_bytes(b[..8].try_into().unwrap()));
    }
    let name = m.type_name(core);
    let mut out = String::new();
    match leaf(&b, size, enc) {
        Val::Char(c) => out = i64::from(c as i8).to_string(),
        val => push_shown(&mut out, name, val),
    }
    Some(out)
}

/// What a function returning `ty` gave back, from the return register;
/// `None` when that register does not hold it (a floating-point number, or
/// an integer it is too narrow for).
pub(crate) fn returned_value(m: &DwarfModel, ty: TypeId, reg: u64) -> Option<String> {
    const DW_ATE_BOOLEAN: u8 = 0x02;
    const DW_ATE_UNSIGNED: u8 = 0x07;
    const DW_ATE_UNSIGNED_CHAR: u8 = 0x08;
    const DW_ATE_UTF: u8 = 0x10;
    let core = m.strip_typedefs(ty);
    // What the caller finds above a narrow value is not part of it.
    let unused = |size: u64| 64 - 8 * size as u32;
    let signed = |size: u64| ((reg << unused(size)) as i64) >> unused(size);
    let unsigned = |size: u64| (reg << unused(size)) >> unused(size);
    match m.ty(core) {
        Type::Base { size, enc, .. } if (1..=8).contains(size) => match *enc {
            DW_ATE_BOOLEAN => match unsigned(*size) {
                0 => Some("false".into()),
                1 => Some("true".into()),
                _ => None,
            },
            DW_ATE_SIGNED_CHAR | DW_ATE_UNSIGNED_CHAR if m.type_name(core) == "char" => {
                let mut out = String::new();
                let code = match *enc {
                    DW_ATE_SIGNED_CHAR => signed(1) as f64,
                    _ => unsigned(1) as f64,
                };
                push_char(&mut out, code);
                Some(out)
            }
            DW_ATE_SIGNED | DW_ATE_SIGNED_CHAR => Some(signed(*size).to_string()),
            DW_ATE_UNSIGNED | DW_ATE_UNSIGNED_CHAR | DW_ATE_UTF => {
                Some(unsigned(*size).to_string())
            }
            _ => None,
        },
        Type::Enum { size, .. } if (1..=8).contains(size) => Some(if is_signed(m, core) {
            signed(*size).to_string()
        } else {
            unsigned(*size).to_string()
        }),
        Type::Pointer { size: 8, .. } | Type::Reference { .. } => Some(match reg {
            0 => "null".into(),
            at => format!("0x{at:x}"),
        }),
        Type::Struct { .. } => Some("{…}".into()),
        _ => None,
    }
}

/// The `__return__` local `attach_return_values` adds to a returning frame:
/// `["C_DATA", "<register>", "int", value]`, marked internal.
pub fn return_cell(cx: &mut DecodeCx, at: u32, v: i32) {
    cx.begin(at, "__return__");
    let reg = cx.arena.intern("<register>");
    let ty = cx.arena.intern("int");
    let m = cx.arena.mark();
    cx.arena
        .push_fmt(format_args!("[\"C_DATA\",\"<register>\",\"int\",{v}]"));
    let raw = cx.arena.since(m);
    let dv = cx.arena.fmt(format_args!("{v}"));
    let c = cx.arena.cell_mut(at);
    c.kind = Kind::Scalar;
    c.address = Some(Addr::Text(reg));
    c.ty = Some(ty);
    c.display_value = dv;
    c.raw = Raw::Json(raw);
    c.internal = Some(true);
}
