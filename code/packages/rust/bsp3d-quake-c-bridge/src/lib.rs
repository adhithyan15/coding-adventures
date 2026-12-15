//! # bsp3d-quake-c-bridge (`GAME35`)
//!
//! Deterministic, zero-allocation (steady-state), pure Tier 2 Era-3 engine bridge
//! combining:
//!
//! 1. **Hardened Quake v29-style 3D BSP Loader, PVS & Zero-Alloc Traversal**:
//!    - [`parse_bsp3d_from_bytes`] validates magic (`"QBSP"`), version (`29`),
//!      checked lump offsets/strides, finite/unit plane normals, and acyclic
//!      tree topology bounded by [`MAX_BSP_DEPTH`] (`64`).
//!    - [`find_bsp_leaf`], [`is_leaf_visible_in_pvs`], and [`render_bsp3d_into`]
//!      traverse front-to-back iteratively on a fixed stack array (`0` recursion,
//!      `0` steady-state heap allocations), perform PVS bitset and frustum AABB
//!      culling, emit triangles into caller-owned [`BspRenderScratch`], and
//!      rasterize via [`raster3d_soft`] into caller-owned [`PixelContainer`] +
//!      Z-buffer with a canonical FNV-1a frame digest.
//!
//! 2. **Hardened QuakeC (`progs.dat` v6) Lifter & Sandboxed `vm-core` Execution**:
//!    - [`lift_quakec_to_iir`] validates header magic (`"QCP6"`), version (`6`),
//!      bounds on statements/functions/globals/strings/entities (`<= 512`),
//!      and intra-function jump targets before lifting into `interpreter_ir::IIRModule`.
//!    - [`QuakeCWorld::tick_entity_fn`] runs lifted modules on `vm_core::VMCore`
//!      under a strict [`MAX_VM_STEPS`] budget with finite `f64` validation and
//!      atomic rollback on error.
//!
//! ## Safety & Capability Guarantees
//!
//! * **Pure Tier 2 (`"capabilities": []`)**: `#![forbid(unsafe_code)]`,
//!   `#![deny(missing_docs)]`, zero filesystem/network/clock/env/process authority.
//! * **Top-level Warrant Entry Points (`bsp3d-quake-c-bridge.warrant`)**:
//!   [`validate_bsp_tree_bounds`], [`validate_bsp_pvs_bytes`],
//!   [`validate_quakec_program_bounds`], [`validate_quakec_entity_count`],
//!   and [`validate_vm_step_budget`] are exposed directly in `src/lib.rs`.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

/// Hardened Quake v29-style 3D BSP loader, PVS bitset visibility, and zero-alloc renderer.
pub mod bsp3d;
/// Generated capability verification witnesses.
pub mod capabilities;
/// Shared constants, limits, and typed errors.
pub mod error;
/// Hardened QuakeC (`progs.dat`) lifter and sandboxed `vm-core` execution world.
pub mod quakec;

pub use bsp3d::{
    encode_bsp3d_to_bytes, Bsp3D, BspChildren, BspFace, BspLeaf, BspNode, BspPlane,
    BspRenderScratch, BspRenderStats, RawBspFace, RawBspLeaf, RawBspNode, RawBspPlane,
    RawBspVertex, Rgba8, UvArray, Vec3Array,
};
pub use capabilities::PureCapabilities;
pub use error::{
    BspQuakeError, BSP3D_MAGIC, BSP3D_VERSION, MAX_BSP_BYTES, MAX_BSP_COORD, MAX_BSP_DEPTH,
    MAX_FACES, MAX_INDICES, MAX_LEAVES, MAX_MARKFACES, MAX_NODES, MAX_PLANES, MAX_PVS_BYTES,
    MAX_QC_BYTES, MAX_QC_ENTITIES, MAX_QC_ENTITY_FIELDS, MAX_QC_FUNCTIONS, MAX_QC_GLOBALS,
    MAX_QC_STATEMENTS, MAX_QC_STRINGS, MAX_VERTICES, MAX_VM_STEPS, MIN_NORMAL_LEN, QC_MAGIC,
    QC_OFS_PARM0, QC_OFS_RETURN, QC_OFS_SELF, QC_VERSION,
};
pub use interpreter_ir::module::IIRModule;
pub use math3d::{Aabb3, Frustum, Mat3, Mat4, Plane, Vec3, Vec4};
pub use pixel_container::PixelContainer;
pub use quakec::{
    encode_quakec_to_bytes, QuakeCEntity, QuakeCFunction, QuakeCOpcode, QuakeCProgram,
    QuakeCStatement, QuakeCTickOutcome, QuakeCWorld, RawQuakeCFunction, RawQuakeCStatement,
    MAX_QC_SCALAR,
};
pub use raster3d_soft::{
    clear_depth_f32, clear_depth_f64, clear_framebuffer, frame_digest_fnv1a, ClipSpace, CullMode,
    DepthBufferMut, DepthFunc, FrontFace, LightRig, RasterConfig, RasterScratch, RasterStats,
    ShadingMode, Texture, TextureWrap, Vertex,
};

// ---------------------------------------------------------------------------
// Top-Level Warrant Contract Validators (bsp3d-quake-c-bridge.warrant)
// ---------------------------------------------------------------------------

/// Validate BSP tree depth, node count, and leaf count against security caps (`CWE-400` / `CWE-674`).
#[inline]
pub fn validate_bsp_tree_bounds(
    depth: usize,
    node_count: usize,
    leaf_count: usize,
) -> Result<bool, BspQuakeError> {
    if depth > MAX_BSP_DEPTH || node_count > MAX_NODES || leaf_count == 0 || leaf_count > MAX_LEAVES
    {
        return Err(BspQuakeError::BspLimitExceeded);
    }
    Ok(true)
}

/// Validate BSP PVS bitset byte length against `MAX_PVS_BYTES` (`CWE-400`).
#[inline]
pub fn validate_bsp_pvs_bytes(byte_count: usize) -> Result<bool, BspQuakeError> {
    if byte_count > MAX_PVS_BYTES {
        return Err(BspQuakeError::BspLimitExceeded);
    }
    Ok(true)
}

/// Validate QuakeC program counts against `MAX_QC_*` security caps (`CWE-400`).
#[inline]
pub fn validate_quakec_program_bounds(
    stmt_count: usize,
    fn_count: usize,
    global_count: usize,
    str_bytes: usize,
) -> Result<bool, BspQuakeError> {
    if stmt_count > MAX_QC_STATEMENTS
        || fn_count > MAX_QC_FUNCTIONS
        || global_count > MAX_QC_GLOBALS
        || str_bytes > MAX_QC_STRINGS
    {
        return Err(BspQuakeError::QuakeCLimitExceeded);
    }
    Ok(true)
}

/// Validate QuakeC entity count against `MAX_QC_ENTITIES` (`512`, `CWE-400`).
#[inline]
pub fn validate_quakec_entity_count(entity_count: usize) -> Result<bool, BspQuakeError> {
    if entity_count > MAX_QC_ENTITIES {
        return Err(BspQuakeError::EntityLimitExceeded);
    }
    Ok(true)
}

/// Validate VM step budget against `[1, MAX_VM_STEPS]` (`CWE-400` / `CWE-835`).
#[inline]
pub fn validate_vm_step_budget(step_budget: u64) -> Result<bool, BspQuakeError> {
    if step_budget == 0 || step_budget > MAX_VM_STEPS {
        return Err(BspQuakeError::StepBudgetExceeded);
    }
    Ok(true)
}

// ---------------------------------------------------------------------------
// Top-Level Public Bridge Entry Points
// ---------------------------------------------------------------------------

/// Parse and validate a Quake v29-style 3D BSP byte slice into a [`Bsp3D`] scene.
#[inline]
pub fn parse_bsp3d_from_bytes(bytes: &[u8]) -> Result<Bsp3D, BspQuakeError> {
    bsp3d::parse_bsp3d_impl(bytes)
}

/// Find the leaf index containing `pos` via zero-allocation iterative BSP descent.
#[inline]
pub fn find_bsp_leaf(bsp: &Bsp3D, pos: Vec3) -> Result<usize, BspQuakeError> {
    bsp3d::bsp_find_leaf_impl(bsp, pos)
}

/// Test whether `target_leaf` is potentially visible from `from_leaf` in the BSP PVS bitset.
#[inline]
pub fn is_leaf_visible_in_pvs(
    bsp: &Bsp3D,
    from_leaf: usize,
    target_leaf: usize,
) -> Result<bool, BspQuakeError> {
    bsp3d::bsp_is_leaf_visible_impl(bsp, from_leaf, target_leaf)
}

/// Perform zero-allocation front-to-back BSP traversal, PVS & frustum culling, and
/// `raster3d-soft` Z-buffered perspective rasterization into caller-owned buffers.
#[allow(clippy::too_many_arguments)]
#[inline]
pub fn render_bsp3d_into(
    bsp: &Bsp3D,
    view_proj: &Mat4,
    camera_pos: Vec3,
    config: &RasterConfig,
    texture: Option<&Texture<'_>>,
    scratch: &mut BspRenderScratch,
    zbuffer: DepthBufferMut<'_>,
    framebuffer: &mut PixelContainer,
) -> Result<BspRenderStats, BspQuakeError> {
    bsp3d::bsp_render_into_impl(
        bsp,
        view_proj,
        camera_pos,
        config,
        texture,
        scratch,
        zbuffer,
        framebuffer,
    )
}

/// Compute the canonical 64-bit FNV-1a digest over a rendered [`PixelContainer`].
#[inline]
pub fn bsp_frame_digest_fnv1a(framebuffer: &PixelContainer) -> u64 {
    frame_digest_fnv1a(framebuffer)
}

/// Parse and validate a `QCP6` v6 `progs.dat` bytecode slice into a [`QuakeCProgram`].
#[inline]
pub fn parse_quakec_program(bytes: &[u8]) -> Result<QuakeCProgram, BspQuakeError> {
    quakec::parse_quakec_impl(bytes)
}

/// Parse, verify, and lift a `QCP6` v6 `progs.dat` bytecode slice into an [`IIRModule`].
#[inline]
pub fn lift_quakec_to_iir(bytes: &[u8], module_name: &str) -> Result<IIRModule, BspQuakeError> {
    let program = quakec::parse_quakec_impl(bytes)?;
    quakec::lift_program_to_iir_impl(&program, module_name)
}
