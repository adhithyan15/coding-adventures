//! A GIF hand assembler for exact-answer cases.
//!
//! An LZW *compressor* is not needed to write a valid GIF. If every pixel is
//! sent as a literal and the table is cleared before it can grow past the
//! starting code width, every code has the same width and the file's pixels
//! are exactly the indices you put in, by construction from GIF89a:
//!
//! ```text
//! min code size m = 2 ... 8      clear = 2^m      end = clear + 1
//! emit:  clear, p0, p1, ... p(clear-3), clear, p(clear-2), ... end
//!        └── at most clear-2 literals between clears, so the
//!            table never reaches 2^(m+1) and width stays m+1
//! ```
//!
//! No code of ours is shared with the codec under test.

/// Why a picture cannot be assembled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssembleError {
    /// A side is zero.
    Empty,
    /// The palette does not have 2 to 256 entries.
    Palette,
    /// `indices.len()` is not `width * height`.
    Length,
    /// An index points past the palette.
    Index,
}

impl std::fmt::Display for AssembleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Empty => "a side is zero",
            Self::Palette => "palette must have 2 to 256 colours",
            Self::Length => "index count does not match the size",
            Self::Index => "index past the palette",
        })
    }
}

impl std::error::Error for AssembleError {}

/// Writes a one-frame GIF89a with a global palette.
pub fn assemble(
    width: u16,
    height: u16,
    palette: &[[u8; 3]],
    indices: &[u8],
) -> Result<Vec<u8>, AssembleError> {
    if width == 0 || height == 0 {
        return Err(AssembleError::Empty);
    }
    if !(2..=256).contains(&palette.len()) {
        return Err(AssembleError::Palette);
    }
    if usize::try_from(u32::from(width).saturating_mul(u32::from(height))).ok()
        != Some(indices.len())
    {
        return Err(AssembleError::Length);
    }
    if indices.iter().any(|&i| usize::from(i) >= palette.len()) {
        return Err(AssembleError::Index);
    }
    // The table size is the next power of two, at least 2.
    let bits = palette.len().next_power_of_two().trailing_zeros().max(1);
    let min_code_size = bits.max(2);

    let mut out = b"GIF89a".to_vec();
    out.extend(width.to_le_bytes());
    out.extend(height.to_le_bytes());
    // Global table present, 8-bit resolution, size field = bits - 1.
    let size_field = u8::try_from(bits.saturating_sub(1)).unwrap_or(7);
    out.extend([0x80 | 0x70 | size_field, 0, 0]);
    for entry in 0..(1usize << bits) {
        out.extend(palette.get(entry).copied().unwrap_or_default());
    }
    out.push(0x2C);
    out.extend([0, 0, 0, 0]);
    out.extend(width.to_le_bytes());
    out.extend(height.to_le_bytes());
    out.push(0);
    out.push(u8::try_from(min_code_size).unwrap_or(8));

    let clear = 1u32 << min_code_size;
    let code_width = min_code_size.saturating_add(1);
    let run = usize::try_from(clear.saturating_sub(2)).unwrap_or(1).max(1);
    let mut data = Vec::new();
    let (mut accumulator, mut held) = (0u32, 0u32);
    let mut emit = |code: u32| {
        accumulator |= code << held;
        held = held.saturating_add(code_width);
        while held >= 8 {
            let [byte, ..] = accumulator.to_le_bytes();
            data.push(byte);
            accumulator >>= 8;
            held = held.saturating_sub(8);
        }
    };
    for chunk in indices.chunks(run) {
        emit(clear);
        for &index in chunk {
            emit(u32::from(index));
        }
    }
    emit(clear.saturating_add(1));
    // Seven zero bits push the last partial byte out. Whole zero bytes after
    // the end code are ignored by every decoder.
    let mut padding = 0u32;
    while padding < 7 {
        emit(0);
        padding = padding.saturating_add(code_width);
    }

    for block in data.chunks(255) {
        out.push(u8::try_from(block.len()).unwrap_or(255));
        out.extend_from_slice(block);
    }
    out.extend([0, 0x3B]);
    Ok(out)
}
