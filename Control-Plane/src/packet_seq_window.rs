//! Zero-allocation, stack-allocated 64-packet sliding sequence and replay-protection window.

/// Number of preceding sequence numbers tracked in the 64-bit acknowledgement mask.
pub const WINDOW_SIZE: u16 = 64;

/// Reason a packet sequence number was rejected by [`SeqWindow64::accept`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeqReject {
    /// Sequence number was already accepted within the active window.
    Duplicate,
    /// Sequence number is more than 64 packets behind `latest_seq`.
    Stale,
}

/// Returns `true` if `a` is strictly newer than `b` under 16-bit wrap-around arithmetic.
#[inline]
#[must_use]
pub const fn seq_gt(a: u16, b: u16) -> bool {
    a != b && a.wrapping_sub(b) < 0x8000
}

/// Stack-allocated, `Copy`, zero-heap-allocation 64-packet sliding sequence window.
///
/// Tracks `latest_seq` and a 64-bit mask where bit `k` (`0..64`) indicates whether
/// `latest_seq.wrapping_sub((k + 1) as u16)` has been received.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SeqWindow64 {
    latest_seq: u16,
    ack_mask: u64,
    initialized: bool,
}

impl SeqWindow64 {
    /// Creates an empty, uninitialized sequence window.
    #[inline]
    #[must_use]
    pub const fn new() -> Self {
        Self {
            latest_seq: 0,
            ack_mask: 0,
            initialized: false,
        }
    }

    /// Returns `true` after at least one packet has been accepted.
    #[inline]
    #[must_use]
    pub const fn is_initialized(&self) -> bool {
        self.initialized
    }

    /// Returns the highest accepted sequence number (or `0` if uninitialized).
    #[inline]
    #[must_use]
    pub const fn latest_seq(&self) -> u16 {
        self.latest_seq
    }

    /// Returns the 64-bit acknowledgement / replay-protection mask.
    #[inline]
    #[must_use]
    pub const fn ack_mask_u64(&self) -> u64 {
        self.ack_mask
    }

    /// Exports `(latest_seq, ack_mask_u64)` for wire packet headers.
    #[inline]
    #[must_use]
    pub const fn export(&self) -> (u16, u64) {
        (self.latest_seq, self.ack_mask)
    }

    /// Validates and records `seq`, rejecting duplicates and stale packets (`> 64` behind).
    pub fn accept(&mut self, seq: u16) -> Result<(), SeqReject> {
        if !self.initialized {
            self.initialized = true;
            self.latest_seq = seq;
            self.ack_mask = 0;
            return Ok(());
        }

        if seq == self.latest_seq {
            return Err(SeqReject::Duplicate);
        }

        if seq_gt(seq, self.latest_seq) {
            let shift = seq.wrapping_sub(self.latest_seq);
            self.ack_mask = if shift > WINDOW_SIZE {
                0
            } else if shift == WINDOW_SIZE {
                1u64 << (WINDOW_SIZE - 1)
            } else {
                (self.ack_mask << shift) | (1u64 << (shift - 1))
            };
            self.latest_seq = seq;
            return Ok(());
        }

        let delta = self.latest_seq.wrapping_sub(seq);
        if delta > WINDOW_SIZE {
            return Err(SeqReject::Stale);
        }

        let bit = 1u64 << (delta - 1);
        if (self.ack_mask & bit) != 0 {
            return Err(SeqReject::Duplicate);
        }

        self.ack_mask |= bit;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in_order_advance_updates_latest_and_mask() {
        let mut win = SeqWindow64::new();
        assert!(!win.is_initialized());
        assert_eq!(win.export(), (0, 0));

        assert_eq!(win.accept(0), Ok(()));
        assert!(win.is_initialized());
        assert_eq!(win.export(), (0, 0));

        assert_eq!(win.accept(1), Ok(()));
        assert_eq!(win.export(), (1, 0b1));

        assert_eq!(win.accept(2), Ok(()));
        assert_eq!(win.export(), (2, 0b11));

        assert_eq!(win.accept(3), Ok(()));
        assert_eq!(win.export(), (3, 0b111));
    }

    #[test]
    fn u16_wrap_around_arithmetic_and_window_advance() {
        assert!(seq_gt(0, u16::MAX));
        assert!(!seq_gt(u16::MAX, 0));
        assert!(seq_gt(10, 65_530));
        assert!(!seq_gt(65_530, 10));
        assert!(!seq_gt(42, 42));
        assert!(seq_gt(32_767, 0));
        assert!(!seq_gt(32_768, 0));

        let mut win = SeqWindow64::new();
        assert_eq!(win.accept(u16::MAX - 1), Ok(()));
        assert_eq!(win.accept(u16::MAX), Ok(()));
        assert_eq!(win.accept(0), Ok(()));
        assert_eq!(win.accept(1), Ok(()));
        assert_eq!(win.export(), (1, 0b111));
    }

    #[test]
    fn duplicate_and_replay_packets_are_rejected() {
        let mut win = SeqWindow64::new();
        assert_eq!(win.accept(10), Ok(()));
        assert_eq!(win.accept(10), Err(SeqReject::Duplicate));

        assert_eq!(win.accept(12), Ok(()));
        assert_eq!(win.accept(11), Ok(()));
        assert_eq!(win.accept(11), Err(SeqReject::Duplicate));
        assert_eq!(win.accept(10), Err(SeqReject::Duplicate));
        assert_eq!(win.accept(12), Err(SeqReject::Duplicate));
        assert_eq!(win.export(), (12, 0b11));
    }

    #[test]
    fn out_of_order_packets_set_expected_bitmask_bits() {
        let mut win = SeqWindow64::new();
        assert_eq!(win.accept(100), Ok(()));
        assert_eq!(win.accept(97), Ok(())); // delta = 3 -> bit 2
        assert_eq!(win.accept(99), Ok(())); // delta = 1 -> bit 0
        assert_eq!(win.accept(36), Ok(())); // delta = 64 -> bit 63

        let expected_mask = (1u64 << 0) | (1u64 << 2) | (1u64 << 63);
        assert_eq!(win.export(), (100, expected_mask));
        assert_eq!(win.accept(97), Err(SeqReject::Duplicate));
    }

    #[test]
    fn stale_packets_more_than_64_behind_are_rejected() {
        let mut win = SeqWindow64::new();
        assert_eq!(win.accept(100), Ok(()));
        assert_eq!(win.accept(36), Ok(())); // exactly 64 behind -> accepted
        assert_eq!(win.accept(35), Err(SeqReject::Stale)); // 65 behind -> rejected
        assert_eq!(win.export(), (100, 1u64 << 63));

        // Wrap-around stale check: latest = 10, seq = 65480 -> delta = 66 > 64
        let mut wrap_win = SeqWindow64::new();
        assert_eq!(wrap_win.accept(10), Ok(()));
        assert_eq!(wrap_win.accept(65_480), Err(SeqReject::Stale));
        assert_eq!(wrap_win.export(), (10, 0));
    }

    #[test]
    fn large_forward_jump_resets_or_shifts_mask_cleanly() {
        // Exact 64-step jump keeps only the previous latest_seq at bit 63.
        let mut win64 = SeqWindow64::new();
        assert_eq!(win64.accept(0), Ok(()));
        assert_eq!(win64.accept(64), Ok(()));
        assert_eq!(win64.export(), (64, 1u64 << 63));

        // Jump > 64 resets mask to 0.
        let mut win_gt64 = SeqWindow64::new();
        assert_eq!(win_gt64.accept(0), Ok(()));
        assert_eq!(win_gt64.accept(1), Ok(()));
        assert_eq!(win_gt64.accept(2), Ok(()));
        assert_eq!(win_gt64.accept(67), Ok(()));
        assert_eq!(win_gt64.export(), (67, 0));

        // Wrap-around jump > 64 resets mask to 0.
        let mut wrap_jump = SeqWindow64::new();
        assert_eq!(wrap_jump.accept(65_530), Ok(()));
        assert_eq!(wrap_jump.accept(65_531), Ok(()));
        assert_eq!(wrap_jump.accept(100), Ok(()));
        assert_eq!(wrap_jump.export(), (100, 0));
    }

    #[test]
    fn window_is_copy_and_stack_allocated() {
        let mut win = SeqWindow64::new();
        assert_eq!(win.accept(5), Ok(()));
        let copy_win = win;
        assert_eq!(win.export(), copy_win.export());
        assert!(std::mem::size_of::<SeqWindow64>() <= 16);
    }
}
