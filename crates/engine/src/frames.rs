//! Call frames at a step: unwinding through the replayed stack, and each
//! frame's variables at resolved addresses.
//!
//! # Usage
//!
//! ```text
//! let syms = Symbols::load(&elf, bias)?;          // once per executable
//! let sites = CallSites::build(&trace, &syms);    // once per trace: O(steps)
//! let frames = frames_at(&trace, &model, &syms, &sites, step, &trace.seek(step));
//! ```
//!
//! [`CallSites`] is a per-step side table (one `u32` per step) that makes the
//! arm64 call-site recovery below O(1); build it once and reuse it for every
//! `frames_at` call on that trace.
//!
//! # Unwinding
//!
//! Every frame is located with the executable's CFI (`.eh_frame`), read once
//! into [`Symbols`]: at a pc it gives the frame's CFA and whether (and where)
//! the caller's FP and return address are saved. In a function body that is
//! the plain frame-pointer chain (`[fp]` and `[fp+8]` on amd64, the
//! `x29`/`x30` pair at `[x29]` on arm64); the CFI matters on the prologue and
//! epilogue steps, which the recorder emits because SP/FP change there.
//!
//! A frame's `fp` (and so its [`FrameId`]) is the value its frame pointer has
//! in the function body: `CFA + saved-FP offset`, which is where `x29`/`rbp`
//! points once the prologue has run. Prologue and epilogue steps therefore
//! keep the body's id, and consecutive steps' frame lists differ only by one
//! push or pop. (Valgrind reported the live register, so the old traces had a
//! transient caller-valued id on those steps, which `vg_to_opt_trace.py`'s
//! continuity filter and `fix_call_frames` then dropped or patched.) A leaf
//! function never sets up a frame record: its `x29` stays the caller's for
//! its whole life, so its id is the caller's FP at its own depth, exactly as
//! today (`sq(int)` at `0x…AB0_1` under `main` at `0x…AB0_0`).
//!
//! On arm64 the return address lives only in `x30` until the prologue's
//! `stp` (one instruction in a non-leaf, the whole function in a leaf), and
//! the log does not carry `x30`. The call site is then recovered from the
//! step history ([`CallSites`] finds the entry step in O(1)): the step just
//! before this invocation's entry step, if it
//! ran in the caller's frame (same FP, SP equal to our CFA, not a `ret`).
//! A caller with no recorded steps (libc's `qsort` calling a user
//! comparator) becomes a `???` frame, and the walk carries on up the FP
//! chain. Frames outside the executable have no CFI and use the FP chain
//! alone.
//!
//! The walk stops after `main`, at a function below `main` by name, at an
//! FP outside the stack or not above the record it was read from, at a zero
//! or unreadable return address, or after [`MAX_FRAMES`] frames.
//!
//! # Names
//!
//! Frame names are today's Valgrind names: the ELF symbol, demangled the way
//! libiberty does (`fib(int)`, `TreeNode::TreeNode(int)`,
//! `dfs(std::vector<int, std::allocator<int> >&, int)`), and `???` when no
//! symbol covers the pc.
//!
//! # Variables
//!
//! Today's order: the innermost lexical block's variables first, then each
//! enclosing block out to the function body, each in declaration order,
//! with function-local statics last, labelled `name (static 0x…)`.
//! Artificial variables (`this`, `__for_range`, `__for_begin`, `__for_end`)
//! are kept: today's traces show them.

use crate::blocks::Blocks;
use crate::dwarf::{eval_location, DwarfError, DwarfModel, FuncId, Place, Regs, Var};
use crate::memory::{Access, MemoryView};
use crate::steps::FrameKey;
use crate::store::{StepInfo, Trace, BLOCK};
use gimli::{
    BaseAddresses, CfaRule, CieOrFde, EhFrame, EndianSlice, LittleEndian, RegisterRule,
    UnwindContext, UnwindSection,
};
use object::{Architecture, Object, ObjectSection, ObjectSymbol, SymbolKind};
use smallvec::SmallVec;
use std::fmt;
use std::sync::Arc;
use tracelog::format::FLAG_RET;
use tracelog::{Arch, LINE_SIZE};

/// Hard cap on the frames of one step.
pub const MAX_FRAMES: usize = 10_000;

/// A frame pointer more than this far above the step's SP is not on the stack.
const MAX_STACK: u64 = 1 << 30;

/// The name of a frame whose pc no symbol covers (Valgrind's placeholder).
pub const UNKNOWN: &str = "???";

/// Valgrind's "below main" functions: the walk stops before them.
const BELOW_MAIN: &[&str] = &["_start", "__libc_start_main", "__libc_start_call_main"];

/// `"0x{FP}_{depth}"` with upper-case hex digits, as Valgrind's `%p` printed
/// the FP and `vg_to_opt_trace.py` suffixed the depth.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FrameId {
    pub fp: u64,
    pub depth: u16,
}

impl fmt::Display for FrameId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "0x{:X}_{}", self.fp, self.depth)
    }
}

/// One variable of a frame.
#[derive(Debug, Clone, Copy)]
pub struct FrameVar<'a> {
    /// `DW_AT_name`.
    pub name: &'a str,
    pub var: &'a Var,
    /// `None` when the location cannot be evaluated here.
    pub addr: Option<u64>,
}

impl<'a> FrameVar<'a> {
    /// Today's display name: `name`, or `name (static 0x…)` for a
    /// function-local static. Formats without allocating.
    pub fn label(&self) -> VarLabel<'a> {
        VarLabel {
            name: self.name,
            static_addr: if self.var.is_static { self.addr } else { None },
        }
    }
}

/// See [`FrameVar::label`].
#[derive(Debug, Clone, Copy)]
pub struct VarLabel<'a> {
    name: &'a str,
    static_addr: Option<u64>,
}

impl fmt::Display for VarLabel<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.static_addr {
            Some(a) => write!(f, "{} (static 0x{:X})", self.name, a),
            None => f.write_str(self.name),
        }
    }
}

/// What the steps of one invocation tell about it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Progress {
    /// The furthest place in the source it has come to since it last went
    /// back, as a loop does: there, the start of the line it went back to.
    pub reached: Place,
    /// See [`Regs::saved`].
    pub saved: Option<u64>,
}

impl Progress {
    /// Whether `var`, which is in scope, has yet to be declared, in this
    /// round of the loop it may be in. False when that is not known. The
    /// variable of a `for` lives on when its loop comes back to that line.
    pub(crate) fn is_before(&self, var: &Var) -> bool {
        let again = var.in_for && self.reached == var.declared.line_start();
        self.reached != Place::UNKNOWN && self.reached <= var.declared && !again
    }
}

#[derive(Debug, Clone)]
pub struct Frame<'a> {
    /// The DWARF function; `None` outside the executable's debug info.
    pub func: Option<FuncId>,
    /// See the module docs; [`UNKNOWN`] when no symbol covers `pc`.
    pub name: &'a str,
    /// The step's line for the innermost frame, the call site's otherwise
    /// (0 when unknown).
    pub line: i32,
    /// The pc used for lookups: the step's ip, or the call site (the
    /// recorded call-site ip, else return address - 4 on arm64, - 1 on amd64).
    pub pc: u64,
    /// The body frame pointer (see the module docs).
    pub fp: u64,
    /// The frame's SP (the step's for the innermost frame); 0 when unknown.
    pub sp: u64,
    pub cfa: Option<u64>,
    /// 0 for the outermost frame (`main`).
    pub depth: u16,
    pub frame_id: FrameId,
    pub progress: Progress,
    pub vars: SmallVec<[FrameVar<'a>; 8]>,
}

impl Frame<'_> {
    /// Whether this is the frame `key` names, at the same place in the code.
    pub(crate) fn is(&self, key: &FrameKey) -> bool {
        let at = key.location;
        (self.frame_id, self.func) == (key.frame_id, key.func)
            && (self.pc, self.sp, self.cfa) == (at.pc, at.sp, at.cfa)
    }
}

// ---- symbols, lines and CFI ----

#[derive(Debug, Clone)]
struct Sym {
    lo: u64,
    hi: u64,
    name: Box<str>,
}

/// One CFA rule row: from `lo` on (within its FDE), CFA = `reg` + `off`.
#[derive(Debug, Clone, Copy)]
struct CfaRow {
    lo: u64,
    /// DWARF register number; `u16::MAX` for an expression rule.
    reg: u16,
    off: i64,
}

/// The CFI of one function, reduced to what unwinding at `-O0` needs.
#[derive(Debug, Clone)]
struct Fde {
    lo: u64,
    hi: u64,
    rows: std::ops::Range<u32>,
    /// (first pc where the caller's FP is saved, offset from the CFA).
    fp_save: Option<(u64, i64)>,
    /// The same for the return address.
    ra_save: Option<(u64, i64)>,
    /// The line of the brace that ends the function.
    end_line: i32,
}

/// The executable's ELF symbols (demangled), line table and CFI, at runtime
/// addresses.
pub struct Symbols {
    arch: Arch,
    syms: Vec<Sym>,
    /// (address, line, column); line 0 ends a sequence.
    lines: Vec<(u64, u32, u16)>,
    fdes: Vec<Fde>,
    rows: Vec<CfaRow>,
}

impl Symbols {
    pub(crate) fn names(&self) -> impl Iterator<Item = &str> {
        self.syms.iter().map(|s| &*s.name)
    }

    /// Read `elf`'s symbols, line table and `.eh_frame`, moved by `bias`
    /// (the run's load bias, as for [`DwarfModel::set_load_bias`]).
    pub fn load(elf: &[u8], bias: u64) -> Result<Symbols, DwarfError> {
        let obj = object::File::parse(elf)?;
        let (arch, fp_reg, ra_reg) = match obj.architecture() {
            Architecture::Aarch64 => (Arch::Arm64, 29u16, 30u16),
            Architecture::X86_64 => (Arch::Amd64, 6, 16),
            _ => return Err(DwarfError::Unsupported("architecture")),
        };

        let mut syms: Vec<Sym> = obj
            .symbols()
            .filter(|s| s.kind() == SymbolKind::Text && s.is_definition() && s.size() > 0)
            .filter_map(|s| {
                let raw = s.name().ok()?;
                let lo = bias.wrapping_add(s.address());
                Some(Sym {
                    lo,
                    hi: lo.wrapping_add(s.size()),
                    name: demangle(raw).into_boxed_str(),
                })
            })
            .collect();
        syms.sort_by_key(|s| s.lo);

        let dwarf =
            gimli::Dwarf::load(|id| -> Result<EndianSlice<'_, LittleEndian>, DwarfError> {
                let data = match obj.section_by_name(id.name()) {
                    Some(s) => s.data()?,
                    None => &[],
                };
                Ok(EndianSlice::new(data, LittleEndian))
            })?;
        let mut lines = Vec::new();
        let mut files = Vec::new();
        let mut units = dwarf.units();
        while let Some(h) = units.next()? {
            let unit = dwarf.unit(h)?;
            let Some(prog) = unit.line_program.clone() else {
                continue;
            };
            let mut rows = prog.rows();
            while let Some((_, row)) = rows.next_row()? {
                let addr = bias.wrapping_add(row.address());
                if row.end_sequence() {
                    lines.push((addr, 0, 0));
                    files.push((addr, 0, 0));
                } else {
                    let l = row.line().map_or(0, |l| l.get()).min(i32::MAX as u64) as u32;
                    let col = match row.column() {
                        gimli::ColumnType::LeftEdge => 0,
                        gimli::ColumnType::Column(c) => c.get().min(u16::MAX as u64) as u16,
                    };
                    lines.push((addr, l, col));
                    files.push((addr, row.file_index(), l));
                }
            }
        }
        // Stable: rows at one address keep program order, and the last wins.
        lines.sort_by_key(|r| r.0);
        files.sort_by_key(|r| r.0);

        let mut fdes = Vec::new();
        let mut rows = Vec::new();
        if let Some(sec) = obj.section_by_name(".eh_frame") {
            let mut eh = EhFrame::new(sec.data()?, LittleEndian);
            if obj.architecture() == Architecture::Aarch64 {
                eh.set_vendor(gimli::Vendor::AArch64);
            }
            let mut bases = BaseAddresses::default().set_eh_frame(sec.address());
            if let Some(text) = obj.section_by_name(".text") {
                bases = bases.set_text(text.address());
            }
            let mut ctx = Box::new(UnwindContext::new());
            let mut entries = eh.entries(&bases);
            while let Some(e) = entries.next()? {
                let CieOrFde::Fde(partial) = e else { continue };
                let first = rows.len();
                let mut one = || -> Result<Fde, gimli::Error> {
                    let fde = partial.parse(EhFrame::cie_from_offset)?;
                    let (mut fp_save, mut ra_save) = (None, None);
                    let mut table = fde.rows(&eh, &bases, &mut ctx)?;
                    while let Some(row) = table.next_row()? {
                        let lo = bias.wrapping_add(row.start_address());
                        let (reg, off) = match row.cfa() {
                            CfaRule::RegisterAndOffset { register, offset } => {
                                (register.0, *offset)
                            }
                            CfaRule::Expression(_) => (u16::MAX, 0),
                        };
                        rows.push(CfaRow { lo, reg, off });
                        if let (None, RegisterRule::Offset(n)) =
                            (fp_save, row.register(gimli::Register(fp_reg)))
                        {
                            fp_save = Some((lo, n));
                        }
                        if let (None, RegisterRule::Offset(n)) =
                            (ra_save, row.register(gimli::Register(ra_reg)))
                        {
                            ra_save = Some((lo, n));
                        }
                    }
                    Ok(Fde {
                        lo: bias.wrapping_add(fde.initial_address()),
                        hi: bias.wrapping_add(fde.end_address()),
                        rows: first as u32..rows.len() as u32,
                        fp_save,
                        ra_save,
                        end_line: 0,
                    })
                };
                // An FDE we cannot evaluate (libc's assembly, say) is skipped:
                // its frames fall back to the plain FP chain.
                match one() {
                    Ok(f) => fdes.push(f),
                    Err(_) => rows.truncate(first),
                }
            }
        }
        fdes.sort_by_key(|f| f.lo);
        for f in &mut fdes {
            // Its last line, but for those of functions put inside it.
            let own = &files[files.partition_point(|r| r.0 < f.lo)..];
            let own = &own[..own.partition_point(|r| r.0 < f.hi)];
            let file = own.first().map(|r| r.1);
            let last = own.iter().filter(|r| Some(r.1) == file).map(|r| r.2).max();
            f.end_line = last.unwrap_or(0) as i32;
        }

        Ok(Symbols {
            arch,
            syms,
            lines,
            fdes,
            rows,
        })
    }

    /// The demangled name of the function symbol covering `pc`.
    pub fn name_at(&self, pc: u64) -> Option<&str> {
        let i = self.syms.partition_point(|s| s.lo <= pc).checked_sub(1)?;
        // Aliases (a constructor's C1/C2) share an address and a demangling.
        let s = &self.syms[i];
        (pc < s.hi).then_some(&*s.name)
    }

    /// The source line of `pc` (any file), from the line table.
    pub fn line_at(&self, pc: u64) -> Option<i32> {
        let i = self.lines.partition_point(|r| r.0 <= pc).checked_sub(1)?;
        match self.lines[i].1 {
            0 => None,
            l => Some(l as i32),
        }
    }

    /// Whether the instruction at `pc` is on `line` only because one before
    /// it is: the line table does not name it.
    fn carried_over(&self, pc: u64, line: i32) -> bool {
        self.lines.binary_search_by_key(&pc, |r| r.0).is_err() && self.line_at(pc) == Some(line)
    }

    fn place_at(&self, pc: u64) -> Place {
        let i = self.lines.partition_point(|r| r.0 <= pc).checked_sub(1);
        i.map_or(Place::UNKNOWN, |i| {
            let (_, line, column) = self.lines[i];
            Place::new(line, column.into())
        })
    }

    /// Where the body of the function at `lo` begins: its parameters are in
    /// their places from there on.
    pub(crate) fn body_start(&self, lo: u64) -> Option<u64> {
        let i = self.lines.partition_point(|r| r.0 <= lo);
        let &(at, line, _) = self.lines.get(i)?;
        (line != 0).then_some(at)
    }

    /// The `[lo, hi)` range of the CFI entry (FDE) covering `pc`: for user
    /// code, its function.
    pub fn cfi_range(&self, pc: u64) -> Option<(u64, u64)> {
        self.fde_at(pc).map(|f| (f.lo, f.hi))
    }

    fn fde_at(&self, pc: u64) -> Option<&Fde> {
        let i = self.fdes.partition_point(|f| f.lo <= pc).checked_sub(1)?;
        let f = &self.fdes[i];
        (pc < f.hi).then_some(f)
    }

    /// The CFA rule in force at `pc` within `fde`.
    fn row_at(&self, fde: &Fde, pc: u64) -> Option<CfaRow> {
        let rows = &self.rows[fde.rows.start as usize..fde.rows.end as usize];
        let i = rows.partition_point(|r| r.lo <= pc).checked_sub(1)?;
        Some(rows[i]).filter(|r| r.reg != u16::MAX)
    }
}

/// libiberty-style demangling of `_Z` names; anything else as is.
fn demangle(raw: &str) -> String {
    if raw.starts_with("_Z") {
        if let Ok(s) = cpp_demangle::Symbol::new(raw.as_bytes()) {
            if let Ok(d) = s.demangle() {
                return d;
            }
        }
    }
    raw.to_string()
}

// ---- unwinding ----

#[derive(Clone, Copy)]
struct RegNums {
    sp: u16,
    fp: u16,
    /// Return address -> a pc inside the call instruction.
    ra_adjust: u64,
}

impl RegNums {
    fn of(arch: Arch) -> RegNums {
        match arch {
            Arch::Arm64 => RegNums {
                sp: 31,
                fp: 29,
                ra_adjust: 4,
            },
            Arch::Amd64 => RegNums {
                sp: 7,
                fp: 6,
                ra_adjust: 1,
            },
        }
    }
}

/// The registers known for the frame being visited.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Cursor {
    /// Lookup pc; 0 when unknown (an unrecorded caller).
    pc: u64,
    /// Exact only for the innermost frame; for a caller, its callee's CFA.
    sp: Option<u64>,
    /// The frame's FP register value.
    fp: u64,
    /// Known line (innermost, or a call site recovered from the history).
    line: Option<i32>,
    innermost: bool,
}

fn read_u64(mem: &MemoryView, addr: u64) -> Option<u64> {
    let mut b = [0u8; 8];
    (mem.read(addr, &mut b) != Access::Unmapped).then(|| u64::from_le_bytes(b))
}

/// Per-trace side table: for each raw step, the entry step of the function
/// invocation it runs in, as far as the steps alone show it. Step `i` whose
/// ip lies in a CFI range `[lo, hi)` has entry `i` if `ip == lo`, else step
/// `i - 1`'s entry when step `i - 1` is in the same range, else none. This is
/// exactly the walk back "while in `[lo, hi)`, until `ip == lo`", computed in
/// one forward pass. It is only consulted while the return address is still
/// register-only (arm64, before the prologue's `stp`, or a whole leaf), when
/// every step back to the entry is in the function.
#[derive(Default, Clone)]
pub struct CallSites {
    entry: Vec<Arc<Vec<u32>>>,
    len: usize,
    previous: Option<(u64, u64, u32)>,
    /// The invocation of each step (an index into `calls`), and how far it
    /// had come then.
    own: Vec<Arc<Vec<(u32, Place)>>>,
    calls: Vec<Arc<Vec<Call>>>,
    n_calls: usize,
    /// The invocations still running, the innermost last.
    open: Vec<Open>,
    /// The last step returned from the innermost one.
    returned: bool,
    /// The callee-saved register now.
    register: Option<u64>,
    /// Steps that are not on the line the log gives them, and theirs: see
    /// [`CallSites::line`].
    lines: Blocks<(u32, i32)>,
}

/// One invocation of a function of the program.
#[derive(Debug, Clone, Copy)]
struct Call {
    /// The function's first instruction.
    lo: u64,
    /// The last step of the recorded invocation that led to it.
    from: u32,
    /// [`Regs::saved`], from the start of its body on.
    saved: Option<u64>,
}

#[derive(Debug, Clone, Copy)]
struct Open {
    call: u32,
    lo: u64,
    /// SP at its first instruction.
    sp: u64,
    last: u32,
    reached: Place,
    /// Where it was last.
    at: Place,
    /// The line it was last on.
    line: i32,
    in_body: bool,
}

impl CallSites {
    const NONE: u32 = u32::MAX;

    pub fn build(trace: &Trace, syms: &Symbols) -> Self {
        let mut sites = Self::default();
        for i in 0..trace.len() {
            sites.push(&trace.step(i), trace.new_saved(i), syms);
        }
        sites
    }

    /// `saved` is the callee-saved register, when this step changed it.
    pub fn push(&mut self, step: &StepInfo, saved: Option<u64>, syms: &Symbols) {
        let ip = step.ip;
        let fde = syms.fde_at(ip);
        let entry = match fde {
            Some(f) if ip == f.lo => self.len as u32,
            Some(f) => match self.previous {
                Some((lo, hi, e)) if lo == f.lo && hi == f.hi => e,
                _ => Self::NONE,
            },
            None => Self::NONE,
        };
        self.previous = fde.map(|f| (f.lo, f.hi, entry));
        self.register = saved.or(self.register);
        let own = fde.map_or((Self::NONE, Place::UNKNOWN), |f| {
            self.run(step, f.lo, f.end_line, syms)
        });
        self.returned = step.flags & FLAG_RET != 0;
        if self.len.is_multiple_of(BLOCK) {
            self.entry.push(Arc::new(Vec::new()));
            self.own.push(Arc::new(Vec::new()));
        }
        Arc::make_mut(self.own.last_mut().unwrap()).push(own);
        Arc::make_mut(self.entry.last_mut().unwrap()).push(entry);
        self.len += 1;
    }

    /// Finds the invocation that `step` of the function at `lo` belongs to.
    fn run(&mut self, step: &StepInfo, lo: u64, end_line: i32, syms: &Symbols) -> (u32, Place) {
        let now = self.len as u32;
        let returned = std::mem::take(&mut self.returned);
        if returned {
            self.open.pop();
        }
        let enters = step.ip == lo;
        while self.open.last().is_some_and(|o| o.sp < step.sp) {
            self.open.pop();
        }
        // An exception or a longjmp leaves calls without returning from them.
        if !enters && !returned {
            if let Some(i) = self.open.iter().rposition(|o| o.lo == lo) {
                self.open.truncate(i + 1);
            }
        }
        // A function without a prologue can jump to its first instruction.
        let again = |o: &Open| o.lo == lo && (!enters || o.sp == step.sp);
        if !self.open.last().is_some_and(again) {
            if self.n_calls.is_multiple_of(BLOCK) {
                self.calls.push(Arc::new(Vec::new()));
            }
            Arc::make_mut(self.calls.last_mut().unwrap()).push(Call {
                lo,
                from: self.open.last().map_or(Self::NONE, |o| o.last),
                saved: None,
            });
            self.open.push(Open {
                call: self.n_calls as u32,
                lo,
                // The first step of a call that library code makes again is
                // not recorded: it looks like the last one of the call before.
                sp: match enters {
                    true => step.sp,
                    false => cfa_of(step, syms).unwrap_or(step.sp),
                },
                last: now,
                // How far any other that is found halfway has come is not known.
                reached: if enters || returned {
                    Place::UNKNOWN
                } else {
                    Place::END
                },
                at: Place::UNKNOWN,
                line: step.line,
                in_body: false,
            });
            self.n_calls += 1;
        }
        let o = self.open.last_mut().unwrap();
        o.last = now;
        // Every way out of a function leads to its last brace.
        if step.line != o.line
            && step.line != end_line
            && !enters
            && syms.carried_over(step.ip, step.line)
        {
            self.lines.push((now, o.line));
            return (o.call, o.reached);
        }
        o.line = step.line;
        let at = syms.place_at(step.ip);
        if at != Place::UNKNOWN {
            o.reached = match at < o.at && o.reached != Place::END {
                true => at.line_start(),
                false => o.reached.max(at),
            };
            o.at = at;
        }
        if !o.in_body && syms.body_start(lo).is_none_or(|b| step.ip >= b) {
            o.in_body = true;
            if self.register.is_some() {
                let call = o.call as usize;
                Arc::make_mut(&mut self.calls[call / BLOCK])[call % BLOCK].saved = self.register;
            }
        }
        (o.call, o.reached)
    }

    /// The line of step `i`, for which the log has `line`. GCC does not say
    /// what line some instructions are of (on amd64, those that make an
    /// allocator), and the debugger's reading is the line of whatever stands
    /// before them, such as a `return` that a jump has just gone around. Such
    /// a step is still on the line it came from.
    pub(crate) fn line(&self, i: usize, line: i32) -> i32 {
        let (mut lo, mut hi) = (0, self.lines.len());
        while lo < hi {
            let mid = (lo + hi) / 2;
            match self.lines[mid] {
                (at, line) if at as usize == i => return line,
                (at, _) if (at as usize) < i => lo = mid + 1,
                _ => hi = mid,
            }
        }
        line
    }

    /// The progress of the invocation running at `step`, its function, and
    /// the last step of the one that led to it.
    fn own(&self, step: usize) -> Option<(Progress, u64, Option<usize>)> {
        let (call, reached) = *self.own.get(step / BLOCK)?.get(step % BLOCK)?;
        let call = call as usize;
        let c = self.calls.get(call / BLOCK)?.get(call % BLOCK)?;
        let progress = Progress {
            reached,
            saved: c.saved,
        };
        Some((
            progress,
            c.lo,
            (c.from != Self::NONE).then_some(c.from as usize),
        ))
    }

    pub fn storage_bytes(&self) -> usize {
        let blocks = |n: usize, item: usize| n * (item + size_of::<Vec<u32>>());
        blocks(self.own.len(), BLOCK * size_of::<(u32, Place)>())
            + blocks(self.calls.len(), BLOCK * size_of::<Call>())
            + self.open.capacity() * size_of::<Open>()
            + self
                .entry
                .iter()
                .map(|v| {
                    v.capacity() * size_of::<u32>() + size_of::<Vec<u32>>() + 2 * size_of::<usize>()
                })
                .sum::<usize>()
            + self.entry.capacity() * size_of::<Arc<Vec<u32>>>()
    }

    /// The entry step of the invocation running at `step` (see the type docs).
    pub fn entry(&self, step: usize) -> Option<usize> {
        match *self.entry.get(step / BLOCK)?.get(step % BLOCK)? {
            Self::NONE => None,
            e => Some(e as usize),
        }
    }
}

/// Where the stack was when the function running at `step` was called: the
/// same at every step of one invocation, lower for a call it makes.
fn innermost_cfa(trace: &Trace, syms: &Symbols, step: usize) -> Option<u64> {
    cfa_of(&trace.step(step), syms)
}

fn cfa_of(s: &StepInfo, syms: &Symbols) -> Option<u64> {
    let rn = RegNums::of(syms.arch);
    let row = syms.row_at(syms.fde_at(s.ip)?, s.ip)?;
    let base = match row.reg {
        x if x == rn.sp => s.sp,
        x if x == rn.fp => s.fp,
        _ => return None,
    };
    Some(base.wrapping_add_signed(row.off))
}

/// Whether the invocation running at `step` began after step `since`: an
/// earlier one, of the same function at the same place on the stack, returned
/// in between. A call the function made to itself is lower on the stack.
pub(crate) fn called_again(trace: &Trace, syms: &Symbols, since: usize, step: usize) -> bool {
    let function = |i: usize| syms.fde_at(trace.step(i).ip).map(|f| f.lo);
    (since..step).rev().any(|i| {
        trace.step(i).flags & FLAG_RET != 0
            && function(i).is_some_and(|f| function(step) == Some(f))
            && innermost_cfa(trace, syms, i)
                .is_some_and(|cfa| innermost_cfa(trace, syms, step) == Some(cfa))
    })
}

/// The first step of the invocation running at `step` with its parameters in
/// place and its body not begun, or as soon after as was recorded: one
/// after `before` and up to `last`.
pub(crate) fn body_step(
    trace: &Trace,
    syms: &Symbols,
    before: Option<usize>,
    step: usize,
    last: usize,
) -> Option<usize> {
    /// Steps of the calls it makes before its own next one.
    const FAR: usize = 4096;
    let fde = syms.fde_at(trace.step(step).ip)?;
    let body = syms.body_start(fde.lo)?;
    let cfa = innermost_cfa(trace, syms, step)?;
    let own = |i: usize| {
        (fde.lo..fde.hi).contains(&trace.step(i).ip) && innermost_cfa(trace, syms, i) == Some(cfa)
    };
    let first = before.map_or(0, |b| b + 1);
    let from = (first..step)
        .rev()
        .take(FAR)
        .take_while(|&i| own(i) && trace.step(i).flags & FLAG_RET == 0)
        .last()
        .unwrap_or(step);
    (from..=last.min(from + FAR)).find(|&i| trace.step(i).ip >= body && own(i))
}

/// What a walk up the stack reports, innermost frame first.
trait Walk<'a> {
    fn frame(&mut self, key: FrameKey<'a>, regs: Regs);
    /// Whether the frame at `cur` and all outside it are known: stop here.
    fn known(&mut self, _cur: &Cursor) -> bool {
        false
    }
    /// The walk went from the last reported frame to its caller through
    /// `value` at `addr`.
    fn followed(&mut self, _addr: u64, _value: u64) {}
}

struct Collect<F, T>(F, SmallVec<[T; 16]>);
impl<'a, T, F: FnMut(FrameKey<'a>, Regs) -> T> Walk<'a> for Collect<F, T> {
    fn frame(&mut self, key: FrameKey<'a>, regs: Regs) {
        self.1.push((self.0)(key, regs));
    }
}

/// [`frame_keys_at`] of one raw step after another. Only the frames whose
/// registers or saved return path changed are walked again, so a step costs
/// the same however deep the recursion.
#[derive(Default)]
pub struct FrameWalk<'a> {
    /// Outermost first, like `at`.
    keys: Vec<FrameKey<'a>>,
    at: Vec<Cursor>,
    /// The saved registers the walk went through: address, value, and the
    /// index of the frame they led out of. Addresses fall.
    saved: Vec<(u64, u64, u32)>,
    next: usize,
    /// The walk reached `main` in at most [`MAX_FRAMES`] frames.
    complete: bool,
    /// Frames `..valid` still hold at the step being walked.
    valid: usize,
    /// The part walked again, innermost first.
    fresh: Vec<(FrameKey<'a>, Cursor)>,
    fresh_saved: Vec<(u64, u64, u32)>,
    pending: Option<Cursor>,
    kept: usize,
}

impl<'a> Walk<'a> for FrameWalk<'a> {
    fn frame(&mut self, key: FrameKey<'a>, _: Regs) {
        let at = self.pending.take().unwrap();
        self.fresh.push((key, at));
    }
    fn known(&mut self, cur: &Cursor) -> bool {
        // Frame pointers fall from the outermost frame in.
        let j = self.at[..self.valid].partition_point(|c| c.fp > cur.fp);
        // The innermost frame's caller can come from the history, not memory.
        if !cur.innermost && j < self.valid && self.at[j] == *cur {
            self.kept = j + 1;
            return true;
        }
        self.pending = Some(*cur);
        false
    }
    fn followed(&mut self, addr: u64, value: u64) {
        let i = self.fresh.len() as u32;
        self.fresh_saved.push((addr, value, i));
    }
}

impl<'a> FrameWalk<'a> {
    /// The frames at `raw`, outermost first, and how many of the outermost
    /// are the very ones of the previous call.
    pub fn at(
        &mut self,
        trace: &Trace<'_>,
        model: &'a DwarfModel,
        syms: &'a Symbols,
        sites: &CallSites,
        raw: usize,
        mem: &MemoryView<'_>,
    ) -> (&[FrameKey<'a>], usize) {
        self.valid = self.still_valid(trace, raw, mem);
        self.next = raw + 1;
        let mut ended = self.walk(trace, model, syms, sites, raw, mem);
        if self.kept + self.fresh.len() > MAX_FRAMES {
            // The frames cut off are the outermost.
            self.valid = 0;
            ended = self.walk(trace, model, syms, sites, raw, mem);
        }

        let kept = self.kept;
        let total = kept + self.fresh.len();
        self.keys.truncate(kept);
        self.at.truncate(kept);
        // The innermost kept frame's own way out is kept with it.
        let from = self.saved.partition_point(|s| (s.2 as usize) < kept);
        self.saved.truncate(from);
        for (i, (mut key, at)) in self.fresh.drain(..).rev().enumerate() {
            key.frame_id.depth = (kept + i) as u16;
            self.keys.push(key);
            self.at.push(at);
        }
        for (addr, value, i) in self.fresh_saved.drain(..).rev() {
            self.saved.push((addr, value, (total - i as usize) as u32));
        }
        self.complete = ended
            && self.saved[from.saturating_sub(1)..]
                .windows(2)
                .all(|w| w[0].0 > w[1].0)
            && self.at[kept.saturating_sub(1)..]
                .windows(2)
                .all(|w| w[0].fp >= w[1].fp);
        (&self.keys, kept)
    }

    fn walk(
        &mut self,
        trace: &Trace<'_>,
        model: &'a DwarfModel,
        syms: &'a Symbols,
        sites: &CallSites,
        raw: usize,
        mem: &MemoryView<'_>,
    ) -> bool {
        self.kept = 0;
        self.fresh.clear();
        self.fresh_saved.clear();
        unwind(trace, model, syms, sites, raw, mem, MAX_FRAMES, self)
    }

    /// How many of the outermost frames a walk at `raw` would find again,
    /// were it to reach them.
    fn still_valid(&self, trace: &Trace<'_>, raw: usize, mem: &MemoryView<'_>) -> usize {
        let sp = trace.step(raw).sp;
        let reach = |c: &Cursor| c.fp >= sp && c.fp - sp < MAX_STACK;
        if !self.complete || raw != self.next || !self.at.first().is_some_and(reach) {
            return 0;
        }
        let mut valid = self.at.len();
        for &line in trace.dirty_lines(raw) {
            // Saved registers with any byte in the line.
            let end = line + LINE_SIZE as u64;
            let lo = self.saved.partition_point(|s| s.0 >= end);
            for &(addr, value, i) in &self.saved[lo..] {
                if addr + 8 <= line {
                    break;
                }
                if read_u64(mem, addr) != Some(value) {
                    valid = valid.min(i as usize);
                }
            }
        }
        valid
    }
}

/// Same outermost-first identities as frames_at, without evaluating locations.
pub fn frame_keys_at<'a>(
    trace: &Trace<'_>,
    model: &'a DwarfModel,
    syms: &'a Symbols,
    sites: &CallSites,
    raw: usize,
    mem: &MemoryView<'_>,
) -> SmallVec<[FrameKey<'a>; 16]> {
    let mut walk = Collect(|key, _| key, SmallVec::new());
    unwind(trace, model, syms, sites, raw, mem, MAX_FRAMES, &mut walk);
    let mut out = walk.1;
    out.reverse();
    for (d, key) in out.iter_mut().enumerate() {
        key.frame_id.depth = d as u16;
    }
    out
}

/// The frames at raw step `step` (`< trace.len()`), outermost (`main`) first.
/// `sites` is [`CallSites::build`] of the same `trace` and `syms`; `mem` is
/// `trace.seek(step)`. See the module docs.
pub fn frames_at<'a>(
    trace: &Trace,
    model: &'a DwarfModel,
    syms: &'a Symbols,
    sites: &CallSites,
    step: usize,
    mem: &MemoryView,
) -> SmallVec<[Frame<'a>; 16]> {
    innermost(trace, model, syms, sites, step, mem, MAX_FRAMES, None)
}

/// The innermost `n` of [`frames_at`], the outermost of them first, or all
/// of them when there are fewer. `depth` is how many frames the step has:
/// they are numbered from the outermost, which this need not reach. It must
/// be the real count, or every number is wrong. It costs what `n` frames
/// cost, however deep the stack.
#[allow(clippy::too_many_arguments)]
pub fn frames_at_most<'a>(
    trace: &Trace,
    model: &'a DwarfModel,
    syms: &'a Symbols,
    sites: &CallSites,
    step: usize,
    mem: &MemoryView,
    n: usize,
    depth: usize,
) -> SmallVec<[Frame<'a>; 16]> {
    innermost(trace, model, syms, sites, step, mem, n, Some(depth))
}

/// The active frame alone, at `depth`: enough to read a callee's arguments.
pub(crate) fn innermost_at<'a>(
    trace: &Trace,
    model: &'a DwarfModel,
    syms: &'a Symbols,
    sites: &CallSites,
    step: usize,
    mem: &MemoryView,
    depth: u16,
) -> Option<Frame<'a>> {
    let count = depth as usize + 1;
    frames_at_most(trace, model, syms, sites, step, mem, 1, count).pop()
}

/// The innermost `n` frames, numbered as the last of `depth`. `None`: the
/// walk goes to the outermost frame, so what it finds is the depth.
#[allow(clippy::too_many_arguments)]
fn innermost<'a>(
    trace: &Trace,
    model: &'a DwarfModel,
    syms: &'a Symbols,
    sites: &CallSites,
    step: usize,
    mem: &MemoryView,
    n: usize,
    depth: Option<usize>,
) -> SmallVec<[Frame<'a>; 16]> {
    let mut found = 0;
    let one = |key, regs| {
        // Where a frame's variables are, and who called it, is its own.
        mem.note(|l| l.frame_from_top(found));
        found += 1;
        resolve(key, regs, model, mem)
    };
    let mut walk = Collect(one, SmallVec::new());
    // The walk checks its limit after a frame, so it cannot find none.
    if n > 0 {
        unwind(trace, model, syms, sites, step, mem, n, &mut walk);
    }
    let mut out = walk.1;
    out.reverse();
    debug_assert!(depth.is_none_or(|d| d >= out.len()), "{depth:?} frames");
    let first = depth.map_or(0, |d| d - out.len());
    for (d, f) in (first..).zip(out.iter_mut()) {
        f.depth = d as u16;
        f.frame_id.depth = d as u16;
    }
    out
}

pub(crate) fn resolve<'a>(
    key: FrameKey<'a>,
    regs: Regs,
    model: &'a DwarfModel,
    mem: &MemoryView,
) -> Frame<'a> {
    let mut vars = SmallVec::new();
    if let Some(f) = key.func {
        let frame_base = &model.func(f).frame_base;
        // Valgrind listed the stack variables, then the statics.
        for statics in [false, true] {
            for scope in model.scopes_at(f, regs.pc).rev() {
                for v in scope.iter().filter(|v| v.is_static == statics) {
                    vars.push(FrameVar {
                        name: model.name(v.name),
                        var: v,
                        addr: eval_location(&v.loc, &regs, frame_base, mem),
                    });
                }
            }
        }
    }

    Frame {
        func: key.func,
        name: key.name,
        line: key.line,
        pc: regs.pc,
        fp: key.frame_id.fp,
        sp: regs.sp,
        cfa: regs.cfa,
        depth: 0,
        frame_id: key.frame_id,
        progress: key.location.progress,
        vars,
    }
}

/// Innermost first. The caller assigns depths once the stack size is known.
/// Whether the walk ended at `main`, or at frames `walk` knows.
#[allow(clippy::too_many_arguments)]
fn unwind<'a>(
    trace: &Trace,
    model: &'a DwarfModel,
    syms: &'a Symbols,
    sites: &CallSites,
    step: usize,
    mem: &MemoryView,
    limit: usize,
    walk: &mut impl Walk<'a>,
) -> bool {
    let s = trace.step(step);
    let rn = RegNums::of(trace.arch());
    let on_stack = |fp: u64| fp >= s.sp && fp - s.sp < MAX_STACK && fp.is_multiple_of(8);
    let mut count = 0;
    // The last step the frame at `cur` ran itself, if it was recorded.
    let mut own = Some(step);
    let mut cur = Cursor {
        pc: s.ip,
        sp: Some(s.sp),
        fp: s.fp,
        line: Some(sites.line(step, s.line)),
        innermost: true,
    };

    loop {
        if walk.known(&cur) {
            return true;
        }
        let pc = cur.pc;
        let name = if pc == 0 {
            UNKNOWN
        } else {
            syms.name_at(pc).unwrap_or(UNKNOWN)
        };
        if BELOW_MAIN.contains(&name) {
            break;
        }
        let fde = if pc == 0 { None } else { syms.fde_at(pc) };
        let row = fde.and_then(|f| syms.row_at(f, pc));

        // The CFA: from the rule in force for the innermost frame; from the
        // frame record for a caller (it sits at its call site, in its body).
        let rule_cfa = |sp: Option<u64>, fp: u64| {
            let r = row?;
            let base = match r.reg {
                x if x == rn.sp => sp?,
                x if x == rn.fp => fp,
                _ => return None,
            };
            Some(base.wrapping_add_signed(r.off))
        };
        let cfa = match fde.and_then(|f| f.fp_save) {
            Some((_, off)) if !cur.innermost => {
                Some(cur.fp.wrapping_add_signed(off.wrapping_neg()))
            }
            _ => rule_cfa(cur.sp, cur.fp),
        };
        // A caller's SP: from the CFA when the rule is SP-based (arm64
        // bodies), else its callee's CFA (SP just before the call).
        let sp = match (cur.innermost, row, cfa) {
            (true, _, _) => cur.sp,
            (false, Some(r), Some(c)) if r.reg == rn.sp => {
                Some(c.wrapping_add_signed(r.off.wrapping_neg()))
            }
            _ => cur.sp,
        };
        let body_fp = match (fde.and_then(|f| f.fp_save), cfa) {
            (Some((_, off)), Some(c)) => c.wrapping_add_signed(off),
            _ => cur.fp,
        };

        // Frames of code that isn't recorded are between those that are.
        let progress = match own.and_then(|i| sites.own(i)) {
            Some((p, lo, from)) if fde.is_some_and(|f| f.lo == lo) => {
                own = from;
                p
            }
            _ => Progress::default(),
        };
        let func = if pc == 0 { None } else { model.function_at(pc) };
        let key = FrameKey {
            location: crate::steps::FrameLocation {
                pc,
                sp: sp.unwrap_or(0),
                cfa,
                progress,
            },
            func,
            name,
            line: cur.line.or_else(|| syms.line_at(pc)).unwrap_or(0),
            frame_id: FrameId {
                fp: body_fp,
                depth: 0,
            },
        };
        let regs = Regs {
            arch: trace.arch(),
            pc,
            sp: sp.unwrap_or(0),
            fp: cur.fp,
            cfa,
            saved: progress.saved,
        };
        walk.frame(key, regs);
        count += 1;
        if name == "main" {
            return true;
        }
        if count == limit {
            break;
        }

        // ---- the caller ----
        let (caller_fp, ra, caller_sp) = match (fde, cfa) {
            (Some(f), Some(cfa)) => {
                let caller_fp = match f.fp_save {
                    Some((from, off)) if pc >= from => {
                        let slot = cfa.wrapping_add_signed(off);
                        match read_u64(mem, slot) {
                            Some(v) if v > slot => {
                                walk.followed(slot, v);
                                v
                            }
                            _ => break,
                        }
                    }
                    _ => cur.fp,
                };
                let ra = match f.ra_save {
                    Some((from, off)) if pc >= from => {
                        let slot = cfa.wrapping_add_signed(off);
                        match read_u64(mem, slot) {
                            Some(v) => {
                                walk.followed(slot, v);
                                Some(v)
                            }
                            None => break,
                        }
                    }
                    _ => None,
                };
                (caller_fp, ra, Some(cfa))
            }
            // No CFI: the plain frame-pointer chain.
            _ => {
                if !on_stack(cur.fp) {
                    break;
                }
                match (read_u64(mem, cur.fp), read_u64(mem, cur.fp + 8)) {
                    (Some(next), Some(ra)) if next > cur.fp => {
                        walk.followed(cur.fp, next);
                        walk.followed(cur.fp + 8, ra);
                        (next, Some(ra), None)
                    }
                    _ => break,
                }
            }
        };
        // Only the innermost frame (a leaf, or mid-prologue) shares its
        // caller's FP; above it the chain must climb.
        if !on_stack(caller_fp) || (!cur.innermost && caller_fp <= cur.fp) {
            break;
        }
        let next = match ra {
            Some(0) => break,
            Some(ra) => Cursor {
                pc: ra.wrapping_sub(rn.ra_adjust),
                sp: caller_sp,
                fp: caller_fp,
                line: None,
                innermost: false,
            },
            // arm64: the return address is still in x30.
            None => {
                let site = match (cur.innermost, fde, caller_sp) {
                    (true, Some(_), Some(cfa)) => call_site(trace, sites, step, caller_fp, cfa),
                    _ => None,
                };
                match site {
                    Some((pc, line)) => Cursor {
                        pc,
                        sp: caller_sp,
                        fp: caller_fp,
                        line: Some(line),
                        innermost: false,
                    },
                    // An unrecorded caller: keep its place, walk on by FP.
                    None if cur.innermost => Cursor {
                        pc: 0,
                        sp: caller_sp,
                        fp: caller_fp,
                        line: None,
                        innermost: false,
                    },
                    None => break,
                }
            }
        };
        cur = next;
    }

    false
}

/// The call site of the invocation running at `step`, from the history: the
/// step just before this invocation's entry step ([`CallSites`]), when it ran
/// in the caller's frame (FP `caller_fp`, SP `cfa` as at an arm64 `bl`) and
/// is not a `ret` (the previous invocation's last step, when an unrecorded
/// caller calls the function again). Returns that step's (ip, line).
fn call_site(
    trace: &Trace,
    sites: &CallSites,
    step: usize,
    caller_fp: u64,
    cfa: u64,
) -> Option<(u64, i32)> {
    let i = sites.entry(step)?.checked_sub(1)?;
    let c = trace.step(i);
    let line = sites.line(i, c.line);
    (c.fp == caller_fp && c.sp == cfa && c.flags & FLAG_RET == 0).then_some((c.ip, line))
}
