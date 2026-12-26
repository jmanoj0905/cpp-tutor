//! The type table: index-addressed, no `Rc`. Names are interned [`NameId`]s.

use smallvec::SmallVec;
use std::ops::Range;

/// Index into [`super::DwarfModel`]'s type table. `TypeId(0)` is `void`
/// (a missing `DW_AT_type`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TypeId(pub u32);

impl TypeId {
    pub const VOID: TypeId = TypeId(0);
}

/// An interned string; resolve with [`super::DwarfModel::name`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NameId(pub u32);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Type {
    /// `DW_TAG_base_type` (and `DW_TAG_unspecified_type`, e.g.
    /// `decltype(nullptr)`, with `enc` 0). `enc` is the `DW_ATE_*` code.
    Base {
        name: NameId,
        size: u64,
        enc: u8,
    },
    /// `DW_TAG_pointer_type` (also pointer-to-member).
    Pointer {
        target: TypeId,
        size: u64,
    },
    /// lvalue or rvalue reference.
    Reference {
        target: TypeId,
        rvalue: bool,
    },
    /// struct, class or union. `fields` indexes the model's field table; a
    /// base class is a field named `<anon_field>` at its offset.
    Struct {
        name: NameId,
        size: u64,
        fields: Range<u32>,
        is_union: bool,
    },
    Enum {
        name: NameId,
        size: u64,
        /// What its values are stored as; [`TypeId::VOID`] when not said.
        under: TypeId,
    },
    /// Element type and bounds, outermost first (`int a[2][3]` is `[2, 3]`);
    /// an unknown bound is 0.
    Array {
        elem: TypeId,
        dims: SmallVec<[u64; 3]>,
    },
    Typedef {
        name: NameId,
        target: TypeId,
    },
    /// const / volatile / restrict.
    Qual {
        target: TypeId,
        is_const: bool,
    },
    /// `void`, and anything the model does not represent (function types).
    Void,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Field {
    /// The member name; `<anon_field>` for a base class or an unnamed member.
    pub name: NameId,
    pub ty: TypeId,
    /// Byte offset in the enclosing struct; 0 for union members.
    pub offset: u64,
    /// A bit field: its first bit in the byte at `offset`, and its width.
    pub bits: Option<(u8, u8)>,
}
