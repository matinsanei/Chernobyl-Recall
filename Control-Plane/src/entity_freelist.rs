//! Pre-allocated, O(1), zero-`unsafe`, zero-per-tick-allocation generational
//! entity handle allocator.

/// Default capacity for [`EntityFreelist`].
pub const DEFAULT_ENTITY_CAPACITY: usize = 4096;

/// Generational handle identifying an allocated entity slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EntityHandle {
    pub index: u32,
    pub generation: u32,
}

/// Fixed-capacity generational freelist backed by pre-allocated `Vec`s.
#[derive(Debug)]
pub struct EntityFreelist {
    generations: Vec<u32>,
    free_stack: Vec<u32>,
    alive: Vec<u64>,
    active_count: usize,
}

impl EntityFreelist {
    /// Creates a new freelist with `capacity` pre-allocated slots.
    ///
    /// # Panics
    /// Panics if `capacity` exceeds `u32::MAX as usize`.
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        let cap_u32 = u32::try_from(capacity).expect("EntityFreelist capacity must fit in u32");
        let word_count = capacity.div_ceil(64);
        let mut free_stack = Vec::with_capacity(capacity);
        free_stack.extend((0..cap_u32).rev());
        Self {
            generations: vec![0; capacity],
            free_stack,
            alive: vec![0; word_count],
            active_count: 0,
        }
    }

    /// Allocates an entity slot in O(1) time without heap allocation.
    ///
    /// Returns `None` if all slots are currently in use.
    pub fn allocate(&mut self) -> Option<EntityHandle> {
        let index = self.free_stack.pop()?;
        let idx = index as usize;
        let generation = self.generations[idx];
        self.set_slot_alive(idx, true);
        self.active_count += 1;
        Some(EntityHandle { index, generation })
    }

    /// Frees an entity slot in O(1) time without heap allocation.
    ///
    /// Returns `false` if the handle is out of bounds, already freed (double-free),
    /// or has a stale generation.
    pub fn free(&mut self, handle: EntityHandle) -> bool {
        let idx = handle.index as usize;
        if idx >= self.generations.len() {
            return false;
        }
        if !self.is_slot_alive(idx) || self.generations[idx] != handle.generation {
            return false;
        }
        self.set_slot_alive(idx, false);
        self.generations[idx] = self.generations[idx].wrapping_add(1);
        self.free_stack.push(handle.index);
        self.active_count -= 1;
        true
    }

    /// Returns `true` if `handle` refers to a currently live entity of the matching generation.
    #[must_use]
    pub fn is_alive(&self, handle: EntityHandle) -> bool {
        let idx = handle.index as usize;
        idx < self.generations.len()
            && self.is_slot_alive(idx)
            && self.generations[idx] == handle.generation
    }

    /// Returns the total fixed slot capacity.
    #[must_use]
    pub fn capacity(&self) -> usize {
        self.generations.len()
    }

    /// Returns the number of currently live entities.
    #[must_use]
    pub fn len(&self) -> usize {
        self.active_count
    }

    /// Returns `true` if no entities are currently allocated.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.active_count == 0
    }

    /// Returns the number of free slots remaining.
    #[must_use]
    pub fn available(&self) -> usize {
        self.free_stack.len()
    }

    #[inline]
    fn is_slot_alive(&self, idx: usize) -> bool {
        let word = self.alive[idx / 64];
        let bit = 1_u64 << (idx % 64);
        (word & bit) != 0
    }

    #[inline]
    fn set_slot_alive(&mut self, idx: usize, alive: bool) {
        let word = &mut self.alive[idx / 64];
        let bit = 1_u64 << (idx % 64);
        if alive {
            *word |= bit;
        } else {
            *word &= !bit;
        }
    }
}

impl Clone for EntityFreelist {
    fn clone(&self) -> Self {
        let mut free_stack = Vec::with_capacity(self.capacity());
        free_stack.extend_from_slice(&self.free_stack);
        Self {
            generations: self.generations.clone(),
            free_stack,
            alive: self.alive.clone(),
            active_count: self.active_count,
        }
    }
}

impl Default for EntityFreelist {
    fn default() -> Self {
        Self::new(DEFAULT_ENTITY_CAPACITY)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allocate_and_free_cycle() {
        let mut freelist = EntityFreelist::new(8);
        assert_eq!(freelist.capacity(), 8);
        assert_eq!(freelist.len(), 0);
        assert!(freelist.is_empty());
        assert_eq!(freelist.available(), 8);

        let h1 = freelist.allocate().expect("first allocate should succeed");
        let h2 = freelist.allocate().expect("second allocate should succeed");
        assert_ne!(h1.index, h2.index);
        assert_eq!(freelist.len(), 2);
        assert_eq!(freelist.available(), 6);
        assert!(freelist.is_alive(h1));
        assert!(freelist.is_alive(h2));

        assert!(freelist.free(h1));
        assert!(!freelist.is_alive(h1));
        assert!(freelist.is_alive(h2));
        assert_eq!(freelist.len(), 1);
        assert_eq!(freelist.available(), 7);

        assert!(freelist.free(h2));
        assert!(!freelist.is_alive(h2));
        assert_eq!(freelist.len(), 0);
        assert!(freelist.is_empty());
        assert_eq!(freelist.available(), 8);
    }

    #[test]
    fn stale_generation_rejected_after_slot_reuse() {
        let mut freelist = EntityFreelist::new(1);
        let first = freelist.allocate().expect("slot 0 available");
        assert!(freelist.is_alive(first));
        assert!(freelist.free(first));
        assert!(!freelist.is_alive(first));

        let second = freelist.allocate().expect("slot 0 reused");
        assert_eq!(second.index, first.index);
        assert_ne!(second.generation, first.generation);

        assert!(freelist.is_alive(second));
        assert!(!freelist.is_alive(first));
        assert!(!freelist.free(first));
        assert!(freelist.is_alive(second));
        assert_eq!(freelist.len(), 1);
    }

    #[test]
    fn double_free_rejected() {
        let mut freelist = EntityFreelist::new(4);
        let handle = freelist.allocate().expect("allocate should succeed");
        assert!(freelist.free(handle));
        assert!(!freelist.free(handle));
        assert_eq!(freelist.len(), 0);
        assert_eq!(freelist.available(), 4);
    }

    #[test]
    fn capacity_exhaustion_returns_none() {
        let mut freelist = EntityFreelist::new(4);
        let mut handles = Vec::new();
        for _ in 0..4 {
            handles.push(freelist.allocate().expect("slot should be available"));
        }
        assert_eq!(freelist.len(), 4);
        assert_eq!(freelist.available(), 0);
        assert!(freelist.allocate().is_none());

        assert!(freelist.free(handles[2]));
        let reused = freelist.allocate().expect("freed slot should be reusable");
        assert_eq!(reused.index, handles[2].index);
        assert!(freelist.allocate().is_none());
    }

    #[test]
    fn zero_reallocation_pointer_stability() {
        let mut freelist = EntityFreelist::new(64);
        let gen_ptr = freelist.generations.as_ptr();
        let gen_cap = freelist.generations.capacity();
        let stack_ptr = freelist.free_stack.as_ptr();
        let stack_cap = freelist.free_stack.capacity();
        let alive_ptr = freelist.alive.as_ptr();
        let alive_cap = freelist.alive.capacity();

        let mut active = Vec::with_capacity(64);
        for _ in 0..1_000 {
            while let Some(h) = freelist.allocate() {
                active.push(h);
            }
            for h in active.drain(..) {
                assert!(freelist.free(h));
            }
        }

        assert_eq!(freelist.generations.as_ptr(), gen_ptr);
        assert_eq!(freelist.generations.capacity(), gen_cap);
        assert_eq!(freelist.free_stack.as_ptr(), stack_ptr);
        assert_eq!(freelist.free_stack.capacity(), stack_cap);
        assert_eq!(freelist.alive.as_ptr(), alive_ptr);
        assert_eq!(freelist.alive.capacity(), alive_cap);
    }

    #[test]
    fn out_of_bounds_and_zero_capacity_handles() {
        let mut empty = EntityFreelist::new(0);
        assert_eq!(empty.capacity(), 0);
        assert!(empty.allocate().is_none());
        let bogus = EntityHandle {
            index: 0,
            generation: 0,
        };
        assert!(!empty.is_alive(bogus));
        assert!(!empty.free(bogus));

        let mut small = EntityFreelist::new(2);
        let oob = EntityHandle {
            index: 99,
            generation: 0,
        };
        assert!(!small.is_alive(oob));
        assert!(!small.free(oob));
    }

    #[test]
    fn default_capacity_is_4096() {
        let freelist = EntityFreelist::default();
        assert_eq!(DEFAULT_ENTITY_CAPACITY, 4096);
        assert_eq!(freelist.capacity(), DEFAULT_ENTITY_CAPACITY);
        assert_eq!(freelist.available(), DEFAULT_ENTITY_CAPACITY);
    }

    #[test]
    fn clone_preserves_free_stack_capacity_and_zero_reallocation() {
        // Fully occupied freelist: derived Clone would give free_stack capacity 0.
        let mut full = EntityFreelist::new(8);
        let mut full_handles = Vec::with_capacity(8);
        for _ in 0..8 {
            full_handles.push(full.allocate().expect("slot should be available"));
        }
        assert_eq!(full.available(), 0);

        let mut full_clone = full.clone();
        assert_eq!(full_clone.capacity(), 8);
        assert_eq!(full_clone.len(), 8);
        assert_eq!(full_clone.available(), 0);
        assert!(full_clone.free_stack.capacity() >= full_clone.capacity());
        let full_stack_ptr = full_clone.free_stack.as_ptr();
        let full_stack_cap = full_clone.free_stack.capacity();

        for h in full_handles {
            assert!(full_clone.free(h));
        }
        assert_eq!(full_clone.free_stack.as_ptr(), full_stack_ptr);
        assert_eq!(full_clone.free_stack.capacity(), full_stack_cap);
        assert_eq!(full_clone.available(), 8);

        // Partially occupied freelist: free_stack has 3 items, 5 live handles.
        let mut partial = EntityFreelist::new(8);
        let mut partial_handles = Vec::with_capacity(5);
        for _ in 0..5 {
            partial_handles.push(partial.allocate().expect("slot should be available"));
        }
        let mut partial_clone = partial.clone();
        assert_eq!(partial_clone.len(), 5);
        assert_eq!(partial_clone.available(), 3);
        assert_eq!(partial_clone.free_stack, partial.free_stack);
        assert!(partial_clone.free_stack.capacity() >= partial_clone.capacity());
        let partial_stack_ptr = partial_clone.free_stack.as_ptr();
        let partial_stack_cap = partial_clone.free_stack.capacity();

        for h in partial_handles {
            assert!(partial_clone.free(h));
        }
        assert_eq!(partial_clone.free_stack.as_ptr(), partial_stack_ptr);
        assert_eq!(partial_clone.free_stack.capacity(), partial_stack_cap);
        assert_eq!(partial_clone.available(), 8);
    }
}
