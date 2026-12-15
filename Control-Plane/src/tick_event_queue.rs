//! Zero-allocation, pre-allocated fixed-capacity ring queue for 60Hz tick events.

/// Fixed-capacity FIFO ring queue for simulation tick events (combat hits,
/// loot pickups, storm ticks, lifecycle events).
///
/// All backing storage is pre-allocated once in [`TickEventQueue::new`].
/// Hot-path operations (`try_push`, `pop`, `drain_slice`, `clear`) never
/// allocate or resize heap memory.
#[derive(Debug)]
pub struct TickEventQueue<T> {
    slots: Box<[Option<T>]>,
    head: usize,
    tail: usize,
    len: usize,
    dropped: u64,
}

impl<T> TickEventQueue<T> {
    /// Creates a new queue with `capacity` pre-allocated slots.
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        let mut slots = Vec::with_capacity(capacity);
        slots.resize_with(capacity, || None);
        Self {
            slots: slots.into_boxed_slice(),
            head: 0,
            tail: 0,
            len: 0,
            dropped: 0,
        }
    }

    /// Returns the fixed pre-allocated capacity of the queue.
    #[inline]
    #[must_use]
    pub fn capacity(&self) -> usize {
        self.slots.len()
    }

    /// Returns the number of events currently queued.
    #[inline]
    #[must_use]
    pub fn len(&self) -> usize {
        self.len
    }

    /// Returns `true` if the queue contains no events.
    #[inline]
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Returns `true` if the queue has reached its fixed capacity.
    #[inline]
    #[must_use]
    pub fn is_full(&self) -> bool {
        self.len == self.slots.len()
    }

    /// Returns the total number of events dropped due to overflow.
    #[inline]
    #[must_use]
    pub fn dropped_count(&self) -> u64 {
        self.dropped
    }

    /// Attempts to push an event without allocating.
    ///
    /// If the queue is full (or has zero capacity), increments `dropped_count`
    /// and returns `Err(event)`.
    #[inline]
    pub fn try_push(&mut self, event: T) -> Result<(), T> {
        let cap = self.slots.len();
        if self.len == cap {
            self.dropped = self.dropped.saturating_add(1);
            return Err(event);
        }

        self.slots[self.tail] = Some(event);
        self.tail = Self::advance_index(self.tail, cap);
        self.len += 1;
        Ok(())
    }

    /// Pops the oldest event in FIFO order without allocating.
    #[inline]
    pub fn pop(&mut self) -> Option<T> {
        if self.len == 0 {
            return None;
        }

        let cap = self.slots.len();
        let event = self.slots[self.head].take();
        self.head = Self::advance_index(self.head, cap);
        self.len -= 1;
        event
    }

    /// Drains up to `dst.len()` events into `dst` in FIFO order without allocating.
    ///
    /// Returns the number of events written to `dst`.
    pub fn drain_slice(&mut self, dst: &mut [T]) -> usize {
        let count = self.len.min(dst.len());
        for slot in &mut dst[..count] {
            if let Some(event) = self.pop() {
                *slot = event;
            }
        }
        count
    }

    /// Drops all queued events and resets indices while preserving pre-allocated capacity.
    pub fn clear(&mut self) {
        while let Some(event) = self.pop() {
            drop(event);
        }
        self.head = 0;
        self.tail = 0;
    }

    #[inline]
    fn advance_index(index: usize, cap: usize) -> usize {
        let next = index + 1;
        if next == cap {
            0
        } else {
            next
        }
    }
}

impl<T: Clone> Clone for TickEventQueue<T> {
    fn clone(&self) -> Self {
        Self {
            slots: self.slots.clone(),
            head: self.head,
            tail: self.tail,
            len: self.len,
            dropped: self.dropped,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    #[derive(Debug, Clone, PartialEq, Eq)]
    enum TestTickEvent {
        CombatHit {
            attacker: u32,
            victim: u32,
            dmg: u16,
        },
        LootPickup {
            player: u32,
            item_id: u32,
        },
        StormTick {
            phase: u8,
        },
        Lifecycle {
            player: u32,
            joined: bool,
        },
    }

    #[test]
    fn empty_and_zero_capacity_behavior() {
        let mut zero: TickEventQueue<u32> = TickEventQueue::new(0);
        assert_eq!(zero.capacity(), 0);
        assert_eq!(zero.len(), 0);
        assert!(zero.is_empty());
        assert!(zero.is_full());
        assert_eq!(zero.dropped_count(), 0);
        assert_eq!(zero.try_push(42), Err(42));
        assert_eq!(zero.dropped_count(), 1);
        assert_eq!(zero.pop(), None);
        let mut buf = [0u32; 4];
        assert_eq!(zero.drain_slice(&mut buf), 0);
        zero.clear();
        assert_eq!(zero.capacity(), 0);
    }

    #[test]
    fn fifo_order_and_wrap_around() {
        let mut q = TickEventQueue::new(4);
        assert_eq!(q.capacity(), 4);
        assert!(q.is_empty());
        assert!(!q.is_full());

        assert_eq!(q.try_push(10), Ok(()));
        assert_eq!(q.try_push(20), Ok(()));
        assert_eq!(q.try_push(30), Ok(()));
        assert_eq!(q.len(), 3);

        assert_eq!(q.pop(), Some(10));
        assert_eq!(q.pop(), Some(20));
        assert_eq!(q.len(), 1);

        // Wrap around tail past capacity=4
        assert_eq!(q.try_push(40), Ok(()));
        assert_eq!(q.try_push(50), Ok(()));
        assert_eq!(q.try_push(60), Ok(()));
        assert!(q.is_full());
        assert_eq!(q.len(), 4);

        assert_eq!(q.pop(), Some(30));
        assert_eq!(q.pop(), Some(40));
        assert_eq!(q.pop(), Some(50));
        assert_eq!(q.pop(), Some(60));
        assert!(q.pop().is_none());
        assert!(q.is_empty());
    }

    #[test]
    fn overflow_tracks_dropped_count_and_preserves_existing_events() {
        let mut q = TickEventQueue::new(2);
        let e1 = TestTickEvent::CombatHit {
            attacker: 1,
            victim: 2,
            dmg: 35,
        };
        let e2 = TestTickEvent::LootPickup {
            player: 3,
            item_id: 99,
        };
        let e3 = TestTickEvent::StormTick { phase: 2 };
        let e4 = TestTickEvent::Lifecycle {
            player: 4,
            joined: true,
        };

        assert_eq!(q.try_push(e1.clone()), Ok(()));
        assert_eq!(q.try_push(e2.clone()), Ok(()));
        assert!(q.is_full());

        assert_eq!(q.try_push(e3.clone()), Err(e3));
        assert_eq!(q.try_push(e4.clone()), Err(e4));
        assert_eq!(q.dropped_count(), 2);
        assert_eq!(q.len(), 2);

        assert_eq!(q.pop(), Some(e1));
        assert_eq!(q.pop(), Some(e2));
        assert!(q.pop().is_none());
        assert_eq!(q.dropped_count(), 2);
    }

    #[test]
    fn drain_slice_handles_partial_and_wrapped_batches() {
        let mut q = TickEventQueue::new(5);
        for i in 1..=5 {
            assert_eq!(q.try_push(i), Ok(()));
        }
        assert_eq!(q.pop(), Some(1));
        assert_eq!(q.pop(), Some(2));
        // Push 6, 7 so queue wraps around: [6, 7, 3, 4, 5] with head=2
        assert_eq!(q.try_push(6), Ok(()));
        assert_eq!(q.try_push(7), Ok(()));
        assert_eq!(q.len(), 5);

        let mut dst = [0u32; 3];
        let n = q.drain_slice(&mut dst);
        assert_eq!(n, 3);
        assert_eq!(dst, [3, 4, 5]);
        assert_eq!(q.len(), 2);

        let mut dst2 = [0u32; 4];
        let n2 = q.drain_slice(&mut dst2);
        assert_eq!(n2, 2);
        assert_eq!(&dst2[..n2], &[6, 7]);
        assert!(q.is_empty());

        // Empty drain
        assert_eq!(q.drain_slice(&mut dst2), 0);
    }

    #[test]
    fn clear_drops_elements_and_preserves_full_capacity() {
        struct DropCounter(Arc<AtomicUsize>);
        impl Drop for DropCounter {
            fn drop(&mut self) {
                self.0.fetch_add(1, Ordering::SeqCst);
            }
        }

        let drops = Arc::new(AtomicUsize::new(0));
        let mut q = TickEventQueue::new(8);
        for _ in 0..5 {
            assert!(q.try_push(DropCounter(Arc::clone(&drops))).is_ok());
        }
        assert_eq!(drops.load(Ordering::SeqCst), 0);

        q.clear();
        assert_eq!(drops.load(Ordering::SeqCst), 5);
        assert_eq!(q.len(), 0);
        assert!(q.is_empty());
        assert_eq!(q.capacity(), 8);

        // Can refill up to full capacity after clear
        for _ in 0..8 {
            assert!(q.try_push(DropCounter(Arc::clone(&drops))).is_ok());
        }
        assert!(q.is_full());
        assert_eq!(q.capacity(), 8);
    }

    #[test]
    fn clone_preserves_full_capacity_when_empty_and_full_and_wrapped() {
        // Empty queue clone preserves capacity
        let empty: TickEventQueue<u32> = TickEventQueue::new(16);
        let mut empty_cloned = empty.clone();
        assert_eq!(empty_cloned.capacity(), 16);
        assert_eq!(empty_cloned.len(), 0);
        assert!(empty_cloned.is_empty());
        for i in 0..16 {
            assert_eq!(empty_cloned.try_push(i), Ok(()));
        }
        assert!(empty_cloned.is_full());

        // Full & wrapped queue clone preserves capacity, order, and dropped_count
        let mut q = TickEventQueue::new(4);
        assert_eq!(q.try_push(1), Ok(()));
        assert_eq!(q.try_push(2), Ok(()));
        assert_eq!(q.pop(), Some(1));
        assert_eq!(q.try_push(3), Ok(()));
        assert_eq!(q.try_push(4), Ok(()));
        assert_eq!(q.try_push(5), Ok(()));
        assert_eq!(q.try_push(99), Err(99));

        let mut cloned = q.clone();
        assert_eq!(cloned.capacity(), 4);
        assert_eq!(cloned.len(), 4);
        assert!(cloned.is_full());
        assert_eq!(cloned.dropped_count(), 1);

        let mut out_orig = [0u32; 4];
        let mut out_clone = [0u32; 4];
        assert_eq!(q.drain_slice(&mut out_orig), 4);
        assert_eq!(cloned.drain_slice(&mut out_clone), 4);
        assert_eq!(out_orig, [2, 3, 4, 5]);
        assert_eq!(out_clone, [2, 3, 4, 5]);
    }

    #[test]
    fn clear_preserves_queue_consistency_if_drop_panics() {
        struct PanicOnFirstDrop {
            id: u32,
            should_panic: Arc<AtomicUsize>,
        }

        impl Drop for PanicOnFirstDrop {
            fn drop(&mut self) {
                if self.should_panic.fetch_sub(1, Ordering::SeqCst) == 1 {
                    panic!("simulated drop panic");
                }
            }
        }

        let panic_countdown = Arc::new(AtomicUsize::new(1));
        let mut q = TickEventQueue::new(2);
        assert!(q
            .try_push(PanicOnFirstDrop {
                id: 1,
                should_panic: Arc::clone(&panic_countdown),
            })
            .is_ok());
        assert!(q
            .try_push(PanicOnFirstDrop {
                id: 2,
                should_panic: Arc::clone(&panic_countdown),
            })
            .is_ok());

        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            q.clear();
        }));
        assert!(result.is_err(), "expected first drop to panic");

        assert_eq!(q.len(), 1);
        let remaining = q
            .pop()
            .expect("second event must remain poppable after panic");
        assert_eq!(remaining.id, 2);
        assert!(q.is_empty());
        assert!(q.pop().is_none());
    }
}
