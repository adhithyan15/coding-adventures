//! Shared constants, error definitions, and domain limits for `bsp3d-quake-c-bridge` (`GAME35`).
//!
//! All numeric caps enforce `CWE-400` / `CWE-674` / `CWE-835` resource bounds
//! before any allocation or execution occurs.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

use std::fmt;

// ---------------------------------------------------------------------------
// 3D BSP (Quake v29-style) Constants & Caps
// ---------------------------------------------------------------------------

/// Four-byte binary header magic for hardened 3D BSP payloads (`"QBSP"`).
pub const BSP3D_MAGIC: [u8; 4] = *b"QBSP";

/// Supported Quake v29-compatible BSP format version.
pub const BSP3D_VERSION: u32 = 29;

/// Maximum accepted raw BSP payload size in bytes (16 MiB, CWE-400).
pub const MAX_BSP_BYTES: usize = 16 * 1024 * 1024;

/// Maximum BSP planes per map (CWE-400).
pub const MAX_PLANES: usize = 8_192;

/// Maximum BSP vertices per map (CWE-400).
pub const MAX_VERTICES: usize = 32_768;

/// Maximum BSP triangle vertex indices per map (CWE-400).
pub const MAX_INDICES: usize = 65_536;

/// Maximum BSP faces per map (CWE-400).
pub const MAX_FACES: usize = 16_384;

/// Maximum BSP internal nodes per map (CWE-400).
pub const MAX_NODES: usize = 16_384;

/// Maximum BSP leaves per map (CWE-400).
pub const MAX_LEAVES: usize = 16_384;

/// Maximum BSP markface references per map (CWE-400).
pub const MAX_MARKFACES: usize = 32_768;

/// Maximum BSP PVS bitset bytes per map (1 MiB, CWE-400).
pub const MAX_PVS_BYTES: usize = 1_048_576;

/// Maximum BSP tree traversal depth (CWE-400 / CWE-674).
pub const MAX_BSP_DEPTH: usize = 64;

/// Maximum finite coordinate magnitude for BSP planes, bounds, and vertices (CWE-20 / CWE-190).
pub const MAX_BSP_COORD: f64 = 1.0e6;

/// Minimum normal vector length accepted for BSP splitting planes (CWE-369).
pub const MIN_NORMAL_LEN: f64 = 1.0e-12;

// ---------------------------------------------------------------------------
// QuakeC (`progs.dat`-style) Constants & Caps
// ---------------------------------------------------------------------------

/// Four-byte binary header magic for hardened QuakeC `progs.dat` payloads (`"QCP6"`).
pub const QC_MAGIC: [u8; 4] = *b"QCP6";

/// Supported QuakeC bytecode version (`6`, matching id Software `progs.dat`).
pub const QC_VERSION: u32 = 6;

/// Maximum accepted raw `progs.dat` payload size in bytes (4 MiB, CWE-400).
pub const MAX_QC_BYTES: usize = 4 * 1024 * 1024;

/// Maximum QuakeC statements per `progs.dat` (CWE-400).
pub const MAX_QC_STATEMENTS: usize = 16_384;

/// Maximum QuakeC functions per `progs.dat` (CWE-400).
pub const MAX_QC_FUNCTIONS: usize = 1_024;

/// Maximum QuakeC global scalar slots per `progs.dat` (CWE-400).
pub const MAX_QC_GLOBALS: usize = 4_096;

/// Maximum QuakeC string table size in bytes (CWE-400).
pub const MAX_QC_STRINGS: usize = 65_536;

/// Maximum active entities in a [`crate::QuakeCWorld`] (CWE-400).
pub const MAX_QC_ENTITIES: usize = 512;

/// Maximum float fields per QuakeC entity (CWE-400).
pub const MAX_QC_ENTITY_FIELDS: usize = 64;

/// Maximum VM instruction steps permitted per `tick_entity_fn` call (CWE-400 / CWE-835).
pub const MAX_VM_STEPS: u64 = 100_000;

/// Standard QuakeC global slot for function return values (`OFS_RETURN`, 3-wide vector/scalar).
pub const QC_OFS_RETURN: usize = 1;

/// Standard QuakeC global slot base for `PARM0..PARM7` (each 3 slots wide: `4 + 3*i`).
pub const QC_OFS_PARM0: usize = 4;

/// Standard QuakeC global slot for the `self` entity index (`28`).
pub const QC_OFS_SELF: usize = 28;

// ---------------------------------------------------------------------------
// Error Type
// ---------------------------------------------------------------------------

/// Typed failure modes for `bsp3d-quake-c-bridge` (`GAME35`).
///
/// Matches the `BspQuakeError` domain in `code/specs/bsp3d-quake-c-bridge.warrant`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BspQuakeError {
    /// A floating-point value (`f32` or `f64`) is `NaN` or `+/-Infinity` (`CWE-20`).
    NonFiniteInput,
    /// A numeric value or coordinate exceeds safe finite bounds (`CWE-20` / `CWE-190`).
    ValueOutOfBounds,
    /// Binary header magic, version, or minimum size check failed (`CWE-20` / `CWE-502`).
    InvalidHeader,
    /// A lump offset, length, alignment stride, or slice bound is invalid (`CWE-125` / `CWE-190`).
    InvalidLumpBounds,
    /// The BSP node graph contains a cycle or invalid multi-parent back-edge (`CWE-674`).
    CyclicBspGraph,
    /// BSP depth, node/leaf/face/vertex/PVS counts, or payload size exceeded limits (`CWE-400` / `CWE-674`).
    BspLimitExceeded,
    /// A BSP splitting plane normal has zero or near-zero length (`CWE-20` / `CWE-369`).
    ZeroLengthNormal,
    /// A node, leaf, face, markface, or vertex index is out of bounds (`CWE-125`).
    IndexOutOfBounds,
    /// Caller-owned [`crate::BspRenderScratch`] has insufficient capacity for this BSP (`CWE-400`).
    ScratchTooSmall,
    /// Target framebuffer or Z-buffer has invalid dimensions or mismatched size (`CWE-125` / `CWE-787`).
    InvalidFramebuffer,
    /// An unknown, malformed, or out-of-range QuakeC opcode was encountered (`CWE-20`).
    InvalidOpcode,
    /// A QuakeC `GOTO`, `IF`, or `IFNOT` jump target falls outside function statement bounds (`CWE-125`).
    InvalidJumpTarget,
    /// QuakeC statement, function, global, or string-table counts exceed caps (`CWE-400`).
    QuakeCLimitExceeded,
    /// QuakeC entity count exceeds `MAX_QC_ENTITIES` (`512`) or field count exceeds `MAX_QC_ENTITY_FIELDS` (`CWE-400`).
    EntityLimitExceeded,
    /// An entity index lies outside `0..entity_count` (`CWE-125`).
    InvalidEntityIndex,
    /// An entity field offset lies outside `0..entity_fields` (`CWE-125`).
    InvalidFieldOffset,
    /// VM execution exceeded `step_budget` or `MAX_VM_STEPS` (`CWE-400` / `CWE-835`).
    StepBudgetExceeded,
    /// Checked integer arithmetic overflowed (`CWE-190`).
    ArithmeticOverflow,
    /// `vm-core` or `InterpreterIR` reported an execution/validation failure (e.g., division by zero).
    VmExecutionError,
    /// Propagated `raster3d-soft` error.
    RasterError(raster3d_soft::RasterError),
    /// Propagated `math3d` error.
    MathError(math3d::Math3dError),
}

impl fmt::Display for BspQuakeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NonFiniteInput => write!(f, "non-finite NaN or Infinity value"),
            Self::ValueOutOfBounds => write!(f, "value exceeds safe finite magnitude bounds"),
            Self::InvalidHeader => write!(f, "invalid binary header magic, version, or size"),
            Self::InvalidLumpBounds => write!(f, "invalid lump offset, length, or alignment"),
            Self::CyclicBspGraph => {
                write!(f, "BSP node graph contains a cycle or invalid DAG edge")
            }
            Self::BspLimitExceeded => write!(f, "BSP depth or element count exceeds security cap"),
            Self::ZeroLengthNormal => write!(f, "BSP plane normal has zero or near-zero length"),
            Self::IndexOutOfBounds => write!(f, "BSP or QuakeC index is out of bounds"),
            Self::ScratchTooSmall => write!(f, "caller BspRenderScratch capacity is too small"),
            Self::InvalidFramebuffer => write!(f, "framebuffer or Z-buffer dimensions are invalid"),
            Self::InvalidOpcode => write!(f, "invalid or unsupported QuakeC opcode"),
            Self::InvalidJumpTarget => write!(f, "QuakeC jump target is out of bounds"),
            Self::QuakeCLimitExceeded => write!(f, "QuakeC program element count exceeds cap"),
            Self::EntityLimitExceeded => write!(f, "QuakeC entity or field count exceeds cap"),
            Self::InvalidEntityIndex => write!(f, "QuakeC entity index is out of bounds"),
            Self::InvalidFieldOffset => write!(f, "QuakeC entity field offset is out of bounds"),
            Self::StepBudgetExceeded => write!(f, "VM execution step budget exceeded"),
            Self::ArithmeticOverflow => write!(f, "checked integer arithmetic overflow"),
            Self::VmExecutionError => write!(f, "sandboxed VM execution failed"),
            Self::RasterError(e) => write!(f, "raster3d-soft error: {e}"),
            Self::MathError(e) => write!(f, "math3d error: {e}"),
        }
    }
}

impl std::error::Error for BspQuakeError {}

impl From<math3d::Math3dError> for BspQuakeError {
    #[inline]
    fn from(err: math3d::Math3dError) -> Self {
        match err {
            math3d::Math3dError::NonFiniteInput => Self::NonFiniteInput,
            math3d::Math3dError::ZeroLength => Self::ZeroLengthNormal,
            math3d::Math3dError::ValueOutOfBounds => Self::ValueOutOfBounds,
            other => Self::MathError(other),
        }
    }
}

impl From<raster3d_soft::RasterError> for BspQuakeError {
    #[inline]
    fn from(err: raster3d_soft::RasterError) -> Self {
        match err {
            raster3d_soft::RasterError::NonFiniteInput => Self::NonFiniteInput,
            raster3d_soft::RasterError::ValueOutOfBounds => Self::ValueOutOfBounds,
            raster3d_soft::RasterError::InvalidDimensions => Self::InvalidFramebuffer,
            other => Self::RasterError(other),
        }
    }
}
