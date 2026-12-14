pub const TICK_METRICS_CAPACITY: usize = 1800;

/// Fixed-capacity circular buffer for tick duration samples (in microseconds)
/// with amortized percentile computation on telemetry scrapes.
#[derive(Debug)]
pub struct TickMetricsRing {
    samples: Vec<u64>,
    scratch: Vec<u64>,
    head: usize,
    len: usize,
}

impl Clone for TickMetricsRing {
    fn clone(&self) -> Self {
        Self {
            samples: self.samples.clone(),
            scratch: Vec::with_capacity(TICK_METRICS_CAPACITY),
            head: self.head,
            len: self.len,
        }
    }
}

impl Default for TickMetricsRing {
    fn default() -> Self {
        Self::new()
    }
}

impl TickMetricsRing {
    /// Creates a new ring buffer with fixed 1,800-sample storage and a
    /// pre-allocated scratch buffer so hot-path pushes and percentile scrapes
    /// perform zero heap allocations.
    pub fn new() -> Self {
        Self {
            samples: vec![0; TICK_METRICS_CAPACITY],
            scratch: Vec::with_capacity(TICK_METRICS_CAPACITY),
            head: 0,
            len: 0,
        }
    }

    /// Records a single tick duration sample in O(1) with zero allocations.
    pub fn push(&mut self, tick_us: u64) {
        self.samples[self.head] = tick_us;
        self.head = (self.head + 1) % TICK_METRICS_CAPACITY;
        if self.len < TICK_METRICS_CAPACITY {
            self.len += 1;
        }
    }

    /// Returns the number of samples currently stored (up to `TICK_METRICS_CAPACITY`).
    pub fn len(&self) -> usize {
        self.len
    }

    /// Returns `true` if no samples have been recorded yet.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Returns the fixed sample capacity of the ring buffer.
    pub fn capacity(&self) -> usize {
        TICK_METRICS_CAPACITY
    }

    /// Computes `(p50, p95, p99)` over the currently stored samples using the
    /// pre-allocated scratch buffer. Returns `(0, 0, 0)` when empty.
    pub fn percentiles(&mut self) -> (u64, u64, u64) {
        if self.len == 0 {
            return (0, 0, 0);
        }

        self.scratch.clear();
        self.scratch.extend_from_slice(&self.samples[..self.len]);
        self.scratch.sort_unstable();

        let n = self.len;
        let p50 = self.scratch[n / 2];
        let p95 = self.scratch[(n * 95) / 100];
        let p99 = self.scratch[(n * 99) / 100];
        (p50, p95, p99)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_ring_returns_zero_percentiles() {
        let mut ring = TickMetricsRing::new();
        assert!(ring.is_empty());
        assert_eq!(ring.len(), 0);
        assert_eq!(ring.capacity(), TICK_METRICS_CAPACITY);
        assert_eq!(ring.percentiles(), (0, 0, 0));
    }

    #[test]
    fn single_sample_percentiles() {
        let mut ring = TickMetricsRing::new();
        ring.push(42);
        assert!(!ring.is_empty());
        assert_eq!(ring.len(), 1);
        assert_eq!(ring.percentiles(), (42, 42, 42));
    }

    #[test]
    fn exact_percentiles_unsorted_input() {
        let mut ring = TickMetricsRing::new();
        for v in (1..=100).rev() {
            ring.push(v);
        }
        assert_eq!(ring.len(), 100);
        assert_eq!(ring.percentiles(), (51, 96, 100));
    }

    #[test]
    fn wrap_around_overwrites_oldest_samples() {
        let mut ring = TickMetricsRing::new();
        for v in 0..2000_u64 {
            ring.push(v);
        }
        assert_eq!(ring.len(), TICK_METRICS_CAPACITY);
        // Retained window is 200..2000 (1800 elements):
        // p50 = 200 + 900 = 1100
        // p95 = 200 + 1710 = 1910
        // p99 = 200 + 1782 = 1982
        assert_eq!(ring.percentiles(), (1100, 1910, 1982));
    }

    #[test]
    fn full_overwrite_replaces_all_prior_samples() {
        let mut ring = TickMetricsRing::new();
        for _ in 0..TICK_METRICS_CAPACITY {
            ring.push(10_000);
        }
        assert_eq!(ring.percentiles(), (10_000, 10_000, 10_000));

        for _ in 0..TICK_METRICS_CAPACITY {
            ring.push(100);
        }
        assert_eq!(ring.len(), TICK_METRICS_CAPACITY);
        assert_eq!(ring.percentiles(), (100, 100, 100));
    }

    #[test]
    fn zero_reallocation_capacity_stability() {
        let mut ring = TickMetricsRing::new();
        let initial_samples_cap = ring.samples.capacity();
        let initial_samples_ptr = ring.samples.as_ptr();
        let initial_scratch_cap = ring.scratch.capacity();
        let initial_scratch_ptr = ring.scratch.as_ptr();

        assert_eq!(initial_samples_cap, TICK_METRICS_CAPACITY);
        assert_eq!(initial_scratch_cap, TICK_METRICS_CAPACITY);

        for i in 0..5000_u64 {
            ring.push(i);
            if i % 60 == 0 {
                let _ = ring.percentiles();
            }
        }

        assert_eq!(ring.samples.capacity(), initial_samples_cap);
        assert_eq!(ring.samples.as_ptr(), initial_samples_ptr);
        assert_eq!(ring.scratch.capacity(), initial_scratch_cap);
        assert_eq!(ring.scratch.as_ptr(), initial_scratch_ptr);
    }

    #[test]
    fn clone_preserves_scratch_capacity_without_reallocation() {
        let mut cloned = TickMetricsRing::new().clone();
        let initial_scratch_cap = cloned.scratch.capacity();
        let initial_scratch_ptr = cloned.scratch.as_ptr();

        assert!(
            initial_scratch_cap >= TICK_METRICS_CAPACITY,
            "cloned scratch capacity ({initial_scratch_cap}) must be >= {TICK_METRICS_CAPACITY}"
        );

        cloned.push(42);
        assert_eq!(cloned.percentiles(), (42, 42, 42));
        assert_eq!(cloned.scratch.capacity(), initial_scratch_cap);
        assert_eq!(cloned.scratch.as_ptr(), initial_scratch_ptr);
    }
}
