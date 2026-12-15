//! Zero-allocation 300-player Area-of-Interest (AOI) membership bitset and delta tracker.
//!
//! Designed for 60 Hz hot-path tick loops where per-tick `HashSet` or `Vec` allocations
//! would degrade `p99` tick latency.

/// Maximum number of players tracked per lobby AOI bitset.
pub const MAX_AOI_PLAYERS: usize = 300;

/// Number of `u64` words required to store `MAX_AOI_PLAYERS` bits (`5 * 64 = 320 >= 300`).
const BITSET_WORDS: usize = 5;

/// Fixed-size 300-bit player AOI membership set backed by `[u64; 5]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AoiBitset300 {
    words: [u64; BITSET_WORDS],
}

impl AoiBitset300 {
    /// Creates an empty 300-player AOI bitset.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            words: [0; BITSET_WORDS],
        }
    }

    /// Clears all membership bits in place.
    #[inline]
    pub fn clear(&mut self) {
        self.words = [0; BITSET_WORDS];
    }

    /// Sets the membership bit for `slot`. Returns `false` if `slot >= MAX_AOI_PLAYERS`.
    #[inline]
    pub fn set(&mut self, slot: u16) -> bool {
        let idx = slot as usize;
        if idx >= MAX_AOI_PLAYERS {
            return false;
        }
        self.words[idx >> 6] |= 1u64 << (idx & 63);
        true
    }

    /// Clears the membership bit for `slot`. Returns `false` if `slot >= MAX_AOI_PLAYERS`.
    #[inline]
    pub fn clear_bit(&mut self, slot: u16) -> bool {
        let idx = slot as usize;
        if idx >= MAX_AOI_PLAYERS {
            return false;
        }
        self.words[idx >> 6] &= !(1u64 << (idx & 63));
        true
    }

    /// Returns `true` if `slot` is present in the AOI bitset (always `false` if `slot >= 300`).
    #[must_use]
    #[inline]
    pub fn contains(&self, slot: u16) -> bool {
        let idx = slot as usize;
        if idx >= MAX_AOI_PLAYERS {
            return false;
        }
        (self.words[idx >> 6] & (1u64 << (idx & 63))) != 0
    }

    /// Returns the number of active players in the AOI bitset.
    #[must_use]
    #[inline]
    pub fn count(&self) -> usize {
        self.words.iter().map(|w| w.count_ones() as usize).sum()
    }

    /// Returns `true` if no players are present in the AOI bitset.
    #[must_use]
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.words == [0; BITSET_WORDS]
    }

    /// Computes the AOI delta (`entered`, `exited`, `retained`) from `self` (previous tick)
    /// to `next` (current tick) into `out` without heap allocations.
    #[inline]
    pub fn delta_into(&self, next: &Self, out: &mut AoiDelta) {
        out.compute_into(self, next);
    }
}

/// Pre-allocated delta output for AOI transitions (`entered`, `exited`, `retained`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AoiDelta {
    entered: [u16; MAX_AOI_PLAYERS],
    entered_len: usize,
    exited: [u16; MAX_AOI_PLAYERS],
    exited_len: usize,
    retained: [u16; MAX_AOI_PLAYERS],
    retained_len: usize,
}

impl Default for AoiDelta {
    fn default() -> Self {
        Self::new()
    }
}

impl AoiDelta {
    /// Creates an empty pre-allocated `AoiDelta`.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            entered: [0; MAX_AOI_PLAYERS],
            entered_len: 0,
            exited: [0; MAX_AOI_PLAYERS],
            exited_len: 0,
            retained: [0; MAX_AOI_PLAYERS],
            retained_len: 0,
        }
    }

    /// Resets the delta lengths to zero without zeroing the backing arrays.
    #[inline]
    pub fn clear(&mut self) {
        self.entered_len = 0;
        self.exited_len = 0;
        self.retained_len = 0;
    }

    /// Computes `entered`, `exited`, and `retained` slot indices from `prev` and `next`
    /// purely via bitwise operations (`&`, `!`, `^`, `trailing_zeros`).
    #[inline]
    pub fn compute_into(&mut self, prev: &AoiBitset300, next: &AoiBitset300) {
        self.clear();

        for word_idx in 0..BITSET_WORDS {
            let p = prev.words[word_idx];
            let n = next.words[word_idx];
            let base = (word_idx * 64) as u16;

            let changed = p ^ n;
            let entered_bits = changed & n;
            let exited_bits = changed & p;
            let retained_bits = p & n;

            extract_bits(entered_bits, base, &mut self.entered, &mut self.entered_len);
            extract_bits(exited_bits, base, &mut self.exited, &mut self.exited_len);
            extract_bits(
                retained_bits,
                base,
                &mut self.retained,
                &mut self.retained_len,
            );
        }
    }

    /// Slots present in `next` that were not in `prev`.
    #[must_use]
    #[inline]
    pub fn entered(&self) -> &[u16] {
        &self.entered[..self.entered_len]
    }

    /// Slots present in `prev` that are no longer in `next`.
    #[must_use]
    #[inline]
    pub fn exited(&self) -> &[u16] {
        &self.exited[..self.exited_len]
    }

    /// Slots present in both `prev` and `next`.
    #[must_use]
    #[inline]
    pub fn retained(&self) -> &[u16] {
        &self.retained[..self.retained_len]
    }
}

#[inline]
fn extract_bits(mut bits: u64, base: u16, out: &mut [u16; MAX_AOI_PLAYERS], len: &mut usize) {
    while bits != 0 {
        let tz = bits.trailing_zeros() as u16;
        let slot = base + tz;
        if (slot as usize) < MAX_AOI_PLAYERS && *len < MAX_AOI_PLAYERS {
            out[*len] = slot;
            *len += 1;
        }
        bits &= bits - 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_bitset_set_clear_and_bounds_safety() {
        let mut bs = AoiBitset300::new();
        assert!(bs.is_empty());
        assert_eq!(bs.count(), 0);

        // Valid boundary slots across u64 word boundaries
        for &slot in &[0u16, 63, 64, 127, 128, 255, 299] {
            assert!(bs.set(slot), "slot {slot} should be valid");
            assert!(bs.contains(slot), "slot {slot} should be set");
        }
        assert_eq!(bs.count(), 7);
        assert!(!bs.is_empty());

        // Out-of-bounds slots (>= 300) must safely return false without panicking
        for &oob in &[300u16, 301, 319, 320, 1024, u16::MAX] {
            assert!(!bs.set(oob), "oob slot {oob} must be rejected");
            assert!(!bs.clear_bit(oob), "oob slot {oob} clear must be rejected");
            assert!(!bs.contains(oob), "oob slot {oob} must not be contained");
        }
        assert_eq!(bs.count(), 7);

        // Clear specific bits
        assert!(bs.clear_bit(64));
        assert!(!bs.contains(64));
        assert_eq!(bs.count(), 6);

        bs.clear();
        assert!(bs.is_empty());
        assert_eq!(bs.count(), 0);
    }

    #[test]
    fn test_aoi_delta_entered_exited_retained_accuracy() {
        let mut prev = AoiBitset300::new();
        let mut next = AoiBitset300::new();

        for &s in &[0u16, 63, 64, 150, 299] {
            assert!(prev.set(s));
        }
        for &s in &[63u16, 64, 128, 200, 299] {
            assert!(next.set(s));
        }

        let mut delta = AoiDelta::new();
        prev.delta_into(&next, &mut delta);

        assert_eq!(delta.entered(), &[128, 200]);
        assert_eq!(delta.exited(), &[0, 150]);
        assert_eq!(delta.retained(), &[63, 64, 299]);
    }

    #[test]
    fn test_aoi_delta_edge_cases_empty_and_full() {
        let mut empty = AoiBitset300::new();
        let mut full = AoiBitset300::new();
        for s in 0..MAX_AOI_PLAYERS as u16 {
            assert!(full.set(s));
        }
        assert_eq!(full.count(), MAX_AOI_PLAYERS);

        let mut delta = AoiDelta::new();

        // empty -> full
        empty.delta_into(&full, &mut delta);
        assert_eq!(delta.entered().len(), MAX_AOI_PLAYERS);
        assert!(delta.exited().is_empty());
        assert!(delta.retained().is_empty());

        // full -> full
        full.delta_into(&full, &mut delta);
        assert!(delta.entered().is_empty());
        assert!(delta.exited().is_empty());
        assert_eq!(delta.retained().len(), MAX_AOI_PLAYERS);

        // full -> empty
        full.delta_into(&empty, &mut delta);
        assert!(delta.entered().is_empty());
        assert_eq!(delta.exited().len(), MAX_AOI_PLAYERS);
        assert!(delta.retained().is_empty());

        // empty -> empty
        empty.clear();
        empty.delta_into(&empty, &mut delta);
        assert!(delta.entered().is_empty());
        assert!(delta.exited().is_empty());
        assert!(delta.retained().is_empty());
    }

    #[test]
    fn test_aoi_delta_300_player_full_tick_churn() {
        let mut prev = AoiBitset300::new();
        let mut next = AoiBitset300::new();
        let mut delta = AoiDelta::new();

        for tick in 0..1_000u16 {
            next.clear();
            // Rotate a 150-player window across all 300 slots
            for offset in 0..150u16 {
                let slot = (tick + offset * 2) % (MAX_AOI_PLAYERS as u16);
                assert!(next.set(slot));
            }

            prev.delta_into(&next, &mut delta);

            assert_eq!(
                delta.entered().len() + delta.retained().len(),
                next.count(),
                "tick {tick}: entered + retained must equal next.count()"
            );
            assert_eq!(
                delta.exited().len() + delta.retained().len(),
                prev.count(),
                "tick {tick}: exited + retained must equal prev.count()"
            );

            prev = next;
        }
    }
}
