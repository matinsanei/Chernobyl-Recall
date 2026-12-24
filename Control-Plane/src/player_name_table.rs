//! Zero-allocation fixed-buffer player callsign table for 60 Hz lobby ticks.
//!
//! Pre-allocates `MAX_PLAYERS` (300) fixed `[u8; MAX_NAME_BYTES]` (32-byte)
//! slots once at construction so `set_name`, `get_name`, and `clear` perform
//! zero heap allocations during hot simulation ticks.

/// Maximum number of player slots per lobby instance.
pub const MAX_PLAYERS: usize = 300;

/// Maximum UTF-8 byte length stored per player callsign.
pub const MAX_NAME_BYTES: usize = 32;

#[derive(Debug, Clone, Copy)]
struct NameSlot {
    buf: [u8; MAX_NAME_BYTES],
    len: u8,
}

impl NameSlot {
    const EMPTY: Self = Self {
        buf: [0; MAX_NAME_BYTES],
        len: 0,
    };

    #[inline]
    fn clear(&mut self) {
        self.buf.fill(0);
        self.len = 0;
    }
}

/// Fixed-capacity player callsign table backed by a single pre-allocated buffer.
#[derive(Debug, Clone)]
pub struct PlayerNameTable {
    slots: Box<[NameSlot]>,
}

impl Default for PlayerNameTable {
    fn default() -> Self {
        Self::new()
    }
}

impl PlayerNameTable {
    /// Allocates all `MAX_PLAYERS` callsign slots upfront.
    pub fn new() -> Self {
        Self {
            slots: vec![NameSlot::EMPTY; MAX_PLAYERS].into_boxed_slice(),
        }
    }

    /// Writes `name` into `slot`, truncating at a valid UTF-8 character boundary
    /// within `MAX_NAME_BYTES`. Returns `false` if `slot >= MAX_PLAYERS`.
    pub fn set_name(&mut self, slot: usize, name: &str) -> bool {
        let Some(entry) = self.slots.get_mut(slot) else {
            return false;
        };

        let end = truncate_utf8_boundary(name, MAX_NAME_BYTES);
        entry.buf.fill(0);
        entry.buf[..end].copy_from_slice(&name.as_bytes()[..end]);
        entry.len = end as u8;
        true
    }

    /// Returns the stored callsign for `slot` in O(1) time without allocating,
    /// or `None` if `slot` is out of bounds or empty/cleared.
    pub fn get_name(&self, slot: usize) -> Option<&str> {
        let entry = self.slots.get(slot)?;
        let len = usize::from(entry.len);
        if len == 0 || len > MAX_NAME_BYTES {
            return None;
        }
        std::str::from_utf8(&entry.buf[..len]).ok()
    }

    /// Clears `slot` and zeroes its backing bytes. Returns `false` if `slot >= MAX_PLAYERS`.
    pub fn clear(&mut self, slot: usize) -> bool {
        let Some(entry) = self.slots.get_mut(slot) else {
            return false;
        };
        entry.clear();
        true
    }

    /// Clears all player callsign slots without reallocating.
    pub fn clear_all(&mut self) {
        for entry in &mut self.slots {
            entry.clear();
        }
    }
}

#[inline]
fn truncate_utf8_boundary(s: &str, max_bytes: usize) -> usize {
    let mut end = s.len().min(max_bytes);
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    end
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_set_and_get_ascii_name() {
        let mut table = PlayerNameTable::new();
        assert_eq!(table.get_name(0), None);

        assert!(table.set_name(0, "Strelok"));
        assert_eq!(table.get_name(0), Some("Strelok"));

        // Exact 32-byte ASCII name fits completely.
        let exact_32 = "ABCDEFGHIJKLMNOPQRSTUVWXYZ012345";
        assert_eq!(exact_32.len(), MAX_NAME_BYTES);
        assert!(table.set_name(1, exact_32));
        assert_eq!(table.get_name(1), Some(exact_32));

        // >32-byte ASCII name is truncated to 32 bytes.
        let over_32 = "ABCDEFGHIJKLMNOPQRSTUVWXYZ012345_EXTRA";
        assert!(table.set_name(2, over_32));
        assert_eq!(table.get_name(2), Some(exact_32));
    }

    #[test]
    fn test_utf8_char_boundary_truncation() {
        let mut table = PlayerNameTable::new();

        // 15 Cyrillic chars (2 bytes each = 30 bytes) + 1 3-byte symbol = 33 bytes.
        // Truncating at byte 32 would split the 3-byte symbol, so it must back off to 30 bytes.
        let cyrillic_prefix = "АБВГДЕЖЗИЙКЛМНО";
        assert_eq!(cyrillic_prefix.len(), 30);
        let name = format!("{cyrillic_prefix}☢");
        assert_eq!(name.len(), 33);

        assert!(table.set_name(5, &name));
        let stored = table
            .get_name(5)
            .expect("slot 5 should contain truncated name");
        assert_eq!(stored, cyrillic_prefix);
        assert!(stored.len() <= MAX_NAME_BYTES);

        // 30 ASCII bytes + 4-byte emoji = 34 bytes -> must back off to 30 bytes.
        let ascii_30 = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        assert_eq!(ascii_30.len(), 30);
        let emoji_name = format!("{ascii_30}🦀");
        assert_eq!(emoji_name.len(), 34);
        assert!(table.set_name(7, &emoji_name));
        assert_eq!(table.get_name(7), Some(ascii_30));

        // 31 ASCII bytes + 2-byte char = 33 bytes -> must truncate to 31 bytes.
        let ascii_31 = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        assert_eq!(ascii_31.len(), 31);
        let boundary_31 = format!("{ascii_31}é");
        assert_eq!(boundary_31.len(), 33);

        assert!(table.set_name(6, &boundary_31));
        assert_eq!(table.get_name(6), Some(ascii_31));
    }

    #[test]
    fn test_out_of_bounds_slot_safety() {
        let mut table = PlayerNameTable::new();

        assert!(!table.set_name(MAX_PLAYERS, "OutOfBounds"));
        assert!(!table.set_name(usize::MAX, "WayOutOfBounds"));
        assert_eq!(table.get_name(MAX_PLAYERS), None);
        assert_eq!(table.get_name(usize::MAX), None);
        assert!(!table.clear(MAX_PLAYERS));
        assert!(!table.clear(usize::MAX));
    }

    #[test]
    fn test_overwrite_and_clear_hygiene() {
        let mut table = PlayerNameTable::new();
        let long_name = "0123456789abcdef0123456789abcdef";
        assert!(table.set_name(10, long_name));
        assert_eq!(table.get_name(10), Some(long_name));

        // Overwrite with shorter name and verify trailing bytes are zeroed.
        assert!(table.set_name(10, "Degtyarev"));
        assert_eq!(table.get_name(10), Some("Degtyarev"));
        assert!(table.slots[10].buf[9..].iter().all(|&b| b == 0));

        // Clear slot and verify both buffer and length are zeroed.
        assert!(table.clear(10));
        assert_eq!(table.get_name(10), None);
        assert_eq!(table.slots[10].len, 0);
        assert!(table.slots[10].buf.iter().all(|&b| b == 0));

        // Setting an empty string behaves cleanly as empty.
        assert!(table.set_name(10, ""));
        assert_eq!(table.get_name(10), None);
    }

    #[test]
    fn test_zero_reallocation_pointer_stability() {
        let mut table = PlayerNameTable::new();
        assert_eq!(table.slots.len(), MAX_PLAYERS);
        let initial_ptr = table.slots.as_ptr();

        for round in 0..30 {
            for slot in 0..MAX_PLAYERS {
                let name = if round % 2 == 0 {
                    "Сталкер_Зона_Отчуждения_2026"
                } else {
                    "MarkedOne"
                };
                assert!(table.set_name(slot, name));
                assert!(table.get_name(slot).is_some());
            }
            if round % 5 == 0 {
                table.clear_all();
            }
        }

        assert_eq!(table.slots.as_ptr(), initial_ptr);
        assert_eq!(table.slots.len(), MAX_PLAYERS);
    }
}
