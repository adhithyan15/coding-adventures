//! # `ShaderImage`: a shader of at most 16 bytes, and the ROM image rotation
//!
//! A shader is *straight-line* code of at most 16 one-byte instructions (spec section 4.3):
//! the ROM address is the 4-bit slot number, so a 17th byte has no address and
//! [`ShaderImage::new`] refuses it.
//!
//! ## Why the ROM image is rotated by one (spec section 3.3)
//!
//! The chip *registers* the byte on `rom_data` into `ir` at every rising edge and executes
//! `ir` on the next clock. So the byte executed in slot `t` must be on the pins during clock
//! `t - 1`. The default design puts `rom_addr = t` on the pins, so the byte at address `a`
//! must be the byte of slot `(a + 1) mod 16`:
//!
//! ```text
//!   slot:      0    1    2   ...  14   15           (what the shader means)
//!   byte:     b0   b1   b2   ...  b14  b15
//!
//!   address:   0    1    2   ...  14   15           (what the ROM holds)
//!   rom:      b1   b2   b3   ...  b15  b0           rom[a] = slot[(a + 1) mod 16]
//! ```
//!
//! The image is padded with `0x00` (`MOV r0,r0`, a true no-op) up to 16 bytes, so the
//! rotation always moves a full 16-byte ring.

use crate::error::ImageError;
use crate::opcodes::SLOTS;

/// A shader: the bytes of slots `0..len`, the rest being `0x00` padding.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ShaderImage {
    slots: [u8; SLOTS],
    len: usize,
}

impl ShaderImage {
    /// A shader of these bytes (slot `i` is `bytes[i]`). More than 16 bytes is refused.
    pub fn new(bytes: &[u8]) -> Result<ShaderImage, ImageError> {
        if bytes.len() > SLOTS {
            return Err(ImageError::TooLong { bytes: bytes.len() });
        }
        let mut slots = [0u8; SLOTS];
        slots[..bytes.len()].copy_from_slice(bytes);
        Ok(ShaderImage {
            slots,
            len: bytes.len(),
        })
    }

    /// The number of bytes the author wrote (before padding).
    pub fn len(&self) -> usize {
        self.len
    }

    /// True for the empty shader (sixteen no-ops).
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// The byte executed in slot `t` (`t` is taken modulo 16, as the 4-bit counter wraps).
    pub fn slot(&self, t: usize) -> u8 {
        self.slots[t % SLOTS]
    }

    /// All 16 slot bytes, padded with `0x00`: the natural (unrotated) image.
    pub fn slots(&self) -> [u8; SLOTS] {
        self.slots
    }

    /// The bytes the author wrote, without padding.
    pub fn written(&self) -> &[u8] {
        &self.slots[..self.len]
    }

    /// The 16 bytes to burn into the external ROM: `rom[a] = slot[(a + 1) mod 16]`.
    pub fn rom_image(&self) -> [u8; SLOTS] {
        let mut rom = [0u8; SLOTS];
        for (a, byte) in rom.iter_mut().enumerate() {
            *byte = self.slots[(a + 1) % SLOTS];
        }
        rom
    }

    /// The inverse of [`ShaderImage::rom_image`]: the shader a rotated ROM image runs. The
    /// length is recovered as the position after the last non-zero slot (0 for all zeros), so
    /// the round trip is exact **up to trailing `0x00` padding**: an image that ends in
    /// explicit zero bytes comes back with a shorter `len` (derived `Eq` compares `len`), but
    /// its `slots()` and `rom_image()` are identical.
    pub fn from_rom_image(rom: &[u8; SLOTS]) -> ShaderImage {
        let mut slots = [0u8; SLOTS];
        for (a, &byte) in rom.iter().enumerate() {
            slots[(a + 1) % SLOTS] = byte;
        }
        let len = slots.iter().rposition(|&b| b != 0).map_or(0, |p| p + 1);
        ShaderImage { slots, len }
    }

    /// The natural image as upper-case hex bytes separated by spaces, as in the golden table
    /// (`83 C3 E0 FF`): only the bytes the author wrote.
    pub fn hex(&self) -> String {
        self.written()
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect::<Vec<_>>()
            .join(" ")
    }
}
