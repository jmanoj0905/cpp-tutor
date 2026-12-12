//! The decoder registry: built-ins in priority order, with room for the
//! STL decoders (Tasks 9–11) ahead of the generic struct decoder.

use super::aggregate::{ArrayDecoder, StructDecoder};
use super::pointer::PointerDecoder;
use super::scalar::ScalarDecoder;
use super::Decoder;
use crate::dwarf::{DwarfModel, TypeId};

pub struct Registry {
    decoders: Vec<Box<dyn Decoder>>,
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
        }
    }
}

impl Registry {
    /// Adds `d` after the decoders registered so far and ahead of the
    /// built-ins, so it wins over the generic struct decoder.
    pub fn register(&mut self, d: Box<dyn Decoder>) {
        self.decoders.insert(self.generic_struct, d);
        self.generic_struct += 1;
    }

    /// The first decoder that matches `ty`.
    pub fn find(&self, m: &DwarfModel, ty: TypeId) -> Option<usize> {
        self.decoders.iter().position(|d| d.matches(m, ty))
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
