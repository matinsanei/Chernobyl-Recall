//! Pre-allocated fixed-capacity player slot table with generation counters.
//!
//! Designed for zero per-tick heap allocations in the 60 Hz lobby loop
//! (up to `MAX_LOBBY_SLOTS = 300` concurrent players) while preventing ABA
//! stale-handle bugs when slots are freed and reused.

/// Default maximum number of player slots in a single lobby instance.
pub const MAX_LOBBY_SLOTS: usize = 300;

/// Generational handle referencing an occupied slot in [`PlayerSlotTable`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SlotHandle {
    pub index: u16,
    pub generation: u32,
}

#[derive(Debug)]
struct SlotEntry<T> {
    generation: u32,
    value: Option<T>,
}

/// Fixed-capacity, pre-allocated slot table with O(1) insert/get/remove and
/// ABA-safe generation counters.
///
/// Both the backing slot array and the free-list stack are allocated once at
/// construction time and never grow or reallocate during normal operation.
#[derive(Debug)]
pub struct PlayerSlotTable<T> {
    slots: Vec<SlotEntry<T>>,
    free_list: Vec<u16>,
    len: usize,
}

impl<T> PlayerSlotTable<T> {
    /// Creates a new [`PlayerSlotTable`] pre-allocated for [`MAX_LOBBY_SLOTS`] entries.
    #[must_use]
    pub fn new() -> Self {
        Self::with_capacity(MAX_LOBBY_SLOTS)
    }

    /// Creates a new [`PlayerSlotTable`] pre-allocated for `capacity` entries.
    ///
    /// # Panics
    ///
    /// Panics if `capacity > u16::MAX as usize`.
    #[must_use]
    pub fn with_capacity(capacity: usize) -> Self {
        assert!(
            capacity <= u16::MAX as usize,
            "PlayerSlotTable capacity ({capacity}) exceeds u16::MAX"
        );

        let mut slots = Vec::with_capacity(capacity);
        let mut free_list = Vec::with_capacity(capacity);

        for i in 0..capacity {
            slots.push(SlotEntry {
                generation: 1,
                value: None,
            });
            // Push in reverse so `pop()` hands out indices 0, 1, 2, ... deterministically.
            free_list.push((capacity - 1 - i) as u16);
        }

        Self {
            slots,
            free_list,
            len: 0,
        }
    }

    /// Returns the fixed maximum number of slots this table can hold.
    #[must_use]
    pub fn capacity(&self) -> usize {
        self.slots.len()
    }

    /// Returns the number of currently occupied slots.
    #[must_use]
    pub fn len(&self) -> usize {
        self.len
    }

    /// Returns `true` if no slots are currently occupied.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Inserts `value` into a free slot in O(1) time without heap allocation.
    ///
    /// Returns `None` if the table is at full capacity.
    pub fn insert(&mut self, value: T) -> Option<SlotHandle> {
        let index = self.free_list.pop()?;
        let entry = &mut self.slots[index as usize];
        debug_assert!(entry.value.is_none(), "free_list pointed to occupied slot");
        entry.value = Some(value);
        self.len += 1;

        Some(SlotHandle {
            index,
            generation: entry.generation,
        })
    }

    /// Returns a shared reference to the value referenced by `handle`,
    /// or `None` if the slot is empty, out of bounds, or its generation has changed.
    #[must_use]
    pub fn get(&self, handle: SlotHandle) -> Option<&T> {
        let entry = self.slots.get(handle.index as usize)?;
        if entry.generation == handle.generation {
            entry.value.as_ref()
        } else {
            None
        }
    }

    /// Returns a mutable reference to the value referenced by `handle`,
    /// or `None` if the slot is empty, out of bounds, or its generation has changed.
    pub fn get_mut(&mut self, handle: SlotHandle) -> Option<&mut T> {
        let entry = self.slots.get_mut(handle.index as usize)?;
        if entry.generation == handle.generation {
            entry.value.as_mut()
        } else {
            None
        }
    }

    /// Removes and returns the value referenced by `handle`, incrementing the
    /// slot's generation counter to invalidate any outstanding stale handles.
    ///
    /// Returns `None` if the slot is empty, out of bounds, or its generation does not match.
    pub fn remove(&mut self, handle: SlotHandle) -> Option<T> {
        let entry = self.slots.get_mut(handle.index as usize)?;
        if entry.generation != handle.generation {
            return None;
        }
        let value = entry.value.take()?;
        let next_gen = entry.generation.wrapping_add(1);
        entry.generation = if next_gen == 0 { 1 } else { next_gen };
        self.free_list.push(handle.index);
        self.len -= 1;
        Some(value)
    }

    /// Iterates over all occupied `(SlotHandle, &T)` pairs with zero heap allocations.
    pub fn iter(&self) -> impl Iterator<Item = (SlotHandle, &T)> + '_ {
        self.slots.iter().enumerate().filter_map(|(idx, entry)| {
            entry.value.as_ref().map(|val| {
                (
                    SlotHandle {
                        index: idx as u16,
                        generation: entry.generation,
                    },
                    val,
                )
            })
        })
    }

    /// Iterates mutably over all occupied `(SlotHandle, &mut T)` pairs with zero heap allocations.
    pub fn iter_mut(&mut self) -> impl Iterator<Item = (SlotHandle, &mut T)> + '_ {
        self.slots
            .iter_mut()
            .enumerate()
            .filter_map(|(idx, entry)| {
                let generation = entry.generation;
                entry.value.as_mut().map(|val| {
                    (
                        SlotHandle {
                            index: idx as u16,
                            generation,
                        },
                        val,
                    )
                })
            })
    }
}

impl<T> Default for PlayerSlotTable<T> {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn insert_get_get_mut_remove_roundtrip() {
        let mut table = PlayerSlotTable::new();
        assert_eq!(table.capacity(), MAX_LOBBY_SLOTS);
        assert_eq!(table.len(), 0);
        assert!(table.is_empty());

        let h1 = table.insert("stalker_1".to_string()).expect("slot 1");
        let h2 = table.insert("stalker_2".to_string()).expect("slot 2");

        assert_eq!(table.len(), 2);
        assert!(!table.is_empty());
        assert_eq!(table.get(h1).map(String::as_str), Some("stalker_1"));
        assert_eq!(table.get(h2).map(String::as_str), Some("stalker_2"));

        if let Some(v) = table.get_mut(h1) {
            v.push_str("_vet");
        }
        assert_eq!(table.get(h1).map(String::as_str), Some("stalker_1_vet"));

        let removed = table.remove(h1);
        assert_eq!(removed.as_deref(), Some("stalker_1_vet"));
        assert_eq!(table.len(), 1);
        assert!(table.get(h1).is_none());
        assert!(table.get_mut(h1).is_none());
        assert!(table.remove(h1).is_none());
    }

    #[test]
    fn generation_counter_rejects_stale_aba_handle_after_reuse() {
        let mut table = PlayerSlotTable::with_capacity(4);
        let stale_handle = table.insert(100_u32).expect("first insert");
        assert_eq!(table.remove(stale_handle), Some(100));

        // Re-inserting into the same freed index must yield a new generation.
        let fresh_handle = table.insert(200_u32).expect("reused slot insert");
        assert_eq!(fresh_handle.index, stale_handle.index);
        assert_ne!(fresh_handle.generation, stale_handle.generation);

        // Stale handle must be rejected for get, get_mut, and remove.
        assert_eq!(table.get(stale_handle), None);
        assert_eq!(table.get_mut(stale_handle), None);
        assert_eq!(table.remove(stale_handle), None);

        // Fresh handle remains valid and intact.
        assert_eq!(table.get(fresh_handle), Some(&200));
    }

    #[test]
    fn full_300_slot_capacity_limit_enforced() {
        let mut table = PlayerSlotTable::new();
        let mut handles = Vec::with_capacity(MAX_LOBBY_SLOTS);

        for i in 0..MAX_LOBBY_SLOTS {
            let h = table
                .insert(i as u32)
                .expect("table should accept up to 300 players");
            handles.push(h);
        }

        assert_eq!(table.len(), MAX_LOBBY_SLOTS);
        assert!(
            table.insert(999).is_none(),
            "inserting 301st player must return None"
        );

        // Removing one slot frees exactly one slot for reuse.
        let freed = handles.swap_remove(42);
        assert_eq!(table.remove(freed), Some(42));
        assert_eq!(table.len(), MAX_LOBBY_SLOTS - 1);

        let replacement = table.insert(777).expect("freed slot should be reusable");
        assert_eq!(replacement.index, freed.index);
        assert_ne!(replacement.generation, freed.generation);
        assert_eq!(table.len(), MAX_LOBBY_SLOTS);
    }

    #[test]
    fn zero_reallocation_capacity_stability_and_iteration() {
        let mut table = PlayerSlotTable::new();
        let initial_slots_cap = table.slots.capacity();
        let initial_free_cap = table.free_list.capacity();
        let initial_slots_ptr = table.slots.as_ptr();
        let initial_free_ptr = table.free_list.as_ptr();

        let mut active = Vec::with_capacity(MAX_LOBBY_SLOTS);
        for round in 0..10 {
            for i in 0..MAX_LOBBY_SLOTS {
                let h = table.insert(round * 1000 + i).unwrap();
                active.push(h);
            }
            assert!(table.insert(0).is_none());

            for (_, val) in table.iter_mut() {
                *val += 1;
            }
            assert_eq!(table.iter().count(), MAX_LOBBY_SLOTS);

            for h in active.drain(..) {
                assert!(table.remove(h).is_some());
            }
            assert!(table.is_empty());
        }

        assert_eq!(table.slots.capacity(), initial_slots_cap);
        assert_eq!(table.free_list.capacity(), initial_free_cap);
        assert_eq!(table.slots.as_ptr(), initial_slots_ptr);
        assert_eq!(table.free_list.as_ptr(), initial_free_ptr);
    }
}
