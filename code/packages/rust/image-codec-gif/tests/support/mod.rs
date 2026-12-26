//! Helpers that build GIF files by hand, without the crate under test.
// Each test binary uses its own subset.
#![allow(dead_code)]

/// Seeded xorshift generator, so "random" tests are the same on every run.
pub struct Rng(u32);

impl Rng {
    pub fn new(seed: u32) -> Self {
        Rng(seed | 1)
    }

    pub fn below(&mut self, n: u32) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 % n
    }
}

/// Pack `(code, width)` pairs LSB-first.
pub fn pack(codes: &[(u16, u8)]) -> Vec<u8> {
    let (mut out, mut acc, mut bits) = (Vec::new(), 0u32, 0u8);
    for &(code, width) in codes {
        acc |= u32::from(code) << bits;
        bits += width;
        while bits >= 8 {
            out.push(acc as u8);
            acc >>= 8;
            bits -= 8;
        }
    }
    if bits > 0 {
        out.push(acc as u8);
    }
    out
}

/// Frame `data` as GIF sub-blocks, terminator included.
pub fn sub_blocks(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    for chunk in data.chunks(255) {
        out.push(chunk.len() as u8);
        out.extend_from_slice(chunk);
    }
    out.push(0);
    out
}

/// Header, screen descriptor and a gray global color table of `2^(field+1)`
/// entries (entry `i` is gray level `i`).
pub fn screen(width: u16, height: u16, field: u8) -> Vec<u8> {
    let mut out = b"GIF89a".to_vec();
    out.extend(width.to_le_bytes());
    out.extend(height.to_le_bytes());
    out.extend([0x80 | field, 0, 0]);
    out.extend((0..2u16 << field).flat_map(|v| [v as u8; 3]));
    out
}

/// An image descriptor followed by the LZW section.
pub fn image(width: u16, height: u16, packed: u8, min_code_size: u8, lzw: &[u8]) -> Vec<u8> {
    let mut out = vec![0x2C, 0, 0, 0, 0];
    out.extend(width.to_le_bytes());
    out.extend(height.to_le_bytes());
    out.extend([packed, min_code_size]);
    out.extend(sub_blocks(lzw));
    out
}

/// A complete single-image file with a 256-entry gray table.
pub fn gif(width: u16, height: u16, min_code_size: u8, lzw: &[u8]) -> Vec<u8> {
    let mut out = screen(width, height, 7);
    out.extend(image(width, height, 0, min_code_size, lzw));
    out.push(0x3B);
    out
}

/// A file with extensions, a local color table and interlacing.
pub fn featureful() -> Vec<u8> {
    let mut file = screen(2, 2, 1);
    file.extend([0x21, 0xFE]);
    file.extend(sub_blocks(b"comment"));
    // GCE: index 0 is transparent.
    file.extend([0x21, 0xF9, 4, 1, 0, 0, 0, 0]);
    let lzw = pack(&[(4, 3), (0, 3), (1, 3), (1, 3), (0, 4), (5, 4)]);
    let mut frame = image(2, 2, 0xC0, 2, &lzw); // local table of 2, interlaced
    frame.splice(10..10, [10, 10, 10, 20, 20, 20]);
    file.extend(frame);
    file.push(0x3B);
    file
}

/// Three-bit codes, packed (minimum code size 2: CLEAR = 4, EOI = 5).
pub fn codes(list: &[u16]) -> Vec<u8> {
    let list: Vec<(u16, u8)> = list.iter().map(|&c| (c, 3)).collect();
    pack(&list)
}

/// Screen, one frame at `at` and the trailer. The table has two entries:
/// black (0, 0, 0) and (1, 1, 1).
pub fn file(screen_size: (u16, u16), at: (u16, u16), size: (u16, u16), list: &[u16]) -> Vec<u8> {
    let mut out = screen(screen_size.0, screen_size.1, 0);
    let mut frame = image(size.0, size.1, 0, 2, &codes(list));
    frame[1..3].copy_from_slice(&at.0.to_le_bytes());
    frame[3..5].copy_from_slice(&at.1.to_le_bytes());
    out.extend(frame);
    out.push(0x3B);
    out
}
