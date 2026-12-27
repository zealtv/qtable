//! A canvas cache that remembers what its drawing was made from, so a canvas redraws only when
//! that changes. The cache lives in a canvas program's `State`, which survives the view being
//! rebuilt every frame; the program asks `refresh` with the key of what it would draw, and only
//! a different key drops the geometry. Whatever the key leaves out (a tick number, a clock)
//! never causes a redraw.
use crate::control::pixels::Cache;
use std::cell::{Cell, RefCell};

pub(crate) struct Cached<K> {
    pub(crate) cache: Cache,
    key: RefCell<Option<K>>,
    rebuilds: Cell<u32>,
}

impl<K> Default for Cached<K> {
    fn default() -> Self {
        Self {
            cache: Cache::new(),
            key: RefCell::new(None),
            rebuilds: Cell::new(0),
        }
    }
}

impl<K: Clone + PartialEq> Cached<K> {
    /// Drops the geometry when `key` differs from the one it was drawn for, so the next `draw`
    /// builds it afresh. Answers whether it did.
    pub(crate) fn refresh(&self, key: &K) -> bool {
        let mut held = self.key.borrow_mut();
        if held.as_ref() == Some(key) {
            return false;
        }
        *held = Some(key.clone());
        self.cache.clear();
        self.rebuilds.set(self.rebuilds.get().wrapping_add(1));
        true
    }

    /// How many times `refresh` has dropped the geometry, the first drawing included: what a
    /// test reads to see that a drawing was rebuilt, or was not.
    #[cfg(test)]
    pub(crate) fn rebuilds(&self) -> u32 {
        self.rebuilds.get()
    }
}
