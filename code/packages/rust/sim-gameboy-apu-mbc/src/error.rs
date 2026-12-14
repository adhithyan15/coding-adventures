//! Typed error conditions for `sim-gameboy-apu-mbc` (`GAME28b`).

use sim_gameboy_ppu::GameBoyPpuError;

/// Error conditions returned by the Game Boy APU, hardware timer, cartridge/MBC
/// loader, and integrated console bus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApuMbcError {
    /// Requested cycle step budget exceeds `MAX_STEP_CYCLES`.
    StepBudgetExceeded {
        /// Requested T-cycles.
        requested: u64,
        /// Maximum allowed T-cycles per call.
        limit: u64,
    },
    /// Audio sample rate falls outside `8_000..=192_000` Hz.
    InvalidSampleRate {
        /// Offending sample rate in Hz.
        rate_hz: u32,
        /// Minimum allowed sample rate in Hz.
        min: u32,
        /// Maximum allowed sample rate in Hz.
        max: u32,
    },
    /// Cartridge ROM or RAM byte counts violate DMG/MBC bounds.
    InvalidCartridgeBounds {
        /// Declared or actual ROM size in bytes.
        rom_bytes: usize,
        /// Declared or actual RAM size in bytes.
        ram_bytes: usize,
    },
    /// Frame sequencer step index exceeds `0..=7`.
    InvalidFrameSequencerStep {
        /// Offending step index.
        step: u8,
    },
    /// Timer prescaler clock-select index exceeds `0..=3`.
    InvalidTimerSelect {
        /// Offending 2-bit clock select value.
        select: u8,
    },
    /// Register or bus address is outside the component's valid range.
    AddressOutOfBounds {
        /// Offending 16-bit address.
        addr: u16,
    },
    /// Caller-provided slice is smaller than required.
    BufferTooSmall {
        /// Minimum required elements.
        required: usize,
        /// Actual provided elements.
        actual: usize,
    },
    /// Interleaved stereo buffer length must be even (L/R pairs).
    InvalidStereoBufferLength {
        /// Provided sample slice length.
        length: usize,
    },
    /// Cartridge image is too short to hold the `$0100..=$014F` header or minimum 32 KiB ROM.
    TruncatedHeader {
        /// Actual byte length of the supplied image.
        length: usize,
    },
    /// Cartridge header checksum at `$014D` failed verification.
    InvalidHeaderChecksum {
        /// Expected checksum computed over `$0134..=$014C`.
        expected: u8,
        /// Actual byte stored at `$014D`.
        actual: u8,
    },
    /// Header ROM size code at `$0148` is unsupported.
    UnsupportedRomSizeCode {
        /// Raw `$0148` header byte.
        code: u8,
    },
    /// Header RAM size code at `$0149` is unsupported.
    UnsupportedRamSizeCode {
        /// Raw `$0149` header byte.
        code: u8,
    },
    /// Supplied ROM byte length does not match the `$0148` header declaration.
    RomSizeMismatch {
        /// Byte size declared by `$0148`.
        declared: usize,
        /// Actual byte slice length.
        actual: usize,
    },
    /// Header cartridge type at `$0147` is unsupported.
    UnsupportedCartridgeType {
        /// Raw `$0147` cartridge type byte.
        cart_type: u8,
    },
    /// Cartridge ROM/RAM size violates the selected MBC's hardware capability.
    CartridgeCapabilityMismatch {
        /// Explanation of the violated hardware limit.
        reason: &'static str,
    },
    /// Checked integer arithmetic overflowed (CWE-190).
    ArithmeticOverflow,
    /// Underlying `sim-gameboy-ppu` operation returned an error.
    PpuError(GameBoyPpuError),
    /// Constructing `pcm_audio::PcmFormat` or `PcmAudio` failed.
    PcmFormatError,
    /// Underlying `z80-simulator` halted or failed an instruction step.
    CpuExecutionFailed,
}

impl From<GameBoyPpuError> for ApuMbcError {
    fn from(err: GameBoyPpuError) -> Self {
        Self::PpuError(err)
    }
}

impl std::fmt::Display for ApuMbcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::StepBudgetExceeded { requested, limit } => {
                write!(f, "step budget {requested} exceeds limit {limit}")
            }
            Self::InvalidSampleRate { rate_hz, min, max } => {
                write!(f, "sample rate {rate_hz} Hz outside [{min}, {max}] Hz")
            }
            Self::InvalidCartridgeBounds {
                rom_bytes,
                ram_bytes,
            } => {
                write!(
                    f,
                    "invalid cartridge bounds: rom={rom_bytes} B, ram={ram_bytes} B"
                )
            }
            Self::InvalidFrameSequencerStep { step } => {
                write!(f, "invalid frame sequencer step {step} (expected 0..=7)")
            }
            Self::InvalidTimerSelect { select } => {
                write!(f, "invalid timer select {select} (expected 0..=3)")
            }
            Self::AddressOutOfBounds { addr } => {
                write!(f, "address 0x{addr:04X} out of bounds")
            }
            Self::BufferTooSmall { required, actual } => {
                write!(f, "buffer too small: need {required}, have {actual}")
            }
            Self::InvalidStereoBufferLength { length } => {
                write!(f, "stereo buffer length {length} must be even")
            }
            Self::TruncatedHeader { length } => {
                write!(f, "truncated cartridge image ({length} bytes)")
            }
            Self::InvalidHeaderChecksum { expected, actual } => {
                write!(
                    f,
                    "invalid header checksum at $014D: expected 0x{expected:02X}, got 0x{actual:02X}"
                )
            }
            Self::UnsupportedRomSizeCode { code } => {
                write!(f, "unsupported ROM size code 0x{code:02X} at $0148")
            }
            Self::UnsupportedRamSizeCode { code } => {
                write!(f, "unsupported RAM size code 0x{code:02X} at $0149")
            }
            Self::RomSizeMismatch { declared, actual } => {
                write!(
                    f,
                    "ROM size mismatch: header declared {declared} bytes, got {actual}"
                )
            }
            Self::UnsupportedCartridgeType { cart_type } => {
                write!(f, "unsupported cartridge type 0x{cart_type:02X} at $0147")
            }
            Self::CartridgeCapabilityMismatch { reason } => {
                write!(f, "cartridge capability mismatch: {reason}")
            }
            Self::ArithmeticOverflow => write!(f, "checked arithmetic overflow"),
            Self::PpuError(err) => write!(f, "PPU error: {err}"),
            Self::PcmFormatError => write!(f, "PCM audio format or buffer error"),
            Self::CpuExecutionFailed => write!(f, "Z80 CPU execution failed"),
        }
    }
}

impl std::error::Error for ApuMbcError {}
