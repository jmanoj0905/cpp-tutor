//! The DWARF model of one user executable: types, functions with their
//! lexical scopes and variables, and globals, in index-addressed tables built
//! by one DFS per compile unit.
//!
//! # Addresses and the load bias
//!
//! GCC on the recorder image builds a PIE (`ET_DYN`, link base 0), and
//! Valgrind maps it at a fixed base (0x4000000 on arm64, 0x108000 on amd64),
//! so the log holds runtime addresses while DWARF holds link-time ones.
//! [`DwarfModel::load`] keeps link-time addresses; [`DwarfModel::infer_load_bias`]
//! recovers the bias from the first STEP ips and [`DwarfModel::set_load_bias`]
//! moves functions, scopes, location lists and `DW_OP_addr` operands to
//! runtime addresses. [`seed_segments`] takes the same bias.

mod elf;
mod expr;
mod scopes;
mod types;

pub use elf::{needs_libstdcxx, seed_segments, SeedImage};
pub use expr::{eval_location, LocExpr, LocRange, Op, Ops, Regs};
pub use scopes::{Func, FuncId, Place, Scope, Var};
pub use types::{Field, NameId, Type, TypeId};

use gimli::{AttributeValue, EndianSlice, LittleEndian};
use object::{Object, ObjectKind, ObjectSection};
use smallvec::SmallVec;
use std::collections::HashMap;
use std::fmt;

type R<'a> = EndianSlice<'a, LittleEndian>;
type Unit<'a> = gimli::Unit<R<'a>>;
type Node<'abbrev, 'unit, 'tree, 'a> = gimli::EntriesTreeNode<'abbrev, 'unit, 'tree, R<'a>>;
type Die<'abbrev, 'unit, 'a> = gimli::DebuggingInformationEntry<'abbrev, 'unit, R<'a>>;

/// Load biases are page multiples.
const PAGE: u64 = 0x1000;

#[derive(Debug)]
pub enum DwarfError {
    Object(object::Error),
    Gimli(gimli::Error),
    /// Big-endian or otherwise unsupported executable.
    Unsupported(&'static str),
}

impl fmt::Display for DwarfError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DwarfError::Object(e) => write!(f, "elf: {e}"),
            DwarfError::Gimli(e) => write!(f, "dwarf: {e}"),
            DwarfError::Unsupported(s) => write!(f, "unsupported executable: {s}"),
        }
    }
}
impl std::error::Error for DwarfError {}
impl From<object::Error> for DwarfError {
    fn from(e: object::Error) -> Self {
        DwarfError::Object(e)
    }
}
impl From<gimli::Error> for DwarfError {
    fn from(e: gimli::Error) -> Self {
        DwarfError::Gimli(e)
    }
}

pub struct DwarfModel {
    /// Unique per loaded model, for caches keyed by type ids.
    generation: u64,
    is_pie: bool,
    bias: u64,
    names: Vec<Box<str>>,
    name_ix: HashMap<Box<str>, NameId>,
    types: Vec<Type>,
    fields: Vec<Field>,
    /// Template type arguments, indexed by `targ_ranges[type]`.
    targs: Vec<TypeId>,
    targ_ranges: Vec<(u32, u32)>,
    /// Whitespace-free type name (qualified, and unqualified when unique) -> type.
    lookup: HashMap<String, TypeId>,
    /// Sorted by `lo`.
    funcs: Vec<Func>,
    scopes: Vec<Scope>,
    vars: Vec<Var>,
    globals: Vec<Var>,
}

impl DwarfModel {
    /// Parse every compile unit of `elf`. Addresses are link-time until
    /// [`Self::set_load_bias`].
    pub fn load(elf: &[u8]) -> Result<Self, DwarfError> {
        let obj = object::File::parse(elf)?;
        if !obj.is_little_endian() {
            return Err(DwarfError::Unsupported("big-endian"));
        }
        let dwarf = gimli::Dwarf::load(|id| -> Result<R<'_>, DwarfError> {
            let data = match obj.section_by_name(id.name()) {
                Some(s) => s.data()?,
                None => &[],
            };
            Ok(EndianSlice::new(data, LittleEndian))
        })?;
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let mut m = DwarfModel {
            generation: NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            is_pie: obj.kind() == ObjectKind::Dynamic,
            bias: 0,
            names: Vec::new(),
            name_ix: HashMap::new(),
            types: vec![Type::Void],
            fields: Vec::new(),
            targs: Vec::new(),
            targ_ranges: vec![(0, 0)],
            lookup: HashMap::new(),
            funcs: Vec::new(),
            scopes: Vec::new(),
            vars: Vec::new(),
            globals: Vec::new(),
        };
        let mut b = Builder {
            dwarf: &dwarf,
            m: &mut m,
            type_ix: HashMap::new(),
            decl: vec![false],
            spec_links: Vec::new(),
            lookup_decl: HashMap::new(),
            prefix: Vec::new(),
        };
        let mut headers = dwarf.units();
        while let Some(header) = headers.next()? {
            let unit = dwarf.unit(header)?;
            b.unit(&unit)?;
        }
        b.finish();
        m.funcs.sort_by_key(|f| f.lo);
        Ok(m)
    }

    /// Unique per [`Self::load`]: caches indexed by [`TypeId`] key on it.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// `ET_DYN`: addresses need a load bias.
    pub fn is_pie(&self) -> bool {
        self.is_pie
    }

    /// The bias currently applied (0 after `load`).
    pub fn load_bias(&self) -> u64 {
        self.bias
    }

    /// The load bias for a run: the log header's `load_base` when the
    /// recorder found it (non-zero), else 0 for a non-PIE, else
    /// [`Self::infer_load_bias`] over the first STEP ips.
    pub fn resolve_load_bias(&self, header_load_base: u64, ips: &[u64]) -> Option<u64> {
        if header_load_base != 0 || !self.is_pie {
            return Some(header_load_base);
        }
        self.infer_load_bias(ips)
    }

    /// Fallback when the log header has no load base: infer the bias from
    /// the ips of the first STEPs (64 is plenty). Every STEP is in user
    /// code, so the right bias puts the ips inside DWARF functions. Each
    /// page-aligned candidate that puts `ips[0]` inside a function is ranked
    /// by how many ips land in a function, then by whether `ips[0]` is a
    /// function entry. When two different biases share the best rank (dense
    /// `.text` makes a one-page shift fit just as well) the answer is
    /// `None` rather than a guess. A non-PIE is always 0.
    pub fn infer_load_bias(&self, ips: &[u64]) -> Option<u64> {
        if !self.is_pie {
            return Some(0);
        }
        let &first = ips.first()?;
        // ((score, ips[0] is an entry), bias, tied with another bias)
        let mut best: Option<((usize, bool), u64, bool)> = None;
        for f in &self.funcs {
            let (lo, hi) = (f.lo.wrapping_sub(self.bias), f.hi.wrapping_sub(self.bias));
            // Smallest pc >= lo with pc == first (mod PAGE), then each page on.
            let mut pc = lo + (first.wrapping_sub(lo) & (PAGE - 1));
            while pc < hi {
                let bias = first.wrapping_sub(pc);
                let score = ips
                    .iter()
                    .filter(|&&ip| {
                        self.function_at(ip.wrapping_sub(bias).wrapping_add(self.bias))
                            .is_some()
                    })
                    .count();
                let key = (score, pc == lo);
                match best {
                    Some((k, b, _)) if k == key && b != bias => best = Some((k, b, true)),
                    Some((k, _, _)) if k >= key => {}
                    _ => best = Some((key, bias, false)),
                }
                pc += PAGE;
            }
        }
        // Two biases that explain the ips equally well: refuse to guess.
        match best? {
            (_, _, true) => None,
            (_, bias, false) => Some(bias),
        }
    }

    /// Move every address to `bias + link-time address`. Absolute: calling it
    /// twice with the same bias is a no-op.
    pub fn set_load_bias(&mut self, bias: u64) {
        let delta = bias.wrapping_sub(self.bias);
        if delta == 0 {
            return;
        }
        self.bias = bias;
        for f in &mut self.funcs {
            f.lo = f.lo.wrapping_add(delta);
            f.hi = f.hi.wrapping_add(delta);
            f.frame_base.rebase(delta);
        }
        for s in &mut self.scopes {
            s.lo = s.lo.wrapping_add(delta);
            s.hi = s.hi.wrapping_add(delta);
        }
        for v in self.vars.iter_mut().chain(self.globals.iter_mut()) {
            v.loc.rebase(delta);
        }
    }

    // ---- names and types ----

    pub fn name(&self, n: NameId) -> &str {
        &self.names[n.0 as usize]
    }

    pub fn types(&self) -> &[Type] {
        &self.types
    }

    pub fn ty(&self, t: TypeId) -> &Type {
        &self.types[t.0 as usize]
    }

    /// The type string today's pipeline shows: `DW_AT_name` for base,
    /// struct, enum and typedef (`vector<int, std::allocator<int> >`,
    /// `size_type`), `<anonymous>` for an unnamed struct or union, `pointer`
    /// for every pointer and reference, the target's name through
    /// qualifiers, the element's name for an array, and `void`.
    pub fn type_name(&self, mut t: TypeId) -> &str {
        for _ in 0..64 {
            match self.ty(t) {
                Type::Base { name, .. }
                | Type::Struct { name, .. }
                | Type::Enum { name, .. }
                | Type::Typedef { name, .. } => return self.name(*name),
                Type::Pointer { .. } | Type::Reference { .. } => return "pointer",
                Type::Qual { target, .. } => t = *target,
                Type::Array { elem, .. } => t = *elem,
                Type::Void => return "void",
            }
        }
        "void"
    }

    /// Skip typedefs and qualifiers.
    pub fn strip_typedefs(&self, mut t: TypeId) -> TypeId {
        for _ in 0..64 {
            match self.ty(t) {
                Type::Typedef { target, .. } | Type::Qual { target, .. } => t = *target,
                _ => break,
            }
        }
        t
    }

    /// The fields of a struct or union (empty for anything else).
    pub fn fields_of(&self, t: TypeId) -> &[Field] {
        match self.ty(t) {
            Type::Struct { fields, .. } => &self.fields[fields.start as usize..fields.end as usize],
            _ => &[],
        }
    }

    /// Look a type up by name, ignoring whitespace: either qualified
    /// (`std::vector<int, std::allocator<int> >`, `std::string`) or as
    /// `DW_AT_name` (`vector<int, std::allocator<int> >`; the first such type
    /// wins when several scopes share a name). Definitions beat declarations.
    pub fn find_type(&self, name: &str) -> Option<TypeId> {
        self.lookup.get(&squash(name)).copied()
    }

    /// `DW_TAG_template_type_param` types of `t`, in order.
    pub fn template_args(&self, t: TypeId) -> &[TypeId] {
        let (a, b) = self.targ_ranges[t.0 as usize];
        &self.targs[a as usize..b as usize]
    }

    // ---- functions and scopes ----

    pub fn funcs(&self) -> &[Func] {
        &self.funcs
    }

    pub fn func(&self, f: FuncId) -> &Func {
        &self.funcs[f.0 as usize]
    }

    pub fn function_at(&self, pc: u64) -> Option<FuncId> {
        let i = self.funcs.partition_point(|f| f.lo <= pc).checked_sub(1)?;
        (pc < self.funcs[i].hi).then_some(FuncId(i as u32))
    }

    /// The variables of `f` whose scope contains `pc`: parameters and
    /// function-level locals (including statics) first, then each enclosing
    /// lexical block outermost first, in declaration order.
    pub fn vars_in_scope(&self, f: FuncId, pc: u64) -> impl Iterator<Item = &Var> + '_ {
        let r = &self.funcs[f.0 as usize].scopes;
        self.scopes[r.start as usize..r.end as usize]
            .iter()
            .filter(move |s| s.lo <= pc && pc < s.hi)
            .flat_map(move |s| &self.vars[s.vars.start as usize..s.vars.end as usize])
    }

    /// The variables of each scope of `f` that contains `pc`, one slice per
    /// scope in declaration order, outermost scope (the function body) first;
    /// `.rev()` gives innermost first. Flattened, this is [`Self::vars_in_scope`].
    pub fn scopes_at(&self, f: FuncId, pc: u64) -> impl DoubleEndedIterator<Item = &[Var]> + '_ {
        let r = &self.funcs[f.0 as usize].scopes;
        self.scopes[r.start as usize..r.end as usize]
            .iter()
            .filter(move |s| s.lo <= pc && pc < s.hi)
            .map(move |s| &self.vars[s.vars.start as usize..s.vars.end as usize])
    }

    /// Moves each local's [`Var::declared`] from its name to the end of its
    /// declaration in `source`: past it, the declaration has run.
    pub(crate) fn end_declarations(&mut self, source: &str) {
        let lines: Vec<&str> = source.split('\n').collect();
        for v in &mut self.vars {
            if v.declared != Place::UNKNOWN {
                v.in_for = scopes::in_for(&lines, v.declared);
                v.declared = scopes::declaration_end(&lines, v.declared);
            }
        }
    }

    /// Variables at namespace scope with a location, in DIE order.
    pub fn globals(&self) -> &[Var] {
        &self.globals
    }

    fn intern(&mut self, s: &str) -> NameId {
        if let Some(&n) = self.name_ix.get(s) {
            return n;
        }
        let n = NameId(self.names.len() as u32);
        self.names.push(s.into());
        self.name_ix.insert(s.into(), n);
        n
    }
}

fn squash(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}

/// Load-time state; dropped after [`DwarfModel::load`].
struct Builder<'d, 'a> {
    dwarf: &'d gimli::Dwarf<R<'a>>,
    m: &'d mut DwarfModel,
    /// `.debug_info` offset of a type DIE -> its id.
    type_ix: HashMap<usize, TypeId>,
    /// `decl[id]`: the DIE is only a declaration.
    decl: Vec<bool>,
    /// (declaration, definition) pairs from `DW_AT_specification` on types.
    spec_links: Vec<(TypeId, TypeId)>,
    /// Whether the `lookup` entry for a key came from a declaration.
    lookup_decl: HashMap<String, bool>,
    /// Enclosing namespace / class names.
    prefix: Vec<String>,
}

impl<'d, 'a> Builder<'d, 'a> {
    fn unit(&mut self, unit: &Unit<'a>) -> Result<(), DwarfError> {
        let mut tree = unit.entries_tree(None)?;
        let root = tree.root()?;
        self.namespace(unit, root)
    }

    fn finish(&mut self) {
        for &(decl, def) in &self.spec_links {
            let (d, f) = (decl.0 as usize, def.0 as usize);
            self.m.types[d] = self.m.types[f].clone();
            self.m.targ_ranges[d] = self.m.targ_ranges[f];
        }
    }

    // ---- DIE helpers ----

    /// `at` on `die`, or on the DIEs its `DW_AT_specification` /
    /// `DW_AT_abstract_origin` chain names (within the unit).
    fn attr(
        &self,
        unit: &Unit<'a>,
        die: &Die<'_, '_, 'a>,
        at: gimli::DwAt,
    ) -> Result<Option<AttributeValue<R<'a>>>, DwarfError> {
        if let Some(v) = die.attr_value(at)? {
            return Ok(Some(v));
        }
        let mut next = origin(die)?;
        for _ in 0..4 {
            let Some(off) = next else { break };
            let e = unit.entry(off)?;
            if let Some(v) = e.attr_value(at)? {
                return Ok(Some(v));
            }
            next = origin(&e)?;
        }
        Ok(None)
    }

    fn name_of(
        &self,
        unit: &Unit<'a>,
        die: &Die<'_, '_, 'a>,
    ) -> Result<Option<String>, DwarfError> {
        match self.attr(unit, die, gimli::DW_AT_name)? {
            Some(v) => Ok(Some(
                self.dwarf
                    .attr_string(unit, v)?
                    .to_string_lossy()
                    .into_owned(),
            )),
            None => Ok(None),
        }
    }

    fn flag(
        &self,
        unit: &Unit<'a>,
        die: &Die<'_, '_, 'a>,
        at: gimli::DwAt,
    ) -> Result<bool, DwarfError> {
        Ok(matches!(
            self.attr(unit, die, at)?,
            Some(AttributeValue::Flag(true))
        ))
    }

    fn type_id_at(&mut self, off: usize) -> TypeId {
        if let Some(&t) = self.type_ix.get(&off) {
            return t;
        }
        let t = TypeId(self.m.types.len() as u32);
        self.m.types.push(Type::Void);
        self.m.targ_ranges.push((0, 0));
        self.decl.push(false);
        self.type_ix.insert(off, t);
        t
    }

    fn die_type_id(&mut self, unit: &Unit<'a>, die: &Die<'_, '_, 'a>) -> TypeId {
        match die.offset().to_debug_info_offset(&unit.header) {
            Some(o) => self.type_id_at(o.0),
            None => TypeId::VOID,
        }
    }

    /// The type a `DW_AT_type` (or other reference) value names.
    fn type_ref(&mut self, unit: &Unit<'a>, v: Option<AttributeValue<R<'a>>>) -> TypeId {
        match v {
            Some(AttributeValue::UnitRef(o)) => match o.to_debug_info_offset(&unit.header) {
                Some(o) => self.type_id_at(o.0),
                None => TypeId::VOID,
            },
            Some(AttributeValue::DebugInfoRef(o)) => self.type_id_at(o.0),
            _ => TypeId::VOID,
        }
    }

    fn type_attr(&mut self, unit: &Unit<'a>, die: &Die<'_, '_, 'a>) -> Result<TypeId, DwarfError> {
        let v = self.attr(unit, die, gimli::DW_AT_type)?;
        Ok(self.type_ref(unit, v))
    }

    fn loc_expr(&self, unit: &Unit<'a>, v: AttributeValue<R<'a>>) -> Result<LocExpr, DwarfError> {
        Ok(match v {
            AttributeValue::Exprloc(e) => LocExpr::Ops(decode(e, unit.encoding())),
            AttributeValue::Block(b) => LocExpr::Ops(decode(gimli::Expression(b), unit.encoding())),
            v => match self.dwarf.attr_locations(unit, v)? {
                Some(mut it) => {
                    let mut list = Vec::new();
                    while let Some(e) = it.next()? {
                        list.push(LocRange {
                            lo: e.range.begin,
                            hi: e.range.end,
                            ops: decode(e.data, unit.encoding()),
                        });
                    }
                    LocExpr::List(list.into_boxed_slice())
                }
                None => LocExpr::None,
            },
        })
    }

    fn ranges(
        &self,
        unit: &Unit<'a>,
        die: &Die<'_, '_, 'a>,
    ) -> Result<SmallVec<[(u64, u64); 1]>, DwarfError> {
        let mut out = SmallVec::new();
        let mut it = self.dwarf.die_ranges(unit, die)?;
        while let Some(r) = it.next()? {
            if r.begin < r.end {
                out.push((r.begin, r.end));
            }
        }
        Ok(out)
    }

    fn index_type(&mut self, plain: &str, id: TypeId) {
        let is_decl = self.decl[id.0 as usize];
        let qualified = if self.prefix.is_empty() {
            plain.to_string()
        } else {
            format!("{}::{plain}", self.prefix.join("::"))
        };
        for key in [squash(&qualified), squash(plain)] {
            // First wins, except that a definition replaces a declaration.
            let replace = match self.lookup_decl.get(&key) {
                None => true,
                Some(&old_decl) => old_decl && !is_decl,
            };
            if replace {
                self.m.lookup.insert(key.clone(), id);
                self.lookup_decl.insert(key, is_decl);
            }
        }
    }

    // ---- the DFS ----

    /// Children of a compile unit or namespace.
    fn namespace(&mut self, unit: &Unit<'a>, node: Node<'_, '_, '_, 'a>) -> Result<(), DwarfError> {
        let mut children = node.children();
        while let Some(child) = children.next()? {
            let tag = child.entry().tag();
            match tag {
                gimli::DW_TAG_namespace => {
                    let name = self
                        .name_of(unit, child.entry())?
                        .unwrap_or_else(|| "(anonymous namespace)".into());
                    self.prefix.push(name);
                    self.namespace(unit, child)?;
                    self.prefix.pop();
                }
                gimli::DW_TAG_subprogram => self.subprogram(unit, child)?,
                gimli::DW_TAG_variable => {
                    if let Some(mut v) = self.var(unit, child.entry(), false)? {
                        v.is_static = !self.flag(unit, child.entry(), gimli::DW_AT_external)?;
                        self.m.globals.push(v);
                    }
                }
                t if is_type_tag(t) => {
                    self.type_die(unit, child)?;
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn type_die(
        &mut self,
        unit: &Unit<'a>,
        node: Node<'_, '_, '_, 'a>,
    ) -> Result<TypeId, DwarfError> {
        let die = node.entry();
        let id = self.die_type_id(unit, die);
        let tag = die.tag();
        let size = die
            .attr_value(gimli::DW_AT_byte_size)?
            .and_then(|v| v.udata_value());
        let name = self.name_of(unit, die)?;
        // Direct attribute only: a definition inherits nothing from its spec here.
        self.decl[id.0 as usize] = matches!(
            die.attr_value(gimli::DW_AT_declaration)?,
            Some(AttributeValue::Flag(true))
        );
        let ty = match tag {
            gimli::DW_TAG_base_type | gimli::DW_TAG_unspecified_type => {
                let enc = match die.attr_value(gimli::DW_AT_encoding)? {
                    Some(AttributeValue::Encoding(e)) => e.0,
                    _ => 0,
                };
                let name = self.m.intern(name.as_deref().unwrap_or("void"));
                Type::Base {
                    name,
                    size: size.unwrap_or(8),
                    enc,
                }
            }
            gimli::DW_TAG_pointer_type | gimli::DW_TAG_ptr_to_member_type => Type::Pointer {
                target: self.type_attr(unit, die)?,
                size: size.unwrap_or(8),
            },
            gimli::DW_TAG_reference_type | gimli::DW_TAG_rvalue_reference_type => Type::Reference {
                rvalue: tag == gimli::DW_TAG_rvalue_reference_type,
                target: self.type_attr(unit, die)?,
            },
            gimli::DW_TAG_const_type
            | gimli::DW_TAG_volatile_type
            | gimli::DW_TAG_restrict_type
            | gimli::DW_TAG_atomic_type => Type::Qual {
                target: self.type_attr(unit, die)?,
                is_const: tag == gimli::DW_TAG_const_type,
            },
            gimli::DW_TAG_typedef => {
                let target = self.type_attr(unit, die)?;
                let name = self.m.intern(name.as_deref().unwrap_or("<anonymous>"));
                Type::Typedef { name, target }
            }
            gimli::DW_TAG_enumeration_type => {
                let name = self.m.intern(name.as_deref().unwrap_or("<anonymous>"));
                Type::Enum {
                    name,
                    size: size.unwrap_or(4),
                    under: self.type_attr(unit, die)?,
                }
            }
            gimli::DW_TAG_array_type => {
                let elem = self.type_attr(unit, die)?;
                let mut dims = SmallVec::new();
                let mut children = node.children();
                while let Some(c) = children.next()? {
                    let c = c.entry();
                    if c.tag() != gimli::DW_TAG_subrange_type {
                        continue;
                    }
                    let n = if let Some(n) = c
                        .attr_value(gimli::DW_AT_count)?
                        .and_then(|v| v.udata_value())
                    {
                        n
                    } else {
                        match c
                            .attr_value(gimli::DW_AT_upper_bound)?
                            .and_then(|v| v.udata_value())
                        {
                            Some(ub) if ub < u32::MAX as u64 => ub + 1,
                            _ => 0,
                        }
                    };
                    dims.push(n);
                }
                self.m.types[id.0 as usize] = Type::Array { elem, dims };
                return Ok(id);
            }
            gimli::DW_TAG_structure_type | gimli::DW_TAG_class_type | gimli::DW_TAG_union_type => {
                if let Some(AttributeValue::UnitRef(_) | AttributeValue::DebugInfoRef(_)) =
                    die.attr_value(gimli::DW_AT_specification)?
                {
                    let spec = die.attr_value(gimli::DW_AT_specification)?;
                    let decl = self.type_ref(unit, spec);
                    self.spec_links.push((decl, id));
                }
                return self.struct_die(
                    unit,
                    node,
                    id,
                    name,
                    size.unwrap_or(0),
                    tag == gimli::DW_TAG_union_type,
                );
            }
            _ => Type::Void, // subroutine types
        };
        self.m.types[id.0 as usize] = ty;
        if let Some(n) = &name {
            if matches!(
                tag,
                gimli::DW_TAG_base_type
                    | gimli::DW_TAG_unspecified_type
                    | gimli::DW_TAG_typedef
                    | gimli::DW_TAG_enumeration_type
            ) {
                self.index_type(n, id);
            }
        }
        Ok(id)
    }

    fn struct_die(
        &mut self,
        unit: &Unit<'a>,
        node: Node<'_, '_, '_, 'a>,
        id: TypeId,
        name: Option<String>,
        size: u64,
        is_union: bool,
    ) -> Result<TypeId, DwarfError> {
        let display = name.as_deref().unwrap_or("<anonymous>");
        let name_id = self.m.intern(display);
        let mut fields: Vec<Field> = Vec::new();
        let mut targs: Vec<TypeId> = Vec::new();
        self.prefix.push(display.to_string());
        let mut children = node.children();
        while let Some(child) = children.next()? {
            let c = child.entry();
            match c.tag() {
                gimli::DW_TAG_member | gimli::DW_TAG_inheritance => {
                    // Static data members are declarations without storage
                    // here. Artificial members (`_vptr.X`) were never shown.
                    if c.attr_value(gimli::DW_AT_declaration)?.is_some()
                        || c.attr_value(gimli::DW_AT_external)?.is_some()
                        || c.attr_value(gimli::DW_AT_artificial)?.is_some()
                    {
                        continue;
                    }
                    let fname = if c.tag() == gimli::DW_TAG_inheritance {
                        None
                    } else {
                        self.name_of(unit, c)?
                    };
                    let fname = self.m.intern(fname.as_deref().unwrap_or("<anon_field>"));
                    let ty = self.type_attr(unit, c)?;
                    let offset = match c.attr_value(gimli::DW_AT_data_member_location)? {
                        Some(v) => member_offset(v, unit.encoding()),
                        None => 0,
                    };
                    let number = |at| -> Result<Option<u64>, DwarfError> {
                        Ok(c.attr_value(at)?.and_then(|v| v.udata_value()))
                    };
                    let bits = number(gimli::DW_AT_bit_size)?;
                    let from = number(gimli::DW_AT_data_bit_offset)?;
                    let (offset, bits) = match (bits, from) {
                        (Some(n @ 1..=64), Some(from)) => {
                            (from / 8, Some(((from % 8) as u8, n as u8)))
                        }
                        // DWARF 4 counts from the top of the `int` it is in.
                        (Some(n @ 1..=64), None) => {
                            let top = number(gimli::DW_AT_bit_offset)?.unwrap_or(0);
                            let unit = number(gimli::DW_AT_byte_size)?.unwrap_or(4) * 8;
                            let from = offset * 8 + unit.saturating_sub(top + n);
                            (from / 8, Some(((from % 8) as u8, n as u8)))
                        }
                        _ => (offset, None),
                    };
                    fields.push(Field {
                        name: fname,
                        ty,
                        offset,
                        bits,
                    });
                }
                gimli::DW_TAG_template_type_parameter => {
                    let t = self.type_attr(unit, c)?;
                    targs.push(t);
                }
                gimli::DW_TAG_subprogram => self.subprogram(unit, child)?,
                t if is_type_tag(t) => {
                    self.type_die(unit, child)?;
                }
                _ => {}
            }
        }
        self.prefix.pop();
        let start = self.m.fields.len() as u32;
        self.m.fields.extend(fields);
        let end = self.m.fields.len() as u32;
        let ta = self.m.targs.len() as u32;
        self.m.targs.extend(targs);
        self.m.targ_ranges[id.0 as usize] = (ta, self.m.targs.len() as u32);
        self.m.types[id.0 as usize] = Type::Struct {
            name: name_id,
            size,
            fields: start..end,
            is_union,
        };
        if let Some(n) = &name {
            self.index_type(n, id);
        }
        Ok(id)
    }

    /// A variable or parameter DIE with a location; `None` for declarations
    /// and location-less (optimised out / constant) ones.
    fn var(
        &mut self,
        unit: &Unit<'a>,
        die: &Die<'_, '_, 'a>,
        is_param: bool,
    ) -> Result<Option<Var>, DwarfError> {
        if die.attr_value(gimli::DW_AT_declaration)?.is_some() {
            return Ok(None);
        }
        let loc = match die.attr_value(gimli::DW_AT_location)? {
            Some(v) => self.loc_expr(unit, v)?,
            None => return Ok(None),
        };
        if loc == LocExpr::None {
            return Ok(None);
        }
        let name = self.name_of(unit, die)?;
        let name = self.m.intern(name.as_deref().unwrap_or("<anon_var>"));
        let ty = self.type_attr(unit, die)?;
        let is_static =
            matches!(&loc, LocExpr::Ops(ops) if ops.iter().any(|o| matches!(o, Op::Addr(_))));
        let is_artificial = self.flag(unit, die, gimli::DW_AT_artificial)?;
        let declared = self.declared(unit, die)?;
        Ok(Some(Var {
            name,
            ty,
            loc,
            is_param,
            is_static,
            is_artificial,
            declared,
            in_for: false,
        }))
    }

    fn declared(&self, unit: &Unit<'a>, die: &Die<'_, '_, 'a>) -> Result<Place, DwarfError> {
        let number = |at| -> Result<Option<u64>, DwarfError> {
            Ok(die.attr_value(at)?.and_then(|v| v.udata_value()))
        };
        let file = match die.attr_value(gimli::DW_AT_decl_file)? {
            Some(AttributeValue::FileIndex(i)) => Some(i),
            other => other.and_then(|v| v.udata_value()),
        };
        let entry = file.and_then(|i| unit.line_program.as_ref()?.header().file(i));
        let own = match entry {
            Some(f) => {
                let path = self.dwarf.attr_string(unit, f.path_name())?;
                let path = path.to_string_lossy();
                path.rsplit('/')
                    .next()
                    .is_some_and(|f| f.starts_with("usercode."))
            }
            None => false,
        };
        let line = number(gimli::DW_AT_decl_line)?.unwrap_or(0) as u32;
        let column = number(gimli::DW_AT_decl_column)?.unwrap_or(0) as u32;
        Ok(match own && column > 0 {
            true => Place::new(line, column),
            false => Place::UNKNOWN,
        })
    }

    fn subprogram(
        &mut self,
        unit: &Unit<'a>,
        node: Node<'_, '_, '_, 'a>,
    ) -> Result<(), DwarfError> {
        let die = node.entry();
        let ranges = self.ranges(unit, die)?;
        if ranges.is_empty() {
            return Ok(()); // declaration or abstract instance
        }
        let name = self.name_of(unit, die)?;
        let name = self.m.intern(name.as_deref().unwrap_or("<anonymous>"));
        let linkage_name = match self.attr(unit, die, gimli::DW_AT_linkage_name)? {
            Some(v) => Some(v),
            None => self.attr(unit, die, gimli::DW_AT_MIPS_linkage_name)?,
        };
        let linkage_name = match linkage_name {
            Some(v) => Some(
                self.m
                    .intern(&self.dwarf.attr_string(unit, v)?.to_string_lossy()),
            ),
            None => None,
        };
        let frame_base = match die.attr_value(gimli::DW_AT_frame_base)? {
            Some(v) => self.loc_expr(unit, v)?,
            None => LocExpr::None,
        };
        let ret = self.type_attr(unit, die)?;
        let lo = ranges.iter().map(|r| r.0).min().unwrap();
        let hi = ranges.iter().map(|r| r.1).max().unwrap();
        let first = self.m.scopes.len() as u32;
        let first_var = self.m.vars.len();
        let mut nested = Vec::new();
        self.block(unit, node, &ranges, &mut nested)?;
        let scopes = first..self.m.scopes.len() as u32;
        let mut own = self.m.vars[first_var..].iter();
        let vars_move = own.any(|v| matches!(v.loc, LocExpr::List(_)));
        self.m.funcs.push(Func {
            name,
            linkage_name,
            lo,
            hi,
            frame_base,
            ret,
            scopes,
            vars_move,
        });
        // Functions nested in this one get their own contiguous scope range.
        for off in nested {
            let mut tree = unit.entries_tree(Some(off))?;
            let root = tree.root()?;
            self.subprogram(unit, root)?;
        }
        Ok(())
    }

    /// A function body or lexical block: its scope entries come first, then
    /// those of nested blocks; its vars are appended after the nested ones.
    fn block(
        &mut self,
        unit: &Unit<'a>,
        node: Node<'_, '_, '_, 'a>,
        ranges: &[(u64, u64)],
        nested: &mut Vec<gimli::UnitOffset>,
    ) -> Result<(), DwarfError> {
        let first = self.m.scopes.len();
        for &(lo, hi) in ranges {
            self.m.scopes.push(Scope { lo, hi, vars: 0..0 });
        }
        let mut vars = Vec::new();
        self.block_children(unit, node, &mut vars, nested)?;
        let start = self.m.vars.len() as u32;
        self.m.vars.extend(vars);
        let end = self.m.vars.len() as u32;
        for s in &mut self.m.scopes[first..first + ranges.len()] {
            s.vars = start..end;
        }
        Ok(())
    }

    /// Collect a block's variables into `vars`. A lexical block without an
    /// address range (GCC emits one around a block-scope `static`, for
    /// instance) adds its variables to the enclosing scope.
    fn block_children(
        &mut self,
        unit: &Unit<'a>,
        node: Node<'_, '_, '_, 'a>,
        vars: &mut Vec<Var>,
        nested: &mut Vec<gimli::UnitOffset>,
    ) -> Result<(), DwarfError> {
        let mut children = node.children();
        while let Some(child) = children.next()? {
            let c = child.entry();
            match c.tag() {
                gimli::DW_TAG_formal_parameter | gimli::DW_TAG_variable => {
                    let is_param = c.tag() == gimli::DW_TAG_formal_parameter;
                    if let Some(mut v) = self.var(unit, c, is_param)? {
                        // Valgrind's `parse_var_DIE` puts a `DW_AT_external`
                        // variable at the global scope (level 0) however
                        // deeply it is nested: a block-scope `static` of an
                        // inline function or template (vague linkage, such as
                        // libstdc++'s `_Sp_make_shared_tag::_S_ti()::__tag`)
                        // is one of the old printer's globals, never a local.
                        if !is_param && self.flag(unit, c, gimli::DW_AT_external)? {
                            v.is_static = false;
                            self.m.globals.push(v);
                        } else {
                            vars.push(v);
                        }
                    }
                }
                gimli::DW_TAG_lexical_block => {
                    let r = self.ranges(unit, c)?;
                    if r.is_empty() {
                        self.block_children(unit, child, vars, nested)?;
                    } else {
                        self.block(unit, child, &r, nested)?;
                    }
                }
                gimli::DW_TAG_subprogram => nested.push(c.offset()),
                t if is_type_tag(t) => {
                    self.type_die(unit, child)?;
                }
                // Inlined subroutines (none in user code at -O0) are skipped.
                _ => {}
            }
        }
        Ok(())
    }
}

fn origin(die: &Die<'_, '_, '_>) -> Result<Option<gimli::UnitOffset>, DwarfError> {
    for at in [gimli::DW_AT_specification, gimli::DW_AT_abstract_origin] {
        if let Some(AttributeValue::UnitRef(o)) = die.attr_value(at)? {
            return Ok(Some(o));
        }
    }
    Ok(None)
}

fn is_type_tag(t: gimli::DwTag) -> bool {
    matches!(
        t,
        gimli::DW_TAG_base_type
            | gimli::DW_TAG_unspecified_type
            | gimli::DW_TAG_pointer_type
            | gimli::DW_TAG_ptr_to_member_type
            | gimli::DW_TAG_reference_type
            | gimli::DW_TAG_rvalue_reference_type
            | gimli::DW_TAG_const_type
            | gimli::DW_TAG_volatile_type
            | gimli::DW_TAG_restrict_type
            | gimli::DW_TAG_atomic_type
            | gimli::DW_TAG_typedef
            | gimli::DW_TAG_enumeration_type
            | gimli::DW_TAG_array_type
            | gimli::DW_TAG_structure_type
            | gimli::DW_TAG_class_type
            | gimli::DW_TAG_union_type
            | gimli::DW_TAG_subroutine_type
    )
}

/// `DW_AT_data_member_location`: a constant, or (DWARF 2) a
/// `DW_OP_plus_uconst N` block.
fn member_offset(v: AttributeValue<R<'_>>, enc: gimli::Encoding) -> u64 {
    let expr = match v {
        AttributeValue::Exprloc(e) => e,
        AttributeValue::Block(b) => gimli::Expression(b),
        v => return v.udata_value().unwrap_or(0),
    };
    match decode(expr, enc).as_slice() {
        [Op::PlusUconst(k)] => *k,
        _ => 0,
    }
}

fn decode(expr: gimli::Expression<R<'_>>, enc: gimli::Encoding) -> Ops {
    let mut out = Ops::new();
    let mut ops = expr.operations(enc);
    loop {
        let op = match ops.next() {
            Ok(Some(op)) => op,
            Ok(None) => break,
            Err(_) => {
                out.push(Op::Unsupported);
                break;
            }
        };
        out.push(match op {
            gimli::Operation::Address { address } => Op::Addr(address),
            gimli::Operation::FrameOffset { offset } => Op::Fbreg(offset),
            gimli::Operation::RegisterOffset {
                register, offset, ..
            } => Op::Breg(register.0, offset),
            gimli::Operation::CallFrameCFA => Op::Cfa,
            gimli::Operation::PlusConstant { value } => Op::PlusUconst(value),
            gimli::Operation::Deref {
                size: 8,
                space: false,
                ..
            } => Op::Deref,
            _ => Op::Unsupported,
        });
    }
    out
}
