//! # PPU CHR Bus Interface & A12 Rising-Edge Tracking
//!
//! The Ricoh 2C02 addresses `$0000`–`$1FFF` (8 KiB) for two 4 KiB pattern
//! tables (`$0000`–`$0FFF` and `$1000`–`$1FFF`). On NES cartridges, CHR lines
//! route directly to the cartridge mapper (NROM, MMC1, MMC3, etc.), and
//! mapper chips such as **MMC3 (Mapper 4, `GAME27b`)** monitor **PPU address
//! line A12 (`addr & 0x1000`)** rising edges (`0 -> 1`) to clock their
//! scanline IRQ counters.
//!
//! ```text
//! PPU address bus ──► addr & 0x1FFF ──► ChrBus::chr_read / chr_write
//!                 └── bit 12 (0->1) ──► ChrBus::on_a12_rising_edge(total_dots)
//! ```
//!
//! Passing the monotonic `ppu_dot_total` counter lets mappers implement the
//! authentic hardware A12 low-pass filter (requiring A12 to stay low for at
//! least ~9 PPU dots / 3 M2 CPU cycles before clocking) without circular crate
//! dependencies between `GAME27a` (`sim-nes-ppu`) and `GAME27b`.

use crate::ppu::PpuError;

/// Size in bytes of the standard 8 KiB CHR pattern-table window (`$0000`–`$1FFF`).
pub const CHR_WINDOW_SIZE: usize = 8192;

/// Minimum PPU dots A12 must remain low to qualify as a filtered rising edge
/// (3 CPU cycles * 3 dots/cycle = 9 PPU dots, matching MMC3 hardware filtering).
pub const MMC3_A12_LOW_FILTER_DOTS: u64 = 9;

/// Trait representing the cartridge CHR bus (`$0000`–`$1FFF`) plus A12 edge hook.
pub trait ChrBus {
    /// Reads one byte from CHR address space (`addr & 0x1FFF`).
    fn chr_read(&mut self, addr: u16) -> u8;

    /// Writes one byte to CHR address space (`addr & 0x1FFF`).
    fn chr_write(&mut self, addr: u16, val: u8);

    /// Invoked whenever PPU address line A12 transitions `0 -> 1`.
    ///
    /// `ppu_dot_total` is the monotonic dot counter of [`crate::Ppu2C02`],
    /// allowing downstream mappers (e.g., MMC3) to apply low-pass filtering.
    fn on_a12_rising_edge(&mut self, _ppu_dot_total: u64) {}
}

/// Zero-allocation 8 KiB CHR-ROM / CHR-RAM backing store implementing [`ChrBus`].
///
/// Tracks both raw A12 rising edges and MMC3-filtered A12 rising edges
/// (edges preceded by at least [`MMC3_A12_LOW_FILTER_DOTS`] low dots).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlatChrRam {
    data: [u8; CHR_WINDOW_SIZE],
    writable: bool,
    a12_rising_edges: u64,
    filtered_a12_edges: u64,
    last_a12_dot: Option<u64>,
}

impl Default for FlatChrRam {
    fn default() -> Self {
        Self::new_chr_ram()
    }
}

impl FlatChrRam {
    /// Creates an all-zero writable 8 KiB CHR-RAM bank.
    pub fn new_chr_ram() -> Self {
        Self {
            data: [0u8; CHR_WINDOW_SIZE],
            writable: true,
            a12_rising_edges: 0,
            filtered_a12_edges: 0,
            last_a12_dot: None,
        }
    }

    /// Initializes a 8 KiB CHR bank from `bytes` (at most 8192 bytes; remaining
    /// trailing bytes are zero-filled).
    ///
    /// # Errors
    ///
    /// Returns [`PpuError::OutOfBounds`] if `bytes.len() > CHR_WINDOW_SIZE`.
    pub fn from_chr_slice(bytes: &[u8], writable: bool) -> Result<Self, PpuError> {
        if bytes.len() > CHR_WINDOW_SIZE {
            return Err(PpuError::OutOfBounds {
                index: bytes.len(),
                limit: CHR_WINDOW_SIZE,
            });
        }
        let mut ram = Self {
            data: [0u8; CHR_WINDOW_SIZE],
            writable,
            a12_rising_edges: 0,
            filtered_a12_edges: 0,
            last_a12_dot: None,
        };
        if let Some(dst) = ram.data.get_mut(..bytes.len()) {
            dst.copy_from_slice(bytes);
        }
        Ok(ram)
    }

    /// Reads one byte from CHR backing storage without mutating edge counters.
    pub fn chr_ram_read_byte(&self, addr: u16) -> u8 {
        self.data[(addr as usize) & (CHR_WINDOW_SIZE - 1)]
    }

    /// Writes one byte directly to CHR backing storage (honouring `writable`).
    pub fn chr_ram_write_byte(&mut self, addr: u16, val: u8) {
        if self.writable {
            self.data[(addr as usize) & (CHR_WINDOW_SIZE - 1)] = val;
        }
    }

    /// Returns whether writes via [`ChrBus::chr_write`] are accepted.
    pub const fn chr_ram_is_writable(&self) -> bool {
        self.writable
    }

    /// Total raw A12 rising-edge notifications observed.
    pub const fn chr_ram_a12_edge_count(&self) -> u64 {
        self.a12_rising_edges
    }

    /// Total MMC3-filtered A12 rising edges observed (`delta >= 9` PPU dots).
    pub const fn chr_ram_filtered_a12_count(&self) -> u64 {
        self.filtered_a12_edges
    }

    /// Resets A12 rising-edge telemetry counters.
    pub fn chr_ram_reset_edge_counts(&mut self) {
        self.a12_rising_edges = 0;
        self.filtered_a12_edges = 0;
        self.last_a12_dot = None;
    }

    /// Returns a read-only view of the 8 KiB CHR backing slice.
    pub fn chr_ram_bytes(&self) -> &[u8] {
        &self.data
    }
}

impl ChrBus for FlatChrRam {
    fn chr_read(&mut self, addr: u16) -> u8 {
        self.data[(addr as usize) & (CHR_WINDOW_SIZE - 1)]
    }

    fn chr_write(&mut self, addr: u16, val: u8) {
        if self.writable {
            self.data[(addr as usize) & (CHR_WINDOW_SIZE - 1)] = val;
        }
    }

    fn on_a12_rising_edge(&mut self, ppu_dot_total: u64) {
        self.a12_rising_edges = self.a12_rising_edges.saturating_add(1);
        let passes_filter = match self.last_a12_dot {
            None => true,
            Some(prev) => ppu_dot_total.saturating_sub(prev) >= MMC3_A12_LOW_FILTER_DOTS,
        };
        if passes_filter {
            self.filtered_a12_edges = self.filtered_a12_edges.saturating_add(1);
        }
        self.last_a12_dot = Some(ppu_dot_total);
    }
}
