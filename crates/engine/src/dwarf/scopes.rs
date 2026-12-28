//! Functions, their lexical scopes, and variables.

use super::expr::LocExpr;
use super::types::{NameId, TypeId};
use std::ops::Range;

/// A line and column (from 1, in bytes) that compare in source order. The
/// default is no place, before all others.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Place(u32);

impl Place {
    const COLUMNS: u32 = 1 << 12;
    pub const UNKNOWN: Place = Place(0);
    /// After every place in the source.
    pub const END: Place = Place(u32::MAX);

    pub fn new(line: u32, column: u32) -> Self {
        match line {
            0 => Self::UNKNOWN,
            l => Place(
                l.min(u32::MAX / Self::COLUMNS - 1) * Self::COLUMNS + column.min(Self::COLUMNS - 1),
            ),
        }
    }
    /// Before anything on its line.
    pub(crate) fn line_start(self) -> Place {
        Place(self.0 - self.column())
    }
    fn line(self) -> u32 {
        self.0 / Self::COLUMNS
    }
    fn column(self) -> u32 {
        self.0 % Self::COLUMNS
    }
}

/// Whether the name at `at` is the first thing that a `for` declares.
pub(super) fn in_for(lines: &[&str], at: Place) -> bool {
    let line = lines.get(at.line().saturating_sub(1) as usize);
    let before = line.and_then(|l| l.get(..at.column().saturating_sub(1) as usize));
    before.is_some_and(|b| {
        let head = b.rsplit(['{', '}', ';']).next().unwrap_or(b);
        let mut words = head.split(|c: char| !c.is_alphanumeric() && c != '_');
        words.any(|w| w == "for")
    })
}

/// Where the declaration whose name is at `from` ends: at the `;` or `,`
/// after it, or the `)` around it.
pub(super) fn declaration_end(lines: &[&str], from: Place) -> Place {
    let mut depth = 0;
    let mut comment = false;
    let mut column = from.column().saturating_sub(1) as usize;
    let first = from.line().saturating_sub(1) as usize;
    for (i, line) in lines.iter().enumerate().skip(first) {
        let b = line.as_bytes();
        let mut k = std::mem::take(&mut column);
        while k < b.len() {
            let two = &b[k..b.len().min(k + 2)];
            if comment {
                if two == b"*/" {
                    comment = false;
                    k += 1;
                }
                k += 1;
                continue;
            }
            match (two, b[k]) {
                (b"//", _) => break,
                (b"/*", _) => {
                    comment = true;
                    k += 1;
                }
                (_, q @ (b'"' | b'\'')) => {
                    // A digit separator is no quote.
                    let digit = q == b'\'' && k > 0 && b[k - 1].is_ascii_alphanumeric();
                    if !digit {
                        k += 1;
                        while k < b.len() && b[k] != q {
                            k += 1 + usize::from(b[k] == b'\\');
                        }
                    }
                }
                (_, b'(' | b'[' | b'{') => depth += 1,
                (_, b')' | b']' | b'}') if depth > 0 => depth -= 1,
                (_, b')' | b']' | b'}' | b';') | (_, b',') if depth == 0 => {
                    return Place::new(i as u32 + 1, k as u32 + 1);
                }
                _ => {}
            }
            k += 1;
        }
    }
    from
}

/// Index into [`super::DwarfModel::funcs`] (sorted by `lo`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FuncId(pub u32);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Var {
    pub name: NameId,
    pub ty: TypeId,
    pub loc: LocExpr,
    /// `DW_TAG_formal_parameter`.
    pub is_param: bool,
    /// For a local: a `static` inside a function (a `DW_OP_addr` location).
    /// For a global: internal linkage (no `DW_AT_external`).
    pub is_static: bool,
    /// `DW_AT_artificial` (`this`, `__for_range`, ...).
    pub is_artificial: bool,
    /// Where the program's own source declares it; the default if elsewhere.
    /// After [`super::DwarfModel::end_declarations`], where that ends.
    pub declared: Place,
    /// Whether the head of a `for` declares it, as far as its line tells.
    pub in_for: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Func {
    /// `DW_AT_name`, following `DW_AT_specification` / `DW_AT_abstract_origin`.
    pub name: NameId,
    /// `DW_AT_linkage_name` / `DW_AT_MIPS_linkage_name`, when present.
    pub linkage_name: Option<NameId>,
    /// `[lo, hi)`, rebased with the model.
    pub lo: u64,
    pub hi: u64,
    pub frame_base: LocExpr,
    /// `DW_AT_type`: what it returns; [`TypeId::VOID`] for nothing.
    pub ret: TypeId,
    /// Indexes the model's scope table: the function body first, then its
    /// lexical blocks in DIE pre-order.
    pub scopes: Range<u32>,
    /// Whether some variable of it has a location list: a place that depends
    /// on the instruction, or none at some. Unoptimized code has none.
    pub vars_move: bool,
}

/// One address range of a function body or lexical block, and the variables
/// declared directly in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scope {
    pub lo: u64,
    pub hi: u64,
    pub vars: Range<u32>,
}
