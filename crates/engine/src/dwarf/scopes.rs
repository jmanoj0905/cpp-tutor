//! Functions, their lexical scopes, and variables.

use super::expr::LocExpr;
use super::types::{NameId, TypeId};
use std::ops::Range;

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
