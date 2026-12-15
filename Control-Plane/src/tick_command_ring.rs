//! Fixed-capacity, zero-allocation (post-construction) bounded ring queue
//! for decoupling network ingress commands from the 60 Hz `LobbyEngine` tick loop.

use std::fmt;
use std::iter::FusedIterator;

/// Error returned by [`TickCommandRing::try_push`] when the ring is at full capacity.
///
/// Carries the rejected command back to the caller so ownership is preserved
/// under backpressure without extra allocations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Full<T>(pub T);

impl<T> fmt::Display for Full<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "tick command ring is full")
    }
}

impl<T: fmt::Debug> std::error::Error for Full<T> {}

/// Fixed-capacity bounded FIFO ring queue backed by a single pre-allocated
/// `Box<[Option<T>]>`.
///
/// Capacity `N` is enforced to be non-zero at compile time:
///
/// ```compile_fail
/// use deadzone_server::tick_command_ring::TickCommandRing;
/// let _ = TickCommandRing::<u32, 0>::new();
/// ```
#[derive(Debug)]
pub struct TickCommandRing<T, const N: usize> {
    buf: Box<[Option<T>]>,
    head: usize,
    tail: usize,
    len: usize,
}

impl<T, const N: usize> TickCommandRing<T, N> {
    /// Creates a new empty `TickCommandRing` with a single heap allocation
    /// of `N` slots. No further heap allocations occur during push, pop, or drain.
    ///
    /// Fails to compile if `N == 0`.
    pub fn new() -> Self {
        const {
            assert!(N > 0, "TickCommandRing capacity N must be greater than 0");
        }
        let buf = std::iter::repeat_with(|| None)
            .take(N)
            .collect::<Vec<Option<T>>>()
            .into_boxed_slice();
        Self {
            buf,
            head: 0,
            tail: 0,
            len: 0,
        }
    }

    /// Returns the fixed capacity `N` of the ring.
    pub const fn capacity(&self) -> usize {
        N
    }

    /// Returns the number of commands currently queued in the ring.
    pub const fn len(&self) -> usize {
        self.len
    }

    /// Returns `true` if the ring contains no commands.
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Returns `true` if the ring has reached its fixed capacity `N`.
    pub const fn is_full(&self) -> bool {
        self.len == N
    }

    /// Attempts to enqueue `item` at the tail of the ring.
    ///
    /// Returns `Err(Full(item))` without allocating or overwriting existing
    /// entries if the ring is already full.
    pub fn try_push(&mut self, item: T) -> Result<(), Full<T>> {
        if self.is_full() {
            return Err(Full(item));
        }
        self.buf[self.tail] = Some(item);
        self.tail = (self.tail + 1) % N;
        self.len += 1;
        Ok(())
    }

    /// Removes and returns the oldest command from the head of the ring,
    /// or `None` if empty.
    pub fn pop(&mut self) -> Option<T> {
        if self.len == 0 {
            return None;
        }
        let item = self.buf[self.head].take();
        self.head = (self.head + 1) % N;
        self.len -= 1;
        item
    }

    /// Returns a zero-allocation iterator that pops up to `max_items` commands
    /// in FIFO order.
    ///
    /// If the returned iterator is dropped before exhausting `max_items`, any
    /// unpopped commands remain in the ring for subsequent ticks.
    pub fn drain_up_to(&mut self, max_items: usize) -> Drain<'_, T, N> {
        let remaining = max_items.min(self.len);
        Drain {
            ring: self,
            remaining,
        }
    }

    /// Removes all queued commands from the ring without deallocating storage.
    pub fn clear(&mut self) {
        while self.pop().is_some() {}
        self.head = 0;
        self.tail = 0;
    }
}

impl<T, const N: usize> Default for TickCommandRing<T, N> {
    fn default() -> Self {
        Self::new()
    }
}

/// Zero-allocation draining iterator returned by [`TickCommandRing::drain_up_to`].
pub struct Drain<'a, T, const N: usize> {
    ring: &'a mut TickCommandRing<T, N>,
    remaining: usize,
}

impl<T, const N: usize> Iterator for Drain<'_, T, N> {
    type Item = T;

    fn next(&mut self) -> Option<Self::Item> {
        if self.remaining == 0 {
            return None;
        }
        let item = self.ring.pop()?;
        self.remaining -= 1;
        Some(item)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.remaining, Some(self.remaining))
    }
}

impl<T, const N: usize> ExactSizeIterator for Drain<'_, T, N> {}
impl<T, const N: usize> FusedIterator for Drain<'_, T, N> {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fifo_ordering_basic() {
        let mut ring: TickCommandRing<u32, 4> = TickCommandRing::new();
        assert_eq!(ring.capacity(), 4);
        assert_eq!(ring.len(), 0);
        assert!(ring.is_empty());
        assert!(!ring.is_full());

        ring.try_push(10).unwrap();
        ring.try_push(20).unwrap();
        ring.try_push(30).unwrap();
        assert_eq!(ring.len(), 3);
        assert!(!ring.is_empty());
        assert!(!ring.is_full());

        assert_eq!(ring.pop(), Some(10));
        assert_eq!(ring.pop(), Some(20));
        assert_eq!(ring.pop(), Some(30));
        assert_eq!(ring.pop(), None);
        assert!(ring.is_empty());
    }

    #[test]
    fn wrap_around_across_1500_push_pop_cycles() {
        let mut ring: TickCommandRing<u64, 8> = TickCommandRing::new();

        // Pre-fill 5 items so head and tail are offset across every cycle.
        for i in 0..5_u64 {
            ring.try_push(i).unwrap();
        }
        assert_eq!(ring.len(), 5);

        let mut next_push = 5_u64;
        let mut expected_pop = 0_u64;

        for _ in 0..1_500 {
            // Pop 3, push 3 to exercise wrap-around continuously.
            for _ in 0..3 {
                assert_eq!(ring.pop(), Some(expected_pop));
                expected_pop += 1;
            }
            for _ in 0..3 {
                ring.try_push(next_push).unwrap();
                next_push += 1;
            }
            assert_eq!(ring.len(), 5);
        }

        while let Some(val) = ring.pop() {
            assert_eq!(val, expected_pop);
            expected_pop += 1;
        }
        assert_eq!(expected_pop, next_push);
        assert!(ring.is_empty());
    }

    #[test]
    fn full_queue_backpressure_preserves_item_and_state() {
        let mut ring: TickCommandRing<u32, 3> = TickCommandRing::new();
        assert_eq!(ring.try_push(1), Ok(()));
        assert_eq!(ring.try_push(2), Ok(()));
        assert_eq!(ring.try_push(3), Ok(()));
        assert!(ring.is_full());
        assert_eq!(ring.len(), 3);

        // Next push must fail with Full(4) and leave existing items intact.
        let err = ring.try_push(4).unwrap_err();
        assert_eq!(err, Full(4));
        assert_eq!(err.to_string(), "tick command ring is full");
        assert_eq!(ring.len(), 3);

        assert_eq!(ring.pop(), Some(1));
        assert!(!ring.is_full());
        assert_eq!(ring.try_push(4), Ok(()));
        assert!(ring.is_full());

        assert_eq!(ring.pop(), Some(2));
        assert_eq!(ring.pop(), Some(3));
        assert_eq!(ring.pop(), Some(4));
        assert_eq!(ring.pop(), None);
    }

    #[test]
    fn drain_up_to_caps_at_budget_and_preserves_remainder() {
        let mut ring: TickCommandRing<u32, 8> = TickCommandRing::new();
        for i in 1..=6 {
            ring.try_push(i).unwrap();
        }

        let batch1: Vec<u32> = ring.drain_up_to(4).collect();
        assert_eq!(batch1, vec![1, 2, 3, 4]);
        assert_eq!(ring.len(), 2);

        // Push more after partial drain to test wrap-around + drain_up_to.
        ring.try_push(7).unwrap();
        ring.try_push(8).unwrap();
        ring.try_push(9).unwrap();
        assert_eq!(ring.len(), 5);

        let batch2: Vec<u32> = ring.drain_up_to(10).collect();
        assert_eq!(batch2, vec![5, 6, 7, 8, 9]);
        assert!(ring.is_empty());
    }

    #[test]
    fn drain_up_to_zero_and_empty_ring() {
        let mut ring: TickCommandRing<u32, 4> = TickCommandRing::new();
        assert_eq!(ring.drain_up_to(5).count(), 0);

        ring.try_push(42).unwrap();
        assert_eq!(ring.drain_up_to(0).count(), 0);
        assert_eq!(ring.len(), 1);
        assert_eq!(ring.pop(), Some(42));
    }

    #[test]
    fn drain_early_drop_leaves_unconsumed_items() {
        let mut ring: TickCommandRing<u32, 4> = TickCommandRing::default();
        for i in 1..=4 {
            ring.try_push(i).unwrap();
        }

        {
            let mut drain = ring.drain_up_to(4);
            assert_eq!(drain.len(), 4);
            assert_eq!(drain.next(), Some(1));
            assert_eq!(drain.next(), Some(2));
        }

        assert_eq!(ring.len(), 2);
        assert_eq!(ring.pop(), Some(3));
        assert_eq!(ring.pop(), Some(4));
    }

    #[test]
    fn clear_resets_ring_for_reuse() {
        let mut ring: TickCommandRing<u32, 4> = TickCommandRing::new();
        ring.try_push(1).unwrap();
        ring.try_push(2).unwrap();
        ring.pop();
        ring.try_push(3).unwrap();
        ring.clear();

        assert_eq!(ring.len(), 0);
        assert!(ring.is_empty());
        assert!(!ring.is_full());
        assert_eq!(ring.pop(), None);

        ring.try_push(99).unwrap();
        assert_eq!(ring.pop(), Some(99));
    }
}
