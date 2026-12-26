//! GIF-variant LZW encoder and decoder.
//!
//! GIF uses a specific flavour of LZW that differs from the generic CMP03
//! encoding in two important ways:
//!
//! 1. **Configurable minimum code size**: regular LZW always starts at 9-bit
//!    codes (CLEAR=256, first dynamic code=258). GIF parameterises this with
//!    `lzw_minimum_code_size` (range 2–8), so a 4-colour image uses 2-bit
//!    initial indices and a 256-colour image uses 8-bit ones. This means
//!    CLEAR_CODE = 2^lzw_minimum_code_size and initial code width =
//!    lzw_minimum_code_size + 1 bits.
//!
//! 2. **Sub-block framing**: GIF packs the raw bit stream inside sub-blocks
//!    of at most 255 bytes each, prefixed by a 1-byte length. A zero-length
//!    sub-block terminates the data.
//!
//! The bit-packing convention (LSB-first within each byte) is the same as the
//! CMP03 `lzw` crate, so we can share the intuition but not the code.
//!
//! # Code table
//!
//! Entries in the code table are stored as byte vectors. In practice we use
//! the "first byte + extension" trick: to reconstruct a code's byte sequence
//! during decode we only need to store the *first byte* and a *parent code*,
//! then walk the parent chain. This avoids allocating a `Vec<u8>` per entry.
//!
//! Max code table size: 4096 (= 2^12). When the table is full at the next
//! mismatch, the encoder emits a CLEAR and resets.
//!
//! # Code width (IC07 §7.4)
//!
//! The *decoder's* table defines how wide every code is: with `next_code` its
//! next free slot before a read, the code is `min(12, bit_length(next_code))`
//! bits.  The decoder therefore widens when `next_code` **reaches**
//! `1 << code_size`.  The encoder adds each entry one code earlier than the
//! decoder can, so it widens when its own `next_code` **exceeds**
//! `1 << code_size`.  For `lzw_minimum_code_size = 2`:
//!
//! ```text
//! code after CLEAR     1   2   3   4   5  ...  11  12
//! decoder next_code    6   6   7   8   9  ...  15  16
//! width in bits        3   3   3   4   4  ...   4   5
//! ```

use std::collections::BTreeMap;

use crate::error::LzwError;

// ── Constants ─────────────────────────────────────────────────────────────────

/// Maximum number of entries in the GIF LZW code table.
/// Codes are at most 12 bits wide.
const MAX_TABLE_SIZE: u16 = 4096;

/// Codes are never wider than this.
const MAX_CODE_SIZE: u8 = 12;

// ── Code-width rule ───────────────────────────────────────────────────────────

/// Decoder side: after adding an entry, must the code width grow?
///
/// `next_code` is the decoder's next free slot. `1 << code_size` is the first
/// value that `code_size` bits cannot express, so reaching it means the next
/// code is one bit wider. The encoder asks the same question once, before EOI,
/// because by then the decoder has caught up with it.
fn decoder_widens(next_code: u16, code_size: u8) -> bool {
    code_size < MAX_CODE_SIZE && next_code >= 1u16.wrapping_shl(u32::from(code_size))
}

/// Encoder side: after adding an entry, must the code width grow?
///
/// The encoder is one entry ahead of the decoder, so its threshold is one
/// higher than [`decoder_widens`].
fn encoder_widens(next_code: u16, code_size: u8) -> bool {
    code_size < MAX_CODE_SIZE && next_code > 1u16.wrapping_shl(u32::from(code_size))
}

/// Where the encoder sends its codes: a bit stream in production, a recorder
/// in the tests that check the width of every single code.
trait CodeSink {
    fn write(&mut self, code: u16, width: u8);
}

// ── Bit writer (LSB-first, byte-buffered) ─────────────────────────────────────

/// Collects variable-width codes into a flat byte vector, LSB-first.
///
/// GIF codes are packed LSB-first: the first code occupies the lowest bits of
/// byte 0, spilling into byte 1 if needed, etc.
struct BitWriter {
    buf: Vec<u8>,
    /// Set to the size refused once the buffer can no longer grow.
    refused: Option<usize>,
    /// Accumulator for the current byte-in-progress.
    acc: u32,
    /// Number of valid bits in `acc` (0..32).
    bits: u8,
}

impl BitWriter {
    fn new() -> Self {
        BitWriter {
            buf: Vec::new(),
            refused: None,
            acc: 0,
            bits: 0,
        }
    }

    /// Flush any remaining bits (padding with zeros) and return the byte stream.
    ///
    /// # Errors
    ///
    /// The number of bytes the allocator refused to hold.
    fn finish(mut self) -> Result<Vec<u8>, usize> {
        if self.bits > 0 {
            self.push(low_byte(self.acc));
        }
        match self.refused {
            Some(bytes) => Err(bytes),
            None => Ok(self.buf),
        }
    }

    /// Append one byte, growing fallibly (CWE-789).
    fn push(&mut self, byte: u8) {
        if self.refused.is_some() {
            return;
        }
        if self.buf.try_reserve(1).is_ok() {
            self.buf.push(byte);
        } else {
            self.refused = Some(self.buf.len().saturating_add(1));
        }
    }
}

impl CodeSink for BitWriter {
    /// Push `width` low-order bits of `code`.
    fn write(&mut self, code: u16, width: u8) {
        // Append bits LSB-first into the accumulator.
        self.acc |= u32::from(code).wrapping_shl(u32::from(self.bits));
        self.bits = self.bits.saturating_add(width);
        // Flush complete bytes.
        while self.bits >= 8 {
            self.push(low_byte(self.acc));
            self.acc >>= 8;
            self.bits = self.bits.saturating_sub(8);
        }
    }
}

/// The least significant byte.
fn low_byte(value: u32) -> u8 {
    let [byte, ..] = value.to_le_bytes();
    byte
}

// ── Bit reader (LSB-first, byte-buffered) ──────────────────────────────────────

/// Reads variable-width codes from a flat byte slice, LSB-first.
///
/// The reader works directly on the concatenated sub-block data; sub-block
/// framing is removed by the caller before construction.
pub struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
    acc: u32,
    bits: u8,
}

impl<'a> BitReader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        BitReader {
            data,
            pos: 0,
            acc: 0,
            bits: 0,
        }
    }

    /// Read the next `width` bits as a u16.
    ///
    /// `None` once fewer than `width` bits remain: a code cut in half is not
    /// a code, and padding it with zeros would invent pixels (CWE-20).
    pub fn read(&mut self, width: u8) -> Option<u16> {
        // Refill accumulator until we have enough bits.
        while self.bits < width {
            let byte = *self.data.get(self.pos)?;
            self.acc |= u32::from(byte).wrapping_shl(u32::from(self.bits));
            self.bits = self.bits.saturating_add(8);
            self.pos = self.pos.saturating_add(1);
        }
        // Widths are at most 12, so the masked value fits.
        debug_assert!(width <= MAX_CODE_SIZE);
        let mask = 1u32.wrapping_shl(u32::from(width)).wrapping_sub(1);
        let val = u16::try_from(self.acc & mask).unwrap_or(u16::MAX);
        self.acc >>= width;
        self.bits = self.bits.saturating_sub(width);
        Some(val)
    }
}

// ── Encoder ───────────────────────────────────────────────────────────────────

/// Wrap a flat byte stream into GIF sub-blocks (≤ 255 bytes each).
///
/// Each sub-block is prefixed by its 1-byte length. A terminator block (length
/// 0x00) follows at the end.
///
/// `head` is written first.
fn to_sub_blocks(head: u8, data: &[u8]) -> Result<Vec<u8>, usize> {
    // `head`, the data, one length byte per 255 of it and the terminator.
    let size = data
        .len()
        .saturating_add(data.len().div_ceil(255))
        .saturating_add(2);
    let mut out = Vec::new();
    out.try_reserve_exact(size).map_err(|_| size)?;
    out.push(head);
    for chunk in data.chunks(255) {
        debug_assert!(chunk.len() <= 255);
        out.push(u8::try_from(chunk.len()).unwrap_or(u8::MAX));
        out.extend_from_slice(chunk);
    }
    out.push(0x00); // terminator
    Ok(out)
}

/// Encode `pixels` (palette indices) using GIF-variant LZW.
///
/// Returns the full image-data section: one byte for `lzw_minimum_code_size`,
/// followed by sub-blocks.
///
/// # Arguments
/// - `pixels`: flat slice of palette indices (row-major)
/// - `min_code_size`: `lzw_minimum_code_size` (2–8)
///
/// The code table is bounded at 4096 entries; the buffers that follow the
/// image's size grow fallibly.
///
/// # Errors
///
/// The number of bytes the allocator refused to hold.
pub fn encode(pixels: &[u8], min_code_size: u8) -> Result<Vec<u8>, usize> {
    let mut bw = BitWriter::new();
    encode_codes(pixels, min_code_size, &mut bw);
    let raw = bw.finish()?;
    to_sub_blocks(min_code_size, &raw)
}

/// The LZW half of [`encode`]: turn `pixels` into codes and their widths.
fn encode_codes(pixels: &[u8], min_code_size: u8, sink: &mut dyn CodeSink) {
    let clear_code = 1u16.wrapping_shl(u32::from(min_code_size));
    let eoi_code = clear_code.saturating_add(1);
    let first_dynamic = eoi_code.saturating_add(1);

    // Code table: each entry is (parent_code: Option<u16>, byte: u8).
    // We only need to find whether (current_string + next_byte) is in the table.
    // A BTreeMap keyed by (parent_code, byte) → code: its behaviour depends on
    // the keys alone, so nothing ambient (a hash seed) enters the codec.
    let mut table: BTreeMap<(u16, u8), u16> = BTreeMap::new();

    let mut next_code = first_dynamic;
    let mut code_size = min_code_size.saturating_add(1);

    // Emit initial CLEAR.
    sink.write(clear_code, code_size);

    let Some((&first, rest)) = pixels.split_first() else {
        sink.write(eoi_code, code_size);
        return;
    };

    let mut prev_code = u16::from(first); // first code = first pixel index

    for &byte in rest {
        let key = (prev_code, byte);
        if let Some(&code) = table.get(&key) {
            // Current string + byte is in the table.
            prev_code = code;
        } else {
            // Emit prev_code; add the new string to the table.
            sink.write(prev_code, code_size);

            if next_code < MAX_TABLE_SIZE {
                table.insert(key, next_code);
                next_code = next_code.saturating_add(1);
                if encoder_widens(next_code, code_size) {
                    code_size = code_size.saturating_add(1);
                }
            } else {
                // Table full: emit CLEAR and reset.
                sink.write(clear_code, code_size);
                table.clear();
                next_code = first_dynamic;
                code_size = min_code_size.saturating_add(1);
            }

            prev_code = u16::from(byte);
        }
    }

    // Emit the final code.
    sink.write(prev_code, code_size);
    // We add no entry for it, but the decoder does when it reads it, so EOI
    // may need one bit more than the code before it.  (If this was the only
    // code since CLEAR the decoder adds nothing, and `next_code` is still
    // `first_dynamic`, which never triggers.)
    if decoder_widens(next_code, code_size) {
        code_size = code_size.saturating_add(1);
    }
    sink.write(eoi_code, code_size);
}

// ── Decoder ───────────────────────────────────────────────────────────────────

/// One code's string, stored as its last byte and the code for the rest.
#[derive(Clone, Copy, Default)]
struct Entry {
    parent: u16,
    suffix: u8,
    first: u8,
    length: usize,
}

/// Decode GIF image data into a flat vector of palette indices, and count the
/// codes read.
///
/// `raw` is the image's sub-block data with the framing removed, and
/// `min_code_size` the byte that preceded it.
///
/// `max_output` caps the number of decoded bytes to prevent decompression-bomb
/// attacks.  Pass `width * height` (the declared pixel count) from the caller;
/// any stream that would expand beyond this returns `Err` before the excess is
/// written. Strings are rebuilt into the output in place, walking the parent
/// chain in a loop: no recursion and no per-code allocation.
pub fn decode(min_code_size: u8, raw: &[u8], max_output: usize) -> Result<(Vec<u8>, u64), LzwError> {
    if !(2..=8).contains(&min_code_size) {
        return Err(LzwError::MinimumCodeSize(min_code_size));
    }

    let clear_code = 1u16.wrapping_shl(u32::from(min_code_size));
    let eoi_code = clear_code.saturating_add(1);
    let first_dynamic = eoi_code.saturating_add(1);

    // Codes 0..clear_code are literals; clear_code and eoi_code are special.
    // On the heap: 64 KiB would not fit a small thread stack.
    let mut table = vec![Entry::default(); 4096];
    for (byte, entry) in (0..=u8::MAX).zip(table.iter_mut()) {
        *entry = Entry {
            parent: 0,
            suffix: byte,
            first: byte,
            length: 1,
        };
    }
    // Every code looked up is a literal or was added since the last CLEAR.
    let entry = |table: &[Entry], code: u16| {
        let found = table.get(usize::from(code)).copied();
        debug_assert!(found.is_some_and(|e| e.length > 0), "no string for {code}");
        found.ok_or(LzwError::Internal {
            invariant: "a looked-up code is inside the table",
        })
    };

    let mut next_code = first_dynamic;
    let mut code_size = min_code_size.saturating_add(1);

    let mut br = BitReader::new(raw);
    let mut output: Vec<u8> = Vec::new();

    // Read and discard the first CLEAR code (required by GIF spec).
    let first = br.read(code_size).ok_or(LzwError::Truncated)?;
    if first != clear_code {
        return Err(LzwError::FirstNotClear {
            clear: clear_code,
            got: first,
        });
    }
    let mut codes: u64 = 1;

    // The last data code since CLEAR, or `None` right after a CLEAR, when
    // the next code starts a fresh run.
    let mut previous: Option<u16> = None;

    // A stream that simply stops (no EOI) ends the loop too.
    while let Some(code) = br.read(code_size) {
        codes = codes.saturating_add(1);
        if code == eoi_code {
            break;
        }

        if code == clear_code {
            // Reset table and code-width back to the initial state. A CLEAR
            // that follows a CLEAR resets an empty table again: harmless, and
            // other decoders accept it (IC07 §7.5.1).
            next_code = first_dynamic;
            code_size = min_code_size.saturating_add(1);
            previous = None;
            continue;
        }

        match previous {
            // First code of a run: the table holds only literals, and there is
            // no previous string to extend, so nothing is added.
            None if code >= clear_code => {
                return Err(LzwError::NotLiteral {
                    code,
                    clear: clear_code,
                });
            }
            Some(_) if code > next_code => {
                return Err(LzwError::InvalidCode { code, next_code });
            }
            _ => {}
        }

        // The "KwKwK" case: the code is the entry about to be added, whose
        // string is the previous one followed by its own first byte.
        let pending = previous.filter(|_| code == next_code);
        let (mut walk, length, first_of_entry) = match pending {
            Some(prev) => {
                let e = entry(&table, prev)?;
                (prev, e.length.saturating_add(1), e.first)
            }
            None => {
                let e = entry(&table, code)?;
                (code, e.length, e.first)
            }
        };

        let end = output
            .len()
            .checked_add(length)
            .filter(|&end| end <= max_output)
            .ok_or(LzwError::OutputTooLarge)?;
        let start = output.len();
        output
            .try_reserve(length)
            .map_err(|_| LzwError::OutOfMemory { bytes: end })?;
        output.resize(end, 0);
        let mut slots = output
            .get_mut(start..)
            .ok_or(LzwError::Internal {
                invariant: "the output was just extended",
            })?
            .iter_mut()
            .rev();
        if pending.is_some() {
            if let Some(last) = slots.next() {
                *last = first_of_entry;
            }
        }
        for slot in slots {
            let e = entry(&table, walk)?;
            *slot = e.suffix;
            walk = e.parent;
        }

        // Add new entry to the table: string(previous) + first_byte(current).
        // When the table is full we stop adding but keep decoding.
        if let Some(prev) = previous {
            let e = entry(&table, prev)?;
            if let Some(free) = table.get_mut(usize::from(next_code)) {
                *free = Entry {
                    parent: prev,
                    suffix: first_of_entry,
                    first: e.first,
                    length: e.length.saturating_add(1),
                };
                next_code = next_code.saturating_add(1);
                if decoder_widens(next_code, code_size) {
                    code_size = code_size.saturating_add(1);
                }
            }
        }

        previous = Some(code);
    }

    Ok((output, codes))
}

// ── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    /// Strip the framing [`encode`] adds and decode what is left.
    fn decode_section(section: &[u8], max_output: usize) -> Result<Vec<u8>, LzwError> {
        let mut raw = Vec::new();
        let mut pos = 1;
        while section[pos] != 0 {
            let len = usize::from(section[pos]);
            raw.extend_from_slice(&section[pos + 1..pos + 1 + len]);
            pos += 1 + len;
        }
        assert_eq!(pos + 1, section.len(), "bytes after the terminator");
        decode(section[0], &raw, max_output).map(|(pixels, _)| pixels)
    }

    fn round_trip(pixels: &[u8], min_code_size: u8) {
        let encoded = encode(pixels, min_code_size).unwrap();
        // usize::MAX used in tests — test data is not adversarial.
        let decoded = decode_section(&encoded, usize::MAX).expect("decode failed");
        assert_eq!(
            decoded, pixels,
            "round-trip failed for min_code_size={}",
            min_code_size
        );
    }

    #[test]
    fn round_trip_empty() {
        round_trip(&[], 2);
    }

    #[test]
    fn round_trip_single_pixel() {
        round_trip(&[0], 2);
        round_trip(&[3], 2);
    }

    #[test]
    fn round_trip_solid_color() {
        // Pixel value must be < clear_code (2^mcs = 4 for mcs=2).
        // Values 4 (CLEAR) and 5 (EOI) are reserved, so use 3.
        let pixels = vec![3u8; 64];
        round_trip(&pixels, 2);
    }

    #[test]
    fn round_trip_2color() {
        let pixels: Vec<u8> = (0u8..64).map(|i| i % 2).collect();
        round_trip(&pixels, 2);
    }

    #[test]
    fn round_trip_256color() {
        let pixels: Vec<u8> = (0u8..=255).collect();
        round_trip(&pixels, 8);
    }

    #[test]
    fn round_trip_rle_pattern() {
        // Long run of the same color — LZW should compress well.
        let pixels = vec![42u8; 1024];
        round_trip(&pixels, 8);
    }

    #[test]
    fn round_trip_gradient() {
        let pixels: Vec<u8> = (0u8..128).collect();
        round_trip(&pixels, 7);
    }

    #[test]
    fn round_trip_all_min_code_sizes() {
        let pixels = vec![0u8, 1, 0, 1, 0];
        for mcs in 2u8..=8 {
            round_trip(&pixels, mcs);
        }
    }

    #[test]
    fn encoded_starts_with_min_code_size() {
        let encoded = encode(&[0, 1, 0], 4).unwrap();
        assert_eq!(encoded[0], 4, "first byte must be lzw_minimum_code_size");
    }

    #[test]
    fn sub_block_framing_max_255() {
        // Each sub-block must be at most 255 bytes.
        let pixels = vec![0u8; 10000];
        let encoded = encode(&pixels, 8).unwrap();
        let mut pos = 1; // skip min_code_size byte
        while pos < encoded.len() {
            let len = encoded[pos] as usize;
            if len == 0 {
                break;
            }
            assert!(len <= 255, "sub-block length {} > 255", len);
            pos += 1 + len;
        }
    }

    #[test]
    fn decode_bad_min_code_size() {
        for bad in [0, 1, 9, 255] {
            let got = decode(bad, &[0], usize::MAX);
            assert_eq!(got, Err(LzwError::MinimumCodeSize(bad)));
        }
    }

    #[test]
    fn decode_empty_data() {
        assert_eq!(decode(2, &[], usize::MAX), Err(LzwError::Truncated));
    }

    #[test]
    fn a_partial_final_code_is_not_read() {
        // CLEAR (4) and literal 1, then two bits of a third code.
        assert_eq!(decode(2, &[0x0C], usize::MAX), Ok((vec![1], 2)));
        let mut reader = BitReader::new(&[0xFF]);
        assert_eq!(reader.read(5), Some(31));
        assert_eq!(reader.read(5), None);
    }

    #[test]
    fn decode_rejects_output_beyond_limit() {
        // Encode a long RLE sequence then try to decode with a tiny limit.
        let pixels = vec![0u8; 512];
        let encoded = encode(&pixels, 8).unwrap();
        // Limit of 10 is well below 512 — must fail.
        assert!(decode_section(&encoded, 10).is_err());
        // Limit of 512 must succeed.
        assert!(decode_section(&encoded, 512).is_ok());
    }

    #[test]
    fn sub_blocks_are_length_prefixed_and_terminated() {
        let data: Vec<u8> = (0..300u32).map(|i| i as u8).collect();
        let blocks = to_sub_blocks(255, &data).unwrap();
        assert_eq!(blocks[0], 255);
        let blocks = &blocks[1..];
        assert_eq!(blocks[0], 255);
        assert_eq!(&blocks[1..256], &data[..255]);
        assert_eq!(blocks[256], 45);
        assert_eq!(&blocks[257..302], &data[255..]);
        assert_eq!(blocks[302..], [0]);
    }

    #[test]
    fn code_size_grows_at_threshold() {
        // With min_code_size=2, initial code_size=3 (8 codes fit).
        // After 5 dynamic entries (4096=max, but first grow happens earlier),
        // verify we can still round-trip.
        let pixels: Vec<u8> = (0u8..30).map(|i| i % 4).collect();
        round_trip(&pixels, 2);
    }

    /// IC07 §7.4 as a closed formula: the width of the code read while the
    /// decoder's next free slot is `next_code`.
    fn reference_width(next_code: u32) -> u8 {
        (32 - next_code.leading_zeros()).min(12) as u8
    }

    /// A [`CodeSink`] that keeps what it was given.
    struct Recorder(Vec<(u16, u8)>);

    impl CodeSink for Recorder {
        fn write(&mut self, code: u16, width: u8) {
            self.0.push((code, width));
        }
    }

    /// Check every width in `codes` against the reference formula and return
    /// the number of CLEARs. Code `k` after a CLEAR (from 1) is read while the
    /// decoder's next free slot is `first_dynamic + max(0, k - 2)`, capped at
    /// 4096.
    fn assert_reference_widths(codes: &[(u16, u8)], min_code_size: u8) -> usize {
        let clear = 1u16 << min_code_size;
        let first_dynamic = u32::from(clear) + 2;
        let mut k = 0u32;
        let mut clears = 0;
        for (index, &(code, width)) in codes.iter().enumerate() {
            k += 1;
            let next_code = (first_dynamic + k.saturating_sub(2)).min(4096);
            assert_eq!(
                width,
                reference_width(next_code),
                "mcs {min_code_size}, code #{index} (k={k})"
            );
            if code == clear {
                k = 0;
                clears += 1;
            }
        }
        clears
    }

    /// Seeded xorshift: the same "random" images on every run and platform.
    fn noise(seed: u32, len: usize, levels: u32) -> Vec<u8> {
        let mut x = seed | 1;
        (0..len)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                (x % levels) as u8
            })
            .collect()
    }

    #[test]
    fn every_emitted_code_has_the_reference_width() {
        let mut filled = [false; 9];
        for mcs in 2u8..=8 {
            // Every length up to 700 visits each early boundary with many
            // different final codes, including the ones where only EOI widens.
            for len in (0..700).chain([1_000, 3_000, 9_000, 30_000]) {
                for levels in [2, 1u32 << mcs] {
                    let pixels = noise(len as u32 * 31 + u32::from(mcs), len, levels);
                    let mut recorder = Recorder(Vec::new());
                    encode_codes(&pixels, mcs, &mut recorder);
                    let clears = assert_reference_widths(&recorder.0, mcs);
                    filled[usize::from(mcs)] |= clears > 1;
                }
            }
        }
        assert!(filled[2..].iter().all(|&f| f), "table never filled: {filled:?}");
    }

    /// The whole state space of both width rules, checked exhaustively.
    ///
    /// A SAT solver would have to reason about a transcription of these two
    /// functions; the space is small enough (7 code sizes, under 4096 table
    /// states each) to run the functions themselves over all of it, which is
    /// the stronger check.
    #[test]
    fn width_rules_match_the_formula_in_every_state() {
        for mcs in 2u8..=8 {
            let first_dynamic = (1u16 << mcs) + 2;
            let (mut encoder, mut decoder) = (mcs + 1, mcs + 1);
            // Each step, the adding side's next_code becomes `n`.
            for n in first_dynamic + 1..=MAX_TABLE_SIZE {
                // Decoder: the next code is read with its next_code at `n`.
                decoder += u8::from(decoder_widens(n, decoder));
                assert_eq!(decoder, reference_width(n.into()), "decoder, mcs {mcs}, n {n}");
                // Encoder: the next code it writes is read at `n - 1`.
                encoder += u8::from(encoder_widens(n, encoder));
                let expected = reference_width(u32::from(n) - 1);
                assert_eq!(encoder, expected, "encoder, mcs {mcs}, n {n}");
                // EOI: if the stream ends after that code, EOI is read at `n`.
                let eoi = encoder + u8::from(decoder_widens(n, encoder));
                assert_eq!(eoi, reference_width(n.into()), "EOI, mcs {mcs}, n {n}");
            }
        }
    }
}
