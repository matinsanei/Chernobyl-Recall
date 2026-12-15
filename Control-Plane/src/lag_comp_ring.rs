//! Fixed-capacity, pre-allocated lag-compensation snapshot ring buffer.
//!
//! Stores flattened per-frame player poses in a single pre-allocated
//! `Vec<LagCompPose>` (`MAX_LAG_COMP_FRAMES * MAX_LAG_COMP_PLAYERS`) and
//! overwrites old frames in-place with zero per-tick or per-query heap
//! allocations.

/// Maximum number of historical frames retained in the lag-compensation ring.
pub const MAX_LAG_COMP_FRAMES: usize = 32;

/// Maximum number of player poses stored per frame.
pub const MAX_LAG_COMP_PLAYERS: usize = 300;

/// A single player's spatial pose captured for lag-compensation rewind.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LagCompPose {
    pub player_id: u32,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub yaw: f32,
    pub pitch: f32,
    pub active: bool,
}

/// Borrowed view of a single retained lag-compensation frame.
#[derive(Clone, Copy, Debug)]
pub struct LagCompFrame<'a> {
    pub tick: u64,
    pub timestamp_us: u64,
    pub poses: &'a [LagCompPose],
}

#[derive(Clone, Copy, Debug, Default)]
struct FrameMeta {
    tick: u64,
    timestamp_us: u64,
    player_count: usize,
    occupied: bool,
}

/// Fixed-capacity circular buffer of flattened player poses for zero-allocation
/// lag-compensation rewind queries.
pub struct LagCompRing {
    poses: Vec<LagCompPose>,
    frames: [FrameMeta; MAX_LAG_COMP_FRAMES],
    head: usize,
    frame_count: usize,
}

impl Default for LagCompRing {
    fn default() -> Self {
        Self::new()
    }
}

impl LagCompRing {
    /// Allocates the flat backing buffer once (`MAX_LAG_COMP_FRAMES * MAX_LAG_COMP_PLAYERS`).
    pub fn new() -> Self {
        Self {
            poses: vec![LagCompPose::default(); MAX_LAG_COMP_FRAMES * MAX_LAG_COMP_PLAYERS],
            frames: [FrameMeta::default(); MAX_LAG_COMP_FRAMES],
            head: 0,
            frame_count: 0,
        }
    }

    /// Returns the number of occupied frames currently retained (at most `MAX_LAG_COMP_FRAMES`).
    pub fn len_frames(&self) -> usize {
        self.frame_count
    }

    /// Returns `true` if no frames have been recorded yet (or after `clear`).
    pub fn is_empty(&self) -> bool {
        self.frame_count == 0
    }

    /// Returns the capacity of the flat backing `Vec<LagCompPose>`.
    pub fn poses_capacity(&self) -> usize {
        self.poses.capacity()
    }

    /// Returns the raw backing pointer of `poses` for allocation-stability checks.
    pub fn poses_ptr(&self) -> *const LagCompPose {
        self.poses.as_ptr()
    }

    /// Records a snapshot for `tick` and `timestamp_us`, overwriting the oldest frame
    /// in-place once the ring reaches `MAX_LAG_COMP_FRAMES`.
    ///
    /// If `poses.len()` exceeds `MAX_LAG_COMP_PLAYERS`, only the first
    /// `MAX_LAG_COMP_PLAYERS` entries are stored.
    pub fn push_frame(&mut self, tick: u64, timestamp_us: u64, poses: &[LagCompPose]) {
        let slot = self.head;
        let count = poses.len().min(MAX_LAG_COMP_PLAYERS);
        let base = slot * MAX_LAG_COMP_PLAYERS;

        self.poses[base..base + count].copy_from_slice(&poses[..count]);
        self.frames[slot] = FrameMeta {
            tick,
            timestamp_us,
            player_count: count,
            occupied: true,
        };

        self.head = (self.head + 1) % MAX_LAG_COMP_FRAMES;
        if self.frame_count < MAX_LAG_COMP_FRAMES {
            self.frame_count += 1;
        }
    }

    /// Looks up a retained frame by exact server `tick`.
    ///
    /// Returns `None` if the ring is empty or the tick has been evicted.
    pub fn get_frame_by_tick(&self, tick: u64) -> Option<LagCompFrame<'_>> {
        if self.frame_count == 0 {
            return None;
        }

        for (slot, &meta) in self.frames.iter().enumerate() {
            if meta.occupied && meta.tick == tick {
                return Some(self.frame_view(slot, meta));
            }
        }
        None
    }

    /// Finds the retained frame whose `timestamp_us` is closest to `target_ts_us`,
    /// rejecting matches whose absolute difference exceeds `max_delta_us`.
    pub fn get_frame_by_timestamp(
        &self,
        target_ts_us: u64,
        max_delta_us: u64,
    ) -> Option<LagCompFrame<'_>> {
        if self.frame_count == 0 {
            return None;
        }

        let mut best: Option<(usize, FrameMeta, u64)> = None;
        for (slot, &meta) in self.frames.iter().enumerate() {
            if !meta.occupied {
                continue;
            }
            let delta = meta.timestamp_us.abs_diff(target_ts_us);
            if delta <= max_delta_us && best.is_none_or(|(_, _, best_delta)| delta < best_delta) {
                best = Some((slot, meta, delta));
            }
        }

        best.map(|(slot, meta, _)| self.frame_view(slot, meta))
    }

    /// Finds a specific active player's pose within a retained `tick`.
    pub fn find_player_pose(&self, tick: u64, player_id: u32) -> Option<LagCompPose> {
        let frame = self.get_frame_by_tick(tick)?;
        frame
            .poses
            .iter()
            .copied()
            .find(|pose| pose.active && pose.player_id == player_id)
    }

    /// Returns the most recently pushed frame, if any.
    pub fn latest_frame(&self) -> Option<LagCompFrame<'_>> {
        if self.frame_count == 0 {
            return None;
        }
        let latest_slot = (self.head + MAX_LAG_COMP_FRAMES - 1) % MAX_LAG_COMP_FRAMES;
        let meta = self.frames[latest_slot];
        if meta.occupied {
            Some(self.frame_view(latest_slot, meta))
        } else {
            None
        }
    }

    /// Clears all frame metadata without releasing the pre-allocated backing buffer.
    pub fn clear(&mut self) {
        self.frames = [FrameMeta::default(); MAX_LAG_COMP_FRAMES];
        self.head = 0;
        self.frame_count = 0;
    }

    #[inline]
    fn frame_view(&self, slot: usize, meta: FrameMeta) -> LagCompFrame<'_> {
        let base = slot * MAX_LAG_COMP_PLAYERS;
        LagCompFrame {
            tick: meta.tick,
            timestamp_us: meta.timestamp_us,
            poses: &self.poses[base..base + meta.player_count],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_pose(player_id: u32, x: f32) -> LagCompPose {
        LagCompPose {
            player_id,
            x,
            y: 1.0,
            z: 2.0,
            yaw: 0.5,
            pitch: -0.1,
            active: true,
        }
    }

    #[test]
    fn empty_ring_rejects_queries() {
        let ring = LagCompRing::new();
        assert!(ring.is_empty());
        assert_eq!(ring.len_frames(), 0);
        assert_eq!(
            ring.poses_capacity(),
            MAX_LAG_COMP_FRAMES * MAX_LAG_COMP_PLAYERS
        );
        assert!(ring.get_frame_by_tick(0).is_none());
        assert!(ring.get_frame_by_timestamp(10_000, 5_000).is_none());
        assert!(ring.find_player_pose(0, 1).is_none());
        assert!(ring.latest_frame().is_none());
    }

    #[test]
    fn frame_wrap_around_overwrites_oldest_and_rejects_stale_ticks() {
        let mut ring = LagCompRing::new();
        let total_ticks = (MAX_LAG_COMP_FRAMES as u64) + 12;

        for tick in 0..total_ticks {
            let poses = [make_pose(1, tick as f32), make_pose(2, tick as f32 * 2.0)];
            ring.push_frame(tick, tick * 16_667, &poses);
        }

        assert_eq!(ring.len_frames(), MAX_LAG_COMP_FRAMES);

        // Oldest 12 ticks (0..12) must be evicted/overwritten.
        for stale_tick in 0..12 {
            assert!(
                ring.get_frame_by_tick(stale_tick).is_none(),
                "stale tick {stale_tick} should be evicted"
            );
        }

        // Most recent 32 ticks (12..44) must be intact.
        for valid_tick in 12..total_ticks {
            let frame = ring
                .get_frame_by_tick(valid_tick)
                .expect("retained tick must be present");
            assert_eq!(frame.tick, valid_tick);
            assert_eq!(frame.timestamp_us, valid_tick * 16_667);
            assert_eq!(frame.poses.len(), 2);
            assert!((frame.poses[0].x - valid_tick as f32).abs() < f32::EPSILON);
            assert!((frame.poses[1].x - valid_tick as f32 * 2.0).abs() < f32::EPSILON);
        }

        let latest = ring.latest_frame().expect("latest frame must exist");
        assert_eq!(latest.tick, total_ticks - 1);
    }

    #[test]
    fn lookup_by_timestamp_selects_closest_and_rejects_out_of_window() {
        let mut ring = LagCompRing::new();
        ring.push_frame(10, 100_000, &[make_pose(7, 10.0)]);
        ring.push_frame(11, 116_667, &[make_pose(7, 11.0)]);
        ring.push_frame(12, 133_334, &[make_pose(7, 12.0)]);

        // Closest to 118_000 within 10_000 us is tick 11 (116_667).
        let frame = ring
            .get_frame_by_timestamp(118_000, 10_000)
            .expect("should match closest frame");
        assert_eq!(frame.tick, 11);
        assert!((frame.poses[0].x - 11.0).abs() < f32::EPSILON);

        // Timestamp too far from any retained frame must be rejected.
        assert!(ring.get_frame_by_timestamp(500_000, 20_000).is_none());
        assert!(ring.get_frame_by_timestamp(10_000, 20_000).is_none());
    }

    #[test]
    fn find_player_pose_and_clamps_to_max_players() {
        let mut ring = LagCompRing::new();
        let mut oversized = [LagCompPose::default(); MAX_LAG_COMP_PLAYERS + 10];
        for (idx, pose) in oversized.iter_mut().enumerate() {
            *pose = make_pose(idx as u32 + 1, idx as f32);
        }

        ring.push_frame(5, 50_000, &oversized);
        let frame = ring.get_frame_by_tick(5).unwrap();
        assert_eq!(frame.poses.len(), MAX_LAG_COMP_PLAYERS);

        let p42 = ring.find_player_pose(5, 42).unwrap();
        assert!((p42.x - 41.0).abs() < f32::EPSILON);

        // Player 305 was beyond MAX_LAG_COMP_PLAYERS and must not be stored.
        assert!(ring.find_player_pose(5, 305).is_none());
    }

    #[test]
    fn raw_pointer_and_capacity_remain_stable_across_120_ticks() {
        let mut ring = LagCompRing::new();
        let initial_ptr = ring.poses_ptr();
        let initial_cap = ring.poses_capacity();
        assert_eq!(initial_cap, MAX_LAG_COMP_FRAMES * MAX_LAG_COMP_PLAYERS);

        let mut frame_poses = [LagCompPose::default(); MAX_LAG_COMP_PLAYERS];
        for (idx, pose) in frame_poses.iter_mut().enumerate() {
            *pose = make_pose(idx as u32, idx as f32);
        }

        for tick in 0..120u64 {
            frame_poses[0].x = tick as f32;
            ring.push_frame(tick, tick * 16_667, &frame_poses);

            assert_eq!(
                ring.poses_ptr(),
                initial_ptr,
                "backing Vec reallocated at tick {tick}"
            );
            assert_eq!(
                ring.poses_capacity(),
                initial_cap,
                "backing Vec capacity changed at tick {tick}"
            );
        }

        ring.clear();
        assert!(ring.is_empty());
        assert_eq!(ring.poses_ptr(), initial_ptr);
        assert_eq!(ring.poses_capacity(), initial_cap);
        assert!(ring.latest_frame().is_none());
    }
}
