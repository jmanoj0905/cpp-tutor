//! What a parameter holds, in a few words, read straight from memory: the
//! call tree asks this of every call of a run.
use super::scalar::scalar_text;
use super::stl::{self, StlKind};
use crate::dwarf::{DwarfModel, Type, TypeId};
use crate::memory::{Access, MemoryView};

/// A parameter's value, and what a call's label says for it.
pub(crate) struct Brief {
    pub value: String,
    /// `None` for something that is only passed along, such as a table: its
    /// name says more than what is in it.
    pub label: Option<String>,
}

/// The most elements of a list in a value, and in a label.
const LISTED: [usize; 2] = [8, 3];
/// The same for the letters of a text.
const LETTERS: [usize; 2] = [60, 12];

/// `None` when it is not set.
pub(crate) fn brief(m: &DwarfModel, mem: &MemoryView, ty: TypeId, addr: u64) -> Option<Brief> {
    let r = Reader { m, mem };
    let core = m.strip_typedefs(ty);
    match *m.ty(core) {
        Type::Reference { target, .. } => {
            let at = r.word(addr)?;
            let target = m.strip_typedefs(target);
            let mut b = r.object(target, at).unwrap_or_else(|| Brief {
                value: format!("0x{at:x}"),
                label: None,
            });
            let list = stl::kind_of(m.type_name(target)) == Some(StlKind::Vector);
            if list {
                b.label = None
            }
            Some(b)
        }
        Type::Pointer { target, .. } => {
            let at = r.word(addr)?;
            if at == 0 {
                return Some(same("null".into()));
            }
            let target = m.strip_typedefs(target);
            let label = match m.ty(target) {
                Type::Struct { .. } => r.object(target, at).and_then(|b| b.label),
                _ if m.type_name(target) == "char" => r.c_text(at),
                _ => None,
            };
            Some(Brief {
                value: format!("0x{at:x}"),
                label,
            })
        }
        _ => r.object(core, addr),
    }
}

fn same(value: String) -> Brief {
    Brief {
        label: Some(value.clone()),
        value,
    }
}
/// `"text"`, cut to `most` letters.
fn quoted(text: &str, most: usize) -> String {
    let mut out = String::from("\"");
    for c in text.chars().take(most) {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    if text.chars().nth(most).is_some() {
        out.push('…')
    }
    out + "\""
}

struct Reader<'a> {
    m: &'a DwarfModel,
    mem: &'a MemoryView<'a>,
}
impl Reader<'_> {
    fn word(&self, addr: u64) -> Option<u64> {
        let mut b = [0; 8];
        (self.mem.read(addr, &mut b) == Access::Ok).then(|| u64::from_le_bytes(b))
    }
    fn object(&self, ty: TypeId, addr: u64) -> Option<Brief> {
        if !matches!(self.m.ty(ty), Type::Struct { .. }) {
            return scalar_text(self.m, self.mem, ty, addr).map(same);
        }
        match stl::kind_of(self.m.type_name(ty)) {
            Some(StlKind::String) => {
                let (at, len) = (self.word(addr)?, self.word(addr + 8)?);
                let mut b = vec![0; len.min(4 * LETTERS[0] as u64 + 4) as usize];
                if self.mem.read(at, &mut b) != Access::Ok {
                    return None;
                }
                let text = String::from_utf8_lossy(&b);
                let [value, label] = LETTERS.map(|most| quoted(&text, most));
                Some(Brief {
                    value,
                    label: Some(label),
                })
            }
            Some(StlKind::Vector) => self.vector(ty, addr),
            Some(StlKind::Pair) | None => {
                let label = self.fields(ty, addr);
                Some(Brief {
                    value: label.clone().unwrap_or("{…}".into()),
                    label,
                })
            }
            _ => Some(Brief {
                value: "{…}".into(),
                label: None,
            }),
        }
    }
    /// `[1, 2, 3]`; a list of anything but numbers is passed along.
    fn vector(&self, ty: TypeId, addr: u64) -> Option<Brief> {
        let elem = *self.m.template_args(ty).first()?;
        let (from, to) = (self.word(addr)?, self.word(addr + 8)?);
        let size = match self.m.ty(self.m.strip_typedefs(elem)) {
            Type::Base { size, .. } if *size > 0 => *size,
            _ => {
                let value = if from == to { "[]" } else { "[…]" };
                return Some(Brief {
                    value: value.into(),
                    label: None,
                });
            }
        };
        let len = (to.checked_sub(from)? / size) as usize;
        let mut each = Vec::new();
        for i in 0..len.min(LISTED[0]) as u64 {
            each.push(scalar_text(self.m, self.mem, elem, from + i * size)?)
        }
        let [value, label] = LISTED.map(|most| {
            let more = if len > most { ", …" } else { "" };
            format!("[{}{more}]", each[..len.min(most)].join(", "))
        });
        Some(Brief {
            value,
            label: Some(label),
        })
    }
    /// The plain values an object starts with, `{3, 4}`; `None` when it
    /// starts with something else.
    fn fields(&self, ty: TypeId, addr: u64) -> Option<String> {
        let mut each = Vec::new();
        for f in self.m.fields_of(ty).iter().take(LISTED[1]) {
            let core = self.m.strip_typedefs(f.ty);
            if f.bits.is_some() || !matches!(self.m.ty(core), Type::Base { .. } | Type::Enum { .. })
            {
                break;
            }
            each.push(scalar_text(self.m, self.mem, core, addr + f.offset)?)
        }
        (!each.is_empty()).then(|| format!("{{{}}}", each.join(", ")))
    }
    fn c_text(&self, at: u64) -> Option<String> {
        let mut text = Vec::new();
        loop {
            let mut b = [0];
            if self.mem.read(at + text.len() as u64, &mut b) != Access::Ok {
                return None;
            }
            if b[0] == 0 || text.len() > 4 * LETTERS[1] {
                break;
            }
            text.push(b[0])
        }
        Some(quoted(&String::from_utf8_lossy(&text), LETTERS[1]))
    }
}
