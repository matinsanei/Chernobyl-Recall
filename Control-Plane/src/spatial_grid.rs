pub const CELL_SIZE: f32 = 100.0;
pub const WORLD_MIN: f32 = -4000.0;
pub const WORLD_MAX: f32 = 4000.0;
pub const GRID_DIM: usize = 80;
pub const TOTAL_CELLS: usize = GRID_DIM * GRID_DIM;
pub const DEFAULT_PLAYER_CAPACITY: usize = 1024;

const EMPTY: u32 = u32::MAX;

#[derive(Clone, Copy, Debug)]
struct GridEntry {
    player_id: u32,
    next: u32,
}

/// Pre-allocated flat spatial hash grid with O(1) generation-epoch clearing
/// and zero per-tick heap allocations (when populated within capacity).
#[derive(Clone, Debug)]
pub struct FlatSpatialGrid {
    cell_head: Vec<u32>,
    cell_epoch: Vec<u32>,
    entries: Vec<GridEntry>,
    epoch: u32,
}

impl Default for FlatSpatialGrid {
    fn default() -> Self {
        Self::new()
    }
}

impl FlatSpatialGrid {
    pub fn new() -> Self {
        Self::with_capacity(DEFAULT_PLAYER_CAPACITY)
    }

    pub fn with_capacity(max_players: usize) -> Self {
        Self {
            cell_head: vec![EMPTY; TOTAL_CELLS],
            cell_epoch: vec![0; TOTAL_CELLS],
            entries: Vec::with_capacity(max_players),
            epoch: 1,
        }
    }

    /// Maps world coordinates `(x, y)` in meters to clamped grid cell indices `(cx, cy)`.
    #[inline]
    pub fn cell_coords(x: f32, y: f32) -> (usize, usize) {
        let max_idx = (GRID_DIM as isize) - 1;
        let cx = (((x - WORLD_MIN) / CELL_SIZE).floor() as isize).clamp(0, max_idx) as usize;
        let cy = (((y - WORLD_MIN) / CELL_SIZE).floor() as isize).clamp(0, max_idx) as usize;
        (cx, cy)
    }

    /// Clears all active cells in O(1) by advancing the generation epoch.
    #[inline]
    pub fn clear_epoch(&mut self) {
        self.entries.clear();
        if self.epoch == u32::MAX {
            self.cell_epoch.fill(0);
            self.epoch = 1;
        } else {
            self.epoch += 1;
        }
    }

    /// Inserts `player_id` at world position `(x, y)` into the current epoch.
    #[inline]
    pub fn insert(&mut self, player_id: u32, x: f32, y: f32) {
        let (cx, cy) = Self::cell_coords(x, y);
        let cell_idx = cy * GRID_DIM + cx;

        if self.cell_epoch[cell_idx] != self.epoch {
            self.cell_epoch[cell_idx] = self.epoch;
            self.cell_head[cell_idx] = EMPTY;
        }

        let entry_idx = self.entries.len() as u32;
        let prev_head = self.cell_head[cell_idx];
        self.entries.push(GridEntry {
            player_id,
            next: prev_head,
        });
        self.cell_head[cell_idx] = entry_idx;
    }

    /// Queries the 3x3 cell neighborhood around `(x, y)` and writes matching player IDs into `out`.
    #[inline]
    pub fn query_nearby(&self, x: f32, y: f32, out: &mut Vec<u32>) {
        self.query_cells_within(x, y, 1, out);
    }

    /// Queries all cells within `cell_radius` (Chebyshev distance) around `(x, y)`.
    pub fn query_cells_within(&self, x: f32, y: f32, cell_radius: isize, out: &mut Vec<u32>) {
        out.clear();
        if cell_radius < 0 {
            return;
        }

        let max_i = (GRID_DIM as isize) - 1;
        let cell_radius = cell_radius.min(max_i);

        let (cx, cy) = Self::cell_coords(x, y);
        let cx_i = cx as isize;
        let cy_i = cy as isize;

        let min_x = (cx_i - cell_radius).max(0) as usize;
        let max_x = (cx_i + cell_radius).min(max_i) as usize;
        let min_y = (cy_i - cell_radius).max(0) as usize;
        let max_y = (cy_i + cell_radius).min(max_i) as usize;

        for ny in min_y..=max_y {
            let row_offset = ny * GRID_DIM;
            for nx in min_x..=max_x {
                let cell_idx = row_offset + nx;
                if self.cell_epoch[cell_idx] != self.epoch {
                    continue;
                }
                let mut idx = self.cell_head[cell_idx];
                while idx != EMPTY {
                    let entry = self.entries[idx as usize];
                    out.push(entry.player_id);
                    idx = entry.next;
                }
            }
        }
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    #[inline]
    pub fn capacity(&self) -> usize {
        self.entries.capacity()
    }

    #[inline]
    pub fn epoch(&self) -> u32 {
        self.epoch
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cell_mapping() {
        assert_eq!(FlatSpatialGrid::cell_coords(-4000.0, -4000.0), (0, 0));
        assert_eq!(FlatSpatialGrid::cell_coords(-3900.1, -3900.1), (0, 0));
        assert_eq!(FlatSpatialGrid::cell_coords(-3900.0, -3900.0), (1, 1));
        assert_eq!(FlatSpatialGrid::cell_coords(0.0, 0.0), (40, 40));
        assert_eq!(FlatSpatialGrid::cell_coords(3999.9, 3999.9), (79, 79));
    }

    #[test]
    fn test_boundary_clamping() {
        assert_eq!(FlatSpatialGrid::cell_coords(-5000.0, -9999.0), (0, 0));
        assert_eq!(FlatSpatialGrid::cell_coords(4000.0, 4000.0), (79, 79));
        assert_eq!(FlatSpatialGrid::cell_coords(5000.0, 9999.0), (79, 79));
        assert_eq!(
            FlatSpatialGrid::cell_coords(f32::NEG_INFINITY, f32::INFINITY),
            (0, 79)
        );
        assert_eq!(FlatSpatialGrid::cell_coords(f32::NAN, 0.0), (0, 40));

        let mut grid = FlatSpatialGrid::with_capacity(16);
        grid.insert(1, -5500.0, -5500.0);
        grid.insert(2, 5500.0, 5500.0);

        let mut out = Vec::with_capacity(16);
        grid.query_nearby(-4000.0, -4000.0, &mut out);
        assert_eq!(out, vec![1]);

        grid.query_nearby(4000.0, 4000.0, &mut out);
        assert_eq!(out, vec![2]);
    }

    #[test]
    fn test_epoch_clearing_and_zero_realloc() {
        let mut grid = FlatSpatialGrid::with_capacity(64);
        let initial_cap = grid.capacity();
        assert!(initial_cap >= 64);

        grid.insert(10, 0.0, 0.0);
        grid.insert(20, 50.0, 50.0);
        assert_eq!(grid.len(), 2);
        assert_eq!(grid.epoch(), 1);

        let mut out = Vec::with_capacity(64);
        let out_ptr = out.as_ptr();
        grid.query_nearby(0.0, 0.0, &mut out);
        assert_eq!(out.len(), 2);

        grid.clear_epoch();
        assert_eq!(grid.len(), 0);
        assert!(grid.is_empty());
        assert_eq!(grid.epoch(), 2);
        assert_eq!(grid.capacity(), initial_cap);

        grid.query_nearby(0.0, 0.0, &mut out);
        assert!(out.is_empty());

        // Re-insert into previously used cell and verify old entries are gone.
        grid.insert(30, 10.0, 10.0);
        grid.query_nearby(0.0, 0.0, &mut out);
        assert_eq!(out, vec![30]);
        assert_eq!(out.as_ptr(), out_ptr);
        assert_eq!(grid.capacity(), initial_cap);

        // Verify epoch wrap-around from u32::MAX resets cleanly.
        grid.epoch = u32::MAX;
        grid.insert(40, 0.0, 0.0);
        grid.clear_epoch();
        assert_eq!(grid.epoch(), 1);
        grid.query_nearby(0.0, 0.0, &mut out);
        assert!(out.is_empty());
    }

    #[test]
    fn test_3x3_neighbor_queries() {
        let mut grid = FlatSpatialGrid::with_capacity(32);

        // Center cell (40, 40) -> [0.0, 100.0) x [0.0, 100.0)
        grid.insert(1, 50.0, 50.0);
        // Same cell
        grid.insert(2, 10.0, 90.0);
        // Adjacent cells in 3x3 neighborhood
        grid.insert(3, -50.0, 50.0); // (39, 40)
        grid.insert(4, 150.0, 150.0); // (41, 41)
        grid.insert(5, -50.0, -50.0); // (39, 39)
                                      // Outside 3x3 neighborhood (2 cells away)
        grid.insert(6, 250.0, 50.0); // (42, 40)
        grid.insert(7, 50.0, -150.0); // (40, 38)

        let mut out = Vec::with_capacity(16);
        grid.query_nearby(50.0, 50.0, &mut out);
        out.sort_unstable();
        assert_eq!(out, vec![1, 2, 3, 4, 5]);
    }

    #[test]
    fn test_query_cells_within_isize_max_no_overflow() {
        let mut grid = FlatSpatialGrid::with_capacity(16);
        grid.insert(1, -4000.0, -4000.0); // (0, 0)
        grid.insert(2, 0.0, 0.0); // (40, 40)
        grid.insert(3, 3999.9, 3999.9); // (79, 79)

        let mut out = Vec::with_capacity(16);
        grid.query_cells_within(0.0, 0.0, isize::MAX, &mut out);
        out.sort_unstable();
        assert_eq!(out, vec![1, 2, 3]);
    }
}
