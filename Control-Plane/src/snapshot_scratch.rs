//! Pre-allocated per-tick AOI candidate and snapshot packet-encoding scratch buffers.
//!
//! Designed for 300-player 60 Hz lobby ticks with zero per-tick heap allocations
//! during AOI gather, selection, and packet serialization.

pub const DEFAULT_MAX_PLAYERS: usize = 300;
pub const DEFAULT_MAX_AOI_ACTORS: usize = 32;
pub const SNAPSHOT_HEADER_BYTES: usize = 19;
pub const SNAPSHOT_ACTOR_BYTES: usize = 25;
pub const DEFAULT_PACKET_BUF_CAPACITY: usize = 1024;
pub const PKT_STATE_SNAPSHOT: u8 = 0x82;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AoiCandidate {
    pub dist_sq: f32,
    pub slot_idx: u16,
    pub player_id: u32,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub yaw: f32,
    pub hp: f32,
    pub flags: u8,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SnapshotHeader {
    pub server_tick: u32,
    pub client_ts_us: u64,
    pub emission_radius: f32,
}

pub struct SnapshotScratch {
    candidates: Vec<AoiCandidate>,
    packet_buf: Vec<u8>,
    max_aoi_actors: usize,
}

impl Default for SnapshotScratch {
    fn default() -> Self {
        Self::with_300_player_defaults()
    }
}

impl SnapshotScratch {
    pub fn new(max_players: usize, max_aoi_actors: usize) -> Self {
        let required_packet_bytes = SNAPSHOT_HEADER_BYTES
            .saturating_add(max_aoi_actors.saturating_mul(SNAPSHOT_ACTOR_BYTES));
        let packet_cap = DEFAULT_PACKET_BUF_CAPACITY.max(required_packet_bytes);
        Self {
            candidates: Vec::with_capacity(max_players),
            packet_buf: Vec::with_capacity(packet_cap),
            max_aoi_actors,
        }
    }

    pub fn with_300_player_defaults() -> Self {
        Self::new(DEFAULT_MAX_PLAYERS, DEFAULT_MAX_AOI_ACTORS)
    }

    pub fn reset(&mut self) {
        self.candidates.clear();
        self.packet_buf.clear();
    }

    pub fn clear(&mut self) {
        self.reset();
    }

    /// Appends a candidate only if pre-allocated capacity allows it.
    /// Returns `false` if the buffer is already at capacity so no heap reallocation occurs.
    pub fn push_candidate(&mut self, candidate: AoiCandidate) -> bool {
        if self.candidates.len() >= self.candidates.capacity() {
            return false;
        }
        self.candidates.push(candidate);
        true
    }

    pub fn select_nearest_aoi(&mut self) -> &[AoiCandidate] {
        if self.max_aoi_actors == 0 {
            self.candidates.clear();
            return &self.candidates;
        }
        if self.candidates.len() > self.max_aoi_actors {
            self.candidates
                .select_nth_unstable_by(self.max_aoi_actors, |a, b| {
                    a.dist_sq.total_cmp(&b.dist_sq)
                });
            self.candidates.truncate(self.max_aoi_actors);
        }
        &self.candidates
    }

    pub fn encode_snapshot(&mut self, header: SnapshotHeader) -> &[u8] {
        self.packet_buf.clear();

        let count = self
            .candidates
            .len()
            .min(self.max_aoi_actors)
            .min(u16::MAX as usize);

        self.packet_buf.push(PKT_STATE_SNAPSHOT);
        self.packet_buf
            .extend_from_slice(&header.server_tick.to_le_bytes());
        self.packet_buf
            .extend_from_slice(&header.client_ts_us.to_le_bytes());
        self.packet_buf
            .extend_from_slice(&header.emission_radius.to_le_bytes());
        self.packet_buf
            .extend_from_slice(&(count as u16).to_le_bytes());

        for actor in &self.candidates[..count] {
            self.packet_buf
                .extend_from_slice(&actor.player_id.to_le_bytes());
            self.packet_buf.extend_from_slice(&actor.x.to_le_bytes());
            self.packet_buf.extend_from_slice(&actor.y.to_le_bytes());
            self.packet_buf.extend_from_slice(&actor.z.to_le_bytes());
            self.packet_buf.extend_from_slice(&actor.yaw.to_le_bytes());
            self.packet_buf.extend_from_slice(&actor.hp.to_le_bytes());
            self.packet_buf.push(actor.flags);
        }

        &self.packet_buf
    }

    pub fn candidates(&self) -> &[AoiCandidate] {
        &self.candidates
    }

    pub fn packet_bytes(&self) -> &[u8] {
        &self.packet_buf
    }

    pub fn candidates_capacity(&self) -> usize {
        self.candidates.capacity()
    }

    pub fn candidates_ptr(&self) -> *const AoiCandidate {
        self.candidates.as_ptr()
    }

    pub fn packet_buf_capacity(&self) -> usize {
        self.packet_buf.capacity()
    }

    pub fn packet_buf_ptr(&self) -> *const u8 {
        self.packet_buf.as_ptr()
    }

    pub fn max_aoi_actors(&self) -> usize {
        self.max_aoi_actors
    }
}

pub struct SnapshotScratchPool {
    slots: Vec<SnapshotScratch>,
}

impl SnapshotScratchPool {
    pub fn new(pool_size: usize, max_players: usize, max_aoi_actors: usize) -> Self {
        let mut slots = Vec::with_capacity(pool_size);
        for _ in 0..pool_size {
            slots.push(SnapshotScratch::new(max_players, max_aoi_actors));
        }
        Self { slots }
    }

    pub fn for_300_player_lobby(pool_size: usize) -> Self {
        Self::new(pool_size, DEFAULT_MAX_PLAYERS, DEFAULT_MAX_AOI_ACTORS)
    }

    pub fn len(&self) -> usize {
        self.slots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    pub fn get_mut(&mut self, index: usize) -> Option<&mut SnapshotScratch> {
        self.slots.get_mut(index)
    }

    pub fn reset_all(&mut self) {
        for slot in &mut self.slots {
            slot.reset();
        }
    }

    pub fn clear_all(&mut self) {
        self.reset_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_candidate(id: u32, dist_sq: f32) -> AoiCandidate {
        AoiCandidate {
            dist_sq,
            slot_idx: id as u16,
            player_id: id,
            x: id as f32,
            y: (id as f32) * 2.0,
            z: 1.5,
            yaw: 0.25,
            hp: 100.0,
            flags: 0x01,
        }
    }

    #[test]
    fn test_300_player_default_capacities() {
        let scratch = SnapshotScratch::with_300_player_defaults();
        assert!(scratch.candidates_capacity() >= DEFAULT_MAX_PLAYERS);
        assert!(scratch.packet_buf_capacity() >= DEFAULT_PACKET_BUF_CAPACITY);
        assert_eq!(scratch.max_aoi_actors(), DEFAULT_MAX_AOI_ACTORS);
        assert!(scratch.candidates().is_empty());
        assert!(scratch.packet_bytes().is_empty());
    }

    #[test]
    fn test_reset_and_clear_preserve_ptr_and_capacity_across_ticks() {
        let mut scratch = SnapshotScratch::with_300_player_defaults();
        let initial_cand_ptr = scratch.candidates_ptr();
        let initial_cand_cap = scratch.candidates_capacity();
        let initial_pkt_ptr = scratch.packet_buf_ptr();
        let initial_pkt_cap = scratch.packet_buf_capacity();

        for tick in 0..100_u32 {
            for i in 0..DEFAULT_MAX_PLAYERS as u32 {
                let dist_sq = ((DEFAULT_MAX_PLAYERS as u32 - i) as f32) * 1.5;
                assert!(scratch.push_candidate(make_candidate(i + 1, dist_sq)));
            }

            let selected = scratch.select_nearest_aoi();
            assert_eq!(selected.len(), DEFAULT_MAX_AOI_ACTORS);

            let pkt = scratch.encode_snapshot(SnapshotHeader {
                server_tick: tick,
                client_ts_us: 1_000_000 + tick as u64,
                emission_radius: 3500.0,
            });
            assert_eq!(
                pkt.len(),
                SNAPSHOT_HEADER_BYTES + DEFAULT_MAX_AOI_ACTORS * SNAPSHOT_ACTOR_BYTES
            );

            if tick % 2 == 0 {
                scratch.reset();
            } else {
                scratch.clear();
            }

            assert!(scratch.candidates().is_empty());
            assert!(scratch.packet_bytes().is_empty());
            assert_eq!(scratch.candidates_ptr(), initial_cand_ptr);
            assert_eq!(scratch.candidates_capacity(), initial_cand_cap);
            assert_eq!(scratch.packet_buf_ptr(), initial_pkt_ptr);
            assert_eq!(scratch.packet_buf_capacity(), initial_pkt_cap);
        }
    }

    #[test]
    fn test_push_candidate_caps_at_preallocated_capacity() {
        let mut scratch = SnapshotScratch::with_300_player_defaults();
        let cap = scratch.candidates_capacity();
        let ptr = scratch.candidates_ptr();

        for i in 0..cap {
            assert!(scratch.push_candidate(make_candidate(i as u32, i as f32)));
        }
        assert!(!scratch.push_candidate(make_candidate(9999, 0.0)));
        assert_eq!(scratch.candidates().len(), cap);
        assert_eq!(scratch.candidates_capacity(), cap);
        assert_eq!(scratch.candidates_ptr(), ptr);
    }

    #[test]
    fn test_encode_snapshot_wire_format_and_aoi_truncation() {
        let mut scratch = SnapshotScratch::with_300_player_defaults();
        for i in 0..50_u32 {
            let dist_sq = (50 - i) as f32;
            assert!(scratch.push_candidate(make_candidate(i + 1, dist_sq)));
        }

        let selected = scratch.select_nearest_aoi();
        assert_eq!(selected.len(), DEFAULT_MAX_AOI_ACTORS);
        assert!(selected.iter().any(|c| c.player_id == 50));
        assert!(!selected.iter().any(|c| c.player_id == 1));

        let pkt = scratch.encode_snapshot(SnapshotHeader {
            server_tick: 42,
            client_ts_us: 987_654_321,
            emission_radius: 1250.5,
        });

        assert_eq!(pkt[0], PKT_STATE_SNAPSHOT);
        assert_eq!(u32::from_le_bytes(pkt[1..5].try_into().unwrap()), 42);
        assert_eq!(
            u64::from_le_bytes(pkt[5..13].try_into().unwrap()),
            987_654_321
        );
        assert_eq!(f32::from_le_bytes(pkt[13..17].try_into().unwrap()), 1250.5);
        assert_eq!(
            u16::from_le_bytes(pkt[17..19].try_into().unwrap()),
            DEFAULT_MAX_AOI_ACTORS as u16
        );
        assert_eq!(
            pkt.len(),
            SNAPSHOT_HEADER_BYTES + DEFAULT_MAX_AOI_ACTORS * SNAPSHOT_ACTOR_BYTES
        );
    }

    #[test]
    fn test_scratch_pool_reset_all_preserves_all_slot_pointers() {
        let mut pool = SnapshotScratchPool::for_300_player_lobby(4);
        assert_eq!(pool.len(), 4);
        assert!(!pool.is_empty());

        let mut initial_ptrs = Vec::with_capacity(4);
        for idx in 0..4 {
            let slot = pool.get_mut(idx).expect("slot exists");
            initial_ptrs.push((
                slot.candidates_ptr(),
                slot.candidates_capacity(),
                slot.packet_buf_ptr(),
                slot.packet_buf_capacity(),
            ));
        }

        for tick in 0..10_u32 {
            for idx in 0..4 {
                let slot = pool.get_mut(idx).unwrap();
                assert!(slot.push_candidate(make_candidate(idx as u32 + 1, 10.0)));
                let _ = slot.encode_snapshot(SnapshotHeader {
                    server_tick: tick,
                    client_ts_us: tick as u64,
                    emission_radius: 4000.0,
                });
            }
            pool.reset_all();
            for (idx, &(c_ptr, c_cap, p_ptr, p_cap)) in initial_ptrs.iter().enumerate() {
                let slot = pool.get_mut(idx).unwrap();
                assert!(slot.candidates().is_empty());
                assert!(slot.packet_bytes().is_empty());
                assert_eq!(slot.candidates_ptr(), c_ptr);
                assert_eq!(slot.candidates_capacity(), c_cap);
                assert_eq!(slot.packet_buf_ptr(), p_ptr);
                assert_eq!(slot.packet_buf_capacity(), p_cap);
            }
        }
    }
}
