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
    code_size < MAX_CODE_SIZE && next_code >= (1u16 << code_size)
}

/// Encoder side: after adding an entry, must the code width grow?
///
/// The encoder is one entry ahead of the decoder, so its threshold is one
/// higher than [`decoder_widens`].
fn encoder_widens(next_code: u16, code_size: u8) -> bool {
    code_size < MAX_CODE_SIZE && next_code > (1u16 << code_size)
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
    /// Accumulator for the current byte-in-progress.
    acc: u32,
    /// Number of valid bits in `acc` (0..32).
    bits: u8,
}

impl BitWriter {
    fn new() -> Self {
        BitWriter {
            buf: Vec::new(),
            acc: 0,
            bits: 0,
        }
    }

    /// Flush any remaining bits (padding with zeros) and return the byte stream.
    fn finish(mut self) -> Vec<u8> {
        if self.bits > 0 {
            self.buf.push((self.acc & 0xFF) as u8);
        }
        self.buf
    }
}

impl CodeSink for BitWriter {
    /// Push `width` low-order bits of `code`.
    fn write(&mut self, code: u16, width: u8) {
        // Append bits LSB-first into the accumulator.
        self.acc |= (code as u32) << self.bits;
        self.bits += width;
        // Flush complete bytes.
        while self.bits >= 8 {
            self.buf.push((self.acc & 0xFF) as u8);
            self.acc >>= 8;
            self.bits -= 8;
        }
    }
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

    /// Read the next `width` bits as a u16. Returns None if the stream ends.
    pub fn read(&mut self, width: u8) -> Option<u16> {
        // Refill accumulator until we have enough bits.
        while self.bits < width {
            if self.pos >= self.data.len() {
                // Allow reading from a partially empty stream (padding zeros).
                if self.bits == 0 {
                    return None;
                }
                // Pad with zeros.
                self.acc |= 0u32 << self.bits;
                self.bits = width; // pretend we have enough
                break;
            }
            self.acc |= (self.data[self.pos] as u32) << self.bits;
            self.bits += 8;
            self.pos += 1;
        }
        let val = (self.acc & ((1u32 << width) - 1)) as u16;
        self.acc >>= width;
        self.bits -= width;
        Some(val)
    }
}

// ── Encoder ───────────────────────────────────────────────────────────────────

/// Wrap a flat byte stream into GIF sub-blocks (≤ 255 bytes each).
///
/// Each sub-block is prefixed by its 1-byte length. A terminator block (length
/// 0x00) follows at the end.
fn to_sub_blocks(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    for chunk in data.chunks(255) {
        out.push(chunk.len() as u8);
        out.extend_from_slice(chunk);
    }
    out.push(0x00); // terminator
    out
}

/// Encode `pixels` (palette indices) using GIF-variant LZW.
///
/// Returns the full image-data section: one byte for `lzw_minimum_code_size`,
/// followed by sub-blocks.
///
/// # Arguments
/// - `pixels`: flat slice of palette indices (row-major)
/// - `min_code_size`: `lzw_minimum_code_size` (2–8)
pub fn encode(pixels: &[u8], min_code_size: u8) -> Vec<u8> {
    assert!(
        (2..=8).contains(&min_code_size),
        "lzw_minimum_code_size must be 2-8, got {}",
        min_code_size
    );

    let mut bw = BitWriter::new();
    encode_codes(pixels, min_code_size, &mut bw);
    let raw = bw.finish();
    let mut out = vec![min_code_size];
    out.extend(to_sub_blocks(&raw));
    out
}

/// The LZW half of [`encode`]: turn `pixels` into codes and their widths.
fn encode_codes(pixels: &[u8], min_code_size: u8, sink: &mut dyn CodeSink) {
    let clear_code = 1u16 << min_code_size;
    let eoi_code = clear_code + 1;
    let first_dynamic = eoi_code + 1;

    // Code table: each entry is (parent_code: Option<u16>, byte: u8).
    // We only need to find whether (current_string + next_byte) is in the table.
    // We use a HashMap keyed by (parent_code, byte) → code for fast lookup.
    let mut table: std::collections::HashMap<(u16, u8), u16> = std::collections::HashMap::new();

    let mut next_code = first_dynamic;
    let mut code_size = min_code_size + 1;

    // Emit initial CLEAR.
    sink.write(clear_code, code_size);

    if pixels.is_empty() {
        sink.write(eoi_code, code_size);
        return;
    }

    let mut prev_code = pixels[0] as u16; // first code = first pixel index

    for &byte in &pixels[1..] {
        let key = (prev_code, byte);
        if let Some(&code) = table.get(&key) {
            // Current string + byte is in the table.
            prev_code = code;
        } else {
            // Emit prev_code; add the new string to the table.
            sink.write(prev_code, code_size);

            if next_code < MAX_TABLE_SIZE {
                table.insert(key, next_code);
                next_code += 1;
                if encoder_widens(next_code, code_size) {
                    code_size += 1;
                }
            } else {
                // Table full: emit CLEAR and reset.
                sink.write(clear_code, code_size);
                table.clear();
                next_code = first_dynamic;
                code_size = min_code_size + 1;
            }

            prev_code = byte as u16;
        }
    }

    // Emit the final code.
    sink.write(prev_code, code_size);
    // We add no entry for it, but the decoder does when it reads it, so EOI
    // may need one bit more than the code before it.  (If this was the only
    // code since CLEAR the decoder adds nothing, and `next_code` is still
    // `first_dynamic`, which never triggers.)
    if decoder_widens(next_code, code_size) {
        code_size += 1;
    }
    sink.write(eoi_code, code_size);
}

// ── Decoder ───────────────────────────────────────────────────────────────────

/// Decode GIF image data into a flat vector of palette indices.
///
/// `data` should be the raw image-data section starting with the
/// `lzw_minimum_code_size` byte, followed by sub-blocks.
///
/// `max_output` caps the number of decoded bytes to prevent decompression-bomb
/// attacks.  Pass `width * height` (the declared pixel count) from the caller;
/// any stream that expands beyond this returns `Err`.
///
/// Returns `Err` on invalid input.
pub fn decode(data: &[u8], max_output: usize) -> Result<Vec<u8>, String> {
    if data.is_empty() {
        return Err("GIF LZW: empty data".into());
    }
    let min_code_size = data[0];
    if !(2..=8).contains(&min_code_size) {
        return Err(format!(
            "GIF LZW: invalid lzw_minimum_code_size {} (expected 2-8)",
            min_code_size
        ));
    }

    // Read sub-blocks into a flat byte buffer.
    let raw = read_sub_blocks(&data[1..])?;

    let clear_code = 1u16 << min_code_size;
    let eoi_code = clear_code + 1;
    let first_dynamic = eoi_code + 1;

    // Code table stored as (parent: u16, byte: u8). Index = code number.
    // Codes 0..clear_code are literals; clear_code and eoi_code are special.
    // Dynamic codes start at first_dynamic.
    //
    // To reconstruct a code's string: walk the parent chain and reverse; the
    // last byte reached (the root) is the string's first byte.
    const TABLE_CAP: usize = 4096;
    let mut parent: [u16; TABLE_CAP] = [0u16; TABLE_CAP];
    // `code_byte[i]` = the byte appended at code i (= last byte of its string).
    let mut code_byte: [u8; TABLE_CAP] = [0u8; TABLE_CAP];

    // Initialize literal entries.
    for i in 0..(clear_code as usize) {
        code_byte[i] = i as u8;
        parent[i] = u16::MAX; // no parent (root)
    }

    let mut next_code = first_dynamic;
    let mut code_size = min_code_size + 1;

    let mut br = BitReader::new(&raw);
    let mut output: Vec<u8> = Vec::new();

    // Helper: reconstruct the byte string for a code (appended in reverse).
    // Returns (string_in_forward_order, first_byte_of_string).
    let decode_string = |code: u16,
                         parent: &[u16; TABLE_CAP],
                         code_byte: &[u8; TABLE_CAP]|
     -> (Vec<u8>, u8) {
        let mut stack = Vec::new();
        let mut c = code;
        loop {
            stack.push(code_byte[c as usize]);
            let p = parent[c as usize];
            if p == u16::MAX {
                break;
            }
            c = p;
        }
        let first = *stack.last().unwrap();
        stack.reverse();
        (stack, first)
    };

    // Read and discard the first CLEAR code (required by GIF spec).
    let first = br
        .read(code_size)
        .ok_or("GIF LZW: truncated before first code")?;
    if first != clear_code {
        return Err(format!(
            "GIF LZW: expected CLEAR_CODE ({}) as first code, got {}",
            clear_code, first
        ));
    }

    // Read the first actual code.
    let mut prev_code = br
        .read(code_size)
        .ok_or("GIF LZW: truncated after first CLEAR")?;
    if prev_code == eoi_code {
        return Ok(output); // empty image
    }
    if prev_code >= next_code {
        return Err(format!(
            "GIF LZW: invalid first code {} (table has {} entries)",
            prev_code, next_code
        ));
    }
    let (s, _) = decode_string(prev_code, &parent, &code_byte);
    output.extend_from_slice(&s);
    if output.len() > max_output {
        return Err("GIF LZW: decompressed output exceeds declared image size".into());
    }

    loop {
        let code = match br.read(code_size) {
            None => break,
            Some(c) => c,
        };

        if code == eoi_code {
            break;
        }

        if code == clear_code {
            // Reset table and code-width back to the initial state.
            next_code = first_dynamic;
            code_size = min_code_size + 1;
            prev_code = match br.read(code_size) {
                None => break,
                Some(c) => {
                    if c == eoi_code {
                        break;
                    }
                    // Guard against "double CLEAR" or a dynamic code used as
                    // the first literal after a reset — both would be invalid
                    // because the table only contains literal codes 0..clear_code
                    // right after a reset.
                    if c == clear_code || c >= next_code {
                        return Err(format!(
                            "GIF LZW: invalid post-CLEAR code {} \
                             (expected literal 0..{})",
                            c, clear_code
                        ));
                    }
                    c
                }
            };
            let (s, _) = decode_string(prev_code, &parent, &code_byte);
            output.extend_from_slice(&s);
            if output.len() > max_output {
                return Err(
                    "GIF LZW: decompressed output exceeds declared image size".into(),
                );
            }
            continue;
        }

        // Normal code.
        let entry: Vec<u8>;
        let first_of_entry: u8;

        if code < next_code {
            // Code is in the table.
            let (s, fb) = decode_string(code, &parent, &code_byte);
            first_of_entry = fb;
            entry = s;
        } else if code == next_code {
            // Special case: code is the next entry being added.
            // Its string = string(prev_code) + first_byte(string(prev_code)).
            let (s, fb) = decode_string(prev_code, &parent, &code_byte);
            first_of_entry = fb;
            let mut s2 = s.clone();
            s2.push(fb);
            entry = s2;
        } else {
            return Err(format!(
                "GIF LZW: invalid code {} (next_code = {})",
                code, next_code
            ));
        }

        output.extend_from_slice(&entry);
        if output.len() > max_output {
            return Err("GIF LZW: decompressed output exceeds declared image size".into());
        }

        // Add new entry to the table: string(prev_code) + first_byte(entry).
        if next_code < MAX_TABLE_SIZE {
            parent[next_code as usize] = prev_code;
            code_byte[next_code as usize] = first_of_entry;
            next_code += 1;
            if decoder_widens(next_code, code_size) {
                code_size += 1;
            }
        }
        // When table full we stop adding but keep decoding.

        prev_code = code;
    }

    Ok(output)
}

/// Read GIF sub-blocks into a flat byte vector.
///
/// A sub-block starts with a length byte (0–255). A length of 0 is the
/// terminator. Returns an error if data ends prematurely.
pub fn read_sub_blocks(data: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut pos = 0;
    loop {
        if pos >= data.len() {
            // Tolerate missing terminator at end of file.
            break;
        }
        let len = data[pos] as usize;
        pos += 1;
        if len == 0 {
            break; // terminator
        }
        if pos + len > data.len() {
            return Err(format!(
                "GIF LZW: sub-block length {} extends past end of data at offset {}",
                len,
                pos - 1
            ));
        }
        out.extend_from_slice(&data[pos..pos + len]);
        pos += len;
    }
    Ok(out)
}

// ── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip(pixels: &[u8], min_code_size: u8) {
        let encoded = encode(pixels, min_code_size);
        // usize::MAX used in tests — test data is not adversarial.
        let decoded = decode(&encoded, usize::MAX).expect("decode failed");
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
        let encoded = encode(&[0, 1, 0], 4);
        assert_eq!(encoded[0], 4, "first byte must be lzw_minimum_code_size");
    }

    #[test]
    fn sub_block_framing_max_255() {
        // Each sub-block must be at most 255 bytes.
        let pixels = vec![0u8; 10000];
        let encoded = encode(&pixels, 8);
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
        // min_code_size = 0 is invalid.
        assert!(decode(&[0], usize::MAX).is_err());
        assert!(decode(&[1], usize::MAX).is_err());
        assert!(decode(&[9], usize::MAX).is_err());
    }

    #[test]
    fn decode_empty_data() {
        assert!(decode(&[], usize::MAX).is_err());
    }

    #[test]
    fn decode_rejects_output_beyond_limit() {
        // Encode a long RLE sequence then try to decode with a tiny limit.
        let pixels = vec![0u8; 512];
        let encoded = encode(&pixels, 8);
        // Limit of 10 is well below 512 — must fail.
        assert!(decode(&encoded, 10).is_err());
        // Limit of 512 must succeed.
        assert!(decode(&encoded, 512).is_ok());
    }

    #[test]
    fn sub_blocks_read_write_roundtrip() {
        let data: Vec<u8> = (0u8..200).collect();
        let blocks = to_sub_blocks(&data);
        let recovered = read_sub_blocks(&blocks).unwrap();
        assert_eq!(recovered, data);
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
