//! The ELF's initial memory image, for seeding the trace store.
//!
//! The recorder logs stores only (plus, at the first STEP, every line written
//! before `main`, which covers the dynamic loader's relocations), so bytes
//! nobody writes, chiefly `.rodata` string literals, must come from the file.

use super::DwarfError;
use crate::store::Segment;
use object::elf::{
    DT_NEEDED, DT_NULL, R_AARCH64_RELATIVE, R_X86_64_RELATIVE, SHF_ALLOC, SHF_EXECINSTR, SHF_TLS,
};
use object::read::elf::{Dyn, ElfFile64};
use object::{Endianness, Object, ObjectSection, RelocationFlags, SectionFlags, SectionKind};

/// Owned seed bytes at runtime addresses; borrow them with [`Self::segments`].
#[derive(Debug, Clone, Default)]
pub struct SeedImage {
    chunks: Vec<(u64, Vec<u8>)>,
}

impl SeedImage {
    /// For [`crate::Trace::index_with_seed`].
    pub fn segments(&self) -> Vec<Segment<'_>> {
        self.chunks
            .iter()
            .map(|(addr, b)| Segment {
                addr: *addr,
                bytes: b,
            })
            .collect()
    }

    /// Total seeded bytes.
    pub fn len(&self) -> usize {
        self.chunks.iter().map(|c| c.1.len()).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn slot_mut(&mut self, addr: u64) -> Option<&mut [u8]> {
        self.chunks.iter_mut().find_map(|(a, b)| {
            let off = addr.checked_sub(*a)? as usize;
            b.get_mut(off..off.checked_add(8)?)
        })
    }
}

/// The file-backed contents of the data sections a program can point into
/// (see [`seeded`]), plus `.bss` as zeros, at `bias + sh_addr`, with `R_*_RELATIVE` dynamic relocations
/// applied (`bias + addend`) so pointers in `.data` are runtime addresses.
/// `bias` is [`super::DwarfModel::infer_load_bias`]'s result (0 for a
/// non-PIE). Symbol relocations (GOT/PLT) are left as in the file; the
/// loader's real values arrive in the log's first STEP.
pub fn seed_segments(elf: &[u8], bias: u64) -> Result<SeedImage, DwarfError> {
    let obj = object::File::parse(elf)?;
    let mut img = SeedImage::default();
    for s in obj.sections() {
        let SectionFlags::Elf { sh_flags } = s.flags() else {
            continue;
        };
        let alloc = sh_flags & u64::from(SHF_ALLOC) != 0;
        let skip = sh_flags & u64::from(SHF_EXECINSTR | SHF_TLS) != 0;
        if !alloc || skip || s.size() == 0 || !seeded(s.name().unwrap_or("")) {
            continue;
        }
        let bytes = if s.kind() == SectionKind::UninitializedData {
            vec![0; s.size() as usize]
        } else {
            s.data()?.to_vec()
        };
        img.chunks.push((bias.wrapping_add(s.address()), bytes));
    }
    if let Some(relocs) = obj.dynamic_relocations() {
        for (off, r) in relocs {
            let RelocationFlags::Elf { r_type } = r.flags() else {
                continue;
            };
            if r_type != R_AARCH64_RELATIVE && r_type != R_X86_64_RELATIVE {
                continue;
            }
            let Some(slot) = img.slot_mut(bias.wrapping_add(off)) else {
                continue;
            };
            let addend = if r.has_implicit_addend() {
                i64::from_le_bytes(slot[..8].try_into().unwrap())
            } else {
                r.addend()
            };
            slot.copy_from_slice(&bias.wrapping_add_signed(addend).to_le_bytes());
        }
    }
    Ok(img)
}

/// Whether the executable asks the loader for libstdc++. `false` when it
/// cannot be told.
pub fn needs_libstdcxx(elf: &[u8]) -> bool {
    let find = || -> object::Result<bool> {
        let file = ElfFile64::<Endianness>::parse(elf)?;
        let (sections, endian) = (file.elf_section_table(), file.endian());
        let Some((entries, names)) = sections.dynamic(endian, elf)? else {
            return Ok(false);
        };
        let names = sections.strings(endian, elf, names)?;
        Ok(entries
            .iter()
            .take_while(|e| e.tag32(endian) != Some(DT_NULL))
            .filter(|e| e.tag32(endian) == Some(DT_NEEDED))
            .filter_map(|e| e.string(endian, names).ok())
            .any(|name| name.starts_with(b"libstdc++.so")))
    };
    find().unwrap_or(false)
}

/// Sections a valid pointer can target: `.rodata*`, `.data*` (including
/// `.data.rel.ro`), `.bss*`, `.got*`, `.init_array` and `.fini_array`.
/// Loader metadata (`.dynsym`, `.rela.dyn`, `.eh_frame`, ...) stays
/// unmapped, so a garbage pointer into it reads as unmapped, not valid.
fn seeded(name: &str) -> bool {
    [".rodata", ".data", ".bss", ".got"]
        .iter()
        .any(|p| name.starts_with(p))
        || name == ".init_array"
        || name == ".fini_array"
}
