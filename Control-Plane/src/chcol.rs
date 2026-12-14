use std::fmt;

/// Magic number `'CHOC'` (`0x43484F43`) from `Shared/WorldCollision.hpp`.
pub const K_CHCOL_MAGIC: u32 = 0x4348_4F43;
/// Supported `.chcol` format version.
pub const K_CHCOL_VERSION: u16 = 1;
/// Maximum allowed triangle count (`256k`).
pub const K_MAX_TRIANGLES: u32 = 262_144;
/// Maximum allowed BVH node count (`512k`).
pub const K_MAX_BVH_NODES: u32 = 524_288;
/// Maximum allowed vertex count (`768k`).
pub const K_MAX_VERTICES: u32 = 786_432;
/// Minimum ray `t` epsilon in centimetres.
pub const K_RAY_EPSILON: f32 = 0.001;
/// Leaf flag bit in `BvhNode::right`.
pub const K_LEAF_FLAG: u32 = 0x8000_0000;

const HEADER_SIZE: usize = 68;
const VERTEX_SIZE: usize = 12;
const TRIANGLE_SIZE: usize = 16;
const BVH_NODE_SIZE: usize = 32;

/// Validation and parsing errors for `.chcol` binary collision files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChcolError {
    BufferTooSmall,
    InvalidMagic(u32),
    UnsupportedVersion(u16),
    CountsOutOfBounds,
    TruncatedPayload,
    ChecksumMismatch { expected: u32, actual: u32 },
    InvalidTriangleIndex,
    InvalidBvhNode,
}

impl fmt::Display for ChcolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BufferTooSmall => write!(f, "buffer smaller than 68-byte .chcol header"),
            Self::InvalidMagic(m) => write!(f, "invalid .chcol magic: 0x{m:08X}"),
            Self::UnsupportedVersion(v) => write!(f, "unsupported .chcol version: {v}"),
            Self::CountsOutOfBounds => {
                write!(f, ".chcol vertex, triangle, or BVH count out of bounds")
            }
            Self::TruncatedPayload => write!(f, ".chcol payload truncated"),
            Self::ChecksumMismatch { expected, actual } => {
                write!(
                    f,
                    ".chcol checksum mismatch: expected 0x{expected:08X}, got 0x{actual:08X}"
                )
            }
            Self::InvalidTriangleIndex => {
                write!(f, ".chcol triangle references out-of-range vertex")
            }
            Self::InvalidBvhNode => write!(f, ".chcol BVH node index or leaf range out of bounds"),
        }
    }
}

impl std::error::Error for ChcolError {}

/// Axis-Aligned Bounding Box (24 bytes in `.chcol`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Aabb {
    pub min_pt: [f32; 3],
    pub max_pt: [f32; 3],
}

impl Aabb {
    /// Slab AABB-ray intersection test for `t` in `[0.0, max_t]`, widened by a small
    /// tolerance so `f32` reciprocal rounding cannot reject exact endpoint hits.
    #[must_use]
    pub fn ray_intersects(&self, origin: [f32; 3], dir: [f32; 3], max_t: f32) -> bool {
        let tol = 1e-4_f32 * (1.0 + max_t.abs());
        let mut t_min = -tol;
        let mut t_max = max_t + tol;

        for i in 0..3 {
            if dir[i] == 0.0 {
                if origin[i] < self.min_pt[i] || origin[i] > self.max_pt[i] {
                    return false;
                }
                continue;
            }
            let inv_d = 1.0 / dir[i];
            let mut t0 = (self.min_pt[i] - origin[i]) * inv_d;
            let mut t1 = (self.max_pt[i] - origin[i]) * inv_d;
            if t0 > t1 {
                std::mem::swap(&mut t0, &mut t1);
            }
            t_min = t_min.max(t0 - tol);
            t_max = t_max.min(t1 + tol);
            if t_min > t_max {
                return false;
            }
        }

        t_min <= t_max
    }
}

/// Compact flat triangle (16 bytes in `.chcol`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColTriangle {
    pub v0: u32,
    pub v1: u32,
    pub v2: u32,
    pub surface_flags: u8,
}

/// BVH node (32 bytes in `.chcol`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BvhNode {
    pub bounds: Aabb,
    pub left: u32,
    pub right: u32,
}

impl BvhNode {
    #[must_use]
    pub const fn is_leaf(&self) -> bool {
        (self.right & K_LEAF_FLAG) != 0
    }

    #[must_use]
    pub const fn tri_start(&self) -> u32 {
        self.left
    }

    #[must_use]
    pub const fn tri_count(&self) -> u32 {
        self.right & !K_LEAF_FLAG
    }
}

/// Map crop bounding box and playzone metadata (40 bytes in `.chcol`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MapCropBounds {
    pub active_sector: Aabb,
    pub safe_zone_center: [f32; 3],
    pub kill_border_width_cm: f32,
}

/// `.chcol` file header (68 bytes).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChColFileHeader {
    pub magic: u32,
    pub version: u16,
    pub flags: u16,
    pub vertex_count: u32,
    pub triangle_count: u32,
    pub bvh_node_count: u32,
    pub bvh_root_index: u32,
    pub payload_checksum: u32,
    pub crop_bounds: MapCropBounds,
}

/// Parsed `.chcol` collision world with BVH-accelerated occlusion raycasting.
#[derive(Debug, Clone)]
pub struct ChcolWorld {
    pub header: ChColFileHeader,
    pub vertices: Vec<[f32; 3]>,
    pub triangles: Vec<ColTriangle>,
    pub bvh_nodes: Vec<BvhNode>,
}

impl ChcolWorld {
    /// Parses and validates a `.chcol` binary buffer matching `Shared/WorldCollision.hpp`.
    pub fn from_bytes(data: &[u8]) -> Result<Self, ChcolError> {
        if data.len() < HEADER_SIZE {
            return Err(ChcolError::BufferTooSmall);
        }

        let header = parse_header(&data[..HEADER_SIZE]);

        if header.magic != K_CHCOL_MAGIC {
            return Err(ChcolError::InvalidMagic(header.magic));
        }
        if header.version != K_CHCOL_VERSION {
            return Err(ChcolError::UnsupportedVersion(header.version));
        }
        if header.vertex_count == 0
            || header.vertex_count > K_MAX_VERTICES
            || header.triangle_count == 0
            || header.triangle_count > K_MAX_TRIANGLES
            || header.bvh_node_count > K_MAX_BVH_NODES
        {
            return Err(ChcolError::CountsOutOfBounds);
        }
        if header.bvh_node_count > 0 && header.bvh_root_index >= header.bvh_node_count {
            return Err(ChcolError::InvalidBvhNode);
        }

        let vert_bytes = (header.vertex_count as usize)
            .checked_mul(VERTEX_SIZE)
            .ok_or(ChcolError::CountsOutOfBounds)?;
        let tri_bytes = (header.triangle_count as usize)
            .checked_mul(TRIANGLE_SIZE)
            .ok_or(ChcolError::CountsOutOfBounds)?;
        let bvh_bytes = (header.bvh_node_count as usize)
            .checked_mul(BVH_NODE_SIZE)
            .ok_or(ChcolError::CountsOutOfBounds)?;

        let payload_size = vert_bytes
            .checked_add(tri_bytes)
            .and_then(|s| s.checked_add(bvh_bytes))
            .ok_or(ChcolError::CountsOutOfBounds)?;
        let expected_size = HEADER_SIZE
            .checked_add(payload_size)
            .ok_or(ChcolError::CountsOutOfBounds)?;

        if data.len() < expected_size {
            return Err(ChcolError::TruncatedPayload);
        }

        let payload = &data[HEADER_SIZE..expected_size];
        if header.payload_checksum != 0 {
            let actual = fnv1a_32(payload);
            if actual != header.payload_checksum {
                return Err(ChcolError::ChecksumMismatch {
                    expected: header.payload_checksum,
                    actual,
                });
            }
        }

        let mut offset = 0usize;
        let mut vertices = Vec::with_capacity(header.vertex_count as usize);
        for _ in 0..header.vertex_count {
            vertices.push(read_vec3f(&payload[offset..offset + VERTEX_SIZE]));
            offset += VERTEX_SIZE;
        }

        let mut triangles = Vec::with_capacity(header.triangle_count as usize);
        for _ in 0..header.triangle_count {
            let chunk = &payload[offset..offset + TRIANGLE_SIZE];
            let v0 = read_u32(chunk, 0);
            let v1 = read_u32(chunk, 4);
            let v2 = read_u32(chunk, 8);
            let surface_flags = chunk[12];
            if v0 >= header.vertex_count || v1 >= header.vertex_count || v2 >= header.vertex_count {
                return Err(ChcolError::InvalidTriangleIndex);
            }
            triangles.push(ColTriangle {
                v0,
                v1,
                v2,
                surface_flags,
            });
            offset += TRIANGLE_SIZE;
        }

        let mut bvh_nodes = Vec::with_capacity(header.bvh_node_count as usize);
        for _ in 0..header.bvh_node_count {
            let chunk = &payload[offset..offset + BVH_NODE_SIZE];
            let node = BvhNode {
                bounds: read_aabb(chunk, 0),
                left: read_u32(chunk, 24),
                right: read_u32(chunk, 28),
            };
            if node.is_leaf() {
                let end = node
                    .tri_start()
                    .checked_add(node.tri_count())
                    .ok_or(ChcolError::InvalidBvhNode)?;
                if end > header.triangle_count {
                    return Err(ChcolError::InvalidBvhNode);
                }
            } else if node.left >= header.bvh_node_count || node.right >= header.bvh_node_count {
                return Err(ChcolError::InvalidBvhNode);
            }
            bvh_nodes.push(node);
            offset += BVH_NODE_SIZE;
        }

        Ok(Self {
            header,
            vertices,
            triangles,
            bvh_nodes,
        })
    }

    /// Returns `true` if the ray `origin + dir * t` hits any triangle for `t` in `(K_RAY_EPSILON, max_t]`.
    #[must_use]
    pub fn raycast_occluded(&self, origin: [f32; 3], dir: [f32; 3], max_t: f32) -> bool {
        self.raycast_occluded_with_stats(origin, dir, max_t).0
    }

    fn raycast_occluded_with_stats(
        &self,
        origin: [f32; 3],
        dir: [f32; 3],
        max_t: f32,
    ) -> (bool, usize) {
        if !max_t.is_finite()
            || max_t <= K_RAY_EPSILON
            || !origin.iter().all(|v| v.is_finite())
            || !dir.iter().all(|v| v.is_finite())
        {
            return (false, 0);
        }

        let mut tri_tests = 0usize;

        if self.bvh_nodes.is_empty() {
            let hit = self.triangles.iter().any(|tri| {
                tri_tests += 1;
                self.triangle_hit(tri, origin, dir, max_t)
            });
            return (hit, tri_tests);
        }

        let mut stack = Vec::with_capacity(64);
        stack.push(self.header.bvh_root_index);
        let mut visited_steps = 0usize;
        let max_steps = self.bvh_nodes.len().saturating_mul(2).max(1);
        let max_tri_tests = self.triangles.len().saturating_mul(2).max(1);

        while let Some(node_idx) = stack.pop() {
            visited_steps += 1;
            if visited_steps > max_steps {
                let hit = self.triangles.iter().any(|tri| {
                    tri_tests += 1;
                    self.triangle_hit(tri, origin, dir, max_t)
                });
                return (hit, tri_tests);
            }
            let Some(node) = self.bvh_nodes.get(node_idx as usize) else {
                continue;
            };
            if !node.bounds.ray_intersects(origin, dir, max_t) {
                continue;
            }
            if node.is_leaf() {
                let start = node.tri_start() as usize;
                let end = start.saturating_add(node.tri_count() as usize);
                if let Some(slice) = self.triangles.get(start..end) {
                    for tri in slice {
                        if tri_tests >= max_tri_tests {
                            let hit = self.triangles.iter().any(|t| {
                                tri_tests += 1;
                                self.triangle_hit(t, origin, dir, max_t)
                            });
                            return (hit, tri_tests);
                        }
                        tri_tests += 1;
                        if self.triangle_hit(tri, origin, dir, max_t) {
                            return (true, tri_tests);
                        }
                    }
                }
            } else {
                stack.push(node.right);
                stack.push(node.left);
            }
        }

        (false, tri_tests)
    }

    fn triangle_hit(&self, tri: &ColTriangle, origin: [f32; 3], dir: [f32; 3], max_t: f32) -> bool {
        let v0 = self.vertices[tri.v0 as usize];
        let v1 = self.vertices[tri.v1 as usize];
        let v2 = self.vertices[tri.v2 as usize];
        ray_intersects_triangle(origin, dir, max_t, v0, v1, v2)
    }
}

/// Möller–Trumbore ray-triangle intersection test for `t` in `(K_RAY_EPSILON, max_t]`.
fn ray_intersects_triangle(
    origin: [f32; 3],
    dir: [f32; 3],
    max_t: f32,
    v0: [f32; 3],
    v1: [f32; 3],
    v2: [f32; 3],
) -> bool {
    let edge1 = sub3(v1, v0);
    let edge2 = sub3(v2, v0);
    let h = cross3(dir, edge2);
    let a = dot3(edge1, h);

    if a.abs() < 1e-8 {
        return false;
    }

    let f = 1.0 / a;
    let s = sub3(origin, v0);
    let u = f * dot3(s, h);
    if !(0.0..=1.0).contains(&u) {
        return false;
    }

    let q = cross3(s, edge1);
    let v = f * dot3(dir, q);
    if v < 0.0 || u + v > 1.0 {
        return false;
    }

    let t = f * dot3(edge2, q);
    t > K_RAY_EPSILON && t <= max_t
}

#[inline]
fn sub3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
fn cross3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn fnv1a_32(bytes: &[u8]) -> u32 {
    let mut h: u32 = 2_166_136_261;
    for &b in bytes {
        h ^= u32::from(b);
        h = h.wrapping_mul(16_777_619);
    }
    h
}

fn parse_header(buf: &[u8]) -> ChColFileHeader {
    ChColFileHeader {
        magic: read_u32(buf, 0),
        version: read_u16(buf, 4),
        flags: read_u16(buf, 6),
        vertex_count: read_u32(buf, 8),
        triangle_count: read_u32(buf, 12),
        bvh_node_count: read_u32(buf, 16),
        bvh_root_index: read_u32(buf, 20),
        payload_checksum: read_u32(buf, 24),
        crop_bounds: MapCropBounds {
            active_sector: read_aabb(buf, 28),
            safe_zone_center: read_vec3f(&buf[52..64]),
            kill_border_width_cm: read_f32(buf, 64),
        },
    }
}

#[inline]
fn read_u16(buf: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([buf[offset], buf[offset + 1]])
}

#[inline]
fn read_u32(buf: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        buf[offset],
        buf[offset + 1],
        buf[offset + 2],
        buf[offset + 3],
    ])
}

#[inline]
fn read_f32(buf: &[u8], offset: usize) -> f32 {
    f32::from_le_bytes([
        buf[offset],
        buf[offset + 1],
        buf[offset + 2],
        buf[offset + 3],
    ])
}

#[inline]
fn read_vec3f(buf: &[u8]) -> [f32; 3] {
    [read_f32(buf, 0), read_f32(buf, 4), read_f32(buf, 8)]
}

#[inline]
fn read_aabb(buf: &[u8], offset: usize) -> Aabb {
    Aabb {
        min_pt: read_vec3f(&buf[offset..offset + 12]),
        max_pt: read_vec3f(&buf[offset + 12..offset + 24]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push_vec3f(out: &mut Vec<u8>, v: [f32; 3]) {
        for c in v {
            out.extend_from_slice(&c.to_le_bytes());
        }
    }

    fn push_aabb(out: &mut Vec<u8>, aabb: Aabb) {
        push_vec3f(out, aabb.min_pt);
        push_vec3f(out, aabb.max_pt);
    }

    fn serialize_chcol(
        vertices: &[[f32; 3]],
        triangles: &[ColTriangle],
        bvh_nodes: &[BvhNode],
        bvh_root_index: u32,
        include_checksum: bool,
    ) -> Vec<u8> {
        let mut payload = Vec::new();
        for &v in vertices {
            push_vec3f(&mut payload, v);
        }
        for tri in triangles {
            payload.extend_from_slice(&tri.v0.to_le_bytes());
            payload.extend_from_slice(&tri.v1.to_le_bytes());
            payload.extend_from_slice(&tri.v2.to_le_bytes());
            payload.push(tri.surface_flags);
            payload.extend_from_slice(&[0_u8; 3]);
        }
        for node in bvh_nodes {
            push_aabb(&mut payload, node.bounds);
            payload.extend_from_slice(&node.left.to_le_bytes());
            payload.extend_from_slice(&node.right.to_le_bytes());
        }

        let checksum = if include_checksum {
            fnv1a_32(&payload)
        } else {
            0
        };

        let mut out = Vec::with_capacity(HEADER_SIZE + payload.len());
        out.extend_from_slice(&K_CHCOL_MAGIC.to_le_bytes());
        out.extend_from_slice(&K_CHCOL_VERSION.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes()); // flags
        out.extend_from_slice(&(vertices.len() as u32).to_le_bytes());
        out.extend_from_slice(&(triangles.len() as u32).to_le_bytes());
        out.extend_from_slice(&(bvh_nodes.len() as u32).to_le_bytes());
        out.extend_from_slice(&bvh_root_index.to_le_bytes());
        out.extend_from_slice(&checksum.to_le_bytes());
        // MapCropBounds (40 bytes)
        push_aabb(
            &mut out,
            Aabb {
                min_pt: [-1000.0, -1000.0, -1000.0],
                max_pt: [1000.0, 1000.0, 1000.0],
            },
        );
        push_vec3f(&mut out, [0.0, 0.0, 0.0]);
        out.extend_from_slice(&50.0_f32.to_le_bytes());
        out.extend_from_slice(&payload);
        out
    }

    fn single_wall_fixture(include_checksum: bool) -> Vec<u8> {
        // Wall triangle in the z = 100 plane covering x in [-50, 50], y in [-50, 50]
        let vertices = [
            [-50.0, -50.0, 100.0],
            [50.0, -50.0, 100.0],
            [0.0, 50.0, 100.0],
        ];
        let triangles = [ColTriangle {
            v0: 0,
            v1: 1,
            v2: 2,
            surface_flags: 1 << 1, // Concrete
        }];
        let bvh_nodes = [BvhNode {
            bounds: Aabb {
                min_pt: [-50.0, -50.0, 100.0],
                max_pt: [50.0, 50.0, 100.0],
            },
            left: 0,
            right: K_LEAF_FLAG | 1,
        }];
        serialize_chcol(&vertices, &triangles, &bvh_nodes, 0, include_checksum)
    }

    #[test]
    fn parses_valid_chcol_with_checksum_and_zero_checksum() {
        let bytes = single_wall_fixture(true);
        let world = ChcolWorld::from_bytes(&bytes).expect("valid .chcol should parse");
        assert_eq!(world.header.magic, K_CHCOL_MAGIC);
        assert_eq!(world.header.version, K_CHCOL_VERSION);
        assert_eq!(world.vertices.len(), 3);
        assert_eq!(world.triangles.len(), 1);
        assert_eq!(world.bvh_nodes.len(), 1);
        assert_eq!(world.header.crop_bounds.kill_border_width_cm, 50.0);

        let no_crc = single_wall_fixture(false);
        assert!(ChcolWorld::from_bytes(&no_crc).is_ok());
    }

    #[test]
    fn rejects_corrupt_headers_and_payloads() {
        assert_eq!(
            ChcolWorld::from_bytes(&[0_u8; 16]).unwrap_err(),
            ChcolError::BufferTooSmall
        );

        let mut bad_magic = single_wall_fixture(true);
        bad_magic[0] = 0x00;
        assert!(matches!(
            ChcolWorld::from_bytes(&bad_magic),
            Err(ChcolError::InvalidMagic(_))
        ));

        let mut bad_version = single_wall_fixture(true);
        bad_version[4..6].copy_from_slice(&99_u16.to_le_bytes());
        assert_eq!(
            ChcolWorld::from_bytes(&bad_version).unwrap_err(),
            ChcolError::UnsupportedVersion(99)
        );

        let mut zero_verts = single_wall_fixture(false);
        zero_verts[8..12].copy_from_slice(&0_u32.to_le_bytes());
        assert_eq!(
            ChcolWorld::from_bytes(&zero_verts).unwrap_err(),
            ChcolError::CountsOutOfBounds
        );

        let mut bad_root = single_wall_fixture(false);
        bad_root[20..24].copy_from_slice(&5_u32.to_le_bytes());
        assert_eq!(
            ChcolWorld::from_bytes(&bad_root).unwrap_err(),
            ChcolError::InvalidBvhNode
        );

        let full = single_wall_fixture(true);
        let truncated = &full[..full.len() - 4];
        assert_eq!(
            ChcolWorld::from_bytes(truncated).unwrap_err(),
            ChcolError::TruncatedPayload
        );

        let mut bad_crc = single_wall_fixture(true);
        let last = bad_crc.len() - 1;
        bad_crc[last] ^= 0xFF;
        assert!(matches!(
            ChcolWorld::from_bytes(&bad_crc),
            Err(ChcolError::ChecksumMismatch { .. })
        ));

        let bad_tri_bytes = serialize_chcol(
            &[[0.0, 0.0, 0.0]],
            &[ColTriangle {
                v0: 0,
                v1: 1,
                v2: 0,
                surface_flags: 0,
            }],
            &[],
            0,
            true,
        );
        assert_eq!(
            ChcolWorld::from_bytes(&bad_tri_bytes).unwrap_err(),
            ChcolError::InvalidTriangleIndex
        );
    }

    #[test]
    fn raycast_occluded_hits_and_misses() {
        let world = ChcolWorld::from_bytes(&single_wall_fixture(true)).unwrap();

        // Direct hit along +Z at t = 100
        assert!(world.raycast_occluded([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], 150.0));
        // Exact boundary hit at t = 100
        assert!(world.raycast_occluded([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], 100.0));
        // Stops short before reaching z = 100
        assert!(!world.raycast_occluded([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], 99.0));
        // Ray pointing away (-Z)
        assert!(!world.raycast_occluded([0.0, 0.0, 0.0], [0.0, 0.0, -1.0], 500.0));
        // Ray missing triangle laterally
        assert!(!world.raycast_occluded([100.0, 0.0, 0.0], [0.0, 0.0, 1.0], 500.0));
        // Ray starting on the wall (t = 0 <= K_RAY_EPSILON)
        assert!(!world.raycast_occluded([0.0, 0.0, 100.0], [0.0, 0.0, 1.0], 100.0));
    }

    #[test]
    fn raycast_occluded_multi_node_bvh_and_no_bvh_fallback() {
        let vertices = [
            // Triangle 0 at z = 50
            [-10.0, -10.0, 50.0],
            [10.0, -10.0, 50.0],
            [0.0, 10.0, 50.0],
            // Triangle 1 at x = 200
            [200.0, -10.0, -10.0],
            [200.0, 10.0, -10.0],
            [200.0, 0.0, 10.0],
        ];
        let triangles = [
            ColTriangle {
                v0: 0,
                v1: 1,
                v2: 2,
                surface_flags: 1,
            },
            ColTriangle {
                v0: 3,
                v1: 4,
                v2: 5,
                surface_flags: 2,
            },
        ];
        let bvh_nodes = [
            // Root (index 0)
            BvhNode {
                bounds: Aabb {
                    min_pt: [-10.0, -10.0, -10.0],
                    max_pt: [200.0, 10.0, 50.0],
                },
                left: 1,
                right: 2,
            },
            // Left leaf (tri 0)
            BvhNode {
                bounds: Aabb {
                    min_pt: [-10.0, -10.0, 50.0],
                    max_pt: [10.0, 10.0, 50.0],
                },
                left: 0,
                right: K_LEAF_FLAG | 1,
            },
            // Right leaf (tri 1)
            BvhNode {
                bounds: Aabb {
                    min_pt: [200.0, -10.0, -10.0],
                    max_pt: [200.0, 10.0, 10.0],
                },
                left: 1,
                right: K_LEAF_FLAG | 1,
            },
        ];

        let with_bvh =
            ChcolWorld::from_bytes(&serialize_chcol(&vertices, &triangles, &bvh_nodes, 0, true))
                .unwrap();
        assert!(with_bvh.raycast_occluded([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], 250.0));
        assert!(!with_bvh.raycast_occluded([0.0, 0.0, 0.0], [0.0, 1.0, 0.0], 250.0));

        let no_bvh =
            ChcolWorld::from_bytes(&serialize_chcol(&vertices, &triangles, &[], 0, true)).unwrap();
        assert!(no_bvh.raycast_occluded([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], 100.0));
        assert!(!no_bvh.raycast_occluded([0.0, 0.0, 0.0], [0.0, -1.0, 0.0], 100.0));
    }

    #[test]
    fn raycast_occluded_exact_endpoint_with_f32_aabb_rounding() {
        let vertices = [[-50.0, -50.0, 21.0], [50.0, -50.0, 21.0], [0.0, 50.0, 21.0]];
        let triangles = [ColTriangle {
            v0: 0,
            v1: 1,
            v2: 2,
            surface_flags: 1,
        }];
        let bvh_nodes = [BvhNode {
            bounds: Aabb {
                min_pt: [-50.0, -50.0, 21.0],
                max_pt: [50.0, 50.0, 21.0],
            },
            left: 0,
            right: K_LEAF_FLAG | 1,
        }];
        let world =
            ChcolWorld::from_bytes(&serialize_chcol(&vertices, &triangles, &bvh_nodes, 0, true))
                .unwrap();

        assert!(world.raycast_occluded([0.0, 0.0, 0.0], [0.0, 0.0, 7.0], 3.0));
    }

    #[test]
    fn raycast_occluded_falls_back_to_linear_scan_on_cyclic_bvh() {
        let vertices = [
            [-50.0, -50.0, 100.0],
            [50.0, -50.0, 100.0],
            [0.0, 50.0, 100.0],
        ];
        let triangles = [ColTriangle {
            v0: 0,
            v1: 1,
            v2: 2,
            surface_flags: 1,
        }];
        let bvh_nodes = [
            // Root (index 0) self-loops on left child before reaching node 1
            BvhNode {
                bounds: Aabb {
                    min_pt: [-50.0, -50.0, 100.0],
                    max_pt: [50.0, 50.0, 100.0],
                },
                left: 0,
                right: 1,
            },
            // Valid wall leaf (index 1)
            BvhNode {
                bounds: Aabb {
                    min_pt: [-50.0, -50.0, 100.0],
                    max_pt: [50.0, 50.0, 100.0],
                },
                left: 0,
                right: K_LEAF_FLAG | 1,
            },
        ];
        let world =
            ChcolWorld::from_bytes(&serialize_chcol(&vertices, &triangles, &bvh_nodes, 0, true))
                .unwrap();

        assert!(world.raycast_occluded([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], 150.0));
        assert!(!world.raycast_occluded([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], 99.0));
    }

    #[test]
    fn raycast_occluded_bounds_triangle_tests_on_cyclic_bvh() {
        let vertices = [
            // Missed triangle at z = 100 (x in [1, 2])
            [1.0, -1.0, 100.0],
            [2.0, -1.0, 100.0],
            [1.0, 1.0, 100.0],
            // Hit triangle at z = 100 (covers [0, 0, 100])
            [-10.0, -10.0, 100.0],
            [10.0, -10.0, 100.0],
            [0.0, 10.0, 100.0],
        ];
        let count = 512usize;
        let triangles = vec![
            ColTriangle {
                v0: 0,
                v1: 1,
                v2: 2,
                surface_flags: 1,
            };
            count
        ];
        let bounds = Aabb {
            min_pt: [-10.0, -10.0, 100.0],
            max_pt: [10.0, 10.0, 100.0],
        };
        let mut bvh_nodes = Vec::with_capacity(count);
        // Root (index 0): cyclic right=0, left=1
        bvh_nodes.push(BvhNode {
            bounds,
            left: 1,
            right: 0,
        });
        // Node 1: leaf covering all `count` triangles
        bvh_nodes.push(BvhNode {
            bounds,
            left: 0,
            right: K_LEAF_FLAG | (count as u32),
        });
        // Remaining valid leaves
        for _ in 2..count {
            bvh_nodes.push(BvhNode {
                bounds,
                left: 0,
                right: K_LEAF_FLAG | 1,
            });
        }

        let world =
            ChcolWorld::from_bytes(&serialize_chcol(&vertices, &triangles, &bvh_nodes, 0, true))
                .unwrap();

        let (hit, tri_tests) =
            world.raycast_occluded_with_stats([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], 150.0);
        assert!(!hit);
        assert!(
            tri_tests <= count * 3,
            "expected triangle tests to be bounded (<= {}), got {tri_tests}",
            count * 3
        );

        // Also verify fallback finds an occluded triangle outside the cyclic leaf within budget
        let mut hit_triangles = triangles;
        hit_triangles[count - 1] = ColTriangle {
            v0: 3,
            v1: 4,
            v2: 5,
            surface_flags: 1,
        };
        let mut hit_bvh = bvh_nodes;
        hit_bvh[1] = BvhNode {
            bounds,
            left: 0,
            right: K_LEAF_FLAG | ((count - 1) as u32),
        };
        let hit_world = ChcolWorld::from_bytes(&serialize_chcol(
            &vertices,
            &hit_triangles,
            &hit_bvh,
            0,
            true,
        ))
        .unwrap();
        let (hit2, tri_tests2) =
            hit_world.raycast_occluded_with_stats([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], 150.0);
        assert!(hit2);
        assert!(
            tri_tests2 <= count * 3,
            "expected triangle tests to be bounded (<= {}), got {tri_tests2}",
            count * 3
        );
    }
}
