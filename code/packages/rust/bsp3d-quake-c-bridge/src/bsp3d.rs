//! Hardened Quake v29-style 3D BSP loader, PVS bitset visibility, and
//! zero-allocation iterative front-to-back traversal into `raster3d-soft`.
//!
//! ## Binary Format (`QBSP` v29)
//!
//! ```text
//! Offset  Size  Field
//! ------  ----  -----
//! 0       4     magic = b"QBSP"
//! 4       4     version = 29 (u32 LE)
//! 8       64    8 lump descriptors: (offset: u32 LE, length: u32 LE)
//!               [0] PLANES    (20 bytes/plane: nx, ny, nz, dist [f32 LE], type [u32 LE])
//!               [1] VERTICES  (36 bytes/vert: pos[3], normal[3], uv[2] [f32 LE], rgba[4])
//!               [2] INDICES   ( 4 bytes/idx:   u32 LE)
//!               [3] FACES     (24 bytes/face:  plane_idx, flags, first_index, index_count, tex_id, light_style)
//!               [4] NODES     (44 bytes/node:  plane_idx, child_front, child_back, mins[3], maxs[3], first_face, num_faces)
//!               [5] LEAVES    (40 bytes/leaf:  contents, vis_offset, mins[3], maxs[3], first_markface, num_markfaces)
//!               [6] MARKFACES ( 4 bytes/mf:    u32 LE face index)
//!               [7] PVS       ( 1 byte/entry:  raw visibility bitset bytes)
//! ```
//!
//! ## Security & Zero-Allocation Guarantees
//!
//! * **No recursion (`CWE-674`)**: Both parse-time cycle/depth verification and
//!   runtime traversal use explicit fixed-size stacks (`[i32; MAX_BSP_DEPTH + 2]`).
//! * **Checked lump arithmetic (`CWE-125` / `CWE-190`)**: All offsets, strides,
//!   and element slices are checked with `checked_mul` and `checked_add`.
//! * **Strict float & normal validation (`CWE-20` / `CWE-369`)**: Rejects `NaN`,
//!   `+/-Inf`, out-of-range coordinates, and zero-length plane normals.
//! * **Zero steady-state heap allocation**: [`bsp_find_leaf_impl`],
//!   [`bsp_is_leaf_visible_impl`], and [`bsp_render_into_impl`] perform zero
//!   allocations once [`BspRenderScratch`] is sized for the BSP.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

use math3d::{Aabb3, Frustum, Mat4, Plane, Vec3};
use pixel_container::PixelContainer;
use raster3d_soft::{
    draw_indexed_mesh_into, frame_digest_fnv1a, DepthBufferMut, RasterConfig, RasterScratch,
    RasterStats, Texture, Vertex,
};

use crate::error::{
    BspQuakeError, BSP3D_MAGIC, BSP3D_VERSION, MAX_BSP_BYTES, MAX_BSP_COORD, MAX_BSP_DEPTH,
    MAX_FACES, MAX_INDICES, MAX_LEAVES, MAX_MARKFACES, MAX_NODES, MAX_PLANES, MAX_PVS_BYTES,
    MAX_VERTICES, MIN_NORMAL_LEN,
};

const BSP_HEADER_BYTES: usize = 72;
const PLANE_STRIDE: usize = 20;
const VERTEX_STRIDE: usize = 36;
const INDEX_STRIDE: usize = 4;
const FACE_STRIDE: usize = 24;
const NODE_STRIDE: usize = 44;
const LEAF_STRIDE: usize = 40;
const MARKFACE_STRIDE: usize = 4;

/// Packed RGBA8 pixel `[r, g, b, a]`.
pub type Rgba8 = [u8; 4];

/// Two BSP node child slots `[front_child, back_child]`.
///
/// Non-negative values (`>= 0`) index `Bsp3D::nodes`; negative values (`< 0`)
/// encode leaf index `(!child) as usize` (Quake v29 `-(leaf + 1)` convention).
pub type BspChildren = [i32; 2];

/// 3D scalar triple `[x, y, z]`.
pub type Vec3Array = [f64; 3];

/// 2D texture coordinate pair `[u, v]`.
pub type UvArray = [f64; 2];

/// A validated BSP splitting plane (`normal.dot(p) + d = 0` with unit normal).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BspPlane {
    /// Unitized plane representation from `math3d`.
    pub plane: Plane,
    /// Quake axial/non-axial classification tag (`0..=5`).
    pub plane_type: u32,
}

/// A validated BSP polygon face referencing triangle indices in `Bsp3D::indices`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BspFace {
    /// Index of the splitting plane in `Bsp3D::planes`.
    pub plane_idx: usize,
    /// Face side flag (`0` = front, `1` = back).
    pub side: u8,
    /// Starting offset into `Bsp3D::indices`.
    pub first_index: usize,
    /// Number of triangle vertex indices (positive multiple of 3).
    pub index_count: usize,
    /// Material / texture identifier.
    pub texture_id: u32,
    /// Light style byte.
    pub light_style: u8,
}

/// A validated internal BSP tree node.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BspNode {
    /// Splitting plane index in `Bsp3D::planes`.
    pub plane_idx: usize,
    /// `[front, back]` child references (`>= 0` node, `< 0` leaf `(!child)`).
    pub children: BspChildren,
    /// Conservative axis-aligned bounding box enclosing this subtree.
    pub bounds: Aabb3,
    /// First face index attached to this node.
    pub first_face: usize,
    /// Number of faces attached to this node.
    pub num_faces: usize,
}

/// A validated BSP leaf volume with PVS offset and markface range.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BspLeaf {
    /// Quake leaf contents tag (`-1` = solid, `0` = empty, `-2` = water, etc.).
    pub contents: i32,
    /// Byte offset into `Bsp3D::pvs` (`-1` when no visibility bitset is attached).
    pub vis_offset: i32,
    /// Axis-aligned bounding box enclosing this leaf.
    pub bounds: Aabb3,
    /// Starting index into `Bsp3D::markfaces`.
    pub first_markface: usize,
    /// Number of markfaces referenced by this leaf.
    pub num_markfaces: usize,
}

/// A parsed, validated, acyclic, depth-bounded Quake v29-style 3D BSP scene.
#[derive(Clone, Debug, PartialEq)]
pub struct Bsp3D {
    planes: Vec<BspPlane>,
    vertices: Vec<Vertex>,
    indices: Vec<u32>,
    faces: Vec<BspFace>,
    nodes: Vec<BspNode>,
    leaves: Vec<BspLeaf>,
    markfaces: Vec<usize>,
    pvs: Vec<u8>,
    pvs_stride: usize,
    max_depth: usize,
    total_face_indices: usize,
}

impl Bsp3D {
    /// Number of splitting planes in the BSP.
    #[inline]
    pub fn bsp_plane_count(&self) -> usize {
        self.planes.len()
    }

    /// Number of vertices in the BSP.
    #[inline]
    pub fn bsp_vertex_count(&self) -> usize {
        self.vertices.len()
    }

    /// Number of vertex indices in the BSP.
    #[inline]
    pub fn bsp_index_count(&self) -> usize {
        self.indices.len()
    }

    /// Number of faces in the BSP.
    #[inline]
    pub fn bsp_face_count(&self) -> usize {
        self.faces.len()
    }

    /// Number of internal nodes in the BSP.
    #[inline]
    pub fn bsp_node_count(&self) -> usize {
        self.nodes.len()
    }

    /// Number of leaves in the BSP.
    #[inline]
    pub fn bsp_leaf_count(&self) -> usize {
        self.leaves.len()
    }

    /// Length of the PVS bitset byte array.
    #[inline]
    pub fn bsp_pvs_byte_len(&self) -> usize {
        self.pvs.len()
    }

    /// Maximum verified tree depth (internal edges along longest root-to-leaf path).
    #[inline]
    pub fn bsp_max_depth(&self) -> usize {
        self.max_depth
    }

    /// Total triangle vertex indices summed across all BSP faces (`<= MAX_INDICES`).
    #[inline]
    pub fn bsp_total_face_indices(&self) -> usize {
        self.total_face_indices
    }

    /// Read-only slice of pre-validated `raster3d-soft` vertices.
    #[inline]
    pub fn bsp_vertices(&self) -> &[Vertex] {
        &self.vertices
    }

    /// Read-only slice of BSP planes.
    #[inline]
    pub fn bsp_planes(&self) -> &[BspPlane] {
        &self.planes
    }

    /// Read-only slice of BSP nodes.
    #[inline]
    pub fn bsp_nodes(&self) -> &[BspNode] {
        &self.nodes
    }

    /// Read-only slice of BSP leaves.
    #[inline]
    pub fn bsp_leaves(&self) -> &[BspLeaf] {
        &self.leaves
    }
}

/// Pre-allocated caller-owned scratch buffers for zero-allocation BSP rendering.
#[derive(Clone, Debug, Default)]
pub struct BspRenderScratch {
    raster: RasterScratch,
    emitted_indices: Vec<u32>,
    face_seen: Vec<u8>,
}

impl BspRenderScratch {
    /// Allocate an empty [`BspRenderScratch`] (must be sized via [`Self::bsp_scratch_for`]).
    #[inline]
    pub fn bsp_scratch_empty() -> Self {
        Self {
            raster: RasterScratch::scratch_new(),
            emitted_indices: Vec::new(),
            face_seen: Vec::new(),
        }
    }

    /// Allocate a [`BspRenderScratch`] with exact capacity for `bsp`.
    pub fn bsp_scratch_for(bsp: &Bsp3D) -> Result<Self, BspQuakeError> {
        let raster = RasterScratch::scratch_with_capacity(bsp.vertices.len())?;
        Ok(Self {
            raster,
            emitted_indices: Vec::with_capacity(bsp.total_face_indices),
            face_seen: vec![0u8; bsp.faces.len()],
        })
    }

    /// Allocate a [`BspRenderScratch`] with explicit capacities (bounded by CWE-400 caps).
    pub fn bsp_scratch_with_caps(
        vertex_cap: usize,
        index_cap: usize,
        face_cap: usize,
    ) -> Result<Self, BspQuakeError> {
        if vertex_cap > MAX_VERTICES || index_cap > MAX_INDICES || face_cap > MAX_FACES {
            return Err(BspQuakeError::BspLimitExceeded);
        }
        let raster = RasterScratch::scratch_with_capacity(vertex_cap)?;
        Ok(Self {
            raster,
            emitted_indices: Vec::with_capacity(index_cap),
            face_seen: vec![0u8; face_cap],
        })
    }

    /// Check whether this scratch instance can render `bsp` without any heap reallocation.
    #[inline]
    pub fn bsp_scratch_can_fit(&self, bsp: &Bsp3D) -> bool {
        self.raster.scratch_capacity() >= bsp.vertices.len()
            && self.emitted_indices.capacity() >= bsp.total_face_indices
            && self.face_seen.len() >= bsp.faces.len()
    }

    /// Reset transient per-frame state while preserving all heap allocations.
    #[inline]
    pub fn bsp_scratch_reset(&mut self) {
        self.raster.scratch_clear();
        self.emitted_indices.clear();
        self.face_seen.fill(0);
    }
}

/// Telemetry and deterministic digest returned by [`crate::render_bsp3d_into`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BspRenderStats {
    /// Leaf index containing the camera origin.
    pub camera_leaf: usize,
    /// Internal BSP nodes whose AABBs overlapped the view frustum.
    pub nodes_visited: u64,
    /// Internal BSP nodes pruned by frustum AABB culling.
    pub nodes_frustum_culled: u64,
    /// Leaves that passed both PVS and frustum culling.
    pub leaves_visited: u64,
    /// Leaves pruned by the PVS visibility bitset.
    pub leaves_pvs_culled: u64,
    /// Leaves pruned by frustum AABB culling.
    pub leaves_frustum_culled: u64,
    /// Unique faces emitted in front-to-back order.
    pub faces_emitted: u64,
    /// Triangle count submitted to `raster3d-soft`.
    pub triangles_emitted: u64,
    /// Rasterizer statistics from `raster3d-soft`.
    pub raster_stats: RasterStats,
    /// Canonical 64-bit FNV-1a digest over the final framebuffer.
    pub frame_digest: u64,
}

// ---------------------------------------------------------------------------
// Little-Endian Binary Helpers (Zero Panics)
// ---------------------------------------------------------------------------

#[inline]
fn read_u32_le(bytes: &[u8], offset: usize) -> Result<u32, BspQuakeError> {
    let end = offset
        .checked_add(4)
        .ok_or(BspQuakeError::ArithmeticOverflow)?;
    let slice = bytes
        .get(offset..end)
        .ok_or(BspQuakeError::InvalidLumpBounds)?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

#[inline]
fn read_i32_le(bytes: &[u8], offset: usize) -> Result<i32, BspQuakeError> {
    let end = offset
        .checked_add(4)
        .ok_or(BspQuakeError::ArithmeticOverflow)?;
    let slice = bytes
        .get(offset..end)
        .ok_or(BspQuakeError::InvalidLumpBounds)?;
    Ok(i32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

#[inline]
fn read_f32_le(bytes: &[u8], offset: usize) -> Result<f64, BspQuakeError> {
    let bits = read_u32_le(bytes, offset)?;
    let val = f64::from(f32::from_bits(bits));
    if !val.is_finite() {
        return Err(BspQuakeError::NonFiniteInput);
    }
    if val.abs() > MAX_BSP_COORD {
        return Err(BspQuakeError::ValueOutOfBounds);
    }
    Ok(val)
}

#[inline]
fn read_u8_at(bytes: &[u8], offset: usize) -> Result<u8, BspQuakeError> {
    bytes
        .get(offset)
        .copied()
        .ok_or(BspQuakeError::InvalidLumpBounds)
}

#[inline]
fn check_bsp_vec3(v: Vec3) -> Result<Vec3, BspQuakeError> {
    if !v.x.is_finite() || !v.y.is_finite() || !v.z.is_finite() {
        return Err(BspQuakeError::NonFiniteInput);
    }
    if v.x.abs() > MAX_BSP_COORD || v.y.abs() > MAX_BSP_COORD || v.z.abs() > MAX_BSP_COORD {
        return Err(BspQuakeError::ValueOutOfBounds);
    }
    Ok(v)
}

fn slice_lump(
    bytes: &[u8],
    lump_idx: usize,
    stride: usize,
    max_items: usize,
) -> Result<&[u8], BspQuakeError> {
    let dir_off = 8usize
        .checked_add(
            lump_idx
                .checked_mul(8)
                .ok_or(BspQuakeError::ArithmeticOverflow)?,
        )
        .ok_or(BspQuakeError::ArithmeticOverflow)?;
    let ofs = usize::try_from(read_u32_le(bytes, dir_off)?)
        .map_err(|_| BspQuakeError::ArithmeticOverflow)?;
    let len = usize::try_from(read_u32_le(bytes, dir_off + 4)?)
        .map_err(|_| BspQuakeError::ArithmeticOverflow)?;
    if len > 0 && ofs < BSP_HEADER_BYTES {
        return Err(BspQuakeError::InvalidLumpBounds);
    }
    let end = ofs
        .checked_add(len)
        .ok_or(BspQuakeError::ArithmeticOverflow)?;
    if end > bytes.len() {
        return Err(BspQuakeError::InvalidLumpBounds);
    }
    if stride == 0 || len % stride != 0 {
        return Err(BspQuakeError::InvalidLumpBounds);
    }
    let count = len / stride;
    if count > max_items {
        return Err(BspQuakeError::BspLimitExceeded);
    }
    bytes.get(ofs..end).ok_or(BspQuakeError::InvalidLumpBounds)
}

// ---------------------------------------------------------------------------
// Parse & Iterative Acyclic / Depth Verification
// ---------------------------------------------------------------------------

/// Parse and strictly validate a Quake v29-style 3D BSP payload from raw bytes.
pub fn parse_bsp3d_impl(bytes: &[u8]) -> Result<Bsp3D, BspQuakeError> {
    if bytes.len() > MAX_BSP_BYTES {
        return Err(BspQuakeError::BspLimitExceeded);
    }
    if bytes.len() < BSP_HEADER_BYTES {
        return Err(BspQuakeError::InvalidHeader);
    }
    if bytes.get(0..4) != Some(&BSP3D_MAGIC) {
        return Err(BspQuakeError::InvalidHeader);
    }
    if read_u32_le(bytes, 4)? != BSP3D_VERSION {
        return Err(BspQuakeError::InvalidHeader);
    }

    let planes_raw = slice_lump(bytes, 0, PLANE_STRIDE, MAX_PLANES)?;
    let verts_raw = slice_lump(bytes, 1, VERTEX_STRIDE, MAX_VERTICES)?;
    let indices_raw = slice_lump(bytes, 2, INDEX_STRIDE, MAX_INDICES)?;
    let faces_raw = slice_lump(bytes, 3, FACE_STRIDE, MAX_FACES)?;
    let nodes_raw = slice_lump(bytes, 4, NODE_STRIDE, MAX_NODES)?;
    let leaves_raw = slice_lump(bytes, 5, LEAF_STRIDE, MAX_LEAVES)?;
    let markfaces_raw = slice_lump(bytes, 6, MARKFACE_STRIDE, MAX_MARKFACES)?;
    let pvs_raw = slice_lump(bytes, 7, 1, MAX_PVS_BYTES)?;

    // 1. Planes
    let plane_count = planes_raw.len() / PLANE_STRIDE;
    let mut planes = Vec::with_capacity(plane_count);
    for i in 0..plane_count {
        let base = i * PLANE_STRIDE;
        let nx = read_f32_le(planes_raw, base)?;
        let ny = read_f32_le(planes_raw, base + 4)?;
        let nz = read_f32_le(planes_raw, base + 8)?;
        let dist = read_f32_le(planes_raw, base + 12)?;
        let plane_type = read_u32_le(planes_raw, base + 16)?;
        let normal = Vec3::new(nx, ny, nz);
        let len_sq = normal.length_sq()?;
        if len_sq <= MIN_NORMAL_LEN * MIN_NORMAL_LEN {
            return Err(BspQuakeError::ZeroLengthNormal);
        }
        let plane = Plane::plane_from_normal_d(normal, -dist)?;
        planes.push(BspPlane { plane, plane_type });
    }

    // 2. Vertices
    let vert_count = verts_raw.len() / VERTEX_STRIDE;
    let mut vertices = Vec::with_capacity(vert_count);
    for i in 0..vert_count {
        let base = i * VERTEX_STRIDE;
        let pos = Vec3::new(
            read_f32_le(verts_raw, base)?,
            read_f32_le(verts_raw, base + 4)?,
            read_f32_le(verts_raw, base + 8)?,
        );
        let normal = Vec3::new(
            read_f32_le(verts_raw, base + 12)?,
            read_f32_le(verts_raw, base + 16)?,
            read_f32_le(verts_raw, base + 20)?,
        );
        let u = read_f32_le(verts_raw, base + 24)?;
        let v = read_f32_le(verts_raw, base + 28)?;
        let r = f64::from(read_u8_at(verts_raw, base + 32)?) / 255.0;
        let g = f64::from(read_u8_at(verts_raw, base + 33)?) / 255.0;
        let b = f64::from(read_u8_at(verts_raw, base + 34)?) / 255.0;
        let _a = read_u8_at(verts_raw, base + 35)?;
        let vert = Vertex::vertex_try_new(pos, normal, [r, g, b], u, v)?;
        vertices.push(vert);
    }

    // 3. Indices
    let index_count = indices_raw.len() / INDEX_STRIDE;
    let mut indices = Vec::with_capacity(index_count);
    for i in 0..index_count {
        let idx = read_u32_le(indices_raw, i * INDEX_STRIDE)?;
        let idx_usize = usize::try_from(idx).map_err(|_| BspQuakeError::ArithmeticOverflow)?;
        if idx_usize >= vertices.len() {
            return Err(BspQuakeError::IndexOutOfBounds);
        }
        indices.push(idx);
    }

    // 4. Faces
    let face_count = faces_raw.len() / FACE_STRIDE;
    let mut faces = Vec::with_capacity(face_count);
    let mut total_face_indices: usize = 0;
    for i in 0..face_count {
        let base = i * FACE_STRIDE;
        let plane_idx = usize::try_from(read_u32_le(faces_raw, base)?)
            .map_err(|_| BspQuakeError::ArithmeticOverflow)?;
        if plane_idx >= planes.len() {
            return Err(BspQuakeError::IndexOutOfBounds);
        }
        let side = read_u8_at(faces_raw, base + 4)?;
        let first_index = usize::try_from(read_u32_le(faces_raw, base + 8)?)
            .map_err(|_| BspQuakeError::ArithmeticOverflow)?;
        let count = usize::try_from(read_u32_le(faces_raw, base + 12)?)
            .map_err(|_| BspQuakeError::ArithmeticOverflow)?;
        if count < 3 || count % 3 != 0 {
            return Err(BspQuakeError::InvalidLumpBounds);
        }
        let end = first_index
            .checked_add(count)
            .ok_or(BspQuakeError::ArithmeticOverflow)?;
        if end > indices.len() {
            return Err(BspQuakeError::IndexOutOfBounds);
        }
        total_face_indices = total_face_indices
            .checked_add(count)
            .ok_or(BspQuakeError::ArithmeticOverflow)?;
        if total_face_indices > MAX_INDICES {
            return Err(BspQuakeError::BspLimitExceeded);
        }
        let texture_id = read_u32_le(faces_raw, base + 16)?;
        let light_style = read_u8_at(faces_raw, base + 20)?;
        faces.push(BspFace {
            plane_idx,
            side,
            first_index,
            index_count: count,
            texture_id,
            light_style,
        });
    }

    // 5. Markfaces
    let mf_count = markfaces_raw.len() / MARKFACE_STRIDE;
    let mut markfaces = Vec::with_capacity(mf_count);
    for i in 0..mf_count {
        let f_idx = usize::try_from(read_u32_le(markfaces_raw, i * MARKFACE_STRIDE)?)
            .map_err(|_| BspQuakeError::ArithmeticOverflow)?;
        if f_idx >= faces.len() {
            return Err(BspQuakeError::IndexOutOfBounds);
        }
        markfaces.push(f_idx);
    }

    // 6. Leaves
    let leaf_count = leaves_raw.len() / LEAF_STRIDE;
    if leaf_count == 0 {
        return Err(BspQuakeError::BspLimitExceeded);
    }
    let pvs_stride = leaf_count.div_ceil(8);
    let mut leaves = Vec::with_capacity(leaf_count);
    for i in 0..leaf_count {
        let base = i * LEAF_STRIDE;
        let contents = read_i32_le(leaves_raw, base)?;
        let vis_offset = read_i32_le(leaves_raw, base + 4)?;
        if vis_offset < -1 {
            return Err(BspQuakeError::InvalidLumpBounds);
        }
        if vis_offset >= 0 {
            let v_start =
                usize::try_from(vis_offset).map_err(|_| BspQuakeError::ArithmeticOverflow)?;
            let v_end = v_start
                .checked_add(pvs_stride)
                .ok_or(BspQuakeError::ArithmeticOverflow)?;
            if v_end > pvs_raw.len() {
                return Err(BspQuakeError::InvalidLumpBounds);
            }
        }
        let min = Vec3::new(
            read_f32_le(leaves_raw, base + 8)?,
            read_f32_le(leaves_raw, base + 12)?,
            read_f32_le(leaves_raw, base + 16)?,
        );
        let max = Vec3::new(
            read_f32_le(leaves_raw, base + 20)?,
            read_f32_le(leaves_raw, base + 24)?,
            read_f32_le(leaves_raw, base + 28)?,
        );
        let bounds = Aabb3::aabb3_from_min_max(min, max)?;
        let first_markface = usize::try_from(read_u32_le(leaves_raw, base + 32)?)
            .map_err(|_| BspQuakeError::ArithmeticOverflow)?;
        let num_markfaces = usize::try_from(read_u32_le(leaves_raw, base + 36)?)
            .map_err(|_| BspQuakeError::ArithmeticOverflow)?;
        let mf_end = first_markface
            .checked_add(num_markfaces)
            .ok_or(BspQuakeError::ArithmeticOverflow)?;
        if mf_end > markfaces.len() {
            return Err(BspQuakeError::IndexOutOfBounds);
        }
        leaves.push(BspLeaf {
            contents,
            vis_offset,
            bounds,
            first_markface,
            num_markfaces,
        });
    }

    // 7. Nodes
    let node_count = nodes_raw.len() / NODE_STRIDE;
    let mut nodes = Vec::with_capacity(node_count);
    for i in 0..node_count {
        let base = i * NODE_STRIDE;
        let plane_idx = usize::try_from(read_u32_le(nodes_raw, base)?)
            .map_err(|_| BspQuakeError::ArithmeticOverflow)?;
        if plane_idx >= planes.len() {
            return Err(BspQuakeError::IndexOutOfBounds);
        }
        let c0 = read_i32_le(nodes_raw, base + 4)?;
        let c1 = read_i32_le(nodes_raw, base + 8)?;
        for child in [c0, c1] {
            if child >= 0 {
                if (child as usize) >= node_count {
                    return Err(BspQuakeError::IndexOutOfBounds);
                }
            } else {
                let leaf_idx = (!child) as usize;
                if leaf_idx >= leaves.len() {
                    return Err(BspQuakeError::IndexOutOfBounds);
                }
            }
        }
        let min = Vec3::new(
            read_f32_le(nodes_raw, base + 12)?,
            read_f32_le(nodes_raw, base + 16)?,
            read_f32_le(nodes_raw, base + 20)?,
        );
        let max = Vec3::new(
            read_f32_le(nodes_raw, base + 24)?,
            read_f32_le(nodes_raw, base + 28)?,
            read_f32_le(nodes_raw, base + 32)?,
        );
        let bounds = Aabb3::aabb3_from_min_max(min, max)?;
        let first_face = usize::try_from(read_u32_le(nodes_raw, base + 36)?)
            .map_err(|_| BspQuakeError::ArithmeticOverflow)?;
        let num_faces = usize::try_from(read_u32_le(nodes_raw, base + 40)?)
            .map_err(|_| BspQuakeError::ArithmeticOverflow)?;
        let f_end = first_face
            .checked_add(num_faces)
            .ok_or(BspQuakeError::ArithmeticOverflow)?;
        if f_end > faces.len() {
            return Err(BspQuakeError::IndexOutOfBounds);
        }
        nodes.push(BspNode {
            plane_idx,
            children: [c0, c1],
            bounds,
            first_face,
            num_faces,
        });
    }

    // 8. Iterative cycle and depth verification across the entire node array (CWE-674).
    let max_depth = verify_acyclic_bounded_bsp(&nodes, leaves.len())?;

    Ok(Bsp3D {
        planes,
        vertices,
        indices,
        faces,
        nodes,
        leaves,
        markfaces,
        pvs: pvs_raw.to_vec(),
        pvs_stride,
        max_depth,
        total_face_indices,
    })
}

/// Iteratively verify every node component is a strict acyclic tree of depth <= `MAX_BSP_DEPTH`.
fn verify_acyclic_bounded_bsp(
    nodes: &[BspNode],
    leaf_count: usize,
) -> Result<usize, BspQuakeError> {
    if nodes.is_empty() {
        if leaf_count == 1 {
            return Ok(0);
        }
        return Err(BspQuakeError::InvalidLumpBounds);
    }

    // Visit color: 0 = unvisited, 1 = active on DFS stack, 2 = completed.
    let mut color = vec![0u8; nodes.len()];
    let mut max_depth_seen: usize = 0;

    // Iterative DFS stack: (node_idx, depth, child_slot: 0 | 1).
    let mut dfs: Vec<(usize, usize, u8)> = Vec::with_capacity(MAX_BSP_DEPTH + 1);

    for start in 0..nodes.len() {
        if color[start] != 0 {
            continue;
        }
        color[start] = 1;
        dfs.push((start, 1, 0));

        while let Some((node_idx, depth, slot)) = dfs.pop() {
            if depth > MAX_BSP_DEPTH {
                return Err(BspQuakeError::BspLimitExceeded);
            }
            if depth > max_depth_seen {
                max_depth_seen = depth;
            }
            if slot < 2 {
                dfs.push((node_idx, depth, slot + 1));
                let child = nodes[node_idx].children[usize::from(slot)];
                if child >= 0 {
                    let c_idx = child as usize;
                    match color.get(c_idx).copied() {
                        Some(0) => {
                            if depth >= MAX_BSP_DEPTH {
                                return Err(BspQuakeError::BspLimitExceeded);
                            }
                            color[c_idx] = 1;
                            dfs.push((c_idx, depth + 1, 0));
                        }
                        Some(1) | Some(2) => {
                            // Back-edge (cycle) or shared multi-parent DAG edge violates strict BSP tree invariant.
                            return Err(BspQuakeError::CyclicBspGraph);
                        }
                        _ => return Err(BspQuakeError::IndexOutOfBounds),
                    }
                }
            } else {
                color[node_idx] = 2;
            }
        }
    }

    Ok(max_depth_seen)
}

// ---------------------------------------------------------------------------
// Zero-Allocation Runtime Traversal, PVS, Frustum Culling & Rasterization
// ---------------------------------------------------------------------------

/// Find the leaf index containing `pos` using iterative O(depth) traversal (0 heap allocations).
pub fn bsp_find_leaf_impl(bsp: &Bsp3D, pos: Vec3) -> Result<usize, BspQuakeError> {
    check_bsp_vec3(pos)?;
    if bsp.nodes.is_empty() {
        return if bsp.leaves.is_empty() {
            Err(BspQuakeError::IndexOutOfBounds)
        } else {
            Ok(0)
        };
    }

    let mut cur: i32 = 0;
    for _ in 0..=MAX_BSP_DEPTH {
        if cur < 0 {
            let leaf_idx = (!cur) as usize;
            if leaf_idx >= bsp.leaves.len() {
                return Err(BspQuakeError::IndexOutOfBounds);
            }
            return Ok(leaf_idx);
        }
        let node = bsp
            .nodes
            .get(cur as usize)
            .ok_or(BspQuakeError::IndexOutOfBounds)?;
        let plane = bsp
            .planes
            .get(node.plane_idx)
            .ok_or(BspQuakeError::IndexOutOfBounds)?;
        let dist = plane.plane.signed_distance(pos)?;
        cur = if dist >= 0.0 {
            node.children[0]
        } else {
            node.children[1]
        };
    }

    Err(BspQuakeError::BspLimitExceeded)
}

/// Test whether `target_leaf` is potentially visible from `from_leaf` via the PVS bitset (0 heap allocations).
#[inline]
pub fn bsp_is_leaf_visible_impl(
    bsp: &Bsp3D,
    from_leaf: usize,
    target_leaf: usize,
) -> Result<bool, BspQuakeError> {
    let from = bsp
        .leaves
        .get(from_leaf)
        .ok_or(BspQuakeError::IndexOutOfBounds)?;
    if target_leaf >= bsp.leaves.len() {
        return Err(BspQuakeError::IndexOutOfBounds);
    }
    if from.contents < 0 {
        return Ok(false);
    }
    if from.vis_offset < 0 {
        return Ok(true);
    }
    let base = usize::try_from(from.vis_offset).map_err(|_| BspQuakeError::InvalidLumpBounds)?;
    let byte_idx = base
        .checked_add(target_leaf >> 3)
        .ok_or(BspQuakeError::ArithmeticOverflow)?;
    let byte = bsp
        .pvs
        .get(byte_idx)
        .copied()
        .ok_or(BspQuakeError::InvalidLumpBounds)?;
    Ok(((byte >> (target_leaf & 7)) & 1) != 0)
}

/// Perform zero-allocation front-to-back BSP traversal with PVS + frustum AABB culling,
/// emit visible faces into `scratch`, rasterize via `raster3d-soft`, and compute a canonical
/// FNV-1a frame digest.
#[allow(clippy::too_many_arguments)]
pub fn bsp_render_into_impl(
    bsp: &Bsp3D,
    view_proj: &Mat4,
    camera_pos: Vec3,
    config: &RasterConfig,
    texture: Option<&Texture<'_>>,
    scratch: &mut BspRenderScratch,
    zbuffer: DepthBufferMut<'_>,
    framebuffer: &mut PixelContainer,
) -> Result<BspRenderStats, BspQuakeError> {
    // 1. Validate all inputs upfront before mutating caller buffers (atomic rollback on Err).
    check_bsp_vec3(camera_pos)?;
    let frustum = Frustum::from_view_proj(view_proj)?;
    let _light_dir = config.raster_config_validate()?;

    if framebuffer.width == 0 || framebuffer.height == 0 {
        return Err(BspQuakeError::InvalidFramebuffer);
    }
    let expected_pixels = (framebuffer.width as usize)
        .checked_mul(framebuffer.height as usize)
        .ok_or(BspQuakeError::InvalidFramebuffer)?;
    let expected_bytes = expected_pixels
        .checked_mul(4)
        .ok_or(BspQuakeError::InvalidFramebuffer)?;
    if framebuffer.data.len() != expected_bytes || zbuffer.depth_mut_len() != expected_pixels {
        return Err(BspQuakeError::InvalidFramebuffer);
    }
    if !scratch.bsp_scratch_can_fit(bsp) {
        return Err(BspQuakeError::ScratchTooSmall);
    }

    let camera_leaf = bsp_find_leaf_impl(bsp, camera_pos)?;

    // Reset caller scratch in-place without allocation.
    scratch.emitted_indices.clear();
    scratch.face_seen.fill(0);

    let mut stats = BspRenderStats {
        camera_leaf,
        ..Default::default()
    };

    // 2. Iterative front-to-back BSP traversal using a fixed stack array (0 heap allocations).
    // Maximum stack depth for a binary tree of internal depth <= 64 is <= 66 entries.
    let mut stack = [0i32; MAX_BSP_DEPTH + 2];
    stack[0] = if bsp.nodes.is_empty() { -1 } else { 0 };
    let mut sp: usize = 1;

    while sp > 0 {
        sp -= 1;
        let idx = stack[sp];

        if idx < 0 {
            let leaf_idx = (!idx) as usize;
            let leaf = bsp
                .leaves
                .get(leaf_idx)
                .ok_or(BspQuakeError::IndexOutOfBounds)?;

            if !bsp_is_leaf_visible_impl(bsp, camera_leaf, leaf_idx)? {
                stats.leaves_pvs_culled += 1;
                continue;
            }
            if !frustum.intersects_aabb(&leaf.bounds)? {
                stats.leaves_frustum_culled += 1;
                continue;
            }

            stats.leaves_visited += 1;
            let mf_end = leaf
                .first_markface
                .checked_add(leaf.num_markfaces)
                .ok_or(BspQuakeError::ArithmeticOverflow)?;
            let mf_slice = bsp
                .markfaces
                .get(leaf.first_markface..mf_end)
                .ok_or(BspQuakeError::IndexOutOfBounds)?;

            for &face_idx in mf_slice {
                let seen_slot = scratch
                    .face_seen
                    .get_mut(face_idx)
                    .ok_or(BspQuakeError::IndexOutOfBounds)?;
                if *seen_slot != 0 {
                    continue;
                }
                *seen_slot = 1;

                let face = bsp
                    .faces
                    .get(face_idx)
                    .ok_or(BspQuakeError::IndexOutOfBounds)?;
                let i_end = face
                    .first_index
                    .checked_add(face.index_count)
                    .ok_or(BspQuakeError::ArithmeticOverflow)?;
                let tri_slice = bsp
                    .indices
                    .get(face.first_index..i_end)
                    .ok_or(BspQuakeError::IndexOutOfBounds)?;
                let next_len = scratch
                    .emitted_indices
                    .len()
                    .checked_add(tri_slice.len())
                    .ok_or(BspQuakeError::ArithmeticOverflow)?;
                if next_len > scratch.emitted_indices.capacity() {
                    return Err(BspQuakeError::ScratchTooSmall);
                }
                scratch.emitted_indices.extend_from_slice(tri_slice);
                stats.faces_emitted += 1;
                stats.triangles_emitted += (face.index_count / 3) as u64;
            }
        } else {
            let node_idx = idx as usize;
            let node = bsp
                .nodes
                .get(node_idx)
                .ok_or(BspQuakeError::IndexOutOfBounds)?;

            if !frustum.intersects_aabb(&node.bounds)? {
                stats.nodes_frustum_culled += 1;
                continue;
            }
            stats.nodes_visited += 1;

            let plane = bsp
                .planes
                .get(node.plane_idx)
                .ok_or(BspQuakeError::IndexOutOfBounds)?;
            let dist = plane.plane.signed_distance(camera_pos)?;
            let (near, far) = if dist >= 0.0 {
                (node.children[0], node.children[1])
            } else {
                (node.children[1], node.children[0])
            };

            if sp + 2 > stack.len() {
                return Err(BspQuakeError::BspLimitExceeded);
            }
            // Push far first, near second so near pops first (front-to-back order).
            stack[sp] = far;
            stack[sp + 1] = near;
            sp += 2;
        }
    }

    // 3. Rasterize emitted triangles into caller-owned framebuffer & Z-buffer.
    let raster_stats = draw_indexed_mesh_into(
        framebuffer,
        zbuffer,
        config,
        texture,
        &bsp.vertices,
        &scratch.emitted_indices,
        &mut scratch.raster,
    )?;

    stats.raster_stats = raster_stats;
    stats.frame_digest = frame_digest_fnv1a(framebuffer);
    Ok(stats)
}

// ---------------------------------------------------------------------------
// Deterministic Binary Builder Helper (For Tests & Tooling)
// ---------------------------------------------------------------------------

/// Input plane record for constructing a binary `QBSP` v29 payload via [`encode_bsp3d_to_bytes`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RawBspPlane {
    /// Plane normal `(nx, ny, nz)`.
    pub normal: Vec3Array,
    /// Plane distance offset (`normal.dot(p) - dist = 0`).
    pub dist: f64,
    /// Axial classification tag (`0..=5`).
    pub plane_type: u32,
}

/// Input vertex record for [`encode_bsp3d_to_bytes`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RawBspVertex {
    /// 3D world position.
    pub pos: Vec3Array,
    /// Surface normal.
    pub normal: Vec3Array,
    /// Texture coordinates `(u, v)`.
    pub uv: UvArray,
    /// Linear/sRGB 8-bit RGBA color.
    pub rgba: Rgba8,
}

/// Input face record for [`encode_bsp3d_to_bytes`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RawBspFace {
    /// Plane index.
    pub plane_idx: u32,
    /// Side flag (`0` or `1`).
    pub side: u8,
    /// First index in `indices`.
    pub first_index: u32,
    /// Number of indices (multiple of 3).
    pub index_count: u32,
    /// Texture identifier.
    pub texture_id: u32,
    /// Light style byte.
    pub light_style: u8,
}

/// Input node record for [`encode_bsp3d_to_bytes`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RawBspNode {
    /// Splitting plane index.
    pub plane_idx: u32,
    /// `[front, back]` child indices (`>= 0` node, `< 0` leaf `(!idx)`).
    pub children: BspChildren,
    /// Subtree AABB minimum corner.
    pub mins: Vec3Array,
    /// Subtree AABB maximum corner.
    pub maxs: Vec3Array,
    /// First node face index.
    pub first_face: u32,
    /// Number of node faces.
    pub num_faces: u32,
}

/// Input leaf record for [`encode_bsp3d_to_bytes`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RawBspLeaf {
    /// Contents code (`-1` solid, `0` empty).
    pub contents: i32,
    /// Offset into PVS lump (`-1` when absent).
    pub vis_offset: i32,
    /// Leaf AABB minimum corner.
    pub mins: Vec3Array,
    /// Leaf AABB maximum corner.
    pub maxs: Vec3Array,
    /// First index into `markfaces`.
    pub first_markface: u32,
    /// Number of markfaces.
    pub num_markfaces: u32,
}

/// Serialize structured BSP lumps into a canonical `QBSP` v29 binary buffer.
#[allow(clippy::too_many_arguments)]
pub fn encode_bsp3d_to_bytes(
    planes: &[RawBspPlane],
    vertices: &[RawBspVertex],
    indices: &[u32],
    faces: &[RawBspFace],
    nodes: &[RawBspNode],
    leaves: &[RawBspLeaf],
    markfaces: &[u32],
    pvs: &[u8],
) -> Vec<u8> {
    let mut lumps: Vec<Vec<u8>> = Vec::with_capacity(8);

    let mut l_planes = Vec::with_capacity(planes.len() * PLANE_STRIDE);
    for p in planes {
        l_planes.extend_from_slice(&(p.normal[0] as f32).to_le_bytes());
        l_planes.extend_from_slice(&(p.normal[1] as f32).to_le_bytes());
        l_planes.extend_from_slice(&(p.normal[2] as f32).to_le_bytes());
        l_planes.extend_from_slice(&(p.dist as f32).to_le_bytes());
        l_planes.extend_from_slice(&p.plane_type.to_le_bytes());
    }
    lumps.push(l_planes);

    let mut l_verts = Vec::with_capacity(vertices.len() * VERTEX_STRIDE);
    for v in vertices {
        l_verts.extend_from_slice(&(v.pos[0] as f32).to_le_bytes());
        l_verts.extend_from_slice(&(v.pos[1] as f32).to_le_bytes());
        l_verts.extend_from_slice(&(v.pos[2] as f32).to_le_bytes());
        l_verts.extend_from_slice(&(v.normal[0] as f32).to_le_bytes());
        l_verts.extend_from_slice(&(v.normal[1] as f32).to_le_bytes());
        l_verts.extend_from_slice(&(v.normal[2] as f32).to_le_bytes());
        l_verts.extend_from_slice(&(v.uv[0] as f32).to_le_bytes());
        l_verts.extend_from_slice(&(v.uv[1] as f32).to_le_bytes());
        l_verts.extend_from_slice(&v.rgba);
    }
    lumps.push(l_verts);

    let mut l_indices = Vec::with_capacity(indices.len() * INDEX_STRIDE);
    for &idx in indices {
        l_indices.extend_from_slice(&idx.to_le_bytes());
    }
    lumps.push(l_indices);

    let mut l_faces = Vec::with_capacity(faces.len() * FACE_STRIDE);
    for f in faces {
        l_faces.extend_from_slice(&f.plane_idx.to_le_bytes());
        l_faces.push(f.side);
        l_faces.extend_from_slice(&[0u8; 3]);
        l_faces.extend_from_slice(&f.first_index.to_le_bytes());
        l_faces.extend_from_slice(&f.index_count.to_le_bytes());
        l_faces.extend_from_slice(&f.texture_id.to_le_bytes());
        l_faces.push(f.light_style);
        l_faces.extend_from_slice(&[0u8; 3]);
    }
    lumps.push(l_faces);

    let mut l_nodes = Vec::with_capacity(nodes.len() * NODE_STRIDE);
    for n in nodes {
        l_nodes.extend_from_slice(&n.plane_idx.to_le_bytes());
        l_nodes.extend_from_slice(&n.children[0].to_le_bytes());
        l_nodes.extend_from_slice(&n.children[1].to_le_bytes());
        for c in n.mins {
            l_nodes.extend_from_slice(&(c as f32).to_le_bytes());
        }
        for c in n.maxs {
            l_nodes.extend_from_slice(&(c as f32).to_le_bytes());
        }
        l_nodes.extend_from_slice(&n.first_face.to_le_bytes());
        l_nodes.extend_from_slice(&n.num_faces.to_le_bytes());
    }
    lumps.push(l_nodes);

    let mut l_leaves = Vec::with_capacity(leaves.len() * LEAF_STRIDE);
    for l in leaves {
        l_leaves.extend_from_slice(&l.contents.to_le_bytes());
        l_leaves.extend_from_slice(&l.vis_offset.to_le_bytes());
        for c in l.mins {
            l_leaves.extend_from_slice(&(c as f32).to_le_bytes());
        }
        for c in l.maxs {
            l_leaves.extend_from_slice(&(c as f32).to_le_bytes());
        }
        l_leaves.extend_from_slice(&l.first_markface.to_le_bytes());
        l_leaves.extend_from_slice(&l.num_markfaces.to_le_bytes());
    }
    lumps.push(l_leaves);

    let mut l_mf = Vec::with_capacity(markfaces.len() * MARKFACE_STRIDE);
    for &mf in markfaces {
        l_mf.extend_from_slice(&mf.to_le_bytes());
    }
    lumps.push(l_mf);

    lumps.push(pvs.to_vec());

    let mut total_size = BSP_HEADER_BYTES;
    for l in &lumps {
        total_size += l.len();
    }

    let mut out = Vec::with_capacity(total_size);
    out.extend_from_slice(&BSP3D_MAGIC);
    out.extend_from_slice(&BSP3D_VERSION.to_le_bytes());

    let mut cursor = BSP_HEADER_BYTES as u32;
    for l in &lumps {
        out.extend_from_slice(&cursor.to_le_bytes());
        out.extend_from_slice(&(l.len() as u32).to_le_bytes());
        cursor = cursor.saturating_add(l.len() as u32);
    }
    for l in &lumps {
        out.extend_from_slice(l);
    }
    out
}
