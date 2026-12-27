//! Replayed client memory: 4 KiB pages behind `Arc`, copy-on-write, plus the
//! allocation map.
//!
//! Byte states. A byte is *mapped* or *unmapped*. A mapped byte has data and
//! V-bits (`0xff` defined, `0x00` undefined, anything else partially defined).
//! Unmapped means "no step ever wrote it and no seed covers it" or "it lies in
//! a freed block": reads report [`Access::Unmapped`], copy `0` into the output
//! and report V-bits `0x00`.
//!
//! Pages are created lazily. ALLOC does not materialise pages: a byte on a
//! page that does not exist yet reads as mapped-undefined with data `0` if a
//! live allocation covers it, otherwise as unmapped. A page created later
//! (by a dirty line) copies that state in from the live allocations, so a huge
//! untouched `new int[N]` costs one map entry, not N/1024 pages.

use crate::reads::ReadLogs;
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::sync::Arc;

pub const PAGE_SIZE: usize = 4096;
const PAGE_SHIFT: u32 = 12;
const PAGE_MASK: u64 = PAGE_SIZE as u64 - 1;

#[derive(Clone)]
pub(crate) struct Page {
    data: [u8; PAGE_SIZE],
    vbits: [u8; PAGE_SIZE],
    /// One bit per byte; set = mapped.
    mapped: [u64; PAGE_SIZE / 64],
}

impl Page {
    fn empty() -> Arc<Page> {
        Arc::new(Page {
            data: [0; PAGE_SIZE],
            vbits: [0; PAGE_SIZE],
            mapped: [0; PAGE_SIZE / 64],
        })
    }
    #[inline]
    fn is_mapped(&self, off: usize) -> bool {
        self.mapped[off >> 6] >> (off & 63) & 1 != 0
    }
    fn set_mapped(&mut self, from: usize, to: usize, on: bool) {
        for off in from..to {
            let (w, b) = (off >> 6, off & 63);
            if on {
                self.mapped[w] |= 1 << b;
            } else {
                self.mapped[w] &= !(1 << b);
            }
        }
    }
}

/// One heap block as seen at a step. Dead blocks are kept (with
/// `live == false`) until a later allocation overlaps them, so a dangling
/// pointer can still be attributed to the block it pointed into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Allocation {
    pub base: u64,
    pub size: u64,
    /// FORMAT.md ALLOC kind: 0 malloc, 1 new, 2 new[], 3 realloc.
    pub kind: u8,
    pub live: bool,
    /// Raw step whose events include the first successful free.
    pub freed_raw: Option<u32>,
}

/// Whether a block looks like the pool libstdc++ keeps for throwing when
/// memory runs out (arm64 and amd64 sizes): made before `main`, not the
/// program's. A program's own `malloc` can look the same.
pub(crate) fn like_runtime_pool(kind: u8, size: u64) -> bool {
    kind == 0 && matches!(size, 73728 | 72704)
}

impl Allocation {
    fn runtime_pool(&self) -> bool {
        like_runtime_pool(self.kind, self.size)
    }

    /// Exclusive end; a zero-size block still owns its base address.
    fn end(&self) -> u64 {
        self.base.saturating_add(self.size.max(1))
    }
}

/// Non-overlapping, keyed by base.
#[derive(Debug, Default, Clone)]
pub(crate) struct AllocMap {
    map: BTreeMap<u64, Allocation>,
    /// Live blocks now, and blocks ever made: counted as they come, so a
    /// step never walks the map for them.
    live: u32,
    made: u32,
}

impl AllocMap {
    pub(crate) fn new() -> Self {
        Self::default()
    }
}

impl std::ops::Deref for AllocMap {
    type Target = BTreeMap<u64, Allocation>;
    fn deref(&self) -> &Self::Target {
        &self.map
    }
}

/// Sorted by page number.
pub(crate) type PageVec = Vec<(u64, Arc<Page>)>;

/// Result of [`MemoryView::read`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    /// Every byte mapped and fully defined.
    Ok,
    /// Every byte mapped and fully undefined (V-bits `0x00`).
    Uninit,
    /// Every byte mapped, some not fully defined.
    PartialUninit,
    /// At least one byte unmapped (never seen, or freed).
    Unmapped,
}

/// Result of [`MemoryView::vbits`]. Unmapped bytes count as undefined.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Init {
    Defined,
    Partial,
    Undefined,
}

/// Mutable memory state: a borrowed base page list (a checkpoint) plus an
/// overlay of pages written since. During indexing `base` is empty and the
/// overlay is the whole state.
pub(crate) struct Mem<'b> {
    base: &'b [(u64, Arc<Page>)],
    over: PageVec,
    allocs: Arc<AllocMap>,
}

fn find(v: &[(u64, Arc<Page>)], pn: u64) -> Result<usize, usize> {
    v.binary_search_by_key(&pn, |e| e.0)
}

impl<'b> Mem<'b> {
    pub(crate) fn new(base: &'b [(u64, Arc<Page>)], allocs: Arc<AllocMap>) -> Self {
        Mem {
            base,
            over: Vec::new(),
            allocs,
        }
    }

    pub(crate) fn from_snapshot(over: PageVec, allocs: Arc<AllocMap>) -> Self {
        Self {
            base: &[],
            over,
            allocs,
        }
    }

    pub(crate) fn snapshot(&self) -> (PageVec, Arc<AllocMap>) {
        debug_assert!(self.base.is_empty());
        (self.over.clone(), self.allocs.clone())
    }

    #[inline]
    fn page(&self, pn: u64) -> Option<&Page> {
        if let Ok(i) = find(&self.over, pn) {
            return Some(&self.over[i].1);
        }
        find(self.base, pn).ok().map(|i| &*self.base[i].1)
    }

    /// The live allocation covering `addr`, if any.
    fn live_at(&self, addr: u64) -> Option<&Allocation> {
        let (_, a) = self.allocs.range(..=addr).next_back()?;
        (a.live && addr < a.end()).then_some(a)
    }

    fn page_mut(&mut self, pn: u64) -> &mut Page {
        let i = match find(&self.over, pn) {
            Ok(i) => i,
            Err(i) => {
                let page = match find(self.base, pn) {
                    Ok(j) => self.base[j].1.clone(),
                    Err(_) => self.fresh_page(pn),
                };
                self.over.insert(i, (pn, page));
                i
            }
        };
        Arc::make_mut(&mut self.over[i].1)
    }

    /// A new page carrying the "mapped, undefined, zero" state of every live
    /// allocation that overlaps it.
    fn fresh_page(&self, pn: u64) -> Arc<Page> {
        let mut page = Page::empty();
        let lo = pn << PAGE_SHIFT;
        let hi = lo.saturating_add(PAGE_SIZE as u64);
        let p = Arc::get_mut(&mut page).unwrap();
        // Ends are sorted like bases (no overlap), so stop at the first block
        // that ends at or below the page.
        for (_, a) in self.allocs.range(..hi).rev() {
            if a.end() <= lo {
                break;
            }
            if a.live && a.size > 0 {
                let from = a.base.max(lo) - lo;
                let to = a.base.saturating_add(a.size).min(hi) - lo;
                p.set_mapped(from as usize, to as usize, true);
            }
        }
        page
    }

    /// Write bytes with the given V-bits (or all `fill_v` when `vbits` is None).
    fn write(&mut self, addr: u64, data: &[u8], vbits: Option<&[u8]>, fill_v: u8) {
        let mut done = 0usize;
        while done < data.len() {
            let Some(a) = addr.checked_add(done as u64) else {
                return;
            };
            let off = (a & PAGE_MASK) as usize;
            let n = (PAGE_SIZE - off).min(data.len() - done);
            let p = self.page_mut(a >> PAGE_SHIFT);
            p.data[off..off + n].copy_from_slice(&data[done..done + n]);
            match vbits {
                Some(v) => p.vbits[off..off + n].copy_from_slice(&v[done..done + n]),
                None => p.vbits[off..off + n].fill(fill_v),
            }
            if off & 63 == 0 && n == 64 {
                p.mapped[off >> 6] = !0;
            } else {
                p.set_mapped(off, off + n, true);
            }
            done += n;
        }
    }

    /// One dirty line from the log: address, 64 data bytes, 64 V-bit bytes.
    ///
    /// Lines are 64 bytes but heap blocks are 16-byte aligned, so a line
    /// written for one block can cover a freed neighbour (emitted as zero
    /// data, zero validity). Those bytes stay unmapped: freed memory reads
    /// `Unmapped` whatever later shares its line.
    #[inline]
    pub(crate) fn write_line(&mut self, addr: u64, data: &[u8], vbits: &[u8]) {
        self.write(addr, data, Some(vbits), 0);
        let hi = addr.saturating_add(data.len() as u64);
        // Ends are sorted like bases (no overlap): walk back until a block
        // ends at or below the line. No allocation.
        let allocs = &self.allocs;
        for (_, a) in allocs.range(..hi).rev() {
            if a.base.saturating_add(a.size) <= addr {
                break;
            }
            if a.live || a.size == 0 {
                continue;
            }
            let (lo, end) = (a.base.max(addr), a.base.saturating_add(a.size).min(hi));
            let mut cur = lo;
            while cur < end {
                let pn = cur >> PAGE_SHIFT;
                let pstart = pn << PAGE_SHIFT;
                let pend = pstart.saturating_add(PAGE_SIZE as u64).min(end);
                // write() just put this page in the overlay
                let i = find(&self.over, pn).expect("page written above");
                Arc::make_mut(&mut self.over[i].1).set_mapped(
                    (cur - pstart) as usize,
                    (pend - pstart) as usize,
                    false,
                );
                cur = pend;
            }
        }
    }

    /// Seed bytes: fully defined.
    pub(crate) fn write_defined(&mut self, addr: u64, data: &[u8]) {
        self.write(addr, data, None, 0xff);
    }

    /// Apply `f(page, from, to)` to every *existing* page overlapping
    /// `[lo, hi)`, copying base pages into the overlay first.
    fn for_existing(&mut self, lo: u64, hi: u64, mut f: impl FnMut(&mut Page, usize, usize)) {
        if hi <= lo {
            return;
        }
        let (plo, phi) = (lo >> PAGE_SHIFT, (hi - 1) >> PAGE_SHIFT);
        let base = self.base;
        let s = base.partition_point(|e| e.0 < plo);
        for (pn, _) in base[s..].iter().take_while(|e| e.0 <= phi) {
            self.page_mut(*pn);
        }
        let s = self.over.partition_point(|e| e.0 < plo);
        for (pn, page) in self.over[s..].iter_mut().take_while(|e| e.0 <= phi) {
            let pstart = *pn << PAGE_SHIFT;
            let from = (lo.max(pstart) - pstart) as usize;
            let to = (hi.min(pstart + PAGE_SIZE as u64) - pstart) as usize;
            f(Arc::make_mut(page), from, to);
        }
    }

    /// ALLOC: the block becomes live and its bytes undefined (data unchanged).
    pub(crate) fn alloc(&mut self, addr: u64, size: u64, kind: u8) {
        let a = Allocation {
            base: addr,
            size,
            kind,
            live: true,
            freed_raw: None,
        };
        let allocs = Arc::make_mut(&mut self.allocs);
        // Drop anything the new block overlaps (normally only dead blocks).
        while let Some((&k, x)) = allocs.range(..a.end()).next_back() {
            if x.end() <= a.base {
                break;
            }
            if allocs
                .map
                .remove(&k)
                .is_some_and(|x| x.live && !x.runtime_pool())
            {
                allocs.live -= 1;
            }
        }
        allocs.map.insert(addr, a);
        if !a.runtime_pool() {
            allocs.live += 1;
            allocs.made += 1;
        }
        self.for_existing(addr, addr.saturating_add(size), |p, from, to| {
            p.vbits[from..to].fill(0);
            p.set_mapped(from, to, true);
        });
    }

    /// FREE: the block at `addr` dies and its range becomes unmapped. A free
    /// of an unknown or already dead block is ignored.
    pub(crate) fn free(&mut self, addr: u64, raw: u32) {
        let Some(a) = self.allocs.get(&addr).copied() else {
            return;
        };
        if !a.live {
            return;
        }
        let allocs = Arc::make_mut(&mut self.allocs);
        if !a.runtime_pool() {
            allocs.live -= 1;
        }
        let block = allocs.map.get_mut(&addr).unwrap();
        block.live = false;
        block.freed_raw = Some(raw);
        self.for_existing(a.base, a.base.saturating_add(a.size), |p, from, to| {
            p.set_mapped(from, to, false);
        });
    }

    /// Visit `[addr, addr + len)` as runs of one source each:
    /// `f(out_pos, n, Some((page, page_off)))` for a run on an existing page,
    /// `f(out_pos, n, None)` with `mapped` telling whether a live allocation
    /// covers that page-less run.
    fn visit(&self, addr: u64, len: usize, mut f: impl FnMut(usize, usize, Src<'_>)) {
        let mut pos = 0usize;
        while pos < len {
            let Some(a) = addr.checked_add(pos as u64) else {
                f(pos, len - pos, Src::Unmapped);
                return;
            };
            let off = (a & PAGE_MASK) as usize;
            let n = (PAGE_SIZE - off).min(len - pos);
            match self.page(a >> PAGE_SHIFT) {
                Some(p) => {
                    f(pos, n, Src::Page(p, off));
                    pos += n;
                }
                None => {
                    // Split the page-less run by live allocation coverage.
                    let run_end = a.saturating_add(n as u64);
                    let (src, upto) = match self.live_at(a) {
                        Some(al) if al.size > 0 => {
                            (Src::Alloc, al.base.saturating_add(al.size).min(run_end))
                        }
                        _ => {
                            let next = self
                                .allocs
                                .range(a..run_end)
                                .find(|(_, x)| x.live && x.size > 0)
                                .map_or(run_end, |(k, _)| *k);
                            (Src::Unmapped, next)
                        }
                    };
                    let m = (upto - a).max(1) as usize;
                    f(pos, m, src);
                    pos += m;
                }
            }
        }
    }
}

enum Src<'p> {
    Page(&'p Page, usize),
    Alloc,
    Unmapped,
}

/// Client memory as of one step. Borrows the checkpoint it was built from.
pub struct MemoryView<'t> {
    pub(crate) mem: Mem<'t>,
    pub(crate) has_vbits: bool,
    /// Every byte looked at, while someone wants to know (see
    /// [`crate::reads`]).
    pub(crate) log: Option<Box<RefCell<ReadLogs>>>,
    /// A range that reads as undefined, whatever is there: a variable whose
    /// declaration has not run.
    pub(crate) blank: Cell<(u64, u64)>,
}

impl<'t> MemoryView<'t> {
    #[inline]
    fn is_blank(&self, addr: u64) -> bool {
        let (lo, hi) = self.blank.get();
        lo <= addr && addr < hi
    }

    #[inline]
    pub(crate) fn note(&self, f: impl FnOnce(&mut ReadLogs)) {
        if let Some(log) = &self.log {
            f(&mut log.borrow_mut());
        }
    }

    /// One 64-byte line as it is: data, V-bits, and which bytes are mapped.
    pub(crate) fn line(&self, addr: u64) -> crate::reads::Line {
        let mut out = crate::reads::Line::default();
        self.mem.visit(addr, 64, |pos, n, src| match src {
            Src::Page(p, off) => {
                out.data[pos..pos + n].copy_from_slice(&p.data[off..off + n]);
                for k in 0..n {
                    out.vbits[pos + k] = self.validity(p, off + k);
                    out.mapped |= u64::from(p.is_mapped(off + k)) << (pos + k);
                }
            }
            Src::Alloc => {
                if !self.has_vbits {
                    out.vbits[pos..pos + n].fill(0xff);
                }
                for k in pos..pos + n {
                    out.mapped |= 1 << k;
                }
            }
            Src::Unmapped => {}
        });
        out
    }

    /// Copy `out.len()` bytes from `addr`. Unmapped bytes come back as `0`.
    pub fn read(&self, addr: u64, out: &mut [u8]) -> Access {
        self.note(|l| l.read(addr, out.len()));
        if self.is_blank(addr) {
            out.fill(0);
            return Access::Uninit;
        }
        let (mut unmapped, mut all_def, mut all_undef) = (false, true, true);
        self.mem.visit(addr, out.len(), |pos, n, src| match src {
            Src::Page(p, off) => {
                out[pos..pos + n].copy_from_slice(&p.data[off..off + n]);
                for k in 0..n {
                    if !p.is_mapped(off + k) {
                        out[pos + k] = 0;
                        unmapped = true;
                    } else if self.has_vbits {
                        let v = p.vbits[off + k];
                        all_def &= v == 0xff;
                        all_undef &= v == 0;
                    }
                }
            }
            Src::Alloc => {
                out[pos..pos + n].fill(0);
                all_def &= !self.has_vbits;
            }
            Src::Unmapped => {
                out[pos..pos + n].fill(0);
                unmapped = true;
            }
        });
        if unmapped {
            Access::Unmapped
        } else if all_def {
            Access::Ok
        } else if all_undef {
            Access::Uninit
        } else {
            Access::PartialUninit
        }
    }

    // An allocation can be mapped before any dirty line covers it. A log
    // without validity data treats these bytes like all other mapped bytes.
    fn validity(&self, p: &Page, offset: usize) -> u8 {
        if !p.is_mapped(offset) {
            0
        } else if self.has_vbits {
            p.vbits[offset]
        } else {
            0xff
        }
    }

    /// Raw V-bit bytes for `[addr, addr + out.len())`; `0x00` where unmapped.
    pub fn read_vbits(&self, addr: u64, out: &mut [u8]) {
        self.note(|l| l.read(addr, out.len()));
        if self.is_blank(addr) {
            return out.fill(0);
        }
        self.mem.visit(addr, out.len(), |pos, n, src| match src {
            Src::Page(p, off) => {
                for k in 0..n {
                    out[pos + k] = self.validity(p, off + k);
                }
            }
            Src::Alloc if !self.has_vbits => out[pos..pos + n].fill(0xff),
            Src::Alloc | Src::Unmapped => out[pos..pos + n].fill(0),
        });
    }

    /// Summarise the V-bits of `[addr, addr + len)`; unmapped bytes count as
    /// undefined. An empty range is `Defined`.
    pub fn vbits(&self, addr: u64, len: usize) -> Init {
        self.note(|l| l.read(addr, len));
        if self.is_blank(addr) && len > 0 {
            return Init::Undefined;
        }
        let (mut any_def, mut any_undef) = (false, false);
        self.mem.visit(addr, len, |_, n, src| match src {
            Src::Page(p, off) => {
                for k in off..off + n {
                    let v = self.validity(p, k);
                    any_def |= v == 0xff;
                    any_undef |= v != 0xff;
                    any_def |= v != 0 && v != 0xff;
                }
            }
            Src::Alloc if !self.has_vbits => any_def = true,
            Src::Alloc | Src::Unmapped => any_undef = true,
        });
        match (any_def, any_undef) {
            (_, false) => Init::Defined,
            (true, true) => Init::Partial,
            (false, true) => Init::Undefined,
        }
    }

    /// Live blocks now, and blocks ever made.
    pub fn allocation_counts(&self) -> (u32, u32) {
        (self.mem.allocs.live, self.mem.allocs.made)
    }

    /// The allocation (live or dead) whose range contains `addr`.
    pub fn allocation_at(&self, addr: u64) -> Option<Allocation> {
        let (_, a) = self.mem.allocs.range(..=addr).next_back()?;
        (addr < a.end()).then_some(*a)
    }
}
