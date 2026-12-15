//! Zero-allocation, pre-allocated fixed-capacity hierarchical-round tick timer wheel
//! for 60Hz server-side cooldowns, status ticks, and extraction/storm timers.

const NONE: u32 = u32::MAX;
const DUE_BUCKET: u32 = u32::MAX - 1;
const MAX_SUPPORTED_ITEMS: usize = (u32::MAX - 2) as usize;

/// Generational handle identifying a scheduled timer in [`TickTimerWheel`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TimerHandle {
    slot_index: u32,
    generation: u32,
}

impl TimerHandle {
    /// Returns the internal slot index of this handle.
    #[must_use]
    pub fn slot_index(self) -> u32 {
        self.slot_index
    }

    /// Returns the generation counter of this handle.
    #[must_use]
    pub fn generation(self) -> u32 {
        self.generation
    }
}

#[derive(Debug, Clone, Copy)]
struct Bucket {
    head: u32,
    tail: u32,
}

impl Bucket {
    const EMPTY: Self = Self {
        head: NONE,
        tail: NONE,
    };
}

#[derive(Debug, Clone)]
struct TimerNode<T> {
    generation: u32,
    rounds: u32,
    bucket: u32,
    prev: u32,
    next: u32,
    payload: Option<T>,
}

/// Pre-allocated fixed-capacity tick timer wheel with O(1) schedule and cancel, and O(k) tick advance (where `k` is the current bucket occupancy; O(capacity) worst case).
#[derive(Debug)]
pub struct TickTimerWheel<T> {
    buckets: Vec<Bucket>,
    nodes: Vec<TimerNode<T>>,
    due: Bucket,
    free_head: u32,
    current_slot: usize,
    active_count: usize,
}

impl<T> TickTimerWheel<T> {
    /// Creates a new [`TickTimerWheel`] with `wheel_slots` buckets and capacity for `max_timers`.
    ///
    /// If either `wheel_slots` or `max_timers` is `0`, returns an empty wheel with `capacity() == 0`.
    #[must_use]
    pub fn with_capacity(wheel_slots: usize, max_timers: usize) -> Self {
        assert!(
            wheel_slots <= MAX_SUPPORTED_ITEMS,
            "wheel_slots exceeds maximum supported count"
        );
        assert!(
            max_timers <= MAX_SUPPORTED_ITEMS,
            "max_timers exceeds maximum supported count"
        );

        if wheel_slots == 0 || max_timers == 0 {
            return Self {
                buckets: Vec::new(),
                nodes: Vec::new(),
                due: Bucket::EMPTY,
                free_head: NONE,
                current_slot: 0,
                active_count: 0,
            };
        }

        let mut buckets = Vec::with_capacity(wheel_slots);
        buckets.resize(wheel_slots, Bucket::EMPTY);

        let mut nodes = Vec::with_capacity(max_timers);
        for i in 0..max_timers {
            let next = if i + 1 < max_timers {
                (i + 1) as u32
            } else {
                NONE
            };
            nodes.push(TimerNode {
                generation: 1,
                rounds: 0,
                bucket: NONE,
                prev: NONE,
                next,
                payload: None,
            });
        }

        Self {
            buckets,
            nodes,
            due: Bucket::EMPTY,
            free_head: 0,
            current_slot: 0,
            active_count: 0,
        }
    }

    /// Schedules `payload` to fire after `delay_ticks` ticks.
    ///
    /// A `delay_ticks` of `0` places the timer directly into the due queue so it can be
    /// popped immediately or on the next drain. Returns `None` if the wheel is at capacity
    /// or has zero capacity.
    pub fn schedule(&mut self, delay_ticks: u32, payload: T) -> Option<TimerHandle> {
        if self.buckets.is_empty() || self.free_head == NONE {
            return None;
        }

        let idx = self.free_head;
        let idx_usize = idx as usize;
        self.free_head = self.nodes[idx_usize].next;

        let generation = self.nodes[idx_usize].generation;
        self.nodes[idx_usize].prev = NONE;
        self.nodes[idx_usize].next = NONE;
        self.nodes[idx_usize].payload = Some(payload);

        if delay_ticks == 0 {
            self.nodes[idx_usize].rounds = 0;
            self.nodes[idx_usize].bucket = DUE_BUCKET;
            Self::push_list_back(&mut self.nodes, &mut self.due, idx);
        } else {
            let slots = self.buckets.len();
            let offset = (delay_ticks as usize) % slots;
            let target_slot = (self.current_slot + offset) % slots;
            let rounds = (delay_ticks - 1) / (slots as u32);

            self.nodes[idx_usize].rounds = rounds;
            self.nodes[idx_usize].bucket = target_slot as u32;
            Self::push_list_back(&mut self.nodes, &mut self.buckets[target_slot], idx);
        }

        self.active_count += 1;
        Some(TimerHandle {
            slot_index: idx,
            generation,
        })
    }

    /// Cancels a scheduled or pending-due timer if `handle` is still valid.
    pub fn cancel(&mut self, handle: TimerHandle) -> bool {
        let idx = handle.slot_index as usize;
        let Some(node) = self.nodes.get(idx) else {
            return false;
        };
        if node.payload.is_none() || node.generation != handle.generation {
            return false;
        }

        let bucket = node.bucket;
        if bucket == DUE_BUCKET {
            Self::unlink_from_list(&mut self.nodes, &mut self.due, handle.slot_index);
        } else if (bucket as usize) < self.buckets.len() {
            Self::unlink_from_list(
                &mut self.nodes,
                &mut self.buckets[bucket as usize],
                handle.slot_index,
            );
        } else {
            return false;
        }

        self.nodes[idx].bucket = NONE;
        self.nodes[idx].rounds = 0;
        self.nodes[idx].generation = self.nodes[idx].generation.wrapping_add(1);
        self.active_count -= 1;
        let payload = self.nodes[idx].payload.take();
        Self::push_free_head(&mut self.free_head, &mut self.nodes, handle.slot_index);
        drop(payload);
        true
    }

    /// Advances the wheel by one tick, moving due timers into the ready queue.
    ///
    /// Runs in O(k) time, where `k` is the current bucket occupancy, and O(capacity) in the worst case.
    pub fn advance_tick(&mut self) {
        if self.buckets.is_empty() {
            return;
        }

        self.current_slot = (self.current_slot + 1) % self.buckets.len();
        let mut cursor = self.buckets[self.current_slot].head;
        while cursor != NONE {
            let next = self.nodes[cursor as usize].next;
            if self.nodes[cursor as usize].rounds > 0 {
                self.nodes[cursor as usize].rounds -= 1;
            } else {
                Self::unlink_from_list(
                    &mut self.nodes,
                    &mut self.buckets[self.current_slot],
                    cursor,
                );
                self.nodes[cursor as usize].bucket = DUE_BUCKET;
                Self::push_list_back(&mut self.nodes, &mut self.due, cursor);
            }
            cursor = next;
        }
    }

    /// Pops the next due timer payload in FIFO order, if any.
    pub fn pop_due(&mut self) -> Option<T> {
        let idx = self.due.head;
        if idx == NONE {
            return None;
        }

        Self::unlink_from_list(&mut self.nodes, &mut self.due, idx);
        let idx_usize = idx as usize;
        self.nodes[idx_usize].bucket = NONE;
        self.nodes[idx_usize].rounds = 0;
        self.nodes[idx_usize].generation = self.nodes[idx_usize].generation.wrapping_add(1);
        self.active_count -= 1;
        let payload = self.nodes[idx_usize].payload.take();
        Self::push_free_head(&mut self.free_head, &mut self.nodes, idx);
        payload
    }

    /// Drains all currently due timer payloads into `callback` without allocating.
    pub fn drain_due<F>(&mut self, mut callback: F)
    where
        F: FnMut(T),
    {
        while let Some(payload) = self.pop_due() {
            callback(payload);
        }
    }

    /// Returns the number of active (scheduled or due) timers.
    #[must_use]
    pub fn len(&self) -> usize {
        self.active_count
    }

    /// Returns `true` if there are no active timers.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.active_count == 0
    }

    /// Returns the fixed maximum number of concurrent timers this wheel can hold.
    #[must_use]
    pub fn capacity(&self) -> usize {
        self.nodes.len()
    }

    /// Returns the number of wheel slots.
    #[must_use]
    pub fn wheel_slots(&self) -> usize {
        self.buckets.len()
    }

    /// Clears all active timers while preserving full pre-allocated capacity.
    ///
    /// Updates all internal bookkeeping and invalidates active handles before dropping
    /// stored payloads so the wheel stays consistent even if a `Drop` impl panics.
    pub fn clear(&mut self) {
        self.active_count = 0;
        self.current_slot = 0;
        self.due = Bucket::EMPTY;
        self.buckets.fill(Bucket::EMPTY);

        let len = self.nodes.len();
        self.free_head = if len == 0 { NONE } else { 0 };
        for (i, node) in self.nodes.iter_mut().enumerate() {
            if node.payload.is_some() {
                node.generation = node.generation.wrapping_add(1);
            }
            node.rounds = 0;
            node.bucket = NONE;
            node.prev = NONE;
            node.next = if i + 1 < len { (i + 1) as u32 } else { NONE };
        }

        let mut first_panic = None;
        for node in &mut self.nodes {
            if let Some(payload) = node.payload.take() {
                if let Err(err) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    drop(payload);
                })) {
                    if first_panic.is_none() {
                        first_panic = Some(err);
                    } else {
                        std::mem::forget(err);
                    }
                }
            }
        }

        if let Some(err) = first_panic {
            std::panic::resume_unwind(err);
        }
    }

    fn push_free_head(free_head: &mut u32, nodes: &mut [TimerNode<T>], idx: u32) {
        nodes[idx as usize].prev = NONE;
        nodes[idx as usize].next = *free_head;
        *free_head = idx;
    }

    fn push_list_back(nodes: &mut [TimerNode<T>], list: &mut Bucket, idx: u32) {
        let old_tail = list.tail;
        nodes[idx as usize].prev = old_tail;
        nodes[idx as usize].next = NONE;
        if old_tail != NONE {
            nodes[old_tail as usize].next = idx;
        } else {
            list.head = idx;
        }
        list.tail = idx;
    }

    fn unlink_from_list(nodes: &mut [TimerNode<T>], list: &mut Bucket, idx: u32) {
        let prev = nodes[idx as usize].prev;
        let next = nodes[idx as usize].next;
        if prev != NONE {
            nodes[prev as usize].next = next;
        } else {
            list.head = next;
        }
        if next != NONE {
            nodes[next as usize].prev = prev;
        } else {
            list.tail = prev;
        }
        nodes[idx as usize].prev = NONE;
        nodes[idx as usize].next = NONE;
    }
}

impl<T: Clone> Clone for TickTimerWheel<T> {
    fn clone(&self) -> Self {
        let mut buckets = Vec::with_capacity(self.buckets.capacity());
        buckets.extend(self.buckets.iter().copied());

        let mut nodes = Vec::with_capacity(self.nodes.capacity());
        nodes.extend(self.nodes.iter().cloned());

        Self {
            buckets,
            nodes,
            due: self.due,
            free_head: self.free_head,
            current_slot: self.current_slot,
            active_count: self.active_count,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::panic::{catch_unwind, AssertUnwindSafe};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    #[test]
    fn zero_delay_timer_is_immediately_due() {
        let mut wheel = TickTimerWheel::with_capacity(16, 8);
        assert_eq!(wheel.len(), 0);
        assert!(wheel.is_empty());
        assert_eq!(wheel.capacity(), 8);

        let h = wheel.schedule(0, "instant").expect("schedule must succeed");
        assert_eq!(wheel.len(), 1);
        assert!(!wheel.is_empty());

        assert_eq!(wheel.pop_due(), Some("instant"));
        assert_eq!(wheel.pop_due(), None);
        assert_eq!(wheel.len(), 0);
        assert!(!wheel.cancel(h));
    }

    #[test]
    fn zero_delay_survives_advance_tick_and_can_be_cancelled() {
        let mut wheel = TickTimerWheel::with_capacity(8, 4);
        let h1 = wheel.schedule(0, 10).unwrap();
        let h2 = wheel.schedule(0, 20).unwrap();
        assert!(wheel.cancel(h1));
        assert!(!wheel.cancel(h1));

        wheel.advance_tick();
        assert_eq!(wheel.pop_due(), Some(20));
        assert_eq!(wheel.pop_due(), None);
        assert!(!wheel.cancel(h2));
    }

    #[test]
    fn single_and_multi_round_timers_fire_on_exact_tick() {
        let mut wheel = TickTimerWheel::with_capacity(4, 16);
        let _h1 = wheel.schedule(1, "t1").unwrap();
        let _h4 = wheel.schedule(4, "t4").unwrap();
        let _h5 = wheel.schedule(5, "t5").unwrap();
        let _h8 = wheel.schedule(8, "t8").unwrap();
        let _h9 = wheel.schedule(9, "t9").unwrap();

        let mut fired = Vec::new();
        for tick in 1..=10 {
            wheel.advance_tick();
            wheel.drain_due(|v| fired.push((tick, v)));
        }

        assert_eq!(
            fired,
            vec![(1, "t1"), (4, "t4"), (5, "t5"), (8, "t8"), (9, "t9")]
        );
        assert!(wheel.is_empty());
    }

    #[test]
    fn cancel_head_middle_and_tail_in_same_bucket() {
        let mut wheel = TickTimerWheel::with_capacity(4, 8);
        let h_head = wheel.schedule(2, "head").unwrap();
        let h_mid = wheel.schedule(2, "mid").unwrap();
        let h_tail = wheel.schedule(2, "tail").unwrap();
        let h_keep = wheel.schedule(2, "keep").unwrap();

        assert!(wheel.cancel(h_mid));
        assert!(wheel.cancel(h_head));
        assert!(wheel.cancel(h_tail));
        assert_eq!(wheel.len(), 1);

        wheel.advance_tick();
        assert_eq!(wheel.pop_due(), None);
        wheel.advance_tick();
        assert_eq!(wheel.pop_due(), Some("keep"));
        assert!(!wheel.cancel(h_keep));
    }

    #[test]
    fn generational_cancel_prevents_aba_reuse() {
        let mut wheel = TickTimerWheel::with_capacity(8, 1);
        let h1 = wheel.schedule(3, "first").expect("slot available");
        assert!(wheel.schedule(3, "overflow").is_none());

        assert!(wheel.cancel(h1));
        assert!(!wheel.cancel(h1));
        assert_eq!(wheel.len(), 0);

        let h2 = wheel.schedule(3, "second").expect("slot freed");
        assert_eq!(h1.slot_index(), h2.slot_index());
        assert_ne!(h1.generation(), h2.generation());

        assert!(!wheel.cancel(h1));
        assert_eq!(wheel.len(), 1);

        for _ in 0..3 {
            wheel.advance_tick();
        }
        assert_eq!(wheel.pop_due(), Some("second"));
        assert!(!wheel.cancel(h2));
    }

    #[test]
    fn expired_handle_cannot_cancel_reallocated_slot() {
        let mut wheel = TickTimerWheel::with_capacity(4, 1);
        let h1 = wheel.schedule(1, 100).unwrap();
        wheel.advance_tick();
        assert_eq!(wheel.pop_due(), Some(100));

        let h2 = wheel.schedule(2, 200).unwrap();
        assert_eq!(h1.slot_index(), h2.slot_index());
        assert_ne!(h1.generation(), h2.generation());

        assert!(!wheel.cancel(h1));
        wheel.advance_tick();
        assert_eq!(wheel.pop_due(), None);
        wheel.advance_tick();
        assert_eq!(wheel.pop_due(), Some(200));
    }

    #[test]
    fn clear_preserves_capacity_and_drops_values_safely() {
        struct DropCounter(Arc<AtomicUsize>);
        impl Drop for DropCounter {
            fn drop(&mut self) {
                self.0.fetch_add(1, Ordering::SeqCst);
            }
        }

        let drops = Arc::new(AtomicUsize::new(0));
        let mut wheel = TickTimerWheel::with_capacity(16, 4);
        let h0 = wheel.schedule(0, DropCounter(Arc::clone(&drops))).unwrap();
        let h1 = wheel.schedule(3, DropCounter(Arc::clone(&drops))).unwrap();
        let h2 = wheel.schedule(20, DropCounter(Arc::clone(&drops))).unwrap();
        assert_eq!(wheel.len(), 3);

        wheel.clear();
        assert_eq!(drops.load(Ordering::SeqCst), 3);
        assert_eq!(wheel.len(), 0);
        assert!(wheel.is_empty());
        assert_eq!(wheel.capacity(), 4);
        assert_eq!(wheel.wheel_slots(), 16);

        assert!(!wheel.cancel(h0));
        assert!(!wheel.cancel(h1));
        assert!(!wheel.cancel(h2));

        for i in 0..4 {
            assert!(wheel
                .schedule(i + 1, DropCounter(Arc::clone(&drops)))
                .is_some());
        }
        assert!(wheel.schedule(1, DropCounter(Arc::clone(&drops))).is_none());
        assert_eq!(wheel.capacity(), 4);
    }

    #[test]
    fn clear_updates_bookkeeping_before_dropping_panicking_payload() {
        struct PanicPayloadDrop;
        impl Drop for PanicPayloadDrop {
            fn drop(&mut self) {
                panic!("secondary panic payload drop panic");
            }
        }

        enum DropBehavior {
            NoPanic,
            SimplePanic,
            PanicWithPanickingPayload,
            TrackDrop(Arc<AtomicUsize>),
        }

        struct TestPayload(DropBehavior);
        impl Drop for TestPayload {
            fn drop(&mut self) {
                match &self.0 {
                    DropBehavior::NoPanic => {}
                    DropBehavior::SimplePanic => panic!("first intentional drop panic"),
                    DropBehavior::PanicWithPanickingPayload => {
                        std::panic::panic_any(PanicPayloadDrop);
                    }
                    DropBehavior::TrackDrop(counter) => {
                        counter.fetch_add(1, Ordering::SeqCst);
                    }
                }
            }
        }

        let slot2_drops = Arc::new(AtomicUsize::new(0));
        let mut wheel = TickTimerWheel::with_capacity(8, 3);
        let h_old_0 = wheel
            .schedule(2, TestPayload(DropBehavior::SimplePanic))
            .unwrap();
        let h_old_1 = wheel
            .schedule(4, TestPayload(DropBehavior::PanicWithPanickingPayload))
            .unwrap();
        let h_old_2 = wheel
            .schedule(
                6,
                TestPayload(DropBehavior::TrackDrop(Arc::clone(&slot2_drops))),
            )
            .unwrap();
        assert!(wheel
            .schedule(1, TestPayload(DropBehavior::NoPanic))
            .is_none());

        let res = catch_unwind(AssertUnwindSafe(|| {
            wheel.clear();
        }));
        let err = res.expect_err("clear() must resume the first panic");
        assert_eq!(
            err.downcast_ref::<&str>(),
            Some(&"first intentional drop panic")
        );
        assert_eq!(
            slot2_drops.load(Ordering::SeqCst),
            1,
            "all remaining slots must be cleared even if a secondary panic payload panics on drop"
        );
        assert_eq!(wheel.len(), 0);
        assert!(wheel.is_empty());
        assert_eq!(wheel.capacity(), 3);
        assert!(!wheel.cancel(h_old_0));
        assert!(!wheel.cancel(h_old_1));
        assert!(!wheel.cancel(h_old_2));

        let h0 = wheel
            .schedule(1, TestPayload(DropBehavior::NoPanic))
            .expect("slot 0 must be reusable after clear panic");
        let h1 = wheel
            .schedule(2, TestPayload(DropBehavior::NoPanic))
            .expect("slot 1 must be reusable after clear panic");
        let h2 = wheel
            .schedule(3, TestPayload(DropBehavior::NoPanic))
            .expect("slot 2 must be reusable after clear panic");
        assert_ne!(h0.slot_index(), h1.slot_index());
        assert_ne!(h1.slot_index(), h2.slot_index());
        assert_ne!(h0.slot_index(), h2.slot_index());
        assert_eq!(wheel.len(), 3);
        assert!(wheel
            .schedule(1, TestPayload(DropBehavior::NoPanic))
            .is_none());

        wheel.advance_tick();
        assert!(wheel.pop_due().is_some());
        wheel.advance_tick();
        assert!(wheel.pop_due().is_some());
        wheel.advance_tick();
        assert!(wheel.pop_due().is_some());
        assert!(wheel.is_empty());
    }

    #[test]
    fn clone_preserves_full_capacity_when_empty_and_full() {
        let empty_wheel: TickTimerWheel<u32> = TickTimerWheel::with_capacity(12, 5);
        let mut empty_clone = empty_wheel.clone();
        assert_eq!(empty_clone.capacity(), 5);
        assert_eq!(empty_clone.wheel_slots(), 12);
        assert!(empty_clone.is_empty());
        for i in 0..5 {
            assert!(empty_clone.schedule(i + 1, i).is_some());
        }
        assert!(empty_clone.schedule(1, 99).is_none());

        let mut full_wheel = TickTimerWheel::with_capacity(8, 3);
        let h1 = full_wheel.schedule(2, "a").unwrap();
        let _h2 = full_wheel.schedule(10, "b").unwrap();
        let _h3 = full_wheel.schedule(0, "c").unwrap();
        assert_eq!(full_wheel.len(), 3);

        let mut cloned = full_wheel.clone();
        assert_eq!(cloned.capacity(), 3);
        assert_eq!(cloned.len(), 3);

        assert!(full_wheel.cancel(h1));
        assert_eq!(full_wheel.len(), 2);
        assert_eq!(cloned.len(), 3);

        assert_eq!(cloned.pop_due(), Some("c"));
        for _ in 0..2 {
            cloned.advance_tick();
        }
        assert_eq!(cloned.pop_due(), Some("a"));
        for _ in 0..8 {
            cloned.advance_tick();
        }
        assert_eq!(cloned.pop_due(), Some("b"));
        assert!(cloned.is_empty());
        assert_eq!(cloned.capacity(), 3);
    }

    #[test]
    fn zero_capacity_wheel_does_not_panic() {
        let mut w1: TickTimerWheel<u32> = TickTimerWheel::with_capacity(0, 8);
        assert_eq!(w1.capacity(), 0);
        assert!(w1.schedule(0, 1).is_none());
        assert!(w1.schedule(5, 1).is_none());
        w1.advance_tick();
        assert_eq!(w1.pop_due(), None);
        w1.clear();

        let mut w2: TickTimerWheel<u32> = TickTimerWheel::with_capacity(8, 0);
        assert_eq!(w2.capacity(), 0);
        assert!(w2.schedule(0, 1).is_none());
        w2.advance_tick();
        assert_eq!(w2.pop_due(), None);
    }
}
