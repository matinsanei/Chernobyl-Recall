//! Flat, cache-friendly BVH acceleration structure for `.chcol` AABB primitives.
//!
//! Traversal uses a fixed stack-allocated `[usize; 64]` stack so
//! `raycast_first_hit` performs zero heap allocations on the hot path.

const MAX_LEAF_PRIMS: usize = 4;
const MAX_TREE_DEPTH: usize = 62;
const TRAVERSAL_STACK_CAP: usize = 64;

/// Axis-aligned bounding box in 3D space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BvhAabb {
    pub min: [f32; 3],
    pub max: [f32; 3],
}

impl BvhAabb {
    #[inline]
    pub const fn new(min: [f32; 3], max: [f32; 3]) -> Self {
        Self { min, max }
    }

    #[inline]
    const fn empty() -> Self {
        Self {
            min: [f32::INFINITY; 3],
            max: [f32::NEG_INFINITY; 3],
        }
    }

    #[inline]
    fn extend(&mut self, other: &Self) {
        for axis in 0..3 {
            self.min[axis] = self.min[axis].min(other.min[axis]);
            self.max[axis] = self.max[axis].max(other.max[axis]);
        }
    }

    #[inline]
    fn center_axis(&self, axis: usize) -> f32 {
        0.5 * (self.min[axis] + self.max[axis])
    }

    #[inline]
    fn intersect_ray(&self, origin: [f32; 3], dir: [f32; 3], max_dist: f32) -> Option<f32> {
        let mut tmin = 0.0f64;
        let mut tmax = f64::from(max_dist);

        for axis in 0..3 {
            if dir[axis] == 0.0 {
                if origin[axis] < self.min[axis] || origin[axis] > self.max[axis] {
                    return None;
                }
            } else {
                let origin_axis = f64::from(origin[axis]);
                let dir_axis = f64::from(dir[axis]);
                let t1 = (f64::from(self.min[axis]) - origin_axis) / dir_axis;
                let t2 = (f64::from(self.max[axis]) - origin_axis) / dir_axis;
                let (t_near, t_far) = if t1 <= t2 { (t1, t2) } else { (t2, t1) };
                tmin = tmin.max(t_near);
                tmax = tmax.min(t_far);
                if tmax < tmin {
                    return None;
                }
            }
        }

        if tmin <= f64::from(max_dist) && tmax >= 0.0 {
            Some(tmin as f32)
        } else {
            None
        }
    }
}

/// Closest raycast hit returned by [`FlatBvh::raycast_first_hit`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BvhHit {
    pub primitive_index: usize,
    pub distance: f32,
}

#[derive(Clone, Copy, Debug)]
struct BvhNode {
    bounds: BvhAabb,
    /// Internal node: index of right child (left child is `node_idx + 1`).
    /// Leaf node: starting offset in `primitive_indices`.
    right_or_first_prim: u32,
    /// `0` for internal nodes, `> 0` for leaf nodes.
    prim_count: u32,
}

/// Flat, DFS-ordered Bounding Volume Hierarchy over indexed AABB primitives.
#[derive(Clone, Debug, Default)]
pub struct FlatBvh {
    nodes: Vec<BvhNode>,
    primitive_indices: Vec<usize>,
    aabbs: Vec<BvhAabb>,
}

impl FlatBvh {
    /// Builds a flat, DFS-ordered BVH over `aabbs`.
    pub fn build(aabbs: &[BvhAabb]) -> Self {
        if aabbs.is_empty() {
            return Self::default();
        }

        let count = aabbs.len();
        let mut primitive_indices: Vec<usize> = (0..count).collect();
        let mut nodes = Vec::with_capacity(count * 2);

        Self::build_recursive(aabbs, &mut primitive_indices, &mut nodes, 0, count, 0);

        Self {
            nodes,
            primitive_indices,
            aabbs: aabbs.to_vec(),
        }
    }

    fn build_recursive(
        aabbs: &[BvhAabb],
        primitive_indices: &mut [usize],
        nodes: &mut Vec<BvhNode>,
        start: usize,
        end: usize,
        depth: usize,
    ) -> usize {
        let count = end - start;
        let mut bounds = BvhAabb::empty();
        let mut c_min = [f32::INFINITY; 3];
        let mut c_max = [f32::NEG_INFINITY; 3];

        for &prim_idx in &primitive_indices[start..end] {
            let b = &aabbs[prim_idx];
            bounds.extend(b);
            for axis in 0..3 {
                let c = b.center_axis(axis);
                c_min[axis] = c_min[axis].min(c);
                c_max[axis] = c_max[axis].max(c);
            }
        }

        let node_idx = nodes.len();
        if count <= MAX_LEAF_PRIMS || depth >= MAX_TREE_DEPTH {
            nodes.push(BvhNode {
                bounds,
                right_or_first_prim: start as u32,
                prim_count: count as u32,
            });
            return node_idx;
        }

        // Pick the axis with the largest centroid extent.
        let extents = [
            c_max[0] - c_min[0],
            c_max[1] - c_min[1],
            c_max[2] - c_min[2],
        ];
        let mut axis = 0;
        if extents[1] > extents[axis] {
            axis = 1;
        }
        if extents[2] > extents[axis] {
            axis = 2;
        }

        let mid_val = 0.5 * (c_min[axis] + c_max[axis]);
        let mut mid =
            Self::partition_by_midpoint(aabbs, &mut primitive_indices[start..end], axis, mid_val)
                + start;

        // Fall back to balanced median split if centroids collapse to one side.
        if mid == start || mid == end {
            let local_mid = count / 2;
            primitive_indices[start..end].select_nth_unstable_by(local_mid, |&a, &b| {
                aabbs[a]
                    .center_axis(axis)
                    .total_cmp(&aabbs[b].center_axis(axis))
            });
            mid = start + local_mid;
        }

        // Reserve internal node slot; left child will be placed at `node_idx + 1`.
        nodes.push(BvhNode {
            bounds,
            right_or_first_prim: 0,
            prim_count: 0,
        });

        Self::build_recursive(aabbs, primitive_indices, nodes, start, mid, depth + 1);
        let right_idx = Self::build_recursive(aabbs, primitive_indices, nodes, mid, end, depth + 1);
        nodes[node_idx].right_or_first_prim = right_idx as u32;

        node_idx
    }

    fn partition_by_midpoint(
        aabbs: &[BvhAabb],
        slice: &mut [usize],
        axis: usize,
        mid_val: f32,
    ) -> usize {
        let mut left = 0;
        let mut right = slice.len();
        while left < right {
            if aabbs[slice[left]].center_axis(axis) < mid_val {
                left += 1;
            } else {
                right -= 1;
                slice.swap(left, right);
            }
        }
        left
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.aabbs.is_empty()
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.aabbs.len()
    }

    #[inline]
    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    /// Finds the closest AABB hit along the ray `[0, max_dist]` with zero heap allocations.
    pub fn raycast_first_hit(
        &self,
        origin: [f32; 3],
        dir: [f32; 3],
        max_dist: f32,
    ) -> Option<BvhHit> {
        if self.nodes.is_empty()
            || !origin.iter().all(|v| v.is_finite())
            || !dir.iter().all(|v| v.is_finite())
            || !max_dist.is_finite()
            || max_dist < 0.0
            || (dir[0] == 0.0 && dir[1] == 0.0 && dir[2] == 0.0)
        {
            return None;
        }

        self.nodes[0].bounds.intersect_ray(origin, dir, max_dist)?;

        let mut stack = [0usize; TRAVERSAL_STACK_CAP];
        let mut stack_len = 1usize;
        stack[0] = 0;

        let mut best_dist = max_dist;
        let mut best_prim: Option<usize> = None;

        while stack_len > 0 {
            stack_len -= 1;
            let node_idx = stack[stack_len];
            let node = &self.nodes[node_idx];

            if node.bounds.intersect_ray(origin, dir, best_dist).is_none() {
                continue;
            }

            if node.prim_count > 0 {
                let start = node.right_or_first_prim as usize;
                let end = start + node.prim_count as usize;
                for &prim_idx in &self.primitive_indices[start..end] {
                    if let Some(t) = self.aabbs[prim_idx].intersect_ray(origin, dir, best_dist) {
                        let is_closer = match best_prim {
                            None => true,
                            Some(prev_idx) => {
                                t < best_dist || (t == best_dist && prim_idx < prev_idx)
                            }
                        };
                        if is_closer {
                            best_dist = t;
                            best_prim = Some(prim_idx);
                        }
                    }
                }
            } else {
                let left_idx = node_idx + 1;
                let right_idx = node.right_or_first_prim as usize;

                let hit_left = self.nodes[left_idx]
                    .bounds
                    .intersect_ray(origin, dir, best_dist);
                let hit_right = self.nodes[right_idx]
                    .bounds
                    .intersect_ray(origin, dir, best_dist);

                match (hit_left, hit_right) {
                    (Some(tl), Some(tr)) => {
                        // Push farther child first so nearer child is popped first.
                        let (first, second) = if tl <= tr {
                            (right_idx, left_idx)
                        } else {
                            (left_idx, right_idx)
                        };
                        if stack_len + 2 <= TRAVERSAL_STACK_CAP {
                            stack[stack_len] = first;
                            stack[stack_len + 1] = second;
                            stack_len += 2;
                        }
                    }
                    (Some(_), None) => {
                        if stack_len < TRAVERSAL_STACK_CAP {
                            stack[stack_len] = left_idx;
                            stack_len += 1;
                        }
                    }
                    (None, Some(_)) => {
                        if stack_len < TRAVERSAL_STACK_CAP {
                            stack[stack_len] = right_idx;
                            stack_len += 1;
                        }
                    }
                    (None, None) => {}
                }
            }
        }

        best_prim.map(|primitive_index| BvhHit {
            primitive_index,
            distance: best_dist,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn brute_force_raycast(
        aabbs: &[BvhAabb],
        origin: [f32; 3],
        dir: [f32; 3],
        max_dist: f32,
    ) -> Option<BvhHit> {
        if !origin.iter().all(|v| v.is_finite())
            || !dir.iter().all(|v| v.is_finite())
            || !max_dist.is_finite()
            || max_dist < 0.0
            || (dir[0] == 0.0 && dir[1] == 0.0 && dir[2] == 0.0)
        {
            return None;
        }

        let mut best: Option<BvhHit> = None;
        for (idx, aabb) in aabbs.iter().enumerate() {
            let mut tmin = 0.0f32;
            let mut tmax = max_dist;
            let mut hit = true;
            for axis in 0..3 {
                if dir[axis] == 0.0 {
                    if origin[axis] < aabb.min[axis] || origin[axis] > aabb.max[axis] {
                        hit = false;
                        break;
                    }
                } else {
                    let inv = 1.0 / dir[axis];
                    let t1 = (aabb.min[axis] - origin[axis]) * inv;
                    let t2 = (aabb.max[axis] - origin[axis]) * inv;
                    let (t_near, t_far) = if t1 <= t2 { (t1, t2) } else { (t2, t1) };
                    tmin = tmin.max(t_near);
                    tmax = tmax.min(t_far);
                    if tmax < tmin {
                        hit = false;
                        break;
                    }
                }
            }
            if hit && tmin <= max_dist {
                let replace = match best {
                    None => true,
                    Some(prev) => {
                        tmin < prev.distance
                            || (tmin == prev.distance && idx < prev.primitive_index)
                    }
                };
                if replace {
                    best = Some(BvhHit {
                        primitive_index: idx,
                        distance: tmin,
                    });
                }
            }
        }
        best
    }

    #[test]
    fn empty_bvh_returns_none() {
        let bvh = FlatBvh::build(&[]);
        assert!(bvh.is_empty());
        assert_eq!(bvh.len(), 0);
        assert_eq!(bvh.node_count(), 0);
        assert_eq!(
            bvh.raycast_first_hit([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], 100.0),
            None
        );
    }

    #[test]
    fn single_aabb_hit_and_miss() {
        let aabbs = [BvhAabb::new([10.0, -1.0, -1.0], [12.0, 1.0, 1.0])];
        let bvh = FlatBvh::build(&aabbs);
        assert!(!bvh.is_empty());
        assert_eq!(bvh.len(), 1);

        let hit = bvh
            .raycast_first_hit([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], 50.0)
            .expect("ray should hit single AABB");
        assert_eq!(hit.primitive_index, 0);
        assert!((hit.distance - 10.0).abs() < 1e-5);

        // Out of range
        assert_eq!(
            bvh.raycast_first_hit([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], 9.5),
            None
        );

        // Wrong direction
        assert_eq!(
            bvh.raycast_first_hit([0.0, 0.0, 0.0], [-1.0, 0.0, 0.0], 50.0),
            None
        );
    }

    #[test]
    fn multi_aabb_closest_hit_matches_brute_force() {
        let mut aabbs = Vec::new();
        for i in 0..128 {
            let x = (i % 16) as f32 * 5.0;
            let y = ((i / 16) % 8) as f32 * 5.0;
            let z = (i / 64) as f32 * 4.0;
            aabbs.push(BvhAabb::new([x, y, z], [x + 2.0, y + 2.0, z + 2.0]));
        }
        let bvh = FlatBvh::build(&aabbs);
        assert_eq!(bvh.len(), 128);

        let rays = [
            ([0.5, 0.5, 0.5], [1.0, 0.0, 0.0], 100.0),
            ([-5.0, 6.0, 1.0], [1.0, 0.15, 0.02], 200.0),
            ([80.0, 36.0, 5.0], [-1.0, -0.4, -0.05], 200.0),
            ([21.0, -3.0, 1.0], [0.0, 1.0, 0.0], 100.0),
            ([11.0, 11.0, -5.0], [0.0, 0.0, 1.0], 50.0),
            ([16.0, 16.0, 1.0], [0.5, -0.5, 0.25], 150.0),
        ];

        for (origin, dir, max_dist) in rays {
            let expected = brute_force_raycast(&aabbs, origin, dir, max_dist);
            let actual = bvh.raycast_first_hit(origin, dir, max_dist);
            match (expected, actual) {
                (None, None) => {}
                (Some(e), Some(a)) => {
                    assert_eq!(a.primitive_index, e.primitive_index);
                    assert!(
                        (a.distance - e.distance).abs() < 1e-4,
                        "distance mismatch: expected {}, got {}",
                        e.distance,
                        a.distance
                    );
                }
                _ => panic!(
                    "hit mismatch for ray {:?}: expected {:?}, got {:?}",
                    origin, expected, actual
                ),
            }
        }
    }

    #[test]
    fn axis_parallel_and_zero_direction_rays_are_safe() {
        let aabbs = [
            BvhAabb::new([2.0, 2.0, 2.0], [4.0, 4.0, 4.0]),
            BvhAabb::new([6.0, 2.0, 2.0], [8.0, 4.0, 4.0]),
        ];
        let bvh = FlatBvh::build(&aabbs);

        // Exactly on boundary plane with zero Y and Z direction
        let hit = bvh
            .raycast_first_hit([0.0, 2.0, 3.0], [1.0, 0.0, 0.0], 20.0)
            .expect("boundary-aligned axis-parallel ray should hit");
        assert_eq!(hit.primitive_index, 0);
        assert!((hit.distance - 2.0).abs() < 1e-5);

        // Parallel to slab but outside bounds
        assert_eq!(
            bvh.raycast_first_hit([0.0, 1.99, 3.0], [1.0, 0.0, 0.0], 20.0),
            None
        );

        // All-zero direction vector must not panic or match
        assert_eq!(
            bvh.raycast_first_hit([3.0, 3.0, 3.0], [0.0, 0.0, 0.0], 20.0),
            None
        );
    }

    #[test]
    fn non_finite_inputs_return_none_safely() {
        let aabbs = [BvhAabb::new([1.0, -1.0, -1.0], [3.0, 1.0, 1.0])];
        let bvh = FlatBvh::build(&aabbs);

        assert_eq!(
            bvh.raycast_first_hit([f32::NAN, 0.0, 0.0], [1.0, 0.0, 0.0], 10.0),
            None
        );
        assert_eq!(
            bvh.raycast_first_hit([0.0, 0.0, 0.0], [f32::NAN, 0.0, 0.0], 10.0),
            None
        );
        assert_eq!(
            bvh.raycast_first_hit([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], f32::NAN),
            None
        );
        assert_eq!(
            bvh.raycast_first_hit([f32::INFINITY, 0.0, 0.0], [1.0, 0.0, 0.0], 10.0),
            None
        );
        assert_eq!(
            bvh.raycast_first_hit([0.0, 0.0, 0.0], [f32::NEG_INFINITY, 0.0, 0.0], 10.0),
            None
        );
        assert_eq!(
            bvh.raycast_first_hit([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], f32::INFINITY),
            None
        );
        assert_eq!(
            bvh.raycast_first_hit([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], -1.0),
            None
        );
    }

    #[test]
    fn f64_slab_prevents_f32_overflow_and_boundary_rounding_misses() {
        // 1. Overflow case: min - origin = 4e38 overflows f32, exact entry is t = 2.0
        let overflow_bvh = FlatBvh::build(&[BvhAabb::new([2e38, -1.0, -1.0], [3e38, 1.0, 1.0])]);
        let overflow_hit = overflow_bvh.raycast_first_hit([-2e38, 0.0, 0.0], [2e38, 0.0, 0.0], 3.0);
        assert_eq!(
            overflow_hit,
            Some(BvhHit {
                primitive_index: 0,
                distance: 2.0,
            })
        );

        // 2. Boundary rounding case: (10.5 - 0.0) / 3.5 = 3.0 exactly, whereas * (1.0 / 3.5) rounds > 3.0 in f32
        let boundary_bvh = FlatBvh::build(&[BvhAabb::new([10.5, -1.0, -1.0], [11.5, 1.0, 1.0])]);
        let boundary_hit = boundary_bvh.raycast_first_hit([0.0, 0.0, 0.0], [3.5, 0.0, 0.0], 3.0);
        assert_eq!(
            boundary_hit,
            Some(BvhHit {
                primitive_index: 0,
                distance: 3.0,
            })
        );
    }
}
