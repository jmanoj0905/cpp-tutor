//! The decoder registry: built-ins in priority order, with room for the
//! STL decoders (Tasks 9–11) ahead of the generic struct decoder.

use super::aggregate::{ArrayDecoder, StructDecoder};
use super::pointer::PointerDecoder;
use super::scalar::ScalarDecoder;
use super::Decoder;
use crate::dwarf::{DwarfModel, TypeId};

pub struct Registry {
    decoders: Vec<Box<dyn Decoder>>,
    /// Unique per registry content: renewed by [`Registry::register`], so
    /// dispatch caches keyed by it go stale exactly when they should.
    id: u64,
    /// Index of the generic struct decoder; [`Registry::register`] inserts
    /// before it.
    generic_struct: usize,
}

impl Default for Registry {
    /// The built-ins: struct/union, array, pointer/reference, then base,
    /// enum and `void` values.
    fn default() -> Self {
        Registry {
            decoders: vec![
                Box::new(StructDecoder),
                Box::new(ArrayDecoder),
                Box::new(PointerDecoder),
                Box::new(ScalarDecoder),
            ],
            generic_struct: 0,
            id: next_id(),
        }
    }
}

fn next_id() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

impl Registry {
    /// Adds `d` after the decoders registered so far and ahead of the
    /// built-ins, so it wins over the generic struct decoder.
    pub fn register(&mut self, d: Box<dyn Decoder>) {
        self.decoders.insert(self.generic_struct, d);
        self.generic_struct += 1;
        self.id = next_id();
    }

    /// Identifies this registry's current decoder list (see the field).
    pub fn id(&self) -> u64 {
        self.id
    }

    /// The first decoder that matches `ty`.
    pub fn find(&self, m: &DwarfModel, ty: TypeId) -> Option<usize> {
        self.decoders.iter().position(|d| d.matches(m, ty))
    }

    /// Whether a value of type `ty` is plain data (see [`Decoder::plain`]).
    pub fn plain(&self, m: &DwarfModel, ty: TypeId) -> bool {
        self.find(m, ty)
            .is_some_and(|i| self.decoders[i].plain(self, m, ty))
    }

    pub fn get(&self, i: usize) -> &dyn Decoder {
        &*self.decoders[i]
    }

    pub fn len(&self) -> usize {
        self.decoders.len()
    }

    pub fn is_empty(&self) -> bool {
        self.decoders.is_empty()
    }
}
