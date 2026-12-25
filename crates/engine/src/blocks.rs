//! Immutable snapshots share complete blocks. After publication, the first
//! append copies at most one partial block.
use std::{ops::Index, sync::Arc};

const SIZE: usize = 1024;

#[derive(Clone)]
pub(crate) struct Blocks<T> {
    chunks: Vec<Arc<Vec<T>>>,
    len: usize,
}

impl<T> Default for Blocks<T> {
    fn default() -> Self {
        Self {
            chunks: Vec::new(),
            len: 0,
        }
    }
}
impl<T> Blocks<T> {
    pub fn len(&self) -> usize {
        self.len
    }
    pub fn get(&self, i: usize) -> Option<&T> {
        (i < self.len).then(|| &self.chunks[i / SIZE][i % SIZE])
    }
    pub fn iter(&self) -> impl Iterator<Item = &T> {
        self.chunks.iter().flat_map(|v| v.iter()).take(self.len)
    }
    pub fn partition_point(&self, mut before: impl FnMut(&T) -> bool) -> usize {
        let (mut lo, mut hi) = (0, self.len);
        while lo < hi {
            let mid = (lo + hi) / 2;
            if before(&self[mid]) {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        lo
    }
    pub fn truncate(&mut self, n: usize) {
        self.len = self.len.min(n);
        self.chunks.truncate(self.len.div_ceil(SIZE));
    }
}
impl<T: Clone> Blocks<T> {
    pub fn push(&mut self, value: T) {
        if self.len.is_multiple_of(SIZE) {
            self.chunks.push(Arc::new(Vec::new()));
        }
        let tail = Arc::make_mut(self.chunks.last_mut().unwrap());
        tail.truncate(self.len % SIZE);
        tail.push(value);
        self.len += 1;
    }
}
impl<T> Index<usize> for Blocks<T> {
    type Output = T;
    fn index(&self, i: usize) -> &T {
        self.get(i).unwrap()
    }
}
