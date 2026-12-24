//! Zero-allocation, pre-allocated 2D spatial hash index with epoch-based O(1) clearing.
//!
//! Designed for 60 Hz 300-player AOI / proximity queries without heap allocations
//! in the tick hot path.

const EMPTY_IDX: u32 = u32::MAX;
const MIN_BUCKETS: usize = 64;

#[derive(Debug, Clone, Copy, Default)]
struct SpatialEntry {
    entity_idx: u32,
    x_m: f32,
    y_m: f32,
    cell_x: i32,
    cell_y: i32,
    next: u32,
}

/// Pre-allocated 2D spatial hash index with O(1) epoch-based `clear()`.
///
/// All backing storage (`entries`, `bucket_heads`, `bucket_epochs`) is allocated
/// once in [`SpatialHashIndex::new`]. Subsequent [`insert`](Self::insert),
/// [`clear`](Self::clear), and [`query_radius_into`](Self::query_radius_into)
/// calls perform zero heap allocations.
#[derive(Debug)]
pub struct SpatialHashIndex {
    cell_size_m: f32,
    entries: Vec<SpatialEntry>,
    len: usize,
    bucket_heads: Vec<u32>,
    bucket_epochs: Vec<u32>,
    bucket_mask: usize,
    epoch: u32,
}

impl SpatialHashIndex {
    /// Creates a new pre-allocated spatial hash index.
    ///
    /// # Panics
    /// Panics if `cell_size_m` is not finite or `<= 0.0`, or if `capacity >= u32::MAX as usize`.
    #[must_use]
    pub fn new(capacity: usize, cell_size_m: f32) -> Self {
        assert!(
            cell_size_m.is_finite() && cell_size_m > 0.0,
            "cell_size_m must be finite and > 0.0"
        );
        assert!(capacity < EMPTY_IDX as usize, "capacity must be < u32::MAX");

        let num_buckets = capacity
            .saturating_mul(2)
            .max(MIN_BUCKETS)
            .next_power_of_two();

        Self {
            cell_size_m,
            entries: vec![SpatialEntry::default(); capacity],
            len: 0,
            bucket_heads: vec![EMPTY_IDX; num_buckets],
            bucket_epochs: vec![0; num_buckets],
            bucket_mask: num_buckets - 1,
            epoch: 1,
        }
    }

    /// Returns the number of entities currently indexed in the active epoch.
    #[must_use]
    pub fn len(&self) -> usize {
        self.len
    }

    /// Returns `true` if no entities are currently indexed.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Returns the fixed pre-allocated entity capacity.
    #[must_use]
    pub fn capacity(&self) -> usize {
        self.entries.len()
    }

    /// Clears all entries in O(1) by advancing the epoch without freeing or zeroing buckets.
    pub fn clear(&mut self) {
        self.len = 0;
        self.epoch = self.epoch.wrapping_add(1);
        if self.epoch == 0 {
            self.bucket_epochs.fill(0);
            self.epoch = 1;
        }
    }

    /// Inserts an entity at `(x_m, y_m)`.
    ///
    /// Returns `false` if coordinates are non-finite (`NaN`/infinite) or capacity is full.
    pub fn insert(&mut self, entity_idx: u32, x_m: f32, y_m: f32) -> bool {
        if !x_m.is_finite() || !y_m.is_finite() || self.len >= self.entries.len() {
            return false;
        }

        let cell_x = self.cell_coord(f64::from(x_m));
        let cell_y = self.cell_coord(f64::from(y_m));
        let bucket_idx = hash_cell(cell_x, cell_y) & self.bucket_mask;

        if self.bucket_epochs[bucket_idx] != self.epoch {
            self.bucket_epochs[bucket_idx] = self.epoch;
            self.bucket_heads[bucket_idx] = EMPTY_IDX;
        }

        let slot = self.len;
        let prev_head = self.bucket_heads[bucket_idx];
        self.entries[slot] = SpatialEntry {
            entity_idx,
            x_m,
            y_m,
            cell_x,
            cell_y,
            next: prev_head,
        };
        self.bucket_heads[bucket_idx] = slot as u32;
        self.len += 1;
        true
    }

    /// Queries all entities within `radius_m` of `(x_m, y_m)` into `out`, returning the
    /// number of entity indices written (truncated to `out.len()`).
    ///
    /// Performs zero heap allocations. Returns `0` if any input is non-finite,
    /// `radius_m < 0.0`, `out` is empty, or the index is empty.
    pub fn query_radius_into(&self, x_m: f32, y_m: f32, radius_m: f32, out: &mut [u32]) -> usize {
        if !x_m.is_finite()
            || !y_m.is_finite()
            || !radius_m.is_finite()
            || radius_m < 0.0
            || out.is_empty()
            || self.len == 0
        {
            return 0;
        }

        let qx = f64::from(x_m);
        let qy = f64::from(y_m);
        let r = f64::from(radius_m);
        let radius_sq = r * r;

        let min_cx = self.cell_coord(qx - r);
        let max_cx = self.cell_coord(qx + r);
        let min_cy = self.cell_coord(qy - r);
        let max_cy = self.cell_coord(qy + r);

        let span_x = i64::from(max_cx) - i64::from(min_cx) + 1;
        let span_y = i64::from(max_cy) - i64::from(min_cy) + 1;
        let cell_count = span_x.saturating_mul(span_y);

        // If the query box spans more cells than active entries, a direct linear scan
        // over active entries is faster and avoids iterating huge empty cell ranges.
        if cell_count > self.len as i64 {
            return self.query_linear_into(qx, qy, radius_sq, out);
        }

        let mut written = 0;
        for cy in min_cy..=max_cy {
            for cx in min_cx..=max_cx {
                let bucket_idx = hash_cell(cx, cy) & self.bucket_mask;
                if self.bucket_epochs[bucket_idx] != self.epoch {
                    continue;
                }

                let mut idx = self.bucket_heads[bucket_idx];
                while idx != EMPTY_IDX {
                    let entry = &self.entries[idx as usize];
                    // Verify exact cell coordinates because distinct cells can share a bucket.
                    if entry.cell_x == cx && entry.cell_y == cy {
                        let dx = f64::from(entry.x_m) - qx;
                        let dy = f64::from(entry.y_m) - qy;
                        if dx * dx + dy * dy <= radius_sq {
                            out[written] = entry.entity_idx;
                            written += 1;
                            if written == out.len() {
                                return written;
                            }
                        }
                    }
                    idx = entry.next;
                }
            }
        }

        written
    }

    fn query_linear_into(&self, qx: f64, qy: f64, radius_sq: f64, out: &mut [u32]) -> usize {
        let mut written = 0;
        for entry in &self.entries[..self.len] {
            let dx = f64::from(entry.x_m) - qx;
            let dy = f64::from(entry.y_m) - qy;
            if dx * dx + dy * dy <= radius_sq {
                out[written] = entry.entity_idx;
                written += 1;
                if written == out.len() {
                    return written;
                }
            }
        }
        written
    }

    #[inline]
    fn cell_coord(&self, coord_m: f64) -> i32 {
        (coord_m / f64::from(self.cell_size_m))
            .floor()
            .clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32
    }
}

impl Clone for SpatialHashIndex {
    fn clone(&self) -> Self {
        let mut entries = Vec::with_capacity(self.entries.capacity());
        entries.extend_from_slice(&self.entries);

        let mut bucket_heads = Vec::with_capacity(self.bucket_heads.capacity());
        bucket_heads.extend_from_slice(&self.bucket_heads);

        let mut bucket_epochs = Vec::with_capacity(self.bucket_epochs.capacity());
        bucket_epochs.extend_from_slice(&self.bucket_epochs);

        Self {
            cell_size_m: self.cell_size_m,
            entries,
            len: self.len,
            bucket_heads,
            bucket_epochs,
            bucket_mask: self.bucket_mask,
            epoch: self.epoch,
        }
    }
}

#[inline]
fn hash_cell(cx: i32, cy: i32) -> usize {
    let h = (cx as u32).wrapping_mul(73_856_093) ^ (cy as u32).wrapping_mul(19_349_663);
    let mut x = h;
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x as usize
}

#[cfg(test)]
mod tests {
    use super::SpatialHashIndex;

    #[test]
    fn insert_and_query_radius_accuracy() {
        let mut index = SpatialHashIndex::new(300, 50.0);
        assert!(index.is_empty());
        assert_eq!(index.capacity(), 300);

        assert!(index.insert(1, 0.0, 0.0));
        assert!(index.insert(2, 30.0, 40.0)); // distance = 50.0 (exact boundary)
        assert!(index.insert(3, 30.1, 40.0)); // distance > 50.0
        assert!(index.insert(4, -20.0, -15.0)); // distance = 25.0 (negative coords)
        assert!(index.insert(5, 500.0, 500.0)); // far away
        assert_eq!(index.len(), 5);
        assert!(!index.is_empty());

        let mut out = [0_u32; 16];
        let count = index.query_radius_into(0.0, 0.0, 50.0, &mut out);
        let mut results = out[..count].to_vec();
        results.sort_unstable();
        assert_eq!(results, vec![1, 2, 4]);
    }

    #[test]
    fn query_zero_radius_matches_exact_point_and_rejects_invalid() {
        let mut index = SpatialHashIndex::new(16, 25.0);
        assert!(index.insert(10, 12.5, -7.5));
        assert!(index.insert(11, 12.6, -7.5));

        let mut out = [0_u32; 8];
        let count = index.query_radius_into(12.5, -7.5, 0.0, &mut out);
        assert_eq!(count, 1);
        assert_eq!(out[0], 10);

        assert_eq!(index.query_radius_into(12.5, -7.5, -1.0, &mut out), 0);
        assert_eq!(index.query_radius_into(f32::NAN, 0.0, 10.0, &mut out), 0);
        assert_eq!(
            index.query_radius_into(0.0, f32::INFINITY, 10.0, &mut out),
            0
        );
        assert_eq!(index.query_radius_into(0.0, 0.0, f32::NAN, &mut out), 0);
        assert_eq!(
            index.query_radius_into(0.0, 0.0, f32::INFINITY, &mut out),
            0
        );
    }

    #[test]
    fn epoch_clear_reuses_capacity_without_stale_results() {
        let mut index = SpatialHashIndex::new(300, 50.0);
        let initial_cap = index.capacity();

        for i in 0..300_u32 {
            assert!(index.insert(i, (i as f32) * 2.0, 0.0));
        }
        assert_eq!(index.len(), 300);
        assert!(!index.insert(999, 0.0, 0.0));

        index.clear();
        assert_eq!(index.len(), 0);
        assert!(index.is_empty());
        assert_eq!(index.capacity(), initial_cap);

        let mut out = [0_u32; 32];
        assert_eq!(index.query_radius_into(0.0, 0.0, 100.0, &mut out), 0);

        assert!(index.insert(42, 5.0, 5.0));
        assert_eq!(index.len(), 1);
        let count = index.query_radius_into(0.0, 0.0, 10.0, &mut out);
        assert_eq!(count, 1);
        assert_eq!(out[0], 42);
    }

    #[test]
    fn rejects_nan_and_infinite_coordinates() {
        let mut index = SpatialHashIndex::new(10, 50.0);
        assert!(!index.insert(1, f32::NAN, 0.0));
        assert!(!index.insert(2, 0.0, f32::NAN));
        assert!(!index.insert(3, f32::INFINITY, 0.0));
        assert!(!index.insert(4, 0.0, f32::NEG_INFINITY));
        assert_eq!(index.len(), 0);
        assert!(index.is_empty());

        assert!(index.insert(5, 1.0, 1.0));
        assert_eq!(index.len(), 1);
    }

    #[test]
    fn clone_preserves_full_preallocated_capacity() {
        let mut index = SpatialHashIndex::new(300, 50.0);
        assert!(index.insert(7, 10.0, 10.0));
        assert!(index.insert(8, 20.0, 20.0));

        let mut cloned = index.clone();
        assert_eq!(cloned.capacity(), 300);
        assert_eq!(cloned.len(), 2);

        let mut out = [0_u32; 8];
        let count = cloned.query_radius_into(10.0, 10.0, 5.0, &mut out);
        assert_eq!(count, 1);
        assert_eq!(out[0], 7);

        cloned.clear();
        assert_eq!(cloned.len(), 0);
        assert_eq!(index.len(), 2);
        assert_eq!(cloned.capacity(), 300);
    }

    #[test]
    fn query_truncates_to_out_slice_length() {
        let mut index = SpatialHashIndex::new(32, 50.0);
        for i in 0..10_u32 {
            assert!(index.insert(100 + i, i as f32, 0.0));
        }

        let mut out = [0_u32; 3];
        let count = index.query_radius_into(5.0, 0.0, 100.0, &mut out);
        assert_eq!(count, 3);
        for &id in &out {
            assert!((100..110).contains(&id));
        }

        let mut empty_out: [u32; 0] = [];
        assert_eq!(index.query_radius_into(5.0, 0.0, 100.0, &mut empty_out), 0);
    }

    #[test]
    fn large_radius_query_handles_wide_bounds_without_stalling() {
        let mut index = SpatialHashIndex::new(64, 10.0);
        assert!(index.insert(1, -5000.0, 5000.0));
        assert!(index.insert(2, 5000.0, -5000.0));

        let mut out = [0_u32; 8];
        let count = index.query_radius_into(0.0, 0.0, 10_000.0, &mut out);
        let mut results = out[..count].to_vec();
        results.sort_unstable();
        assert_eq!(results, vec![1, 2]);
    }

    #[test]
    fn zero_capacity_index_is_safe_and_non_allocating() {
        let mut index = SpatialHashIndex::new(0, 50.0);
        assert_eq!(index.capacity(), 0);
        assert!(index.is_empty());
        assert!(!index.insert(1, 0.0, 0.0));
        index.clear();
        let mut out = [0_u32; 4];
        assert_eq!(index.query_radius_into(0.0, 0.0, 10.0, &mut out), 0);
    }
}
