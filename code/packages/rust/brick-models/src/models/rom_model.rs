//! # `rom-model`: a ROM as a function (the model of the `rom-cut`)
//!
//! The contract of a ROM cut (`brick-proofs/contracts/rom-cut.md`) says one thing about the memory
//! on the other side: **its answer is a function of the address**.  The simplest such thing is an
//! array, and that is all this model is:
//!
//! ```text
//!   words listed:   [ 3E, 07, 00, 76 ]          addr_w = 3, so there are 8 addresses
//!   addr    0   1   2   3   4   5   6   7
//!   word   3E  07  00  76  00  00  00  00       past the list reads 0
//! ```
//!
//! It is used to simulate a chip against a chosen image, and as the oracle of the `rom-image`
//! brick.  It says nothing about a real memory: that is what the assumption
//! `cut.rom.function-of-address` is for.

/// This model file and every other model file it imports, as `(name, text)`.
pub const FILES: &[(&str, &str)] = &[("rom_model.rs", include_str!("rom_model.rs"))];

/// The widest address.
pub const MAX_ADDR_W: u64 = 16;
/// The widest word.
pub const MAX_DATA_W: u64 = 16;

/// An attached ROM: `2^addr_w` words of `data_w` bits read as a function of the address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RomModel {
    addr_w: u64,
    data_w: u64,
    words: Vec<u64>,
}

impl RomModel {
    /// The ROM holding `words` from address 0 up.  Total: every out-of-range input is an `Err`.
    pub fn new(addr_w: u64, data_w: u64, words: &[u64]) -> Result<RomModel, String> {
        if !(1..=MAX_ADDR_W).contains(&addr_w) {
            return Err(format!("addr_w is 1 to {MAX_ADDR_W}"));
        }
        if !(1..=MAX_DATA_W).contains(&data_w) {
            return Err(format!("data_w is 1 to {MAX_DATA_W}"));
        }
        if words.len() > (1usize << addr_w) {
            return Err("the image is larger than the address space".to_string());
        }
        if words.iter().any(|&w| (w >> data_w) != 0) {
            return Err("a word does not fit the data width".to_string());
        }
        Ok(RomModel {
            addr_w,
            data_w,
            words: words.to_vec(),
        })
    }

    /// Address bits.
    pub fn addr_w(&self) -> u64 {
        self.addr_w
    }

    /// Word bits.
    pub fn data_w(&self) -> u64 {
        self.data_w
    }

    /// The word the memory answers at `addr`.  Only the low `addr_w` bits of `addr` exist, as on
    /// a real address bus.
    pub fn read(&self, addr: u64) -> u64 {
        let at = addr & ((1u64 << self.addr_w) - 1);
        self.words.get(at as usize).copied().unwrap_or(0)
    }

    /// How many words are listed before only zeros remain: the "programmed" part.
    pub fn programmed(&self) -> u64 {
        let zeros = self.words.iter().rev().take_while(|&&w| w == 0).count();
        (self.words.len() - zeros) as u64
    }
}
