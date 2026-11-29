//! # gba-hardware-bridge (`GAME26`)
//!
//! Pure Tier 2 GBA hardware bridge linking memory-mapped I/O (`0x0400_0000`),
//! Palette RAM (`0x0500_0000`), Tile/Map/Bitmap VRAM (`0x0600_0000`), and
//! 128-entry Object Attribute Memory (`0x0700_0000`) to the repository's native
//! tile and sprite pipeline (`tilemap2d`, `sprite-oam`, `palette-indexed`,
//! `paint-batch-tiles`, `paint-palette-blend`, and `pixel-container`) with a
//! separate bounded ARM7TDMI CPU adapter (`bridge_arm7`).
//!
//! ## Safety & Resource Model
//!
//! * `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`, zero ambient authority
//!   (`"capabilities": []`, [`PureCapabilities`]).
//! * **Compact stack**: all large hardware RAM and pipeline tables are boxed once
//!   inside [`new_bridge`], keeping `core::mem::size_of::<GbaHardwareBridge>() <= 8192`.
//! * **Strict `CWE-843` alignment**: every 16-bit (`addr & 1 != 0`) and 32-bit
//!   (`addr & 3 != 0`) access to MMIO, PRAM, VRAM, or OAM fails closed with
//!   [`GbaBridgeError::UnalignedAccess`] without mutating state.
//! * **Zero-allocation hot paths**: MMIO/PRAM/VRAM/OAM reads and writes,
//!   [`GbaHardwareBridge::sync_to_pipeline`], [`GbaHardwareBridge::render_frame_into`],
//!   [`GbaHardwareBridge::lower_frame_cells_into`], and
//!   [`GbaHardwareBridge::hard_reset`] perform zero heap allocations.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod bridge_arm7;
/// Generated pure-computation capability witness module.
pub mod capabilities;

pub use arm7tdmi_simulator::{Arm7TdmiSimulator, InstructionSet};
pub use capabilities::PureCapabilities;
pub use paint_batch_tiles::{
    PaintBatchError, PaintInstruction, PaintScene, SpriteQuad, TileBatchCell,
};
pub use paint_palette_blend::{
    blend_pixel, blit_indexed_scanline, BlendMode, BlitParams, PaletteBlendError,
};
pub use palette_indexed::{fade_palette_into, BitDepth, ChannelBits, Palette, PaletteError};
pub use pixel_container::PixelContainer;
pub use sprite_oam::{
    AffineParams, OamEntry, OamError, OamTable, SpriteShape, SpriteSize, AFFINE_SLOTS, OAM_SLOTS,
};
pub use tilemap2d::{
    cull_layer, lower_layer_cells_into, lower_layers_to_paint_scene, render_layers_to_container,
    Camera, Rgba8, TileCell, TileLayer, TilemapError, Tileset, Viewport, WrapMode, EMPTY_TILE,
};

/// GBA LCD width in pixels.
pub const GBA_WIDTH: u32 = 240;

/// GBA LCD height in pixels.
pub const GBA_HEIGHT: u32 = 160;

/// Total RGBA8 bytes in a GBA LCD frame (`240 * 160 * 4 = 153_600` bytes).
pub const GBA_FRAME_BYTES: usize = (GBA_WIDTH as usize) * (GBA_HEIGHT as usize) * 4;

/// GBA MMIO base address (`0x0400_0000`).
pub const MMIO_BASE: u32 = 0x0400_0000;

/// Size of decoded GBA MMIO space in bytes (`1 KiB`).
pub const MMIO_SIZE: usize = 0x400;

/// GBA Palette RAM base address (`0x0500_0000`).
pub const PRAM_BASE: u32 = 0x0500_0000;

/// Size of GBA Palette RAM in bytes (`1 KiB`: 512 B BG + 512 B OBJ).
pub const PRAM_SIZE: usize = 0x400;

/// GBA Video RAM base address (`0x0600_0000`).
pub const VRAM_BASE: u32 = 0x0600_0000;

/// Size of GBA Video RAM in bytes (`96 KiB`: 64 KiB BG + 32 KiB OBJ).
pub const VRAM_SIZE: usize = 0x1_8000;

/// Offset within VRAM where OBJ tile character data begins (`64 KiB`).
pub const OBJ_VRAM_OFFSET: usize = 0x1_0000;

/// Size of OBJ tile character VRAM (`32 KiB`).
pub const OBJ_VRAM_SIZE: usize = 0x8000;

/// GBA Object Attribute Memory base address (`0x0700_0000`).
pub const OAM_BASE: u32 = 0x0700_0000;

/// Size of GBA OAM in bytes (`1 KiB`: 128 x 8-byte entries).
pub const OAM_SIZE: usize = 0x400;

/// Maximum execution steps allowed per bounded ARM7TDMI run (`CWE-400`).
pub const MAX_BRIDGE_STEPS: u32 = 1_000_000;

/// Number of hardware background layers (`BG0..=BG3`).
pub const MAX_BG_LAYERS: usize = 4;

/// Maximum GBA blend coefficient (`EVA`, `EVB`, `EVY` in `0..=16`).
pub const MAX_BLEND_COEFF: u8 = 16;

/// MMIO offset for `DISPCNT` (`0x0400_0000`).
pub const REG_DISPCNT: u32 = 0x000;
/// MMIO offset for `DISPSTAT` (`0x0400_0004`).
pub const REG_DISPSTAT: u32 = 0x004;
/// MMIO offset for `VCOUNT` (`0x0400_0006`).
pub const REG_VCOUNT: u32 = 0x006;
/// MMIO offset for `BG0CNT` (`0x0400_0008`).
pub const REG_BG0CNT: u32 = 0x008;
/// MMIO offset for `BG1CNT` (`0x0400_000A`).
pub const REG_BG1CNT: u32 = 0x00A;
/// MMIO offset for `BG2CNT` (`0x0400_000C`).
pub const REG_BG2CNT: u32 = 0x00C;
/// MMIO offset for `BG3CNT` (`0x0400_000E`).
pub const REG_BG3CNT: u32 = 0x00E;
/// MMIO offset for `BG0HOFS` (`0x0400_0010`).
pub const REG_BG0HOFS: u32 = 0x010;
/// MMIO offset for `BG0VOFS` (`0x0400_0012`).
pub const REG_BG0VOFS: u32 = 0x012;
/// MMIO offset for `BG1HOFS` (`0x0400_0014`).
pub const REG_BG1HOFS: u32 = 0x014;
/// MMIO offset for `BG1VOFS` (`0x0400_0016`).
pub const REG_BG1VOFS: u32 = 0x016;
/// MMIO offset for `BG2HOFS` (`0x0400_0018`).
pub const REG_BG2HOFS: u32 = 0x018;
/// MMIO offset for `BG2VOFS` (`0x0400_001A`).
pub const REG_BG2VOFS: u32 = 0x01A;
/// MMIO offset for `BG3HOFS` (`0x0400_001C`).
pub const REG_BG3HOFS: u32 = 0x01C;
/// MMIO offset for `BG3VOFS` (`0x0400_001E`).
pub const REG_BG3VOFS: u32 = 0x01E;
/// MMIO offset for `BLDCNT` (`0x0400_0050`).
pub const REG_BLDCNT: u32 = 0x050;
/// MMIO offset for `BLDALPHA` (`0x0400_0052`).
pub const REG_BLDALPHA: u32 = 0x052;
/// MMIO offset for `BLDY` (`0x0400_0054`).
pub const REG_BLDY: u32 = 0x054;
/// MMIO offset for `KEYINPUT` (`0x0400_0130`).
pub const REG_KEYINPUT: u32 = 0x130;
/// MMIO offset for `IE` (`0x0400_0200`).
pub const REG_IE: u32 = 0x200;
/// MMIO offset for `IF` (`0x0400_0202`).
pub const REG_IF: u32 = 0x202;
/// MMIO offset for `IME` (`0x0400_0208`).
pub const REG_IME: u32 = 0x208;

/// Valid 10-bit `KEYINPUT` mask (A, B, Select, Start, Right, Left, Up, Down, R, L).
pub const KEY_MASK: u16 = 0x03FF;
/// Key bit: Button A.
pub const KEY_A: u16 = 1 << 0;
/// Key bit: Button B.
pub const KEY_B: u16 = 1 << 1;
/// Key bit: Select.
pub const KEY_SELECT: u16 = 1 << 2;
/// Key bit: Start.
pub const KEY_START: u16 = 1 << 3;
/// Key bit: D-Pad Right.
pub const KEY_RIGHT: u16 = 1 << 4;
/// Key bit: D-Pad Left.
pub const KEY_LEFT: u16 = 1 << 5;
/// Key bit: D-Pad Up.
pub const KEY_UP: u16 = 1 << 6;
/// Key bit: D-Pad Down.
pub const KEY_DOWN: u16 = 1 << 7;
/// Key bit: Shoulder R.
pub const KEY_R: u16 = 1 << 8;
/// Key bit: Shoulder L.
pub const KEY_L: u16 = 1 << 9;

/// IRQ bit: VBlank (`0`).
pub const IRQ_VBLANK: u16 = 1 << 0;
/// IRQ bit: HBlank (`1`).
pub const IRQ_HBLANK: u16 = 1 << 1;
/// IRQ bit: VCount match (`2`).
pub const IRQ_VCOUNT: u16 = 1 << 2;
/// IRQ bit: Keypad (`12`).
pub const IRQ_KEYPAD: u16 = 1 << 12;

/// Number of `TileCell` entries reserved per BG layer (`64 * 64 = 4096`).
const BG_CELL_CAPACITY: usize = 4096;

/// Size in bytes of one 4bpp charblock-relative tile buffer (`32 + 65_536`).
const BG_4BPP_STRIDE: usize = 32 + 65_536;

/// Size in bytes of one 8bpp charblock-relative tile buffer (`64 + 65_536`).
const BG_8BPP_STRIDE: usize = 64 + 65_536;

/// Failure modes of every fallible operation in `gba-hardware-bridge`.
#[derive(Clone, Debug, PartialEq)]
pub enum GbaBridgeError {
    /// A 16-bit (`addr & 1 != 0`) or 32-bit (`addr & 3 != 0`) bus access was misaligned (`CWE-843`).
    UnalignedAccess {
        /// Offending 32-bit bus address.
        addr: u32,
        /// Access width in bytes (`2` or `4`).
        width: u8,
    },
    /// Address is outside MMIO bounds (`0x0400_0000..0x0400_0400`).
    InvalidMmioAddress {
        /// Offending address or offset.
        addr: u32,
    },
    /// Address is outside PRAM bounds (`0x0500_0000..0x0500_0400`).
    InvalidPramAddress {
        /// Offending address.
        addr: u32,
    },
    /// Address is outside VRAM bounds (`0x0600_0000..0x0601_8000`).
    InvalidVramAddress {
        /// Offending address.
        addr: u32,
    },
    /// Address is outside OAM bounds (`0x0700_0000..0x0700_0400`).
    InvalidOamAddress {
        /// Offending address.
        addr: u32,
    },
    /// Address does not map to any bridged GBA hardware region.
    InvalidBusAddress {
        /// Offending address.
        addr: u32,
    },
    /// Background index is `>= 4`.
    InvalidBgIndex {
        /// Offending background index.
        bg: u8,
    },
    /// OAM slot index is `>= 128`.
    InvalidOamSlot {
        /// Offending OAM slot index.
        slot: usize,
    },
    /// Hardware blend coefficient exceeds [`MAX_BLEND_COEFF`] (`16`).
    InvalidBlendCoeff {
        /// Offending blend coefficient.
        value: u8,
    },
    /// Step count is `0` or exceeds [`MAX_BRIDGE_STEPS`] (`1_000_000`).
    StepLimitExceeded {
        /// Requested steps.
        requested: u32,
        /// Enforced maximum steps.
        limit: u32,
    },
    /// Destination [`PixelContainer`] does not match `240x160` RGBA8 (`153_600` bytes).
    InvalidFrameBuffer {
        /// Expected width (`240`).
        expected_w: u32,
        /// Expected height (`160`).
        expected_h: u32,
        /// Supplied width.
        actual_w: u32,
        /// Supplied height.
        actual_h: u32,
        /// Supplied byte length.
        actual_len: usize,
    },
    /// A caller-supplied slice buffer is too small.
    BufferTooSmall {
        /// Required capacity.
        required: usize,
        /// Actual capacity.
        actual: usize,
    },
    /// Key mask contains bits outside [`KEY_MASK`] (`0x03FF`).
    InvalidKeyMask {
        /// Offending key mask.
        mask: u16,
    },
    /// Lowering or rendering failed in `tilemap2d` / `sprite-oam` / `palette-indexed` / `paint-palette-blend` / `paint-batch-tiles`.
    PipelineError,
    /// Bounded ARM7TDMI CPU execution failed.
    Arm7Execution(arm7tdmi_simulator::Arm7TdmiError),
}

impl core::fmt::Display for GbaBridgeError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::UnalignedAccess { addr, width } => {
                write!(f, "unaligned {width}-byte access at {addr:#010x}")
            }
            Self::InvalidMmioAddress { addr } => {
                write!(f, "invalid MMIO address {addr:#010x}")
            }
            Self::InvalidPramAddress { addr } => {
                write!(f, "invalid PRAM address {addr:#010x}")
            }
            Self::InvalidVramAddress { addr } => {
                write!(f, "invalid VRAM address {addr:#010x}")
            }
            Self::InvalidOamAddress { addr } => {
                write!(f, "invalid OAM address {addr:#010x}")
            }
            Self::InvalidBusAddress { addr } => {
                write!(f, "invalid GBA bus address {addr:#010x}")
            }
            Self::InvalidBgIndex { bg } => write!(f, "background index {bg} out of range 0..4"),
            Self::InvalidOamSlot { slot } => write!(f, "OAM slot {slot} out of range 0..128"),
            Self::InvalidBlendCoeff { value } => {
                write!(f, "blend coefficient {value} exceeds {MAX_BLEND_COEFF}")
            }
            Self::StepLimitExceeded { requested, limit } => {
                write!(f, "step count {requested} outside 1..={limit}")
            }
            Self::InvalidFrameBuffer {
                expected_w,
                expected_h,
                actual_w,
                actual_h,
                actual_len,
            } => write!(
                f,
                "invalid framebuffer {actual_w}x{actual_h} ({actual_len} B), expected {expected_w}x{expected_h}"
            ),
            Self::BufferTooSmall { required, actual } => {
                write!(f, "buffer too small: required {required}, actual {actual}")
            }
            Self::InvalidKeyMask { mask } => {
                write!(f, "key mask {mask:#06x} has bits outside {KEY_MASK:#06x}")
            }
            Self::PipelineError => f.write_str("native tile/sprite pipeline rejected state"),
            Self::Arm7Execution(err) => write!(f, "ARM7TDMI error: {err}"),
        }
    }
}

impl std::error::Error for GbaBridgeError {}

// ---------------------------------------------------------------------------
// Top-level Warrant-verified validation entry points (#595)
// ---------------------------------------------------------------------------

/// Validates that an ARM7TDMI step count is within `1..=MAX_BRIDGE_STEPS`.
///
/// # Errors
///
/// Returns [`GbaBridgeError::StepLimitExceeded`] if `steps == 0` or `steps > MAX_BRIDGE_STEPS`.
pub fn validate_gba_steps(steps: u32) -> Result<bool, GbaBridgeError> {
    if (1..=MAX_BRIDGE_STEPS).contains(&steps) {
        Ok(true)
    } else {
        Err(GbaBridgeError::StepLimitExceeded {
            requested: steps,
            limit: MAX_BRIDGE_STEPS,
        })
    }
}

/// Validates a GBA background layer index (`0..4`).
///
/// # Errors
///
/// Returns [`GbaBridgeError::InvalidBgIndex`] if `bg >= 4`.
pub fn validate_bg_index(bg: u8) -> Result<bool, GbaBridgeError> {
    if (bg as usize) < MAX_BG_LAYERS {
        Ok(true)
    } else {
        Err(GbaBridgeError::InvalidBgIndex { bg })
    }
}

/// Validates a GBA OAM sprite slot (`0..128`).
///
/// # Errors
///
/// Returns [`GbaBridgeError::InvalidOamSlot`] if `slot >= 128`.
pub fn validate_oam_slot(slot: usize) -> Result<bool, GbaBridgeError> {
    if slot < OAM_SLOTS {
        Ok(true)
    } else {
        Err(GbaBridgeError::InvalidOamSlot { slot })
    }
}

/// Validates a GBA hardware blend coefficient (`0..=16`).
///
/// # Errors
///
/// Returns [`GbaBridgeError::InvalidBlendCoeff`] if `coeff > 16`.
pub fn validate_blend_coeff(coeff: u8) -> Result<bool, GbaBridgeError> {
    if coeff <= MAX_BLEND_COEFF {
        Ok(true)
    } else {
        Err(GbaBridgeError::InvalidBlendCoeff { value: coeff })
    }
}

/// Validates a byte offset within GBA MMIO space (`0..1024`).
///
/// # Errors
///
/// Returns [`GbaBridgeError::InvalidMmioAddress`] if `offset >= MMIO_SIZE`.
pub fn validate_mmio_offset(offset: u32) -> Result<bool, GbaBridgeError> {
    if (offset as usize) < MMIO_SIZE {
        Ok(true)
    } else {
        Err(GbaBridgeError::InvalidMmioAddress {
            addr: MMIO_BASE.saturating_add(offset),
        })
    }
}

/// Deterministically converts a GBA 15-bit `RGB555` color to 8-bit `RGBA8`
/// using 5-to-8 bit replication (`(c << 3) | (c >> 2)`).
pub const fn rgb555_to_rgba8(color: u16, alpha: u8) -> Rgba8 {
    let r5 = (color & 0x1F) as u8;
    let g5 = ((color >> 5) & 0x1F) as u8;
    let b5 = ((color >> 10) & 0x1F) as u8;
    [
        (r5 << 3) | (r5 >> 2),
        (g5 << 3) | (g5 >> 2),
        (b5 << 3) | (b5 >> 2),
        alpha,
    ]
}

// ---------------------------------------------------------------------------
// Decoded MMIO Register Types
// ---------------------------------------------------------------------------

/// Decoded `DISPCNT` (`0x0400_0000`) display control register.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DispcntRegs {
    /// Video mode (`0..=5` valid; `6..=7` reserved).
    pub bg_mode: u8,
    /// Page flip for bitmap Modes 4 and 5 (`0x0600_0000` vs `0x0600_A000`).
    pub frame_select: bool,
    /// `true` for 1D OBJ tile mapping, `false` for 2D mapping.
    pub obj_1d_mapping: bool,
    /// `true` forces the display white.
    pub forced_blank: bool,
    /// Bitmask of enabled BGs (`bit 0 = BG0 .. bit 3 = BG3`).
    pub bg_enable_mask: u8,
    /// `true` enables OAM sprites.
    pub obj_enable: bool,
    /// Window 0 enable.
    pub win0_enable: bool,
    /// Window 1 enable.
    pub win1_enable: bool,
    /// OBJ window enable.
    pub obj_win_enable: bool,
}

impl DispcntRegs {
    /// Decodes a raw 16-bit `DISPCNT` register value.
    pub const fn decode_dispcnt(raw: u16) -> Self {
        Self {
            bg_mode: (raw & 0x0007) as u8,
            frame_select: (raw & (1 << 4)) != 0,
            obj_1d_mapping: (raw & (1 << 6)) != 0,
            forced_blank: (raw & (1 << 7)) != 0,
            bg_enable_mask: ((raw >> 8) & 0x0F) as u8,
            obj_enable: (raw & (1 << 12)) != 0,
            win0_enable: (raw & (1 << 13)) != 0,
            win1_enable: (raw & (1 << 14)) != 0,
            obj_win_enable: (raw & (1 << 15)) != 0,
        }
    }

    /// Returns `true` if background `bg` (`0..4`) is enabled.
    pub const fn is_bg_enabled(&self, bg: u8) -> bool {
        if bg < 4 {
            (self.bg_enable_mask & (1 << bg)) != 0
        } else {
            false
        }
    }
}

/// Decoded `BGxCNT` + `BGxHOFS` / `BGxVOFS` state for one background layer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BgControlRegs {
    /// Priority (`0..=3`, lower is in front).
    pub priority: u8,
    /// Character tile base block (`0..=3`, * 16 KiB).
    pub char_base_block: u8,
    /// Mosaic flag.
    pub mosaic: bool,
    /// `false` = 4bpp (16-color banks), `true` = 8bpp (256-color).
    pub is_8bpp: bool,
    /// Screen map base block (`0..=31`, * 2 KiB).
    pub screen_base_block: u8,
    /// Affine wraparound flag.
    pub wraparound: bool,
    /// Screen size selector (`0..=3`: `32x32`, `64x32`, `32x64`, `64x64`).
    pub screen_size: u8,
    /// 9-bit horizontal scroll (`0..=511`).
    pub scroll_x: u16,
    /// 9-bit vertical scroll (`0..=511`).
    pub scroll_y: u16,
}

impl BgControlRegs {
    /// Updates control fields from a 16-bit `BGxCNT` write, preserving scroll offsets.
    pub const fn apply_bgcnt(&mut self, raw: u16) {
        self.priority = (raw & 0x0003) as u8;
        self.char_base_block = ((raw >> 2) & 0x0003) as u8;
        self.mosaic = (raw & (1 << 6)) != 0;
        self.is_8bpp = (raw & (1 << 7)) != 0;
        self.screen_base_block = ((raw >> 8) & 0x001F) as u8;
        self.wraparound = (raw & (1 << 13)) != 0;
        self.screen_size = ((raw >> 14) & 0x0003) as u8;
    }

    /// Map dimensions in 8x8 tiles `(cols, rows)` for text BG modes.
    pub const fn text_dimensions(&self) -> (u32, u32) {
        match self.screen_size & 3 {
            0 => (32, 32),
            1 => (64, 32),
            2 => (32, 64),
            _ => (64, 64),
        }
    }
}

/// Hardware special color effect encoded in `BLDCNT` bits 6..=7.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BlendEffect {
    /// Blending disabled.
    #[default]
    Off,
    /// Alpha blending (`EVA` * first + `EVB` * second).
    Alpha,
    /// Brightness increase toward white (`EVY`).
    Lighten,
    /// Brightness decrease toward black (`EVY`).
    Darken,
}

/// Decoded `BLDCNT`, `BLDALPHA`, and `BLDY` registers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BlendRegs {
    /// 6-bit first target mask (BG0, BG1, BG2, BG3, OBJ, BD).
    pub first_target_mask: u8,
    /// 6-bit second target mask (BG0, BG1, BG2, BG3, OBJ, BD).
    pub second_target_mask: u8,
    /// Special color effect mode.
    pub effect: BlendEffect,
    /// First-target alpha coefficient (`0..=16`).
    pub eva: u8,
    /// Second-target alpha coefficient (`0..=16`).
    pub evb: u8,
    /// Brightness fade coefficient (`0..=16`).
    pub evy: u8,
}

/// Decoded `IE`, `IF`, and `IME` interrupt controller registers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IrqRegs {
    /// Interrupt Enable mask (`0x0400_0200`).
    pub ie: u16,
    /// Interrupt Request Flags (`0x0400_0202`).
    pub irq_flags: u16,
    /// Interrupt Master Enable (`0x0400_0208` bit 0).
    pub ime: bool,
}

// ---------------------------------------------------------------------------
// GbaHardwareBridge
// ---------------------------------------------------------------------------

/// GBA hardware bridge (`GAME26`) with compact stack footprint (`<= 8 KiB`) and
/// zero-allocation pipeline lowering and rendering.
#[derive(Clone, Debug)]
pub struct GbaHardwareBridge {
    mmio: Box<[u8]>,
    pram: Box<[u8]>,
    vram: Box<[u8]>,
    oam_raw: Box<[u8]>,
    bg_cells: Box<[TileCell]>,
    bg_tiles_4bpp: Box<[u8]>,
    bg_tiles_8bpp: Box<[u8]>,
    bg_palettes_4bpp: Box<[Palette]>,
    bg_palette_8bpp: Box<Palette>,
    bg_faded_palettes_4bpp: Box<[Palette]>,
    bg_faded_palette_8bpp: Box<Palette>,
    obj_palettes_4bpp: Box<[Palette]>,
    obj_palette_8bpp: Box<Palette>,
    oam_table: Box<OamTable>,
    dispcnt: DispcntRegs,
    bg_cnt: [BgControlRegs; MAX_BG_LAYERS],
    bg_tile_counts_4bpp: [u32; MAX_BG_LAYERS],
    bg_tile_counts_8bpp: [u32; MAX_BG_LAYERS],
    blend: BlendRegs,
    irqs: IrqRegs,
    keyinput: u16,
}

/// Allocates and initializes a fresh [`GbaHardwareBridge`] with all large buffers
/// boxed on the heap once (`size_of::<GbaHardwareBridge>() <= 8192`).
pub fn new_bridge() -> GbaHardwareBridge {
    let mut bridge = GbaHardwareBridge {
        mmio: vec![0u8; MMIO_SIZE].into_boxed_slice(),
        pram: vec![0u8; PRAM_SIZE].into_boxed_slice(),
        vram: vec![0u8; VRAM_SIZE].into_boxed_slice(),
        oam_raw: vec![0u8; OAM_SIZE].into_boxed_slice(),
        bg_cells: vec![TileCell::tile(EMPTY_TILE); MAX_BG_LAYERS * BG_CELL_CAPACITY]
            .into_boxed_slice(),
        bg_tiles_4bpp: vec![0u8; MAX_BG_LAYERS * BG_4BPP_STRIDE].into_boxed_slice(),
        bg_tiles_8bpp: vec![0u8; MAX_BG_LAYERS * BG_8BPP_STRIDE].into_boxed_slice(),
        bg_palettes_4bpp: vec![Palette::blank(BitDepth::Bpp4); 16].into_boxed_slice(),
        bg_palette_8bpp: Box::new(Palette::blank(BitDepth::Bpp8)),
        bg_faded_palettes_4bpp: vec![Palette::blank(BitDepth::Bpp4); 16].into_boxed_slice(),
        bg_faded_palette_8bpp: Box::new(Palette::blank(BitDepth::Bpp8)),
        obj_palettes_4bpp: vec![Palette::blank(BitDepth::Bpp4); 16].into_boxed_slice(),
        obj_palette_8bpp: Box::new(Palette::blank(BitDepth::Bpp8)),
        oam_table: Box::new(OamTable::blank_table()),
        dispcnt: DispcntRegs::default(),
        bg_cnt: [BgControlRegs::default(); MAX_BG_LAYERS],
        bg_tile_counts_4bpp: [1; MAX_BG_LAYERS],
        bg_tile_counts_8bpp: [1; MAX_BG_LAYERS],
        blend: BlendRegs::default(),
        irqs: IrqRegs::default(),
        keyinput: KEY_MASK,
    };
    bridge.write_mmio_u16_raw(REG_KEYINPUT as usize, KEY_MASK);
    bridge
}

impl GbaHardwareBridge {
    /// Resets all MMIO, PRAM, VRAM, OAM, and lowered pipeline buffers in place
    /// via `.fill(...)` with **zero heap allocations**.
    pub fn hard_reset(&mut self) {
        self.mmio.fill(0);
        self.pram.fill(0);
        self.vram.fill(0);
        self.oam_raw.fill(0);
        self.bg_cells.fill(TileCell::tile(EMPTY_TILE));
        self.bg_tiles_4bpp.fill(0);
        self.bg_tiles_8bpp.fill(0);
        for pal in self.bg_palettes_4bpp.iter_mut() {
            *pal = Palette::blank(BitDepth::Bpp4);
        }
        *self.bg_palette_8bpp = Palette::blank(BitDepth::Bpp8);
        for pal in self.bg_faded_palettes_4bpp.iter_mut() {
            *pal = Palette::blank(BitDepth::Bpp4);
        }
        *self.bg_faded_palette_8bpp = Palette::blank(BitDepth::Bpp8);
        for pal in self.obj_palettes_4bpp.iter_mut() {
            *pal = Palette::blank(BitDepth::Bpp4);
        }
        *self.obj_palette_8bpp = Palette::blank(BitDepth::Bpp8);
        self.oam_table.clear_all();
        self.dispcnt = DispcntRegs::default();
        self.bg_cnt.fill(BgControlRegs::default());
        self.bg_tile_counts_4bpp.fill(1);
        self.bg_tile_counts_8bpp.fill(1);
        self.blend = BlendRegs::default();
        self.irqs = IrqRegs::default();
        self.keyinput = KEY_MASK;
        self.write_mmio_u16_raw(REG_KEYINPUT as usize, KEY_MASK);
    }

    /// Returns the decoded `DISPCNT` state.
    pub const fn dispcnt_regs(&self) -> DispcntRegs {
        self.dispcnt
    }

    /// Returns the decoded control and scroll state for background `bg` (`0..4`).
    ///
    /// # Errors
    ///
    /// Returns [`GbaBridgeError::InvalidBgIndex`] if `bg >= 4`.
    pub fn bg_control_regs(&self, bg: u8) -> Result<BgControlRegs, GbaBridgeError> {
        let _ = validate_bg_index(bg)?;
        Ok(self.bg_cnt[bg as usize])
    }

    /// Returns the decoded `BLDCNT` / `BLDALPHA` / `BLDY` blend state.
    pub const fn blend_regs(&self) -> BlendRegs {
        self.blend
    }

    /// Returns the decoded `IE` / `IF` / `IME` interrupt controller state.
    pub const fn irq_regs(&self) -> IrqRegs {
        self.irqs
    }

    /// Returns the active-low 10-bit `KEYINPUT` register value (`0x03FF` = none pressed).
    pub const fn keyinput_raw(&self) -> u16 {
        self.keyinput
    }

    /// Sets pressed keys using active-high bit flags from [`KEY_A`]..=[`KEY_L`].
    ///
    /// # Errors
    ///
    /// Returns [`GbaBridgeError::InvalidKeyMask`] if any bit outside [`KEY_MASK`] is set.
    pub fn set_key_state(&mut self, pressed_mask: u16) -> Result<(), GbaBridgeError> {
        if (pressed_mask & !KEY_MASK) != 0 {
            return Err(GbaBridgeError::InvalidKeyMask { mask: pressed_mask });
        }
        let raw = (!pressed_mask) & KEY_MASK;
        self.keyinput = raw;
        self.write_mmio_u16_raw(REG_KEYINPUT as usize, raw);
        Ok(())
    }

    /// Sets interrupt request bits in `IF` (`0x0400_0202`).
    pub fn raise_irq(&mut self, irq_mask: u16) {
        self.irqs.irq_flags |= irq_mask;
        self.write_mmio_u16_raw(REG_IF as usize, self.irqs.irq_flags);
    }

    /// Marks all 128 OAM hardware entries disabled (`attr0` bit 9 = `0x0200`) in place.
    pub fn hide_all_oam_slots(&mut self) {
        for slot in 0..OAM_SLOTS {
            let off = slot * 8;
            let attr0 = u16::from_le_bytes([self.oam_raw[off], self.oam_raw[off + 1]]);
            let hidden = (attr0 & !0x0300) | 0x0200;
            self.oam_raw[off..off + 2].copy_from_slice(&hidden.to_le_bytes());
        }
    }

    /// Returns a read-only view of the lowered `sprite-oam` table.
    pub fn oam_table(&self) -> &OamTable {
        &self.oam_table
    }

    /// Returns a read-only slice of the 16 lowered 4bpp BG palettes.
    pub fn bg_palettes_4bpp(&self) -> &[Palette] {
        &self.bg_palettes_4bpp
    }

    /// Returns a read-only reference to the lowered 8bpp BG palette.
    pub fn bg_palette_8bpp(&self) -> &Palette {
        &self.bg_palette_8bpp
    }

    /// Returns a read-only slice of the 16 lowered 4bpp OBJ palettes.
    pub fn obj_palettes_4bpp(&self) -> &[Palette] {
        &self.obj_palettes_4bpp
    }

    /// Returns a read-only reference to the lowered 8bpp OBJ palette.
    pub fn obj_palette_8bpp(&self) -> &Palette {
        &self.obj_palette_8bpp
    }

    /// Returns a read-only view of raw PRAM bytes (`1 KiB`).
    pub fn pram_bytes(&self) -> &[u8] {
        &self.pram
    }

    /// Returns a read-only view of raw VRAM bytes (`96 KiB`).
    pub fn vram_bytes(&self) -> &[u8] {
        &self.vram
    }

    /// Returns a read-only view of raw OAM bytes (`1 KiB`).
    pub fn oam_bytes(&self) -> &[u8] {
        &self.oam_raw
    }

    // -----------------------------------------------------------------------
    // Strict-alignment MMIO, PRAM, VRAM, OAM, and unified 32-bit bus access
    // -----------------------------------------------------------------------

    fn mmio_offset(addr: u32, width: usize) -> Result<usize, GbaBridgeError> {
        let rel = if addr >= MMIO_BASE {
            addr.checked_sub(MMIO_BASE)
        } else {
            Some(addr)
        };
        let Some(off) = rel else {
            return Err(GbaBridgeError::InvalidMmioAddress { addr });
        };
        let end = (off as usize)
            .checked_add(width)
            .ok_or(GbaBridgeError::InvalidMmioAddress { addr })?;
        if end > MMIO_SIZE {
            return Err(GbaBridgeError::InvalidMmioAddress { addr });
        }
        Ok(off as usize)
    }

    fn region_offset(
        addr: u32,
        base: u32,
        size: usize,
        width: usize,
        make_err: fn(u32) -> GbaBridgeError,
    ) -> Result<usize, GbaBridgeError> {
        let off = addr.checked_sub(base).ok_or_else(|| make_err(addr))?;
        let end = (off as usize)
            .checked_add(width)
            .ok_or_else(|| make_err(addr))?;
        if end > size {
            return Err(make_err(addr));
        }
        Ok(off as usize)
    }

    fn write_mmio_u16_raw(&mut self, off: usize, val: u16) {
        let bytes = val.to_le_bytes();
        if let Some(slot) = self.mmio.get_mut(off..off + 2) {
            slot.copy_from_slice(&bytes);
        }
    }

    fn apply_mmio_halfword(&mut self, off: usize, val: u16) {
        match off as u32 {
            REG_DISPCNT => {
                self.dispcnt = DispcntRegs::decode_dispcnt(val);
                self.write_mmio_u16_raw(off, val);
            }
            REG_BG0CNT => {
                self.bg_cnt[0].apply_bgcnt(val);
                self.write_mmio_u16_raw(off, val);
            }
            REG_BG1CNT => {
                self.bg_cnt[1].apply_bgcnt(val);
                self.write_mmio_u16_raw(off, val);
            }
            REG_BG2CNT => {
                self.bg_cnt[2].apply_bgcnt(val);
                self.write_mmio_u16_raw(off, val);
            }
            REG_BG3CNT => {
                self.bg_cnt[3].apply_bgcnt(val);
                self.write_mmio_u16_raw(off, val);
            }
            REG_BG0HOFS => {
                self.bg_cnt[0].scroll_x = val & 0x01FF;
                self.write_mmio_u16_raw(off, val & 0x01FF);
            }
            REG_BG0VOFS => {
                self.bg_cnt[0].scroll_y = val & 0x01FF;
                self.write_mmio_u16_raw(off, val & 0x01FF);
            }
            REG_BG1HOFS => {
                self.bg_cnt[1].scroll_x = val & 0x01FF;
                self.write_mmio_u16_raw(off, val & 0x01FF);
            }
            REG_BG1VOFS => {
                self.bg_cnt[1].scroll_y = val & 0x01FF;
                self.write_mmio_u16_raw(off, val & 0x01FF);
            }
            REG_BG2HOFS => {
                self.bg_cnt[2].scroll_x = val & 0x01FF;
                self.write_mmio_u16_raw(off, val & 0x01FF);
            }
            REG_BG2VOFS => {
                self.bg_cnt[2].scroll_y = val & 0x01FF;
                self.write_mmio_u16_raw(off, val & 0x01FF);
            }
            REG_BG3HOFS => {
                self.bg_cnt[3].scroll_x = val & 0x01FF;
                self.write_mmio_u16_raw(off, val & 0x01FF);
            }
            REG_BG3VOFS => {
                self.bg_cnt[3].scroll_y = val & 0x01FF;
                self.write_mmio_u16_raw(off, val & 0x01FF);
            }
            REG_BLDCNT => {
                self.blend.first_target_mask = (val & 0x003F) as u8;
                self.blend.effect = match (val >> 6) & 0x03 {
                    1 => BlendEffect::Alpha,
                    2 => BlendEffect::Lighten,
                    3 => BlendEffect::Darken,
                    _ => BlendEffect::Off,
                };
                self.blend.second_target_mask = ((val >> 8) & 0x003F) as u8;
                self.write_mmio_u16_raw(off, val);
            }
            REG_BLDALPHA => {
                self.blend.eva = ((val & 0x001F) as u8).min(MAX_BLEND_COEFF);
                self.blend.evb = (((val >> 8) & 0x001F) as u8).min(MAX_BLEND_COEFF);
                self.write_mmio_u16_raw(off, val);
            }
            REG_BLDY => {
                self.blend.evy = ((val & 0x001F) as u8).min(MAX_BLEND_COEFF);
                self.write_mmio_u16_raw(off, val);
            }
            REG_KEYINPUT | REG_VCOUNT => {
                // Read-only hardware registers ignore MMIO writes.
            }
            REG_IE => {
                self.irqs.ie = val;
                self.write_mmio_u16_raw(off, val);
            }
            REG_IF => {
                // GBA IF register acknowledges (clears) written 1 bits.
                self.irqs.irq_flags &= !val;
                self.write_mmio_u16_raw(off, self.irqs.irq_flags);
            }
            REG_IME => {
                self.irqs.ime = (val & 1) != 0;
                self.write_mmio_u16_raw(off, val & 1);
            }
            _ => {
                self.write_mmio_u16_raw(off, val);
            }
        }
    }

    /// Reads an aligned 16-bit MMIO register (`addr` may be full `0x0400_0xxx` or offset `0x0xxx`).
    ///
    /// # Errors
    ///
    /// [`GbaBridgeError::UnalignedAccess`] if `addr & 1 != 0`; [`GbaBridgeError::InvalidMmioAddress`] if out of range.
    pub fn mmio_read16(&self, addr: u32) -> Result<u16, GbaBridgeError> {
        if addr & 1 != 0 {
            return Err(GbaBridgeError::UnalignedAccess { addr, width: 2 });
        }
        let off = Self::mmio_offset(addr, 2)?;
        if off as u32 == REG_KEYINPUT {
            return Ok(self.keyinput);
        }
        Ok(u16::from_le_bytes([self.mmio[off], self.mmio[off + 1]]))
    }

    /// Writes an aligned 16-bit MMIO register (`addr` may be full `0x0400_0xxx` or offset `0x0xxx`).
    ///
    /// # Errors
    ///
    /// [`GbaBridgeError::UnalignedAccess`] if `addr & 1 != 0`; [`GbaBridgeError::InvalidMmioAddress`] if out of range.
    pub fn mmio_write16(&mut self, addr: u32, val: u16) -> Result<(), GbaBridgeError> {
        if addr & 1 != 0 {
            return Err(GbaBridgeError::UnalignedAccess { addr, width: 2 });
        }
        let off = Self::mmio_offset(addr, 2)?;
        self.apply_mmio_halfword(off, val);
        Ok(())
    }

    /// Reads an aligned 32-bit MMIO register pair.
    ///
    /// # Errors
    ///
    /// [`GbaBridgeError::UnalignedAccess`] if `addr & 3 != 0`; [`GbaBridgeError::InvalidMmioAddress`] if out of range.
    pub fn mmio_read32(&self, addr: u32) -> Result<u32, GbaBridgeError> {
        if addr & 3 != 0 {
            return Err(GbaBridgeError::UnalignedAccess { addr, width: 4 });
        }
        let off = Self::mmio_offset(addr, 4)?;
        let lo = self.mmio_read16(MMIO_BASE + off as u32)?;
        let hi = self.mmio_read16(MMIO_BASE + off as u32 + 2)?;
        Ok(u32::from(lo) | (u32::from(hi) << 16))
    }

    /// Writes an aligned 32-bit MMIO register pair atomically.
    ///
    /// # Errors
    ///
    /// [`GbaBridgeError::UnalignedAccess`] if `addr & 3 != 0`; [`GbaBridgeError::InvalidMmioAddress`] if out of range.
    pub fn mmio_write32(&mut self, addr: u32, val: u32) -> Result<(), GbaBridgeError> {
        if addr & 3 != 0 {
            return Err(GbaBridgeError::UnalignedAccess { addr, width: 4 });
        }
        let off = Self::mmio_offset(addr, 4)?;
        self.apply_mmio_halfword(off, (val & 0xFFFF) as u16);
        self.apply_mmio_halfword(off + 2, ((val >> 16) & 0xFFFF) as u16);
        Ok(())
    }

    /// Reads an aligned 16-bit halfword from Palette RAM (`0x0500_0000..0x0500_0400`).
    ///
    /// # Errors
    ///
    /// [`GbaBridgeError::UnalignedAccess`] or [`GbaBridgeError::InvalidPramAddress`].
    pub fn pram_read16(&self, addr: u32) -> Result<u16, GbaBridgeError> {
        if addr & 1 != 0 {
            return Err(GbaBridgeError::UnalignedAccess { addr, width: 2 });
        }
        let off = Self::region_offset(addr, PRAM_BASE, PRAM_SIZE, 2, |a| {
            GbaBridgeError::InvalidPramAddress { addr: a }
        })?;
        Ok(u16::from_le_bytes([self.pram[off], self.pram[off + 1]]))
    }

    /// Writes an aligned 16-bit halfword into Palette RAM (`0x0500_0000..0x0500_0400`).
    ///
    /// # Errors
    ///
    /// [`GbaBridgeError::UnalignedAccess`] or [`GbaBridgeError::InvalidPramAddress`].
    pub fn pram_write16(&mut self, addr: u32, val: u16) -> Result<(), GbaBridgeError> {
        if addr & 1 != 0 {
            return Err(GbaBridgeError::UnalignedAccess { addr, width: 2 });
        }
        let off = Self::region_offset(addr, PRAM_BASE, PRAM_SIZE, 2, |a| {
            GbaBridgeError::InvalidPramAddress { addr: a }
        })?;
        self.pram[off..off + 2].copy_from_slice(&val.to_le_bytes());
        Ok(())
    }

    /// Reads an aligned 16-bit halfword from VRAM (`0x0600_0000..0x0601_8000`).
    ///
    /// # Errors
    ///
    /// [`GbaBridgeError::UnalignedAccess`] or [`GbaBridgeError::InvalidVramAddress`].
    pub fn vram_read16(&self, addr: u32) -> Result<u16, GbaBridgeError> {
        if addr & 1 != 0 {
            return Err(GbaBridgeError::UnalignedAccess { addr, width: 2 });
        }
        let off = Self::region_offset(addr, VRAM_BASE, VRAM_SIZE, 2, |a| {
            GbaBridgeError::InvalidVramAddress { addr: a }
        })?;
        Ok(u16::from_le_bytes([self.vram[off], self.vram[off + 1]]))
    }

    /// Writes an aligned 16-bit halfword into VRAM (`0x0600_0000..0x0601_8000`).
    ///
    /// # Errors
    ///
    /// [`GbaBridgeError::UnalignedAccess`] or [`GbaBridgeError::InvalidVramAddress`].
    pub fn vram_write16(&mut self, addr: u32, val: u16) -> Result<(), GbaBridgeError> {
        if addr & 1 != 0 {
            return Err(GbaBridgeError::UnalignedAccess { addr, width: 2 });
        }
        let off = Self::region_offset(addr, VRAM_BASE, VRAM_SIZE, 2, |a| {
            GbaBridgeError::InvalidVramAddress { addr: a }
        })?;
        self.vram[off..off + 2].copy_from_slice(&val.to_le_bytes());
        Ok(())
    }

    /// Reads an aligned 32-bit word from VRAM (`0x0600_0000..0x0601_8000`).
    ///
    /// # Errors
    ///
    /// [`GbaBridgeError::UnalignedAccess`] or [`GbaBridgeError::InvalidVramAddress`].
    pub fn vram_read32(&self, addr: u32) -> Result<u32, GbaBridgeError> {
        if addr & 3 != 0 {
            return Err(GbaBridgeError::UnalignedAccess { addr, width: 4 });
        }
        let off = Self::region_offset(addr, VRAM_BASE, VRAM_SIZE, 4, |a| {
            GbaBridgeError::InvalidVramAddress { addr: a }
        })?;
        Ok(u32::from_le_bytes([
            self.vram[off],
            self.vram[off + 1],
            self.vram[off + 2],
            self.vram[off + 3],
        ]))
    }

    /// Writes an aligned 32-bit word into VRAM (`0x0600_0000..0x0601_8000`).
    ///
    /// # Errors
    ///
    /// [`GbaBridgeError::UnalignedAccess`] or [`GbaBridgeError::InvalidVramAddress`].
    pub fn vram_write32(&mut self, addr: u32, val: u32) -> Result<(), GbaBridgeError> {
        if addr & 3 != 0 {
            return Err(GbaBridgeError::UnalignedAccess { addr, width: 4 });
        }
        let off = Self::region_offset(addr, VRAM_BASE, VRAM_SIZE, 4, |a| {
            GbaBridgeError::InvalidVramAddress { addr: a }
        })?;
        self.vram[off..off + 4].copy_from_slice(&val.to_le_bytes());
        Ok(())
    }

    /// Reads an aligned 16-bit halfword from OAM (`0x0700_0000..0x0700_0400`).
    ///
    /// # Errors
    ///
    /// [`GbaBridgeError::UnalignedAccess`] or [`GbaBridgeError::InvalidOamAddress`].
    pub fn oam_read16(&self, addr: u32) -> Result<u16, GbaBridgeError> {
        if addr & 1 != 0 {
            return Err(GbaBridgeError::UnalignedAccess { addr, width: 2 });
        }
        let off = Self::region_offset(addr, OAM_BASE, OAM_SIZE, 2, |a| {
            GbaBridgeError::InvalidOamAddress { addr: a }
        })?;
        Ok(u16::from_le_bytes([
            self.oam_raw[off],
            self.oam_raw[off + 1],
        ]))
    }

    /// Writes an aligned 16-bit halfword into OAM (`0x0700_0000..0x0700_0400`).
    ///
    /// # Errors
    ///
    /// [`GbaBridgeError::UnalignedAccess`] or [`GbaBridgeError::InvalidOamAddress`].
    pub fn oam_write16(&mut self, addr: u32, val: u16) -> Result<(), GbaBridgeError> {
        if addr & 1 != 0 {
            return Err(GbaBridgeError::UnalignedAccess { addr, width: 2 });
        }
        let off = Self::region_offset(addr, OAM_BASE, OAM_SIZE, 2, |a| {
            GbaBridgeError::InvalidOamAddress { addr: a }
        })?;
        self.oam_raw[off..off + 2].copy_from_slice(&val.to_le_bytes());
        Ok(())
    }

    /// Reads an aligned 32-bit word from OAM (`0x0700_0000..0x0700_0400`).
    ///
    /// # Errors
    ///
    /// [`GbaBridgeError::UnalignedAccess`] or [`GbaBridgeError::InvalidOamAddress`].
    pub fn oam_read32(&self, addr: u32) -> Result<u32, GbaBridgeError> {
        if addr & 3 != 0 {
            return Err(GbaBridgeError::UnalignedAccess { addr, width: 4 });
        }
        let off = Self::region_offset(addr, OAM_BASE, OAM_SIZE, 4, |a| {
            GbaBridgeError::InvalidOamAddress { addr: a }
        })?;
        Ok(u32::from_le_bytes([
            self.oam_raw[off],
            self.oam_raw[off + 1],
            self.oam_raw[off + 2],
            self.oam_raw[off + 3],
        ]))
    }

    /// Writes an aligned 32-bit word into OAM (`0x0700_0000..0x0700_0400`).
    ///
    /// # Errors
    ///
    /// [`GbaBridgeError::UnalignedAccess`] or [`GbaBridgeError::InvalidOamAddress`].
    pub fn oam_write32(&mut self, addr: u32, val: u32) -> Result<(), GbaBridgeError> {
        if addr & 3 != 0 {
            return Err(GbaBridgeError::UnalignedAccess { addr, width: 4 });
        }
        let off = Self::region_offset(addr, OAM_BASE, OAM_SIZE, 4, |a| {
            GbaBridgeError::InvalidOamAddress { addr: a }
        })?;
        self.oam_raw[off..off + 4].copy_from_slice(&val.to_le_bytes());
        Ok(())
    }

    /// Dispatches an aligned 16-bit read across MMIO (`0x0400_0000`), PRAM
    /// (`0x0500_0000`), VRAM (`0x0600_0000`), or OAM (`0x0700_0000`).
    ///
    /// # Errors
    ///
    /// [`GbaBridgeError::UnalignedAccess`] if `addr & 1 != 0`, or the region's address error.
    pub fn bus_read16(&self, addr: u32) -> Result<u16, GbaBridgeError> {
        if addr & 1 != 0 {
            return Err(GbaBridgeError::UnalignedAccess { addr, width: 2 });
        }
        match addr >> 24 {
            0x04 => self.mmio_read16(addr),
            0x05 => self.pram_read16(addr),
            0x06 => self.vram_read16(addr),
            0x07 => self.oam_read16(addr),
            _ => Err(GbaBridgeError::InvalidBusAddress { addr }),
        }
    }

    /// Dispatches an aligned 16-bit write across MMIO, PRAM, VRAM, or OAM.
    ///
    /// # Errors
    ///
    /// [`GbaBridgeError::UnalignedAccess`] if `addr & 1 != 0`, or the region's address error.
    pub fn bus_write16(&mut self, addr: u32, val: u16) -> Result<(), GbaBridgeError> {
        if addr & 1 != 0 {
            return Err(GbaBridgeError::UnalignedAccess { addr, width: 2 });
        }
        match addr >> 24 {
            0x04 => self.mmio_write16(addr, val),
            0x05 => self.pram_write16(addr, val),
            0x06 => self.vram_write16(addr, val),
            0x07 => self.oam_write16(addr, val),
            _ => Err(GbaBridgeError::InvalidBusAddress { addr }),
        }
    }

    /// Dispatches an aligned 32-bit read across MMIO, PRAM, VRAM, or OAM.
    ///
    /// # Errors
    ///
    /// [`GbaBridgeError::UnalignedAccess`] if `addr & 3 != 0`, or the region's address error.
    pub fn bus_read32(&self, addr: u32) -> Result<u32, GbaBridgeError> {
        if addr & 3 != 0 {
            return Err(GbaBridgeError::UnalignedAccess { addr, width: 4 });
        }
        match addr >> 24 {
            0x04 => self.mmio_read32(addr),
            0x05 => {
                let lo = self.pram_read16(addr)?;
                let hi = self.pram_read16(addr + 2)?;
                Ok(u32::from(lo) | (u32::from(hi) << 16))
            }
            0x06 => self.vram_read32(addr),
            0x07 => self.oam_read32(addr),
            _ => Err(GbaBridgeError::InvalidBusAddress { addr }),
        }
    }

    /// Dispatches an aligned 32-bit write across MMIO, PRAM, VRAM, or OAM atomically.
    ///
    /// # Errors
    ///
    /// [`GbaBridgeError::UnalignedAccess`] if `addr & 3 != 0`, or the region's address error.
    pub fn bus_write32(&mut self, addr: u32, val: u32) -> Result<(), GbaBridgeError> {
        if addr & 3 != 0 {
            return Err(GbaBridgeError::UnalignedAccess { addr, width: 4 });
        }
        match addr >> 24 {
            0x04 => self.mmio_write32(addr, val),
            0x05 => {
                let off = Self::region_offset(addr, PRAM_BASE, PRAM_SIZE, 4, |a| {
                    GbaBridgeError::InvalidPramAddress { addr: a }
                })?;
                self.pram[off..off + 4].copy_from_slice(&val.to_le_bytes());
                Ok(())
            }
            0x06 => self.vram_write32(addr, val),
            0x07 => self.oam_write32(addr, val),
            _ => Err(GbaBridgeError::InvalidBusAddress { addr }),
        }
    }

    /// Atomically copies a byte slice into PRAM starting at `offset` (`0..PRAM_SIZE`).
    ///
    /// # Errors
    ///
    /// [`GbaBridgeError::UnalignedAccess`] if `offset & 1 != 0` or `bytes.len() & 1 != 0`;
    /// [`GbaBridgeError::InvalidPramAddress`] if `offset + bytes.len() > PRAM_SIZE`.
    pub fn write_pram_slice(&mut self, offset: usize, bytes: &[u8]) -> Result<(), GbaBridgeError> {
        let off_u32 = u32::try_from(offset).unwrap_or(u32::MAX);
        let addr = PRAM_BASE.saturating_add(off_u32);
        if offset & 1 != 0 || bytes.len() & 1 != 0 {
            return Err(GbaBridgeError::UnalignedAccess { addr, width: 2 });
        }
        let end = offset
            .checked_add(bytes.len())
            .ok_or(GbaBridgeError::InvalidPramAddress { addr })?;
        if end > PRAM_SIZE {
            return Err(GbaBridgeError::InvalidPramAddress { addr });
        }
        self.pram[offset..end].copy_from_slice(bytes);
        Ok(())
    }

    /// Atomically copies a byte slice into VRAM starting at `offset` (`0..VRAM_SIZE`).
    ///
    /// # Errors
    ///
    /// [`GbaBridgeError::UnalignedAccess`] if `offset & 1 != 0` or `bytes.len() & 1 != 0`;
    /// [`GbaBridgeError::InvalidVramAddress`] if `offset + bytes.len() > VRAM_SIZE`.
    pub fn write_vram_slice(&mut self, offset: usize, bytes: &[u8]) -> Result<(), GbaBridgeError> {
        let off_u32 = u32::try_from(offset).unwrap_or(u32::MAX);
        let addr = VRAM_BASE.saturating_add(off_u32);
        if offset & 1 != 0 || bytes.len() & 1 != 0 {
            return Err(GbaBridgeError::UnalignedAccess { addr, width: 2 });
        }
        let end = offset
            .checked_add(bytes.len())
            .ok_or(GbaBridgeError::InvalidVramAddress { addr })?;
        if end > VRAM_SIZE {
            return Err(GbaBridgeError::InvalidVramAddress { addr });
        }
        self.vram[offset..end].copy_from_slice(bytes);
        Ok(())
    }

    /// Atomically copies a byte slice into OAM starting at `offset` (`0..OAM_SIZE`).
    ///
    /// # Errors
    ///
    /// [`GbaBridgeError::UnalignedAccess`] if `offset & 1 != 0` or `bytes.len() & 1 != 0`;
    /// [`GbaBridgeError::InvalidOamAddress`] if `offset + bytes.len() > OAM_SIZE`.
    pub fn write_oam_slice(&mut self, offset: usize, bytes: &[u8]) -> Result<(), GbaBridgeError> {
        let off_u32 = u32::try_from(offset).unwrap_or(u32::MAX);
        let addr = OAM_BASE.saturating_add(off_u32);
        if offset & 1 != 0 || bytes.len() & 1 != 0 {
            return Err(GbaBridgeError::UnalignedAccess { addr, width: 2 });
        }
        let end = offset
            .checked_add(bytes.len())
            .ok_or(GbaBridgeError::InvalidOamAddress { addr })?;
        if end > OAM_SIZE {
            return Err(GbaBridgeError::InvalidOamAddress { addr });
        }
        self.oam_raw[offset..end].copy_from_slice(bytes);
        Ok(())
    }

    // -----------------------------------------------------------------------
    // Zero-allocation dual-realization pipeline lowering
    // -----------------------------------------------------------------------

    fn sync_palettes(&mut self) -> Result<(), GbaBridgeError> {
        for bank in 0..16usize {
            let mut pal4 = Palette::blank(BitDepth::Bpp4);
            for idx in 0..16usize {
                let pram_off = (bank * 16 + idx) * 2;
                let rgb555 = u16::from_le_bytes([self.pram[pram_off], self.pram[pram_off + 1]]);
                pal4.set_entry(idx as u8, rgb555_to_rgba8(rgb555, 255))
                    .map_err(|_| GbaBridgeError::PipelineError)?;
            }
            self.bg_palettes_4bpp[bank] = pal4;
        }
        for idx in 0..256usize {
            let pram_off = idx * 2;
            let rgb555 = u16::from_le_bytes([self.pram[pram_off], self.pram[pram_off + 1]]);
            self.bg_palette_8bpp
                .set_entry(idx as u8, rgb555_to_rgba8(rgb555, 255))
                .map_err(|_| GbaBridgeError::PipelineError)?;
        }
        for bank in 0..16usize {
            let mut pal4 = Palette::blank(BitDepth::Bpp4);
            for idx in 0..16usize {
                let pram_off = 512 + (bank * 16 + idx) * 2;
                let rgb555 = u16::from_le_bytes([self.pram[pram_off], self.pram[pram_off + 1]]);
                pal4.set_entry(idx as u8, rgb555_to_rgba8(rgb555, 255))
                    .map_err(|_| GbaBridgeError::PipelineError)?;
            }
            self.obj_palettes_4bpp[bank] = pal4;
        }
        for idx in 0..256usize {
            let pram_off = 512 + idx * 2;
            let rgb555 = u16::from_le_bytes([self.pram[pram_off], self.pram[pram_off + 1]]);
            self.obj_palette_8bpp
                .set_entry(idx as u8, rgb555_to_rgba8(rgb555, 255))
                .map_err(|_| GbaBridgeError::PipelineError)?;
        }
        let fade_target = match self.blend.effect {
            BlendEffect::Lighten => Some([255, 255, 255, 255]),
            BlendEffect::Darken => Some([0, 0, 0, 255]),
            _ => None,
        };
        if let Some(target) = fade_target {
            let step = u16::from(self.blend.evy);
            for bank in 0..16usize {
                fade_palette_into(
                    &self.bg_palettes_4bpp[bank],
                    &mut self.bg_faded_palettes_4bpp[bank],
                    target,
                    step,
                    u16::from(MAX_BLEND_COEFF),
                    ChannelBits::Bits5,
                )
                .map_err(|_| GbaBridgeError::PipelineError)?;
            }
            fade_palette_into(
                &self.bg_palette_8bpp,
                &mut self.bg_faded_palette_8bpp,
                target,
                step,
                u16::from(MAX_BLEND_COEFF),
                ChannelBits::Bits5,
            )
            .map_err(|_| GbaBridgeError::PipelineError)?;
        } else {
            self.bg_faded_palettes_4bpp
                .copy_from_slice(&self.bg_palettes_4bpp);
            *self.bg_faded_palette_8bpp = *self.bg_palette_8bpp;
        }
        Ok(())
    }

    fn sync_oam(&mut self) -> Result<(), GbaBridgeError> {
        for slot in 0..OAM_SLOTS {
            let off = slot * 8;
            let attr0 = u16::from_le_bytes([self.oam_raw[off], self.oam_raw[off + 1]]);
            let attr1 = u16::from_le_bytes([self.oam_raw[off + 2], self.oam_raw[off + 3]]);
            let attr2 = u16::from_le_bytes([self.oam_raw[off + 4], self.oam_raw[off + 5]]);

            let raw_y = (attr0 & 0x00FF) as i16;
            let y = if raw_y >= 160 { raw_y - 256 } else { raw_y };
            let obj_mode = (attr0 >> 8) & 0x03;
            let (affine, double_size, mode_hidden) = match obj_mode {
                0 => (false, false, false),
                1 => (true, false, false),
                2 => (false, false, true),
                _ => (true, true, false),
            };
            let shape_bits = (attr0 >> 14) & 0x03;
            let (shape, bad_shape) = match shape_bits {
                0 => (SpriteShape::Square, false),
                1 => (SpriteShape::Wide, false),
                2 => (SpriteShape::Tall, false),
                _ => (SpriteShape::Square, true),
            };

            let raw_x = (attr1 & 0x01FF) as i16;
            let x = if raw_x >= 256 { raw_x - 512 } else { raw_x };
            let affine_slot = if affine {
                ((attr1 >> 9) & 0x1F) as u8
            } else {
                0
            };
            let h_flip = !affine && ((attr1 & (1 << 12)) != 0);
            let v_flip = !affine && ((attr1 & (1 << 13)) != 0);
            let size = match (attr1 >> 14) & 0x03 {
                0 => SpriteSize::Size0,
                1 => SpriteSize::Size1,
                2 => SpriteSize::Size2,
                _ => SpriteSize::Size3,
            };

            let tile = attr2 & 0x03FF;
            let priority = ((attr2 >> 10) & 0x03) as u8;
            let palette_bank = ((attr2 >> 12) & 0x0F) as u8;

            let entry = OamEntry {
                x,
                y,
                shape,
                size,
                h_flip,
                v_flip,
                palette_bank,
                priority,
                affine_slot,
                tile,
                hidden: mode_hidden || bad_shape,
                affine,
                double_size,
            };
            self.oam_table
                .set_entry(slot, entry)
                .map_err(|_| GbaBridgeError::PipelineError)?;
        }

        for k in 0..AFFINE_SLOTS {
            let base = k * 32;
            let pa = i16::from_le_bytes([self.oam_raw[base + 6], self.oam_raw[base + 7]]);
            let pb = i16::from_le_bytes([self.oam_raw[base + 14], self.oam_raw[base + 15]]);
            let pc = i16::from_le_bytes([self.oam_raw[base + 22], self.oam_raw[base + 23]]);
            let pd = i16::from_le_bytes([self.oam_raw[base + 30], self.oam_raw[base + 31]]);
            self.oam_table
                .set_affine(k, AffineParams { pa, pb, pc, pd })
                .map_err(|_| GbaBridgeError::PipelineError)?;
        }
        Ok(())
    }

    fn sync_bg_layer(&mut self, bg: usize) {
        let cfg = self.bg_cnt[bg];
        let (cols, rows) = cfg.text_dimensions();
        let char_base = (cfg.char_base_block as usize) * 0x4000;
        let screen_base = (cfg.screen_base_block as usize) * 0x0800;
        let cell_base = bg * BG_CELL_CAPACITY;

        if cfg.is_8bpp {
            let tile0_nonempty = (0..64usize).any(|k| {
                let off = (char_base + k) % OBJ_VRAM_OFFSET;
                self.vram[off] != 0
            });
            let mut max_tile_plus_1 = 1u32;
            for r in 0..rows {
                for c in 0..cols {
                    let sb_index = match cfg.screen_size & 3 {
                        1 => {
                            if c >= 32 {
                                1
                            } else {
                                0
                            }
                        }
                        2 => {
                            if r >= 32 {
                                1
                            } else {
                                0
                            }
                        }
                        3 => (if r >= 32 { 2 } else { 0 }) + (if c >= 32 { 1 } else { 0 }),
                        _ => 0,
                    };
                    let local_c = (c % 32) as usize;
                    let local_r = (r % 32) as usize;
                    let map_off = (screen_base + sb_index * 0x0800 + (local_r * 32 + local_c) * 2)
                        % OBJ_VRAM_OFFSET;
                    let entry = u16::from_le_bytes([self.vram[map_off], self.vram[map_off + 1]]);
                    let raw_tid = entry & 0x03FF;
                    let h_flip = (entry & (1 << 10)) != 0;
                    let v_flip = (entry & (1 << 11)) != 0;
                    let cell_tid = if raw_tid == 0 && !tile0_nonempty {
                        EMPTY_TILE
                    } else {
                        let shifted = u32::from(raw_tid) + 1;
                        if shifted + 1 > max_tile_plus_1 {
                            max_tile_plus_1 = shifted + 1;
                        }
                        shifted as u16
                    };
                    let dst_idx = cell_base + (r * cols + c) as usize;
                    self.bg_cells[dst_idx] = TileCell::tile(cell_tid).with_flip(h_flip, v_flip);
                }
            }
            let buf_base = bg * BG_8BPP_STRIDE;
            self.bg_tiles_8bpp[buf_base..buf_base + 64].fill(0);
            let used_tiles = max_tile_plus_1.min(1025) as usize;
            for tid in 1..used_tiles {
                let src_base = char_base + (tid - 1) * 64;
                let dst_base = buf_base + tid * 64;
                for b in 0..64usize {
                    let vram_off = (src_base + b) % OBJ_VRAM_OFFSET;
                    self.bg_tiles_8bpp[dst_base + b] = self.vram[vram_off];
                }
            }
            self.bg_tile_counts_8bpp[bg] = used_tiles as u32;
        } else {
            let tile0_nonempty = (0..32usize).any(|k| {
                let off = (char_base + k) % OBJ_VRAM_OFFSET;
                self.vram[off] != 0
            });
            let mut max_tile_plus_1 = 1u32;
            for r in 0..rows {
                for c in 0..cols {
                    let sb_index = match cfg.screen_size & 3 {
                        1 => {
                            if c >= 32 {
                                1
                            } else {
                                0
                            }
                        }
                        2 => {
                            if r >= 32 {
                                1
                            } else {
                                0
                            }
                        }
                        3 => (if r >= 32 { 2 } else { 0 }) + (if c >= 32 { 1 } else { 0 }),
                        _ => 0,
                    };
                    let local_c = (c % 32) as usize;
                    let local_r = (r % 32) as usize;
                    let map_off = (screen_base + sb_index * 0x0800 + (local_r * 32 + local_c) * 2)
                        % OBJ_VRAM_OFFSET;
                    let entry = u16::from_le_bytes([self.vram[map_off], self.vram[map_off + 1]]);
                    let raw_tid = entry & 0x03FF;
                    let h_flip = (entry & (1 << 10)) != 0;
                    let v_flip = (entry & (1 << 11)) != 0;
                    let pal_bank = ((entry >> 12) & 0x0F) as u8;
                    let cell_tid = if raw_tid == 0 && !tile0_nonempty {
                        EMPTY_TILE
                    } else {
                        let shifted = u32::from(raw_tid) + 1;
                        if shifted + 1 > max_tile_plus_1 {
                            max_tile_plus_1 = shifted + 1;
                        }
                        shifted as u16
                    };
                    let dst_idx = cell_base + (r * cols + c) as usize;
                    self.bg_cells[dst_idx] = TileCell::tile(cell_tid)
                        .with_flip(h_flip, v_flip)
                        .with_bank(pal_bank);
                }
            }
            let buf_base = bg * BG_4BPP_STRIDE;
            self.bg_tiles_4bpp[buf_base..buf_base + 32].fill(0);
            let used_tiles = max_tile_plus_1.min(1025) as usize;
            for tid in 1..used_tiles {
                let src_base = char_base + (tid - 1) * 32;
                let dst_base = buf_base + tid * 32;
                for b in 0..32usize {
                    let vram_off = (src_base + b) % OBJ_VRAM_OFFSET;
                    let raw_byte = self.vram[vram_off];
                    // GBA stores low nibble = left pixel, high nibble = right pixel;
                    // palette-indexed BitDepth::Bpp4 expects high nibble = left pixel.
                    self.bg_tiles_4bpp[dst_base + b] = ((raw_byte & 0x0F) << 4) | (raw_byte >> 4);
                }
            }
            self.bg_tile_counts_4bpp[bg] = used_tiles as u32;
        }
    }

    /// Lowers PRAM, Tile/Map VRAM, and OAM hardware memory into the native
    /// `palette-indexed`, `tilemap2d`, and `sprite-oam` representations with
    /// **zero heap allocations**.
    ///
    /// # Errors
    ///
    /// Returns [`GbaBridgeError::PipelineError`] if palette/OAM lowering fails.
    pub fn sync_to_pipeline(&mut self) -> Result<(), GbaBridgeError> {
        self.sync_palettes()?;
        self.sync_oam()?;
        if self.dispcnt.bg_mode <= 2 {
            for bg in 0..MAX_BG_LAYERS {
                if self.dispcnt.is_bg_enabled(bg as u8) {
                    self.sync_bg_layer(bg);
                }
            }
        }
        Ok(())
    }

    fn build_bg_layer(&self, bg: usize) -> Result<TileLayer<'_>, GbaBridgeError> {
        let cfg = self.bg_cnt[bg];
        let (cols, rows) = cfg.text_dimensions();
        let count = (cols as usize) * (rows as usize);
        let cell_base = bg * BG_CELL_CAPACITY;
        let cells = &self.bg_cells[cell_base..cell_base + count];
        let mut layer = TileLayer::attach(cells, cols, rows, 8, 8)
            .map_err(|_| GbaBridgeError::PipelineError)?;
        layer.scroll_x = i32::from(cfg.scroll_x);
        layer.scroll_y = i32::from(cfg.scroll_y);
        layer.wrap_x = WrapMode::Wrap;
        layer.wrap_y = WrapMode::Wrap;
        layer.visible = self.dispcnt.is_bg_enabled(bg as u8);
        layer.color0_transparent = true;

        let target_bit = 1u8 << bg;
        if self.blend.effect == BlendEffect::Alpha
            && (self.blend.first_target_mask & target_bit) != 0
        {
            layer.blend = BlendMode::Alpha;
            layer.alpha = (((u32::from(self.blend.eva) * 255) + 8) / 16).min(255) as u8;
        } else {
            layer.blend = BlendMode::Normal;
            layer.alpha = 255;
        }
        Ok(layer)
    }

    fn apply_brightness_channel(c: u8, effect: BlendEffect, evy: u8) -> u8 {
        let c32 = u32::from(c);
        let e32 = u32::from(evy);
        match effect {
            BlendEffect::Lighten => (c32 + ((255 - c32) * e32) / 16).min(255) as u8,
            BlendEffect::Darken => c32.saturating_sub((c32 * e32) / 16) as u8,
            _ => c,
        }
    }

    fn render_sprites_at_priority(
        &self,
        prio: u8,
        dst: &mut PixelContainer,
    ) -> Result<usize, GbaBridgeError> {
        if !self.dispcnt.obj_enable {
            return Ok(0);
        }
        let mut order = [0u8; OAM_SLOTS];
        let visible_count = self
            .oam_table
            .draw_order_into(&mut order)
            .map_err(|_| GbaBridgeError::PipelineError)?;
        let obj_target = (self.blend.first_target_mask & (1 << 4)) != 0;
        let obj_alpha = if self.blend.effect == BlendEffect::Alpha && obj_target {
            (((u32::from(self.blend.eva) * 255) + 8) / 16).min(255) as u8
        } else {
            255
        };
        let obj_blend_mode = if self.blend.effect == BlendEffect::Alpha && obj_target {
            BlendMode::Alpha
        } else {
            BlendMode::Normal
        };

        let mut drawn = 0usize;
        for &slot_u8 in order.iter().take(visible_count) {
            let slot = usize::from(slot_u8);
            let entry = self
                .oam_table
                .entry(slot)
                .map_err(|_| GbaBridgeError::PipelineError)?;
            if entry.priority != prio || entry.hidden {
                continue;
            }
            let off = slot * 8;
            let attr0 = u16::from_le_bytes([self.oam_raw[off], self.oam_raw[off + 1]]);
            let is_8bpp = (attr0 & (1 << 13)) != 0;
            let (tex_w, _tex_h) = entry.shape.dimensions(entry.size);
            let (disp_w, disp_h) = entry.display_size();

            let x0 = i32::from(entry.x).max(0);
            let y0 = i32::from(entry.y).max(0);
            let x1 = (i32::from(entry.x) + disp_w as i32).min(GBA_WIDTH as i32);
            let y1 = (i32::from(entry.y) + disp_h as i32).min(GBA_HEIGHT as i32);
            if x0 >= x1 || y0 >= y1 {
                continue;
            }

            let tiles_per_row = tex_w / 8;
            let row_stride_tiles = if self.dispcnt.obj_1d_mapping {
                if is_8bpp {
                    tiles_per_row * 2
                } else {
                    tiles_per_row
                }
            } else {
                32
            };

            for sy in y0..y1 {
                for sx in x0..x1 {
                    let Some((tx, ty)) = self
                        .oam_table
                        .texel_at(slot, sx, sy)
                        .map_err(|_| GbaBridgeError::PipelineError)?
                    else {
                        continue;
                    };
                    let tile_cx = tx / 8;
                    let tile_cy = ty / 8;
                    let px = tx % 8;
                    let py = ty % 8;

                    let color_idx = if is_8bpp {
                        let tile_index =
                            u32::from(entry.tile) + tile_cy * row_stride_tiles + tile_cx * 2;
                        let byte_off =
                            ((tile_index as usize) * 32 + (py as usize) * 8 + (px as usize))
                                % OBJ_VRAM_SIZE;
                        self.vram[OBJ_VRAM_OFFSET + byte_off]
                    } else {
                        let tile_index =
                            u32::from(entry.tile) + tile_cy * row_stride_tiles + tile_cx;
                        let byte_off =
                            ((tile_index as usize) * 32 + (py as usize) * 4 + (px as usize) / 2)
                                % OBJ_VRAM_SIZE;
                        let raw_byte = self.vram[OBJ_VRAM_OFFSET + byte_off];
                        if (px & 1) == 0 {
                            raw_byte & 0x0F
                        } else {
                            raw_byte >> 4
                        }
                    };

                    if color_idx == 0 {
                        continue;
                    }
                    let mut rgba = if is_8bpp {
                        self.obj_palette_8bpp
                            .entry(color_idx)
                            .map_err(|_| GbaBridgeError::PipelineError)?
                    } else {
                        self.obj_palettes_4bpp[usize::from(entry.palette_bank)]
                            .entry(color_idx)
                            .map_err(|_| GbaBridgeError::PipelineError)?
                    };
                    if obj_target
                        && (self.blend.effect == BlendEffect::Lighten
                            || self.blend.effect == BlendEffect::Darken)
                    {
                        rgba[0] = Self::apply_brightness_channel(
                            rgba[0],
                            self.blend.effect,
                            self.blend.evy,
                        );
                        rgba[1] = Self::apply_brightness_channel(
                            rgba[1],
                            self.blend.effect,
                            self.blend.evy,
                        );
                        rgba[2] = Self::apply_brightness_channel(
                            rgba[2],
                            self.blend.effect,
                            self.blend.evy,
                        );
                    }
                    let dst_off = ((sy as usize) * (GBA_WIDTH as usize) + (sx as usize)) * 4;
                    let cur = [
                        dst.data[dst_off],
                        dst.data[dst_off + 1],
                        dst.data[dst_off + 2],
                        dst.data[dst_off + 3],
                    ];
                    let out = blend_pixel(obj_blend_mode, rgba, cur, obj_alpha);
                    dst.data[dst_off..dst_off + 4].copy_from_slice(&out);
                    drawn += 1;
                }
            }
        }
        Ok(drawn)
    }

    /// Renders the synced GBA hardware state into `dst` (`240x160` RGBA8
    /// [`PixelContainer`], `153_600` bytes) with **zero heap allocations**.
    ///
    /// On error (`InvalidFrameBuffer` or `PipelineError`), `dst` is left untouched.
    ///
    /// # Errors
    ///
    /// Returns [`GbaBridgeError::InvalidFrameBuffer`] if `dst` is not `240x160`
    /// with `153_600` bytes, or [`GbaBridgeError::PipelineError`] if rendering fails.
    pub fn render_frame_into(&self, dst: &mut PixelContainer) -> Result<usize, GbaBridgeError> {
        if dst.width != GBA_WIDTH || dst.height != GBA_HEIGHT || dst.data.len() != GBA_FRAME_BYTES {
            return Err(GbaBridgeError::InvalidFrameBuffer {
                expected_w: GBA_WIDTH,
                expected_h: GBA_HEIGHT,
                actual_w: dst.width,
                actual_h: dst.height,
                actual_len: dst.data.len(),
            });
        }

        if self.dispcnt.forced_blank {
            dst.data.fill(255);
            return Ok((GBA_WIDTH as usize) * (GBA_HEIGHT as usize));
        }

        let mut backdrop = self.bg_palettes_4bpp[0]
            .entry(0)
            .map_err(|_| GbaBridgeError::PipelineError)?;
        if (self.blend.first_target_mask & (1 << 5)) != 0
            && (self.blend.effect == BlendEffect::Lighten
                || self.blend.effect == BlendEffect::Darken)
        {
            backdrop[0] =
                Self::apply_brightness_channel(backdrop[0], self.blend.effect, self.blend.evy);
            backdrop[1] =
                Self::apply_brightness_channel(backdrop[1], self.blend.effect, self.blend.evy);
            backdrop[2] =
                Self::apply_brightness_channel(backdrop[2], self.blend.effect, self.blend.evy);
        }

        // Pre-validate all enabled BG layers and tilesets before mutating `dst.data`.
        if self.dispcnt.bg_mode <= 2 {
            let view = Viewport {
                width: GBA_WIDTH,
                height: GBA_HEIGHT,
            };
            for bg in 0..MAX_BG_LAYERS {
                if !self.dispcnt.is_bg_enabled(bg as u8) {
                    continue;
                }
                let layer = self.build_bg_layer(bg)?;
                let _ = cull_layer(&layer, view, Camera::default())
                    .map_err(|_| GbaBridgeError::PipelineError)?;
                let count = if self.bg_cnt[bg].is_8bpp {
                    let buf_base = bg * BG_8BPP_STRIDE;
                    let c = self.bg_tile_counts_8bpp[bg].max(1);
                    let data_len = (c as usize) * 64;
                    let slice = self
                        .bg_tiles_8bpp
                        .get(buf_base..buf_base + data_len)
                        .ok_or(GbaBridgeError::PipelineError)?;
                    let _ = Tileset::attach_tiles(BitDepth::Bpp8, slice, 8, 8, c)
                        .map_err(|_| GbaBridgeError::PipelineError)?;
                    c
                } else {
                    let buf_base = bg * BG_4BPP_STRIDE;
                    let c = self.bg_tile_counts_4bpp[bg].max(1);
                    let data_len = (c as usize) * 32;
                    let slice = self
                        .bg_tiles_4bpp
                        .get(buf_base..buf_base + data_len)
                        .ok_or(GbaBridgeError::PipelineError)?;
                    let _ = Tileset::attach_tiles(BitDepth::Bpp4, slice, 8, 8, c)
                        .map_err(|_| GbaBridgeError::PipelineError)?;
                    c
                };
                for cell in layer.layer_cells() {
                    if !cell.is_blank() && u32::from(cell.tile_id) >= count {
                        return Err(GbaBridgeError::PipelineError);
                    }
                }
            }
        }

        for px_idx in 0..((GBA_WIDTH as usize) * (GBA_HEIGHT as usize)) {
            let off = px_idx * 4;
            dst.data[off..off + 4].copy_from_slice(&backdrop);
        }

        let mut drawn = 0usize;
        match self.dispcnt.bg_mode {
            0..=2 => {
                for prio in (0..=3u8).rev() {
                    for bg in (0..MAX_BG_LAYERS).rev() {
                        if !self.dispcnt.is_bg_enabled(bg as u8) || self.bg_cnt[bg].priority != prio
                        {
                            continue;
                        }
                        let layer = self.build_bg_layer(bg)?;
                        let bg_faded = (self.blend.first_target_mask & (1 << bg)) != 0
                            && (self.blend.effect == BlendEffect::Lighten
                                || self.blend.effect == BlendEffect::Darken);
                        if self.bg_cnt[bg].is_8bpp {
                            let buf_base = bg * BG_8BPP_STRIDE;
                            let count = self.bg_tile_counts_8bpp[bg].max(1);
                            let data_len = (count as usize) * 64;
                            let tileset = Tileset::attach_tiles(
                                BitDepth::Bpp8,
                                &self.bg_tiles_8bpp[buf_base..buf_base + data_len],
                                8,
                                8,
                                count,
                            )
                            .map_err(|_| GbaBridgeError::PipelineError)?;
                            let pal = if bg_faded {
                                *self.bg_faded_palette_8bpp
                            } else {
                                *self.bg_palette_8bpp
                            };
                            let banks = [pal];
                            drawn += render_layers_to_container(
                                &[layer],
                                &tileset,
                                &banks,
                                Camera::default(),
                                None,
                                dst,
                            )
                            .map_err(|_| GbaBridgeError::PipelineError)?;
                        } else {
                            let buf_base = bg * BG_4BPP_STRIDE;
                            let count = self.bg_tile_counts_4bpp[bg].max(1);
                            let data_len = (count as usize) * 32;
                            let tileset = Tileset::attach_tiles(
                                BitDepth::Bpp4,
                                &self.bg_tiles_4bpp[buf_base..buf_base + data_len],
                                8,
                                8,
                                count,
                            )
                            .map_err(|_| GbaBridgeError::PipelineError)?;
                            let pal_banks = if bg_faded {
                                &self.bg_faded_palettes_4bpp
                            } else {
                                &self.bg_palettes_4bpp
                            };
                            drawn += render_layers_to_container(
                                &[layer],
                                &tileset,
                                pal_banks,
                                Camera::default(),
                                None,
                                dst,
                            )
                            .map_err(|_| GbaBridgeError::PipelineError)?;
                        }
                    }
                    drawn += self.render_sprites_at_priority(prio, dst)?;
                }
            }
            3 => {
                if self.dispcnt.is_bg_enabled(2) {
                    for px_idx in 0..((GBA_WIDTH as usize) * (GBA_HEIGHT as usize)) {
                        let v_off = px_idx * 2;
                        let rgb555 = u16::from_le_bytes([self.vram[v_off], self.vram[v_off + 1]]);
                        let rgba = rgb555_to_rgba8(rgb555, 255);
                        let d_off = px_idx * 4;
                        dst.data[d_off..d_off + 4].copy_from_slice(&rgba);
                    }
                    drawn += (GBA_WIDTH as usize) * (GBA_HEIGHT as usize);
                }
                for prio in (0..=3u8).rev() {
                    drawn += self.render_sprites_at_priority(prio, dst)?;
                }
            }
            4 => {
                if self.dispcnt.is_bg_enabled(2) {
                    let frame_base = if self.dispcnt.frame_select { 0xA000 } else { 0 };
                    let params = BlitParams {
                        mode: BlendMode::Normal,
                        alpha: 255,
                        transparent_index: Some(0),
                        h_flip: false,
                        v_flip: false,
                    };
                    let entries = self.bg_palette_8bpp.active_entries();
                    let row_bytes = (GBA_WIDTH as usize) * 4;
                    for y in 0..(GBA_HEIGHT as usize) {
                        let v_off = frame_base + y * (GBA_WIDTH as usize);
                        let d_off = y * row_bytes;
                        drawn += blit_indexed_scanline(
                            &mut dst.data[d_off..d_off + row_bytes],
                            &self.vram[v_off..v_off + GBA_WIDTH as usize],
                            entries,
                            &params,
                        )
                        .map_err(|_| GbaBridgeError::PipelineError)?;
                    }
                }
                for prio in (0..=3u8).rev() {
                    drawn += self.render_sprites_at_priority(prio, dst)?;
                }
            }
            5 => {
                if self.dispcnt.is_bg_enabled(2) {
                    let frame_base = if self.dispcnt.frame_select { 0xA000 } else { 0 };
                    for y in 0..128usize {
                        for x in 0..160usize {
                            let v_off = frame_base + (y * 160 + x) * 2;
                            let rgb555 =
                                u16::from_le_bytes([self.vram[v_off], self.vram[v_off + 1]]);
                            let rgba = rgb555_to_rgba8(rgb555, 255);
                            let d_off = (y * (GBA_WIDTH as usize) + x) * 4;
                            dst.data[d_off..d_off + 4].copy_from_slice(&rgba);
                        }
                    }
                    drawn += 160 * 128;
                }
                for prio in (0..=3u8).rev() {
                    drawn += self.render_sprites_at_priority(prio, dst)?;
                }
            }
            _ => {}
        }

        Ok(drawn)
    }

    /// Zero-allocation lowering of active background tiles and OAM sprites into
    /// caller-owned [`TileBatchCell`] and [`SpriteQuad`] slices (`P2D09`).
    ///
    /// Returns `(tiles_written, sprites_written)`.
    ///
    /// # Errors
    ///
    /// Returns [`GbaBridgeError::BufferTooSmall`] if either output slice cannot
    /// hold the lowered items, or [`GbaBridgeError::PipelineError`] on invalid state.
    pub fn lower_frame_cells_into(
        &self,
        out_tiles: &mut [TileBatchCell],
        out_sprites: &mut [SpriteQuad],
    ) -> Result<(usize, usize), GbaBridgeError> {
        let mut bank_colors = [[255u8, 255, 255]; 16];
        for (bank, tint) in bank_colors.iter_mut().enumerate() {
            if let Ok(rgba) = self.bg_palettes_4bpp[bank].entry(1) {
                *tint = [rgba[0], rgba[1], rgba[2]];
            }
        }
        let view = Viewport {
            width: GBA_WIDTH,
            height: GBA_HEIGHT,
        };
        // Pass 1: count required tiles and sprites before mutating either output buffer.
        let mut required_tiles = 0usize;
        if self.dispcnt.bg_mode <= 2 {
            for bg in 0..MAX_BG_LAYERS {
                if !self.dispcnt.is_bg_enabled(bg as u8) {
                    continue;
                }
                let layer = self.build_bg_layer(bg)?;
                let rect = cull_layer(&layer, view, Camera::default())
                    .map_err(|_| GbaBridgeError::PipelineError)?;
                let count = tilemap2d::count_visible_cells(&layer, &rect)
                    .map_err(|_| GbaBridgeError::PipelineError)?;
                required_tiles = required_tiles
                    .checked_add(count)
                    .ok_or(GbaBridgeError::PipelineError)?;
            }
        }
        if required_tiles > out_tiles.len() {
            return Err(GbaBridgeError::BufferTooSmall {
                required: required_tiles,
                actual: out_tiles.len(),
            });
        }
        let required_sprites = if self.dispcnt.obj_enable {
            self.oam_table.visible_count()
        } else {
            0
        };
        if required_sprites > out_sprites.len() {
            return Err(GbaBridgeError::BufferTooSmall {
                required: required_sprites,
                actual: out_sprites.len(),
            });
        }

        // Pass 2: write lowered tiles and sprites atomically.
        let mut total_tiles = 0usize;
        if self.dispcnt.bg_mode <= 2 {
            for bg in 0..MAX_BG_LAYERS {
                if !self.dispcnt.is_bg_enabled(bg as u8) {
                    continue;
                }
                let layer = self.build_bg_layer(bg)?;
                let rect = cull_layer(&layer, view, Camera::default())
                    .map_err(|_| GbaBridgeError::PipelineError)?;
                let actual_len = out_tiles.len();
                let rem =
                    out_tiles
                        .get_mut(total_tiles..)
                        .ok_or(GbaBridgeError::BufferTooSmall {
                            required: total_tiles + 1,
                            actual: actual_len,
                        })?;
                let written =
                    lower_layer_cells_into(&layer, &rect, &bank_colors, rem).map_err(|err| {
                        match err {
                            TilemapError::BufferTooSmall { required, actual } => {
                                GbaBridgeError::BufferTooSmall {
                                    required: total_tiles + required,
                                    actual: total_tiles + actual,
                                }
                            }
                            _ => GbaBridgeError::PipelineError,
                        }
                    })?;
                total_tiles += written;
            }
        }

        let sprites_written = if self.dispcnt.obj_enable {
            self.oam_table
                .lower_to_quads_into(Some(&self.obj_palettes_4bpp[0]), 1, out_sprites)
                .map_err(|err| match err {
                    OamError::BufferTooSmall { required, actual } => {
                        GbaBridgeError::BufferTooSmall { required, actual }
                    }
                    _ => GbaBridgeError::PipelineError,
                })?
        } else {
            0
        };
        Ok((total_tiles, sprites_written))
    }

    /// Lowers the synced tilemap BGs and OAM sprites into a unified
    /// [`PaintScene`] (`P2D00`, `240.0 x 160.0`) with stable IDs.
    ///
    /// # Errors
    ///
    /// Returns [`GbaBridgeError::PipelineError`] if lowering fails.
    pub fn lower_to_paint_scene(&self, background: &str) -> Result<PaintScene, GbaBridgeError> {
        let mut bank_colors = [[255u8, 255, 255]; 16];
        for (bank, tint) in bank_colors.iter_mut().enumerate() {
            if let Ok(rgba) = self.bg_palettes_4bpp[bank].entry(1) {
                *tint = [rgba[0], rgba[1], rgba[2]];
            }
        }
        let view = Viewport {
            width: GBA_WIDTH,
            height: GBA_HEIGHT,
        };
        let mut instructions: Vec<PaintInstruction> = Vec::new();
        if self.dispcnt.bg_mode <= 2 {
            let mut layers = Vec::with_capacity(MAX_BG_LAYERS);
            for bg in 0..MAX_BG_LAYERS {
                layers.push(self.build_bg_layer(bg)?);
            }
            let bg_scene = lower_layers_to_paint_scene(
                &layers,
                view,
                Camera::default(),
                &bank_colors,
                background,
            )
            .map_err(|_| GbaBridgeError::PipelineError)?;
            for instr in bg_scene.instructions {
                instructions.push(instr);
            }
        }
        if self.dispcnt.obj_enable {
            let obj_scene = self
                .oam_table
                .lower_to_paint_scene(
                    f64::from(GBA_WIDTH),
                    f64::from(GBA_HEIGHT),
                    background,
                    Some(&self.obj_palettes_4bpp[0]),
                    1,
                )
                .map_err(|_| GbaBridgeError::PipelineError)?;
            for instr in obj_scene.instructions {
                instructions.push(instr);
            }
        }

        Ok(PaintScene {
            width: f64::from(GBA_WIDTH),
            height: f64::from(GBA_HEIGHT),
            background: background.to_string(),
            instructions,
            id: None,
            metadata: None,
        })
    }
}

/// Computes a canonical 64-bit FNV-1a digest over a [`PixelContainer`]'s RGBA8 bytes.
pub fn frame_digest_fnv1a(frame: &PixelContainer) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &byte in &frame.data {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}
