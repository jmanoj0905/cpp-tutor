//! DWARF location expressions: the decoded subset GCC emits at `-O0`, and a
//! small evaluator over replayed memory.
//!
//! Expressions are decoded once at load into [`Op`]s, so evaluation never
//! parses bytes or allocates, and rebasing a PIE only adds to `Addr` operands
//! and location-list ranges.

use crate::memory::{Access, MemoryView};
use smallvec::SmallVec;
use tracelog::Arch;

/// One decoded DWARF operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    /// `DW_OP_addr`: a static address (rebased with the model).
    Addr(u64),
    /// `DW_OP_fbreg`: frame base + offset.
    Fbreg(i64),
    /// `DW_OP_breg<n>` / `DW_OP_bregx`: register `n` (DWARF numbering) + offset.
    Breg(u16, i64),
    /// `DW_OP_call_frame_cfa`.
    Cfa,
    /// `DW_OP_plus_uconst`.
    PlusUconst(u64),
    /// `DW_OP_deref`: replace the top of stack with the 8 bytes it points to.
    Deref,
    /// Anything else (register locations, pieces, arithmetic); evaluation fails.
    Unsupported,
}

pub type Ops = SmallVec<[Op; 2]>;

/// One entry of a location list: `ops` applies for `lo <= pc < hi`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocRange {
    pub lo: u64,
    pub hi: u64,
    pub ops: Ops,
}

/// A variable's (or a frame base's) location.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum LocExpr {
    /// No location.
    #[default]
    None,
    /// A single expression (`exprloc` / DWARF 2 block).
    Ops(Ops),
    /// A location list (`.debug_loc`), e.g. GCC's arm64 frame base.
    List(Box<[LocRange]>),
}

impl LocExpr {
    /// The expression that applies at `pc`.
    pub fn at(&self, pc: u64) -> Option<&[Op]> {
        match self {
            LocExpr::None => None,
            LocExpr::Ops(ops) => Some(ops),
            LocExpr::List(l) => l
                .iter()
                .find(|r| r.lo <= pc && pc < r.hi)
                .map(|r| &r.ops[..]),
        }
    }

    /// Shift every address by `delta` (wrapping; used to rebase a PIE).
    pub(crate) fn rebase(&mut self, delta: u64) {
        let shift = |ops: &mut Ops| {
            for op in ops.iter_mut() {
                if let Op::Addr(a) = op {
                    *a = a.wrapping_add(delta);
                }
            }
        };
        match self {
            LocExpr::None => {}
            LocExpr::Ops(ops) => shift(ops),
            LocExpr::List(l) => {
                for r in l.iter_mut() {
                    r.lo = r.lo.wrapping_add(delta);
                    r.hi = r.hi.wrapping_add(delta);
                    shift(&mut r.ops);
                }
            }
        }
    }
}

/// The registers a location can name, for one frame. Task 5's unwinder fills
/// these per frame; for the innermost frame they are the STEP's ip/sp/fp.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Regs {
    pub arch: Arch,
    pub pc: u64,
    pub sp: u64,
    pub fp: u64,
    /// Canonical frame address, when the unwinder knows it.
    pub cfa: Option<u64>,
    /// The callee-saved register (x19, rbx) in the function's body. GCC
    /// keeps the address of a local that is returned by value there.
    pub saved: Option<u64>,
}

impl Regs {
    /// A DWARF register number's value: sp and fp (x31/x29 on arm64,
    /// rsp/rbp on amd64) and `saved`, which is all
    /// `-O0 -fno-omit-frame-pointer` uses.
    fn reg(&self, r: u16) -> Option<u64> {
        match (self.arch, r) {
            (Arch::Arm64, 31) | (Arch::Amd64, 7) => Some(self.sp),
            (Arch::Arm64, 29) | (Arch::Amd64, 6) => Some(self.fp),
            (Arch::Arm64, 19) | (Arch::Amd64, 3) => self.saved,
            _ => None,
        }
    }
}

/// The address `loc` describes at `regs.pc`. `frame_base` is the enclosing
/// function's `DW_AT_frame_base` (pass [`LocExpr::None`] for statics and
/// globals). A trailing `DW_OP_deref` reads the 8-byte slot, which is how a
/// by-value class parameter passed by hidden reference is located. `None`
/// when an operand is missing, unsupported, or a deref hits unmapped memory.
pub fn eval_location(
    loc: &LocExpr,
    regs: &Regs,
    frame_base: &LocExpr,
    mem: &MemoryView,
) -> Option<u64> {
    eval_ops(loc.at(regs.pc)?, regs, Some(frame_base), mem)
}

fn eval_ops(
    ops: &[Op],
    regs: &Regs,
    frame_base: Option<&LocExpr>,
    mem: &MemoryView,
) -> Option<u64> {
    let mut stack = [0u64; 8];
    let mut n = 0usize;
    for &op in ops {
        let push = match op {
            Op::Addr(a) => Some(a),
            Op::Fbreg(off) => {
                // The frame base must not itself use fbreg.
                let fb = frame_base?.at(regs.pc)?;
                Some(eval_ops(fb, regs, None, mem)?.wrapping_add_signed(off))
            }
            Op::Breg(r, off) => Some(regs.reg(r)?.wrapping_add_signed(off)),
            Op::Cfa => Some(regs.cfa?),
            Op::PlusUconst(k) => {
                let top = stack[..n].last_mut()?;
                *top = top.wrapping_add(k);
                None
            }
            Op::Deref => {
                let top = stack[..n].last_mut()?;
                let mut b = [0u8; 8];
                if mem.read(*top, &mut b) == Access::Unmapped {
                    return None;
                }
                *top = u64::from_le_bytes(b);
                None
            }
            Op::Unsupported => return None,
        };
        if let Some(v) = push {
            *stack.get_mut(n)? = v;
            n += 1;
        }
    }
    n.checked_sub(1).map(|i| stack[i])
}
