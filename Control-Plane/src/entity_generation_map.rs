//! Zero-allocation, pre-allocated generational slot-indexed entity storage
//! designed for 300-player 60Hz simulation ticks.

/// Opaque generational handle referencing a slot in [`EntityGenerationMap`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EntityHandle {
    index: usize,
    generation: u64,
}

impl EntityHandle {
    /// Returns the underlying slot index.
    #[must_use]
    pub const fn index(self) -> usize {
        self.index
    }

    /// Returns the generation counter associated with this handle.
    #[must_use]
    pub const fn generation(self) -> u64 {
        self.generation
    }
}

#[derive(Debug, Clone)]
struct Slot<T> {
    generation: u64,
    value: Option<T>,
}

/// Fixed-capacity generational slot map with zero heap allocations after construction.
#[derive(Debug)]
pub struct EntityGenerationMap<T> {
    slots: Vec<Slot<T>>,
    free_list: Vec<usize>,
    len: usize,
}

impl<T> EntityGenerationMap<T> {
    /// Pre-allocates storage for `cap` entities. No further heap allocations occur
    /// during `insert`, `get`, `get_mut`, `remove`, or `clear`.
    #[must_use]
    pub fn with_capacity(cap: usize) -> Self {
        let mut slots = Vec::with_capacity(cap);
        for _ in 0..cap {
            slots.push(Slot {
                generation: 1,
                value: None,
            });
        }
        let mut free_list = Vec::with_capacity(cap);
        free_list.extend((0..cap).rev());

        Self {
            slots,
            free_list,
            len: 0,
        }
    }

    /// Returns the number of currently occupied entities.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.len
    }

    /// Returns `true` if no entities are currently stored.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Returns the fixed pre-allocated slot capacity.
    #[must_use]
    pub fn capacity(&self) -> usize {
        self.slots.len()
    }

    /// Inserts `val` into a free slot, returning its generational [`EntityHandle`],
    /// or `None` if the map is at full capacity.
    pub fn insert(&mut self, val: T) -> Option<EntityHandle> {
        let index = self.free_list.pop()?;
        let slot = &mut self.slots[index];
        debug_assert!(slot.value.is_none());
        slot.value = Some(val);
        self.len += 1;
        Some(EntityHandle {
            index,
            generation: slot.generation,
        })
    }

    /// Returns a shared reference to the entity if `handle` is still live.
    #[must_use]
    pub fn get(&self, handle: EntityHandle) -> Option<&T> {
        let slot = self.slots.get(handle.index)?;
        if slot.generation == handle.generation {
            slot.value.as_ref()
        } else {
            None
        }
    }

    /// Returns a mutable reference to the entity if `handle` is still live.
    pub fn get_mut(&mut self, handle: EntityHandle) -> Option<&mut T> {
        let slot = self.slots.get_mut(handle.index)?;
        if slot.generation == handle.generation {
            slot.value.as_mut()
        } else {
            None
        }
    }

    /// Removes and returns the entity for `handle`, advancing the slot generation
    /// to reject any stale handles (ABA protection).
    pub fn remove(&mut self, handle: EntityHandle) -> Option<T> {
        let slot = self.slots.get_mut(handle.index)?;
        if slot.generation != handle.generation {
            return None;
        }
        let val = slot.value.take()?;
        slot.generation = slot.generation.wrapping_add(1);
        self.free_list.push(handle.index);
        self.len -= 1;
        Some(val)
    }

    /// Removes all entities and invalidates all outstanding handles without
    /// freeing pre-allocated capacity.
    pub fn clear(&mut self) {
        for (index, slot) in self.slots.iter_mut().enumerate().rev() {
            if let Some(val) = slot.value.take() {
                slot.generation = slot.generation.wrapping_add(1);
                self.free_list.push(index);
                self.len -= 1;
                drop(val);
            }
        }
    }

    /// Iterates over all live `(EntityHandle, &T)` pairs without allocating.
    pub fn iter(&self) -> impl Iterator<Item = (EntityHandle, &T)> {
        self.slots.iter().enumerate().filter_map(|(index, slot)| {
            slot.value.as_ref().map(|val| {
                (
                    EntityHandle {
                        index,
                        generation: slot.generation,
                    },
                    val,
                )
            })
        })
    }

    /// Iterates over all live `(EntityHandle, &mut T)` pairs without allocating.
    pub fn iter_mut(&mut self) -> impl Iterator<Item = (EntityHandle, &mut T)> {
        self.slots
            .iter_mut()
            .enumerate()
            .filter_map(|(index, slot)| {
                let generation = slot.generation;
                slot.value
                    .as_mut()
                    .map(|val| (EntityHandle { index, generation }, val))
            })
    }
}

impl<T: Clone> Clone for EntityGenerationMap<T> {
    fn clone(&self) -> Self {
        let cap = self.slots.len();
        let mut slots = Vec::with_capacity(cap);
        slots.extend_from_slice(&self.slots);

        let mut free_list = Vec::with_capacity(cap);
        free_list.extend_from_slice(&self.free_list);

        Self {
            slots,
            free_list,
            len: self.len,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn insert_get_remove_basic_lifecycle() {
        let mut map = EntityGenerationMap::with_capacity(4);
        assert_eq!(map.capacity(), 4);
        assert_eq!(map.len(), 0);
        assert!(map.is_empty());

        let h1 = map.insert(10_u32).expect("slot available");
        let h2 = map.insert(20_u32).expect("slot available");
        assert_eq!(map.len(), 2);
        assert!(!map.is_empty());
        assert_eq!(map.get(h1), Some(&10));
        assert_eq!(map.get(h2), Some(&20));

        if let Some(v) = map.get_mut(h1) {
            *v = 99;
        }
        assert_eq!(map.get(h1), Some(&99));

        assert_eq!(map.remove(h1), Some(99));
        assert_eq!(map.len(), 1);
        assert_eq!(map.get(h1), None);
        assert_eq!(map.get_mut(h1), None);
        assert_eq!(map.remove(h1), None);
        assert_eq!(map.get(h2), Some(&20));
    }

    #[test]
    fn zero_capacity_rejects_inserts() {
        let mut map: EntityGenerationMap<u32> = EntityGenerationMap::with_capacity(0);
        assert_eq!(map.capacity(), 0);
        assert_eq!(map.len(), 0);
        assert!(map.is_empty());
        assert_eq!(map.insert(42), None);
    }

    #[test]
    fn capacity_limit_and_slot_reuse_with_aba_rejection() {
        let mut map = EntityGenerationMap::with_capacity(2);
        let h1 = map.insert("alpha").unwrap();
        let h2 = map.insert("beta").unwrap();
        assert_eq!(map.insert("gamma"), None);
        assert_eq!(map.len(), 2);

        // Remove h1 and reuse its slot for h3.
        assert_eq!(map.remove(h1), Some("alpha"));
        assert_eq!(map.len(), 1);

        let h3 = map.insert("gamma").unwrap();
        assert_eq!(h3.index(), h1.index());
        assert_ne!(h3.generation(), h1.generation());
        assert_eq!(map.len(), 2);

        // Stale handle h1 must be rejected even though its slot index is now occupied by h3.
        assert_eq!(map.get(h1), None);
        assert_eq!(map.get_mut(h1), None);
        assert_eq!(map.remove(h1), None);

        // Live handles remain valid.
        assert_eq!(map.get(h2), Some(&"beta"));
        assert_eq!(map.get(h3), Some(&"gamma"));
    }

    #[test]
    fn out_of_bounds_handle_is_safely_rejected() {
        let mut big = EntityGenerationMap::with_capacity(10);
        let mut big_handles = Vec::new();
        for i in 0..10_u32 {
            big_handles.push(big.insert(i).unwrap());
        }
        let oob_handle = big_handles[9];

        let mut small: EntityGenerationMap<u32> = EntityGenerationMap::with_capacity(2);
        assert_eq!(small.get(oob_handle), None);
        assert_eq!(small.get_mut(oob_handle), None);
        assert_eq!(small.remove(oob_handle), None);
    }

    #[test]
    fn clear_invalidates_handles_and_preserves_capacity() {
        let mut map = EntityGenerationMap::with_capacity(300);
        let mut handles = Vec::new();
        for i in 0..300_u32 {
            handles.push(map.insert(i).expect("within 300 capacity"));
        }
        assert_eq!(map.len(), 300);
        assert_eq!(map.capacity(), 300);
        assert_eq!(map.insert(300), None);

        let slots_cap_before = map.slots.capacity();
        let free_cap_before = map.free_list.capacity();

        map.clear();
        assert_eq!(map.len(), 0);
        assert!(map.is_empty());
        assert_eq!(map.capacity(), 300);
        assert_eq!(map.slots.capacity(), slots_cap_before);
        assert_eq!(map.free_list.capacity(), free_cap_before);

        // All handles issued prior to clear() must be rejected.
        for h in &handles {
            assert_eq!(map.get(*h), None);
            assert_eq!(map.remove(*h), None);
        }

        // All 300 slots must be reusable without reallocation.
        for i in 0..300_u32 {
            assert!(map.insert(i + 1000).is_some());
        }
        assert_eq!(map.len(), 300);
        assert_eq!(map.slots.capacity(), slots_cap_before);
        assert_eq!(map.free_list.capacity(), free_cap_before);
    }

    #[test]
    fn custom_clone_preserves_full_capacity_when_empty_and_full() {
        // Case 1: Clone when empty.
        let empty_map: EntityGenerationMap<u32> = EntityGenerationMap::with_capacity(16);
        let empty_clone = empty_map.clone();
        assert_eq!(empty_clone.len(), 0);
        assert_eq!(empty_clone.capacity(), 16);
        assert!(empty_clone.slots.capacity() >= 16);
        assert!(empty_clone.free_list.capacity() >= 16);

        // Case 2: Clone when completely full (free_list.len() == 0).
        let mut full_map = EntityGenerationMap::with_capacity(8);
        let mut handles = Vec::new();
        for i in 0..8_u32 {
            handles.push(full_map.insert(i).unwrap());
        }
        assert_eq!(full_map.free_list.len(), 0);

        let mut full_clone = full_map.clone();
        assert_eq!(full_clone.len(), 8);
        assert_eq!(full_clone.capacity(), 8);
        assert!(full_clone.slots.capacity() >= 8);
        assert!(
            full_clone.free_list.capacity() >= 8,
            "cloned free_list must preserve full pre-allocated capacity even when empty"
        );

        let free_cap_before = full_clone.free_list.capacity();
        for h in handles {
            assert!(full_clone.remove(h).is_some());
        }
        assert_eq!(full_clone.len(), 0);
        assert_eq!(full_clone.free_list.capacity(), free_cap_before);
    }

    #[test]
    fn iter_and_iter_mut_visit_only_live_entities() {
        let mut map = EntityGenerationMap::with_capacity(5);
        let h0 = map.insert(1_u32).unwrap();
        let h1 = map.insert(2_u32).unwrap();
        let h2 = map.insert(3_u32).unwrap();
        assert_eq!(map.remove(h1), Some(2));

        for (_h, v) in map.iter_mut() {
            *v *= 10;
        }

        let collected: Vec<(EntityHandle, u32)> = map.iter().map(|(h, v)| (h, *v)).collect();
        assert_eq!(collected, vec![(h0, 10), (h2, 30)]);
    }

    #[test]
    fn clear_drop_panic_preserves_bookkeeping_and_invalidates_handle() {
        use std::panic::{catch_unwind, AssertUnwindSafe};
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;

        struct PanicOnDrop {
            should_panic: Arc<AtomicBool>,
            id: u32,
        }

        impl Drop for PanicOnDrop {
            fn drop(&mut self) {
                if self.should_panic.load(Ordering::SeqCst) {
                    panic!("intentional drop panic for id {}", self.id);
                }
            }
        }

        let flag = Arc::new(AtomicBool::new(true));
        let mut map = EntityGenerationMap::with_capacity(2);
        let h0 = map
            .insert(PanicOnDrop {
                should_panic: Arc::new(AtomicBool::new(false)),
                id: 0,
            })
            .unwrap();
        let h1 = map
            .insert(PanicOnDrop {
                should_panic: Arc::clone(&flag),
                id: 1,
            })
            .unwrap();

        let res = catch_unwind(AssertUnwindSafe(|| {
            map.clear();
        }));
        assert!(res.is_err(), "expected PanicOnDrop to panic during clear()");

        flag.store(false, Ordering::SeqCst);

        assert!(map.get(h1).is_none(), "panicked slot handle must be stale");
        assert_eq!(map.len(), 1);
        assert!(
            map.get(h0).is_some(),
            "unvisited slot h0 must still be live"
        );

        let h_new = map
            .insert(PanicOnDrop {
                should_panic: Arc::new(AtomicBool::new(false)),
                id: 2,
            })
            .expect("freed slot must be reusable after drop panic");
        assert_eq!(h_new.index(), h1.index());
        assert_ne!(h_new.generation(), h1.generation());
        assert!(
            map.get(h1).is_none(),
            "old handle h1 must not alias newly inserted entity"
        );
        assert_eq!(map.get(h_new).unwrap().id, 2);
        assert_eq!(map.len(), 2);
    }
}
