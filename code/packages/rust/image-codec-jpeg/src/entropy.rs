// # entropy.rs — JPEG Huffman entropy coding
//
// Entropy coding is the final compression step in JPEG. By this point we have
// 64 quantized DCT coefficients per block. Entropy coding encodes those integers
// into the fewest possible bits by assigning shorter codes to values that appear
// more often (Huffman coding).
//
// ## JPEG's specific entropy coding format
//
// JPEG baseline uses two kinds of Huffman codes per colour component:
//
// 1. **DC codes**: encode the difference between the current block's DC
//    coefficient (position 0 in the zigzag) and the previous block's DC
//    coefficient. This exploits the fact that adjacent blocks tend to have
//    similar brightness/colour averages — the difference is usually small.
//
// 2. **AC codes**: encode positions 1–63 of the zigzag-ordered block using
//    a run-length encoding scheme. A Huffman symbol encodes (run_of_zeros, size)
//    pairs, followed by the actual coefficient value if size > 0.
//
// ## Bit order: MSB first
//
// JPEG uses MSB-first bit packing — the most significant bit of each code word
// goes into the output stream first. This is the OPPOSITE of DEFLATE/ZIP, which
// use LSB-first packing. Be careful not to confuse them.
//
// ## Byte stuffing
//
// JPEG uses 0xFF as a marker byte (to delimit segments). In the entropy-coded
// data stream, if we happen to output 0xFF as a data byte, we must immediately
// follow it with 0x00. Decoders skip the 0x00; they see only 0xFF as data.
// This is called "byte stuffing".
//
// ## Standard Huffman tables (Annex K of ITU-T T.81)
//
// JPEG mandates that baseline files use one of the standard Huffman table sets
// or embed their own. We always use the standard Annex K tables — they are
// pre-computed to be good for typical photographic content. Using these tables
// means we don't need to analyse the image to build optimal tables, saving time
// and simplifying the format (the decoder can use the same built-in tables).
//
// The tables are specified as:
//   BITS[1..16] — how many codes exist at each code length (1 to 16 bits)
//   HUFFVAL     — the symbol values, in the order their codes are assigned
//
// From BITS + HUFFVAL, we reconstruct the canonical Huffman code assignments.

use crate::decoder::{NoMeter, WorkMeter};
use crate::error::{malformed, reserve, JpegError};

// ---------------------------------------------------------------------------
// Standard Annex K Huffman table data
// ---------------------------------------------------------------------------
//
// These are the exact BITS and HUFFVAL arrays from Table K.3 (Luma DC),
// Table K.4 (Luma AC), Table K.5 (Chroma DC), Table K.6 (Chroma AC) of
// ITU-T T.81 (JPEG standard).
//
// BITS: 16 bytes, one per code length. BITS[0] = count of 1-bit codes,
//       BITS[1] = count of 2-bit codes, ..., BITS[15] = count of 16-bit codes.
//
// HUFFVAL: the symbols in ascending code-length order.

/// Luma DC BITS: counts by code length 1..16.
pub const LUMA_DC_BITS: [u8; 16] = [
    0, 1, 5, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0,
];
/// Luma DC symbols (12 categories: 0–11).
pub const LUMA_DC_HUFFVAL: &[u8] = &[
    0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11,
];

/// Luma AC BITS: counts by code length 1..16.
pub const LUMA_AC_BITS: [u8; 16] = [
    0, 2, 1, 3, 3, 2, 4, 3, 5, 5, 4, 4, 0, 0, 1, 125,
];
/// Luma AC symbols (162 symbols from Annex K Table K.5).
///
/// Each byte encodes (run_of_zeros << 4) | size. Special symbols:
///   0x00 = EOB (End of Block — all remaining AC coefficients are zero)
///   0xF0 = ZRL (Zero Run Length — 16 zeros in a row)
pub const LUMA_AC_HUFFVAL: &[u8] = &[
    0x01, 0x02, 0x03, 0x00, 0x04, 0x11, 0x05, 0x12,
    0x21, 0x31, 0x41, 0x06, 0x13, 0x51, 0x61, 0x07,
    0x22, 0x71, 0x14, 0x32, 0x81, 0x91, 0xa1, 0x08,
    0x23, 0x42, 0xb1, 0xc1, 0x15, 0x52, 0xd1, 0xf0,
    0x24, 0x33, 0x62, 0x72, 0x82, 0x09, 0x0a, 0x16,
    0x17, 0x18, 0x19, 0x1a, 0x25, 0x26, 0x27, 0x28,
    0x29, 0x2a, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39,
    0x3a, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49,
    0x4a, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59,
    0x5a, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69,
    0x6a, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79,
    0x7a, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89,
    0x8a, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98,
    0x99, 0x9a, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7,
    0xa8, 0xa9, 0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6,
    0xb7, 0xb8, 0xb9, 0xba, 0xc2, 0xc3, 0xc4, 0xc5,
    0xc6, 0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3, 0xd4,
    0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda, 0xe1, 0xe2,
    0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9, 0xea,
    0xf1, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8,
    0xf9, 0xfa,
];

/// Chroma DC BITS: counts by code length 1..16.
pub const CHROMA_DC_BITS: [u8; 16] = [
    0, 3, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0,
];
/// Chroma DC symbols (12 categories: 0–11).
pub const CHROMA_DC_HUFFVAL: &[u8] = &[
    0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11,
];

/// Chroma AC BITS: counts by code length 1..16.
pub const CHROMA_AC_BITS: [u8; 16] = [
    0, 2, 1, 2, 4, 4, 3, 4, 7, 5, 4, 4, 0, 1, 2, 119,
];
/// Chroma AC symbols (162 symbols from Annex K Table K.6).
pub const CHROMA_AC_HUFFVAL: &[u8] = &[
    0x00, 0x01, 0x02, 0x03, 0x11, 0x04, 0x05, 0x21,
    0x31, 0x06, 0x12, 0x41, 0x51, 0x07, 0x61, 0x71,
    0x13, 0x22, 0x32, 0x81, 0x08, 0x14, 0x42, 0x91,
    0xa1, 0xb1, 0xc1, 0x09, 0x23, 0x33, 0x52, 0xf0,
    0x15, 0x62, 0x72, 0xd1, 0x0a, 0x16, 0x24, 0x34,
    0xe1, 0x25, 0xf1, 0x17, 0x18, 0x19, 0x1a, 0x26,
    0x27, 0x28, 0x29, 0x2a, 0x35, 0x36, 0x37, 0x38,
    0x39, 0x3a, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48,
    0x49, 0x4a, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58,
    0x59, 0x5a, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68,
    0x69, 0x6a, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78,
    0x79, 0x7a, 0x82, 0x83, 0x84, 0x85, 0x86, 0x87,
    0x88, 0x89, 0x8a, 0x92, 0x93, 0x94, 0x95, 0x96,
    0x97, 0x98, 0x99, 0x9a, 0xa2, 0xa3, 0xa4, 0xa5,
    0xa6, 0xa7, 0xa8, 0xa9, 0xaa, 0xb2, 0xb3, 0xb4,
    0xb5, 0xb6, 0xb7, 0xb8, 0xb9, 0xba, 0xc2, 0xc3,
    0xc4, 0xc5, 0xc6, 0xc7, 0xc8, 0xc9, 0xca, 0xd2,
    0xd3, 0xd4, 0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda,
    0xe2, 0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9,
    0xea, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8,
    0xf9, 0xfa,
];

// ---------------------------------------------------------------------------
// What a file may put in a Huffman table
// ---------------------------------------------------------------------------
//
// A DHT segment comes from the file, so neither its code lengths nor its
// symbols can be assumed to describe a sensible table.

/// Largest DC difference category a table may name. Conforming 8-bit files
/// stop at 11; libjpeg-turbo accepts up to 15, and so do we.
pub const MAX_DC_CATEGORY: u8 = 15;

/// Can these code-length counts be given out as a JPEG Huffman code?
///
/// Picture the binary tree of codes: a code of length `n` uses up `2^(16-n)`
/// of the `2^16` leaves at depth 16. JPEG also reserves the all-ones code, so
/// at least one leaf must be left over (libjpeg refuses a complete code too).
///
/// ```text
///   counts     leaves used                      verdict
///   [1, 1]     2^15 + 2^14         < 2^16        ok
///   [2, 0]     2 * 2^15            = 2^16        refused: uses all ones
///   [2, 1]     2 * 2^15 + 2^14     > 2^16        over-subscribed
/// ```
///
/// Sixteen counts of at most 255 cannot overflow a `u32`.
pub fn is_prefix_code(bits: &[u8; 16]) -> bool {
    let weights = (0..16u32).rev().map(|shift| 1u32 << shift);
    let used = bits
        .iter()
        .zip(weights)
        .fold(0u32, |sum, (&count, weight)| {
            sum.saturating_add(u32::from(count).saturating_mul(weight))
        });
    used < 1 << 16
}

// ---------------------------------------------------------------------------
// Canonical Huffman code builder
// ---------------------------------------------------------------------------

/// Build canonical Huffman code assignments from BITS + HUFFVAL arrays.
///
/// Returns a `Vec` of `(symbol, code, code_length)` tuples.
///
/// ## Canonical Huffman algorithm
///
/// Canonical codes are assigned in order: first all 1-bit codes (if any),
/// then all 2-bit codes, etc. Within each length, codes are assigned
/// numerically. The assignment rule is:
///
/// ```text
/// code = 0
/// for length in 1..=16:
///     for each symbol in HUFFVAL at this length:
///         assign (symbol, code, length)
///         code += 1
///     code <<= 1  // left-shift when moving to next length
/// ```
///
/// This produces the unique canonical Huffman code set for the given BITS table.
pub fn build_huffman_codes(bits: &[u8; 16], huffval: &[u8]) -> Vec<(u8, u16, u8)> {
    let mut codes = Vec::new();
    let mut code: u16 = 0;
    let mut symbols = huffval.iter();

    for (&count, length) in bits.iter().zip(1u8..) {
        for _ in 0..count {
            codes.extend(symbols.next().map(|&symbol| (symbol, code, length)));
            code = code.wrapping_add(1);
        }
        // Shift left to move to the next code length. This preserves the prefix-free
        // property: no code of length n is a prefix of any code of length n+1.
        code = code.wrapping_shl(1);
    }
    codes
}

/// A canonical Huffman code ready for decoding, in fixed-size arrays (as
/// libjpeg's `jpeg_make_d_derived_tbl`).
///
/// Canonical codes of one length are consecutive numbers, so a code of length
/// `n` is valid exactly when it is at most the largest code of that length,
/// and its symbol sits at `code + offset[n]` in the symbol list:
///
/// ```text
///   length   codes        symbols          max   offset
///     2      00 01        values[0..2]      1      0
///     3      100          values[2]         4     -2
/// ```
pub struct HuffmanTable {
    /// Largest code of each length 1..=16, or -1 if there is none.
    max: [i32; 16],
    /// Where the symbol of a code of each length is: `code + offset`.
    offset: [i32; 16],
    /// The symbols, in code order.
    values: [u8; 256],
}

impl HuffmanTable {
    /// The table for code-length counts that [`is_prefix_code`] accepts.
    pub fn new(bits: &[u8; 16], huffval: &[u8]) -> Self {
        let mut table = Self {
            max: [-1; 16],
            offset: [0; 16],
            values: [0; 256],
        };
        for (value, &symbol) in table.values.iter_mut().zip(huffval) {
            *value = symbol;
        }
        let (mut code, mut index) = (0i32, 0i32);
        for ((max, offset), &count) in table.max.iter_mut().zip(&mut table.offset).zip(bits) {
            let count = i32::from(count);
            if count != 0 {
                *offset = index.saturating_sub(code);
                code = code.saturating_add(count);
                index = index.saturating_add(count);
                *max = code.saturating_sub(1);
            }
            code = code.saturating_mul(2);
        }
        table
    }

    /// The symbol of `code`, if it is a code of the length at `level`
    /// (0 for one bit).
    fn symbol(&self, level: usize, code: i32) -> Option<u8> {
        let max = *self.max.get(level)?;
        if code > max {
            return None;
        }
        let at = code.saturating_add(*self.offset.get(level)?);
        self.values.get(usize::try_from(at).ok()?).copied()
    }
}

// ---------------------------------------------------------------------------
// MSB-first bit writer with 0xFF byte stuffing
// ---------------------------------------------------------------------------

/// JPEG bit writer: packs bits MSB-first into bytes, with 0xFF byte stuffing.
///
/// ## MSB-first packing
///
/// For a 3-bit code `101` followed by a 5-bit code `00110`, the output byte
/// would be `10100110`. The most significant (leftmost) bits come first.
///
/// ## 0xFF stuffing
///
/// If a completed byte equals 0xFF, we immediately write 0x00 after it. This
/// prevents the decoder from misinterpreting data bytes as JPEG markers (which
/// all begin with 0xFF). The decoder knows to discard the 0x00 after any 0xFF.
pub struct BitWriter {
    buf: Vec<u8>,
    /// The byte currently being assembled (bits filled from the MSB side).
    current_byte: u8,
    /// How many bits have been written into `current_byte` so far.
    bits_filled: u8,
    /// The first allocation failure, if the buffer could not grow.
    failed: Option<JpegError>,
}

impl BitWriter {
    /// Create a new empty BitWriter.
    pub fn new() -> Self {
        Self {
            buf: Vec::new(),
            current_byte: 0,
            bits_filled: 0,
            failed: None,
        }
    }

    /// Write `n_bits` bits from `value`, MSB of `value` first.
    ///
    /// For example, `write_bits(0b101, 3)` writes bits `1`, `0`, `1`.
    pub fn write_bits(&mut self, value: u32, n_bits: u8) {
        // Process each bit from the most significant to least significant.
        for i in (0..n_bits).rev() {
            let bit = value.wrapping_shr(i.into()) & 1;
            // Place the bit at the current MSB-first position.
            let shift = 7u8.saturating_sub(self.bits_filled);
            self.current_byte |= u8::from(bit != 0).wrapping_shl(shift.into());
            self.bits_filled = self.bits_filled.saturating_add(1);
            if self.bits_filled == 8 {
                self.push_byte(self.current_byte);
                self.current_byte = 0;
                self.bits_filled = 0;
            }
        }
    }

    /// Flush the partial byte by padding with 1-bits to reach a byte boundary.
    ///
    /// The JPEG standard says the entropy-coded segment must be padded to a byte
    /// boundary with 1-bits (0xFF padding). This is called at the end of the scan.
    pub fn flush(&mut self) {
        if self.bits_filled > 0 {
            // Pad remaining bits with 1-bits.
            // e.g., 5 bits filled, 3 remain → 0b111
            let padding = 0xFFu8.wrapping_shr(self.bits_filled.into());
            self.current_byte |= padding;
            self.push_byte(self.current_byte);
            self.current_byte = 0;
            self.bits_filled = 0;
        }
    }

    /// Push a completed byte to the buffer, applying 0xFF byte stuffing.
    fn push_byte(&mut self, byte: u8) {
        // The output grows with the image, so growing may fail.
        if let Err(error) = reserve(&mut self.buf, 2) {
            self.failed.get_or_insert(error);
            return;
        }
        self.buf.push(byte);
        if byte == 0xFF {
            // Byte stuffing: always follow 0xFF with 0x00 in the entropy stream.
            self.buf.push(0x00);
        }
    }

    /// Consume the writer and return the byte buffer, or the allocation
    /// failure that stopped it.
    pub fn into_bytes(self) -> Result<Vec<u8>, JpegError> {
        match self.failed {
            Some(error) => Err(error),
            None => Ok(self.buf),
        }
    }
}

// ---------------------------------------------------------------------------
// MSB-first bit reader with 0xFF un-stuffing
// ---------------------------------------------------------------------------
//
// Real files are often damaged: cut off by a lost connection, or with a few
// stray bytes. Browsers show what they can, because libjpeg-turbo does, so
// this reader recovers the way libjpeg-turbo recovers:
//
// ```text
//   data ran out, or a marker appeared   -> every further bit is 0
//   end of file                          -> pretend an EOI marker was there
//   bytes where a marker should be       -> skip them
// ```
//
// Nothing is hidden: the two flags record that it happened.

/// Read the next marker at or after `data[*pos]`, skipping anything else.
///
/// Returns the marker code and whether bytes had to be skipped, or `None` if
/// the data ends first. Extra `FF` fill bytes are legal and not "skipped";
/// `FF 00` is a stuffed data byte, not a marker.
pub fn next_marker(data: &[u8], pos: &mut usize, meter: &dyn WorkMeter) -> Option<(u8, bool)> {
    let start = *pos;
    // However the search ends, what it looked at is reported once, below.
    let found = 'search: {
        let mut skipped = false;
        loop {
            loop {
                match data.get(*pos) {
                    Some(&0xFF) => break,
                    Some(_) => *pos = pos.saturating_add(1),
                    None => break 'search None,
                }
                skipped = true;
            }
            while data.get(*pos) == Some(&0xFF) {
                *pos = pos.saturating_add(1);
            }
            let Some(&code) = data.get(*pos) else {
                break 'search None;
            };
            *pos = pos.saturating_add(1);
            if code != 0x00 {
                break 'search Some((code, skipped));
            }
            skipped = true;
        }
    };
    meter.scanned(pos.saturating_sub(start));
    found
}

/// End of image.
const EOI: u8 = 0xD9;

/// JPEG bit reader: reads bits MSB-first, un-stuffing 0xFF 0x00 sequences.
pub struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
    /// The current byte being consumed.
    current_byte: u8,
    /// How many bits remain available in `current_byte`.
    bits_left: u8,
    /// A marker met while reading bits, not yet dealt with.
    marker: Option<u8>,
    /// Bits were wanted beyond the data since the last restart marker.
    pub starved: bool,
    /// The data ended too soon, at some point.
    pub truncated: bool,
    /// Something else had to be skipped or guessed.
    pub corrupt: bool,
    /// Told about the bytes read while searching for a marker.
    meter: &'a dyn WorkMeter,
}

impl<'a> BitReader<'a> {
    /// Create a new BitReader over the given byte slice.
    pub fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            pos: 0,
            current_byte: 0,
            bits_left: 0,
            marker: None,
            starved: false,
            truncated: false,
            corrupt: false,
            meter: &NoMeter,
        }
    }

    /// The same reader, reporting its marker searches to `meter`.
    pub fn with_meter(mut self, meter: &'a dyn WorkMeter) -> Self {
        self.meter = meter;
        self
    }

    /// The next data byte, or `None` once a marker or the end is reached.
    fn next_byte(&mut self) -> Option<u8> {
        if self.marker.is_some() {
            return None;
        }
        let byte = *self.data.get(self.pos)?;
        self.pos = self.pos.saturating_add(1);
        if byte != 0xFF {
            return Some(byte);
        }
        // Any further `FF` bytes are fill: a search too, and reported.
        let start = self.pos;
        while self.data.get(self.pos) == Some(&0xFF) {
            self.pos = self.pos.saturating_add(1);
        }
        if self.pos > start {
            self.meter.scanned(self.pos.saturating_sub(start));
        }
        let code = *self.data.get(self.pos)?;
        self.pos = self.pos.saturating_add(1);
        if code == 0x00 {
            return Some(0xFF);
        }
        self.marker = Some(code);
        None
    }

    /// Read `n` bits from the stream, MSB first. Past the end of the data
    /// the bits are zeros.
    pub fn read_bits(&mut self, n: u8) -> u32 {
        let mut result = 0u32;
        for _ in 0..n {
            if self.bits_left == 0 {
                self.current_byte = self.next_byte().unwrap_or_else(|| {
                    // No marker means the file itself ran out.
                    if self.marker.is_none() {
                        self.marker = Some(EOI);
                    }
                    self.starved = true;
                    self.truncated = true;
                    0
                });
                self.bits_left = 8;
            }
            // Extract the MSB of the current byte.
            let bit = (self.current_byte >> 7) & 1;
            self.current_byte = self.current_byte.wrapping_shl(1);
            self.bits_left = self.bits_left.saturating_sub(1);
            result = result.wrapping_shl(1) | u32::from(bit);
        }
        result
    }

    /// How many bytes of the data have been read.
    pub fn position(&self) -> usize {
        self.pos
    }

    /// Drop the padding bits and take the next marker: the one already met,
    /// or the next in the data. The end of the data reads as EOI.
    pub fn take_marker(&mut self) -> u8 {
        self.bits_left = 0;
        if let Some(marker) = self.marker.take() {
            return marker;
        }
        match next_marker(self.data, &mut self.pos, self.meter) {
            Some((marker, skipped)) => {
                self.corrupt |= skipped;
                marker
            }
            None => {
                self.truncated = true;
                EOI
            }
        }
    }

    /// Put a marker back, to be seen by the next read.
    fn keep_marker(&mut self, marker: u8) {
        self.marker = Some(marker);
    }

    /// Cross a restart boundary, expecting `RST0 + number`.
    ///
    /// A wrong marker is handled by libjpeg's `jpeg_resync_to_restart`
    /// rules. With `d` the expected number:
    ///
    /// ```text
    ///   found              guess                      action
    ///   RST d              all is well                consume it
    ///   RST d+1, d+2       markers were lost          leave it for later
    ///   RST d-1, d-2       a stale one                skip to the next
    ///   any other RST      damaged number             consume it
    ///   code below C0      garbage                    skip to the next
    ///   other marker       the scan has ended early   leave it
    /// ```
    ///
    /// While a marker is left in place the reader yields zeros and stays
    /// `starved`.
    pub fn restart(&mut self, number: u8) {
        const RST0: u8 = 0xD0;
        let mut marker = self.take_marker();
        let expected = RST0 | (number & 7);
        while marker != expected {
            // Meeting the end of the image here is truncation, which the
            // reads that follow will report; anything else is damage.
            self.corrupt |= marker != EOI;
            let ahead = marker.wrapping_sub(RST0).wrapping_sub(number) & 7;
            let is_restart = (0xD0..=0xD7).contains(&marker);
            if marker < 0xC0 || (is_restart && ahead >= 6) {
                marker = self.take_marker();
            } else if !is_restart || ahead <= 2 {
                self.keep_marker(marker);
                return;
            } else {
                break;
            }
        }
        self.starved = false;
    }
}

/// The amplitude bits of a non-zero value, in the low bits of the result;
/// the writer takes only as many as the value's category.
///
/// A positive value is written as it is; a negative one as `value - 1` in
/// two's complement: -1 → `..0`, -2 → `..01`.
fn amplitude(value: i16) -> u32 {
    let value = i32::from(value);
    let pattern = if value > 0 {
        value
    } else {
        value.saturating_sub(1)
    };
    u32::from_ne_bytes(pattern.to_ne_bytes())
}

// ---------------------------------------------------------------------------
// DC coefficient encoding / decoding
// ---------------------------------------------------------------------------

/// Compute the "category" (also called "size" or "ssss") of a DC difference.
///
/// In JPEG, the DC difference is encoded as two parts:
///   1. A Huffman code for the number of bits needed (the "category")
///   2. The actual value bits (the "amplitude")
///
/// The category is the minimum number of bits needed to represent the magnitude
/// of the difference value. `category(0) = 0`, `category(±1) = 1`,
/// `category(±2..±3) = 2`, `category(±4..±7) = 3`, ..., up to 11.
///
/// # Examples
///
/// ```
/// // dc_category(0) == 0 (no bits needed)
/// // dc_category(1) == 1 (one bit: "1")
/// // dc_category(-1) == 1 (one bit: "0", per JPEG sign convention)
/// // dc_category(127) == 7
/// ```
pub fn dc_category(diff: i16) -> u8 {
    // Number of bits needed to represent the magnitude in binary: zero needs
    // none; 1 → 1 bit, 2 → 2 bits, 3 → 2 bits, 4 → 3 bits.
    let bits = u16::BITS.saturating_sub(diff.unsigned_abs().leading_zeros());
    u8::try_from(bits).unwrap_or(16)
}

/// Encode the DC difference coefficient to the bit writer.
///
/// Format: Huffman(category) followed by `category` raw amplitude bits.
///
/// The amplitude bits encode the value:
///   positive value v: write v in binary (category bits)
///   negative value v: write (v - 1) in binary (category bits, two's-complement-like)
///
/// This encoding ensures that 0 is never written as an amplitude (it only
/// appears as a category-0 with no following bits), and positive/negative
/// values have distinct bit patterns.
pub fn encode_dc(
    writer: &mut BitWriter,
    diff: i16,
    codes: &[(u8, u16, u8)],
) -> Result<(), JpegError> {
    let category = dc_category(diff);

    // Look up and write the Huffman code for the category.
    let (_, code, code_len) = codes
        .iter()
        .find(|(sym, _, _)| *sym == category)
        .ok_or_else(|| malformed(format!("DC: no Huffman code for category {category}")))?;
    writer.write_bits(u32::from(*code), *code_len);

    // Write the amplitude bits (if category > 0).
    if category > 0 {
        writer.write_bits(amplitude(diff), category);
    }

    Ok(())
}

/// Decode a DC difference from the bit reader (to be added to the previous
/// DC value).
///
/// The table's symbols must be at most [`MAX_DC_CATEGORY`], which the decoder
/// checks when it builds the table.
pub fn decode_dc(reader: &mut BitReader, table: &HuffmanTable) -> i16 {
    let category = decode_huffman_symbol(reader, table) & MAX_DC_CATEGORY;
    // Read `category` amplitude bits (none for a difference of zero). Both
    // arguments are in range, so the conversion cannot fail.
    let raw = u16::try_from(reader.read_bits(category)).unwrap_or_default();
    amplitude_to_signed(raw, category).unwrap_or_default()
}

// ---------------------------------------------------------------------------
// AC coefficient encoding / decoding
// ---------------------------------------------------------------------------

/// Encode 63 AC coefficients (positions 1–63 in zigzag order).
///
/// JPEG AC encoding uses run-length + Huffman encoding:
/// - Each non-zero coefficient is preceded by a count of zero coefficients.
/// - A Huffman symbol byte encodes (run_of_zeros << 4) | category.
/// - Special symbols:
///   - EOB (0x00): End Of Block — remaining coefficients are all zero.
///   - ZRL (0xF0): 16 zeros — used when there are more than 15 zeros in a row.
pub fn encode_ac(
    writer: &mut BitWriter,
    coeffs: &[i16; 63],
    codes: &[(u8, u16, u8)],
) -> Result<(), JpegError> {
    // Only coefficients up to the last non-zero one are spelled out; the
    // zeros after it are all covered by one EOB.
    let used = coeffs
        .iter()
        .rposition(|&c| c != 0)
        .map_or(0, |last| last.saturating_add(1));
    let mut zero_run = 0u8;

    for &coeff in coeffs.iter().take(used) {
        if coeff == 0 {
            zero_run = zero_run.saturating_add(1);
            // After 16 zeros, we must emit ZRL (0xF0) and reset the counter.
            if zero_run == 16 {
                encode_ac_symbol(writer, 0xF0, codes)?;
                zero_run = 0;
            }
        } else {
            // Non-zero coefficient: encode (run, category) symbol + amplitude.
            let category = dc_category(coeff); // same formula works for AC
            encode_ac_symbol(writer, zero_run.wrapping_shl(4) | category, codes)?;
            // Write the amplitude bits.
            writer.write_bits(amplitude(coeff), category);
            zero_run = 0;
        }
    }

    if used < 63 {
        encode_ac_symbol(writer, 0x00, codes)?; // EOB
    }

    Ok(())
}

/// Write a single AC Huffman symbol to the bit writer.
fn encode_ac_symbol(
    writer: &mut BitWriter,
    symbol: u8,
    codes: &[(u8, u16, u8)],
) -> Result<(), JpegError> {
    let (_, code, code_len) = codes
        .iter()
        .find(|(sym, _, _)| *sym == symbol)
        .ok_or_else(|| malformed(format!("AC: no Huffman code for symbol 0x{symbol:02X}")))?;
    writer.write_bits(u32::from(*code), *code_len);
    Ok(())
}

/// Decode 63 AC coefficients from the bit reader.
///
/// `coeffs` must be zeroed. Odd symbols are read as libjpeg reads them: a
/// size of zero is "16 zeros" for run 15 and end of block otherwise, and a
/// run past the end of the block lands on the last coefficient.
pub fn decode_ac(reader: &mut BitReader, coeffs: &mut [i16; 63], table: &HuffmanTable) {
    let mut pos = 0usize;
    while pos < 63 {
        // Read the Huffman symbol (run_of_zeros | category byte).
        let symbol = decode_huffman_symbol(reader, table);
        let run = usize::from(symbol >> 4);
        let category = symbol & 0x0F;

        if category != 0 {
            // Skip `run` zero coefficients.
            pos = pos.saturating_add(run);
            // Read `category` amplitude bits; four bits, so at most 15.
            let raw = u16::try_from(reader.read_bits(category)).unwrap_or_default();
            for coefficient in coeffs.iter_mut().skip(pos.min(62)).take(1) {
                *coefficient = amplitude_to_signed(raw, category).unwrap_or_default();
            }
            pos = pos.saturating_add(1);
        } else if run == 15 {
            pos = pos.saturating_add(16); // ZRL
        } else {
            break; // EOB: the rest stay zero.
        }
    }
}

/// Read one Huffman-encoded symbol from the bit reader.
///
/// Bits that match no code give symbol 0 after 17 bits, as in libjpeg, and
/// mark the stream corrupt.
fn decode_huffman_symbol(reader: &mut BitReader, table: &HuffmanTable) -> u8 {
    // Read bits one at a time, checking for a code at each length.
    let mut code = 0i32;
    for level in 0..16 {
        code = code.wrapping_shl(1) | i32::from(reader.read_bits(1) != 0);
        if let Some(symbol) = table.symbol(level, code) {
            return symbol;
        }
    }
    reader.read_bits(1);
    reader.corrupt = true;
    0
}

// ---------------------------------------------------------------------------
// Amplitude encoding helper
// ---------------------------------------------------------------------------

/// Convert a raw amplitude bit pattern back to a signed coefficient value.
///
/// In JPEG's amplitude encoding:
/// - If the MSB of the raw pattern is 1, the value is positive: value = raw.
/// - If the MSB of the raw pattern is 0, the value is negative: value = raw - (2^category - 1).
///
/// This is essentially JPEG's variant of offset binary (the opposite mapping
/// from two's complement): positive values have a leading 1, negative values
/// have a leading 0.
///
/// The function is total. It answers `None` unless `category <= 15` and `raw`
/// fits in `category` bits. The sum is done in `i32` because at category 15
/// the constant `2^15 - 1` is in range for `i16` but `1i16 << 15` is not.
/// Every accepted result lies in `-32767..=32767`.
///
/// # Examples
///
/// ```text
/// category=1: raw=1 → +1, raw=0 → -1
/// category=2: raw=2 (10b) → +2, raw=1 (01b) → -2, raw=3 → +3, raw=0 → -3
/// category=3: raw=7 → +7, raw=4 → +4, raw=3 → -4, raw=0 → -7
/// ```
fn amplitude_to_signed(raw: u16, category: u8) -> Option<i16> {
    if category > 15 || u32::from(raw).wrapping_shr(category.into()) != 0 {
        return None;
    }
    if category == 0 {
        return Some(0);
    }
    let raw = i32::from(raw);
    // If the MSB of the raw value is set, it's a positive number.
    let top = u32::from(category).saturating_sub(1);
    let value = if raw.wrapping_shr(top) != 0 {
        raw
    } else {
        // Negative: subtract (2^category - 1).
        raw.saturating_sub(1i32.wrapping_shl(category.into()).saturating_sub(1))
    };
    i16::try_from(value).ok()
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::integer_division_remainder_used
)]
mod tests {
    use super::*;

    /// The table with these counts and symbols.
    fn build_decode_table(bits: &[u8; 16], huffval: &[u8]) -> HuffmanTable {
        HuffmanTable::new(bits, huffval)
    }

    /// A table whose one code, the bit `0`, means `symbol`.
    fn one_code(symbol: u8) -> HuffmanTable {
        let mut bits = [0u8; 16];
        bits[0] = 1;
        HuffmanTable::new(&bits, &[symbol])
    }
    use coding_adventures_test_bootstrap::prng::SplitMix64;

    // ── BitWriter ────────────────────────────────────────────────

    #[test]
    fn bitwriter_byte_aligned_output() {
        let mut w = BitWriter::new();
        // Write 0xAB = 10101011 as 8 bits.
        w.write_bits(0xAB, 8);
        let bytes = w.into_bytes().unwrap();
        assert_eq!(bytes, vec![0xAB]);
    }

    #[test]
    fn bitwriter_ff_stuffing() {
        let mut w = BitWriter::new();
        w.write_bits(0xFF, 8);
        w.flush();
        let bytes = w.into_bytes().unwrap();
        // 0xFF should be followed by 0x00 (byte stuffing).
        assert_eq!(bytes[0], 0xFF);
        assert_eq!(bytes[1], 0x00, "0xFF must be followed by stuffed 0x00");
    }

    #[test]
    fn bitwriter_multi_bit_sequence() {
        let mut w = BitWriter::new();
        // Write 3 bits (101) then 5 bits (10101) = 10110101 = 0xB5
        w.write_bits(0b101, 3);
        w.write_bits(0b10101, 5);
        let bytes = w.into_bytes().unwrap();
        assert_eq!(bytes, vec![0b10110101]);
    }

    #[test]
    fn bitwriter_flush_pads_with_ones() {
        let mut w = BitWriter::new();
        w.write_bits(0b101, 3); // Write 3 bits
        w.flush(); // Should pad with 5 ones: 10111111 = 0xBF
        let bytes = w.into_bytes().unwrap();
        assert_eq!(bytes[0], 0b10111111);
    }

    // ── BitReader ────────────────────────────────────────────────

    #[test]
    fn bitreader_reads_bits_msb_first() {
        // 0xAB = 10101011
        let data = [0xABu8];
        let mut r = BitReader::new(&data);
        assert_eq!(r.read_bits(4), 0b1010); // high nibble
        assert_eq!(r.read_bits(4), 0b1011); // low nibble
        assert!(!r.truncated && !r.corrupt);
    }

    #[test]
    fn bitreader_unstuffs_ff00() {
        // 0xFF 0x00 is a single 0xFF data byte, fill bytes or not.
        for data in [
            &[0xFF, 0x00, 0b11000000][..],
            &[0xFF, 0xFF, 0x00, 0b11000000],
        ] {
            let mut r = BitReader::new(data);
            assert_eq!(r.read_bits(8), 0xFF);
            assert_eq!(r.read_bits(2), 0b11);
        }
    }

    #[test]
    fn bitreader_roundtrip_with_writer() {
        let mut w = BitWriter::new();
        // Write a sequence of codes.
        w.write_bits(0b101, 3);
        w.write_bits(0b00110, 5);
        w.write_bits(0xFF, 8); // will be stuffed
        w.flush();
        let data = w.into_bytes().unwrap();

        let mut r = BitReader::new(&data);
        assert_eq!(r.read_bits(3), 0b101);
        assert_eq!(r.read_bits(5), 0b00110);
        assert_eq!(r.read_bits(8), 0xFF); // un-stuffed back to 0xFF
    }

    /// Past the end of the data, or past a marker, the bits are zeros.
    #[test]
    fn short_data_reads_as_zeros() {
        for (data, marker) in [
            (&[][..], 0xD9),
            (&[0xFF], 0xD9),
            (&[0xFF, 0xFF], 0xD9),
            (&[0xFF, 0xD9], 0xD9),
            (&[0xFF, 0xC4, 0x55], 0xC4),
        ] {
            let mut r = BitReader::new(data);
            assert_eq!(r.read_bits(16), 0, "{data:02X?}");
            assert!(r.starved && r.truncated);
            assert_eq!(r.take_marker(), marker, "{data:02X?}");
        }
    }

    #[test]
    fn markers_are_found_past_anything_else() {
        let find = |data: &[u8]| next_marker(data, &mut 0, &NoMeter);
        assert_eq!(find(&[0xFF, 0xD9]), Some((0xD9, false)));
        assert_eq!(find(&[0xFF, 0xFF, 0xFF, 0xD3]), Some((0xD3, false)));
        assert_eq!(find(&[0x12, 0xFF, 0x00, 0xFF, 0xD9]), Some((0xD9, true)));
        for none in [&[][..], &[0x12], &[0xFF], &[0xFF, 0xFF], &[0xFF, 0x00]] {
            assert_eq!(find(none), None, "{none:02X?}");
        }
        let mut r = BitReader::new(&[0x12]);
        assert_eq!(r.take_marker(), 0xD9);
        assert!(r.truncated && !r.corrupt);
    }

    /// The resync table of `jpeg_resync_to_restart`, for every expected
    /// number and every marker found.
    #[test]
    fn restart_resync_follows_libjpeg() {
        for number in 0..8u8 {
            for offset in 0..8u8 {
                let found = 0xD0 + (number + offset) % 8;
                let data = [0xFF, found, 0xFF, 0xC4];
                let mut r = BitReader::new(&data);
                r.starved = true;
                r.restart(number);
                assert_eq!(r.corrupt, offset != 0, "{number} {offset}");
                // Lost markers are left in place; stale ones are skipped up
                // to the next marker, which is then left in place.
                let (starved, next) = match offset {
                    1 | 2 => (true, found),
                    6 | 7 => (true, 0xC4),
                    _ => (false, 0xC4),
                };
                assert_eq!(
                    (r.starved, r.take_marker()),
                    (starved, next),
                    "{number} {offset}"
                );
            }
        }
        // Garbage codes are skipped; another marker ends the scan.
        let mut r = BitReader::new(&[0xFF, 0x02, 0xFF, 0xD0]);
        r.restart(0);
        assert!(r.corrupt && !r.starved);
        let mut r = BitReader::new(&[0xFF, 0xD9]);
        r.starved = true;
        r.restart(0);
        assert!(r.starved);
        assert_eq!(r.take_marker(), 0xD9);
    }

    // ── DC category ─────────────────────────────────────────────

    #[test]
    fn dc_category_zero() {
        assert_eq!(dc_category(0), 0);
    }

    #[test]
    fn dc_category_powers_of_two() {
        assert_eq!(dc_category(1), 1);
        assert_eq!(dc_category(-1), 1);
        assert_eq!(dc_category(2), 2);
        assert_eq!(dc_category(-2), 2);
        assert_eq!(dc_category(4), 3);
        assert_eq!(dc_category(127), 7);
        assert_eq!(dc_category(-128), 8);
        assert_eq!(dc_category(1023), 10);
    }

    // ── Amplitude encoding ───────────────────────────────────────

    #[test]
    fn amplitude_to_signed_category_1() {
        // category=1: 1 bit. raw=1 → +1, raw=0 → -1
        assert_eq!(amplitude_to_signed(1, 1), Some(1));
        assert_eq!(amplitude_to_signed(0, 1), Some(-1));
    }

    #[test]
    fn amplitude_to_signed_category_2() {
        // raw=3 (11b) → +3, raw=2 (10b) → +2
        // raw=1 (01b) → -2, raw=0 (00b) → -3
        assert_eq!(amplitude_to_signed(3, 2), Some(3));
        assert_eq!(amplitude_to_signed(2, 2), Some(2));
        assert_eq!(amplitude_to_signed(1, 2), Some(-2));
        assert_eq!(amplitude_to_signed(0, 2), Some(-3));
    }

    /// Bounded model check by enumeration: every `(category, raw)` pair the
    /// types can express, 2^24 of them, against the Rust code itself. This
    /// runs with overflow checks on in the test profile, so no pair can
    /// overflow or over-shift.
    #[test]
    fn amplitude_to_signed_is_correct_on_its_whole_domain() {
        for category in 0..=u8::MAX {
            for raw in 0..=u16::MAX {
                let got = amplitude_to_signed(raw, category);
                if category > 15 || u32::from(raw) >= 1u32 << category.min(16) {
                    assert_eq!(got, None, "category {category} raw {raw}");
                    continue;
                }
                let value = i32::from(got.expect("in domain"));
                if category == 0 {
                    assert_eq!(value, 0);
                    continue;
                }
                // The magnitude needs exactly `category` bits, and encoding
                // the value again gives back the same raw pattern.
                let magnitude = value.unsigned_abs();
                assert_eq!(32 - magnitude.leading_zeros(), u32::from(category));
                let encoded = if value > 0 {
                    value
                } else {
                    value + (1 << category) - 1
                };
                assert_eq!(encoded, i32::from(raw), "category {category}");
            }
        }
    }

    /// Accepted counts give codes where none is a prefix of another; refused
    /// counts are exactly those whose Kraft sum exceeds one.
    #[test]
    fn is_prefix_code_agrees_with_the_kraft_sum() {
        let mut rng = SplitMix64::new(23125);
        let (mut accepted, mut refused) = (0, 0);
        for _ in 0..20_000 {
            let mut bits = [0u8; 16];
            let used = 1 + rng.bounded(16) as usize;
            for count in bits.iter_mut().take(used) {
                *count = rng.bounded(4) as u8;
            }
            let kraft: u64 = (0..16).map(|i| u64::from(bits[i]) << (15 - i)).sum();
            assert_eq!(is_prefix_code(&bits), kraft < 1 << 16, "{bits:?}");
            if !is_prefix_code(&bits) {
                refused += 1;
                continue;
            }
            accepted += 1;
            let total = bits.iter().map(|&b| usize::from(b)).sum();
            let symbols: Vec<u8> = (0..total).map(|i: usize| i as u8).collect();
            let codes = build_huffman_codes(&bits, &symbols);
            for (i, &(_, a, a_len)) in codes.iter().enumerate() {
                for &(_, b, b_len) in &codes[i + 1..] {
                    assert_ne!(u32::from(a), u32::from(b) >> (b_len - a_len), "{bits:?}");
                }
            }
        }
        assert!(accepted > 1000 && refused > 1000, "{accepted} {refused}");
    }

    #[test]
    fn the_standard_tables_are_accepted() {
        for bits in [LUMA_DC_BITS, LUMA_AC_BITS, CHROMA_DC_BITS, CHROMA_AC_BITS] {
            assert!(is_prefix_code(&bits));
        }
    }

    #[test]
    fn amplitude_roundtrip_dc() {
        let codes = build_huffman_codes(&LUMA_DC_BITS, LUMA_DC_HUFFVAL);
        let decode_table = build_decode_table(&LUMA_DC_BITS, LUMA_DC_HUFFVAL);

        for diff in [-1023i16, -127, -1, 0, 1, 50, 127, 1023] {
            let mut w = BitWriter::new();
            encode_dc(&mut w, diff, &codes).expect("encode_dc failed");
            w.flush();
            let bytes = w.into_bytes().unwrap();
            let mut r = BitReader::new(&bytes);
            let decoded = decode_dc(&mut r, &decode_table);
            assert_eq!(decoded, diff, "DC round-trip failed for diff={diff}");
        }
    }

    // ── Canonical Huffman code builder ───────────────────────────

    #[test]
    fn huffman_codes_are_prefix_free() {
        // Verify no shorter code is a prefix of a longer code.
        let codes = build_huffman_codes(&LUMA_AC_BITS, LUMA_AC_HUFFVAL);
        for i in 0..codes.len() {
            for j in 0..codes.len() {
                if i == j {
                    continue;
                }
                let (_, ci, li) = codes[i];
                let (_, cj, lj) = codes[j];
                if li < lj {
                    // Shift ci to align with cj's length.
                    let shifted = (ci as u32) << (lj - li);
                    assert_ne!(
                        shifted as u16, cj,
                        "code {i} (len={li}) is a prefix of code {j} (len={lj})"
                    );
                }
            }
        }
    }

    #[test]
    fn luma_ac_table_has_162_symbols() {
        // Annex K specifies exactly 162 symbols in the luma AC table.
        assert_eq!(LUMA_AC_HUFFVAL.len(), 162);
    }

    #[test]
    fn chroma_ac_table_has_162_symbols() {
        assert_eq!(CHROMA_AC_HUFFVAL.len(), 162);
    }

    #[test]
    fn ac_encode_decode_roundtrip() {
        let codes = build_huffman_codes(&LUMA_AC_BITS, LUMA_AC_HUFFVAL);
        let decode_table = build_decode_table(&LUMA_AC_BITS, LUMA_AC_HUFFVAL);

        let mut original = [0i16; 63];
        original[0] = 10;
        original[2] = -5;
        original[15] = 3;
        original[62] = 1;

        let mut w = BitWriter::new();
        encode_ac(&mut w, &original, &codes).expect("encode_ac failed");
        w.flush();
        let bytes = w.into_bytes().unwrap();

        let mut decoded = [0i16; 63];
        let mut r = BitReader::new(&bytes);
        decode_ac(&mut r, &mut decoded, &decode_table);

        assert_eq!(decoded, original, "AC round-trip mismatch");
    }

    #[test]
    fn ac_encode_all_zeros_produces_eob() {
        // An all-zero block should produce just EOB.
        let codes = build_huffman_codes(&LUMA_AC_BITS, LUMA_AC_HUFFVAL);
        let decode_table = build_decode_table(&LUMA_AC_BITS, LUMA_AC_HUFFVAL);

        let zeros = [0i16; 63];
        let mut w = BitWriter::new();
        encode_ac(&mut w, &zeros, &codes).unwrap();
        w.flush();
        let bytes = w.into_bytes().unwrap();

        let mut decoded = [0i16; 63];
        let mut r = BitReader::new(&bytes);
        decode_ac(&mut r, &mut decoded, &decode_table);
        assert_eq!(decoded, zeros);
    }

    /// Symbols no encoder writes are read as libjpeg reads them.
    #[test]
    fn odd_ac_symbols() {
        let decode = |symbol: u8, byte: u8| {
            let table = one_code(symbol);
            let data = [byte; 16];
            let mut reader = BitReader::new(&data);
            let mut coeffs = [0i16; 63];
            decode_ac(&mut reader, &mut coeffs, &table);
            assert!(!reader.starved);
            coeffs
        };
        // ZRL over and over just walks off the end.
        assert_eq!(decode(0xF0, 0), [0; 63]);
        // Run 1..14 with size 0 is an end of block.
        for run in 1..15u8 {
            assert_eq!(decode(run << 4, 0), [0; 63], "{run}");
        }
        // (run 9, size 1): 9, 19, ... 59, then 69 lands on the last one.
        let coeffs = decode(0x91, 0);
        let set: Vec<usize> = (0..63).filter(|&i| coeffs[i] != 0).collect();
        assert_eq!(set, [9, 19, 29, 39, 49, 59, 62]);
    }

    #[test]
    fn a_table_with_no_code_for_what_must_be_written_is_an_error() {
        let mut writer = BitWriter::new();
        assert!(encode_dc(&mut writer, 1, &[]).is_err());
        assert!(encode_ac(&mut writer, &[0; 63], &[]).is_err());
    }

    /// Bits matching no code give symbol 0 and are reported.
    #[test]
    fn an_unmatched_code_reads_as_zero() {
        let data = [0u8; 4];
        let mut reader = BitReader::new(&data);
        assert_eq!(decode_dc(&mut reader, &HuffmanTable::new(&[0; 16], &[])), 0);
        assert!(reader.corrupt && !reader.truncated);
    }
    /// A run of `FF` fill bytes inside the scan is a search too, and is
    /// reported. Of `FF FF FF FF 00` the first `FF` is the byte being read,
    /// the next three are fill, and `00` says the byte was a data `FF`: the
    /// meter hears of exactly the three.
    #[test]
    fn a_fill_run_in_the_scan_is_reported_to_the_meter() {
        struct Reports(std::cell::RefCell<Vec<usize>>);
        impl WorkMeter for Reports {
            fn scanned(&self, bytes: usize) {
                self.0.borrow_mut().push(bytes);
            }
        }
        let meter = Reports(std::cell::RefCell::default());
        let data = [0xFF, 0xFF, 0xFF, 0xFF, 0x00];
        let mut reader = BitReader::new(&data).with_meter(&meter);
        assert_eq!(reader.read_bits(8), 0xFF);
        assert_eq!(*meter.0.borrow(), [3]);
        assert_eq!(reader.position(), data.len());
    }
    /// Restart resync is the one place the decoder searches forward
    /// for something a hostile file can withhold. It never goes back, so all
    /// the searching of a scan together reads each byte once.
    #[test]
    fn restart_resync_reads_each_byte_once() {
        for n in [1000usize, 2000] {
            // Stale restart markers buried in junk: the resync's worst case.
            let data = [0x11, 0x22, 0x33, 0xFF, 0xD7].repeat(n);
            let mut reader = BitReader::new(&data);
            let mut scanned = 0;
            for interval in 0..n {
                let before = reader.position();
                reader.restart((interval % 8) as u8);
                assert!(reader.position() >= before, "never goes back");
                scanned += reader.position() - before;
            }
            assert!(scanned <= data.len(), "{n}: {scanned}");
        }
    }
}
