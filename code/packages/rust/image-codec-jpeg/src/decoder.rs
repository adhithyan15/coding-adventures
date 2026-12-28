// # decoder.rs — JPEG sequential decoder
//
// The decoder reverses every step an encoder performed:
//
//   1. Parse the container, reading segments until SOS
//   2. For each MCU of the scan, for each of its 8x8 blocks:
//      a. Huffman-decode DC (differential) and AC (RLE) coefficients
//      b. Inverse-zigzag the 64 coefficients back to row-major order
//      c. Dequantize: multiply each coefficient by its quantization table entry
//      d. Inverse 2-D DCT
//      e. Level un-shift: add 128, clamp to [0, 255]
//   3. Upsample the subsampled planes to full size
//   4. Convert YCbCr (or grey, or RGB) to RGBA (alpha = 255)
//
// ## What is accepted
//
// Sequential Huffman DCT (SOF0 and SOF1), 8-bit samples, one (grey) or three
// (YCbCr or RGB) components in one scan, any whole sampling ratio, and
// restart intervals.
//
// ## Damage
//
// Browsers show damaged JPEGs as libjpeg-turbo decodes them, so this decoder
// does the same: what libjpeg only warns about is decoded, and reported in
// [`JpegWarnings`]; what libjpeg refuses is an error here too. The picture
// after data runs out is mid grey.
//
// ## The shape of a file
//
// ```text
//   FFD8 │ FFxx len payload │ ... │ FFDA len header │ entropy data │ FFD9
//   SOI  │ header segments        │ SOS             │ (RSTn inside)│ EOI
// ```

use crate::color::{clamp_u8, ycbcr_to_rgb};
use crate::entropy::{
    decode_ac, decode_dc, is_prefix_code, next_marker, BitReader, HuffmanTable, CHROMA_AC_BITS,
    CHROMA_AC_HUFFVAL, CHROMA_DC_BITS, CHROMA_DC_HUFFVAL, LUMA_AC_BITS, LUMA_AC_HUFFVAL,
    LUMA_DC_BITS, LUMA_DC_HUFFVAL, MAX_DC_CATEGORY,
};
use crate::error::{filled, malformed, unsupported, JpegError};
use crate::idct::Idct;
use crate::limits::{mcu_shape, DecodeLimits, FrameLayout, Sampling};
use crate::quantize::{dequantize, ZIGZAG};
use crate::upsample::Plane;

// ---------------------------------------------------------------------------
// JPEG marker constants
// ---------------------------------------------------------------------------

const M_TEM: u8 = 0x01;
const M_SOF0: u8 = 0xC0;
const M_SOF1: u8 = 0xC1;
const M_DHT: u8 = 0xC4;
const M_DAC: u8 = 0xCC;
const M_RST0: u8 = 0xD0;
const M_RST7: u8 = 0xD7;
const M_SOI: u8 = 0xD8;
const M_EOI: u8 = 0xD9;
const M_SOS: u8 = 0xDA;
const M_DQT: u8 = 0xDB;
const M_DNL: u8 = 0xDC;
const M_DRI: u8 = 0xDD;
const M_APP0: u8 = 0xE0;
const M_APP14: u8 = 0xEE;
const M_APP15: u8 = 0xEF;
const M_COM: u8 = 0xFE;

/// What a marker this decoder does not read means, for the error message.
fn feature_name(marker: u8) -> Option<&'static str> {
    Some(match marker {
        0xC2 => "progressive JPEG (SOF2)",
        0xC3 => "lossless JPEG (SOF3)",
        0xC5..=0xC7 => "hierarchical JPEG (SOF5-SOF7)",
        0xC9..=0xCB | 0xCD..=0xCF => "arithmetic-coded JPEG (SOF9-SOF15)",
        0xDE | 0xDF => "hierarchical JPEG (DHP/EXP)",
        _ => return None,
    })
}

// ---------------------------------------------------------------------------
// What the decoder had to forgive
// ---------------------------------------------------------------------------

/// Damage that was decoded around, the way libjpeg-turbo does.
///
/// Both are false for an intact file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct JpegWarnings {
    /// The data ended too soon: blocks are missing (they are mid grey), or
    /// the file has no EOI marker.
    pub truncated: bool,
    /// Something was wrong and was skipped or guessed: stray bytes, a bad
    /// Huffman code, a misnumbered restart marker or odd scan parameters.
    pub corrupt: bool,
}

/// A decoded frame: size, RGBA pixels and warnings.
pub(crate) struct Raster {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) rgba: Vec<u8>,
    pub(crate) warnings: JpegWarnings,
}

// ---------------------------------------------------------------------------
// Decoder state
// ---------------------------------------------------------------------------

/// A Huffman table as DHT gave it. It is only judged if a scan uses it.
struct TableSpec {
    bits: [u8; 16],
    values: Vec<u8>,
}

/// One colour component as SOF describes it.
#[derive(Clone, Copy)]
struct Component {
    id: u8,
    sampling: Sampling,
    qtable: u8,
}

/// A frame that has passed every check SOF allows.
struct Frame {
    layout: FrameLayout,
    /// One (grey) or three.
    components: Vec<Component>,
}

/// Which Huffman tables the scan header gave one component.
#[derive(Clone, Copy)]
struct ScanSelectors {
    dc: usize,
    ac: usize,
}

/// Internal state accumulated while parsing the JPEG header segments.
#[derive(Default)]
struct DecoderState {
    frame: Option<Frame>,
    /// Quantization tables, row-major, by id.
    qtables: [Option<[u16; 64]>; 4],
    dc_tables: [Option<TableSpec>; 4],
    ac_tables: [Option<TableSpec>; 4],
    /// MCUs between restart markers; 0 means none.
    restart_interval: usize,
    /// An APP0 segment announced JFIF, which fixes the colour space.
    jfif: bool,
    /// The colour transform byte of an Adobe APP14 segment.
    adobe_transform: Option<u8>,
    warnings: JpegWarnings,
}

/// The file and how far it has been read.
struct Stream<'a> {
    data: &'a [u8],
    pos: usize,
    /// Told about the bytes read while searching for a marker.
    meter: &'a dyn WorkMeter,
}

impl<'a> Stream<'a> {
    /// The next marker, noting any bytes that had to be skipped to find it.
    fn marker(&mut self, warnings: &mut JpegWarnings) -> Option<u8> {
        let (marker, skipped) = next_marker(self.data, &mut self.pos, self.meter)?;
        warnings.corrupt |= skipped;
        Some(marker)
    }

    /// Read a length-prefixed segment payload (not including the marker).
    ///
    /// JPEG segment layout: marker(2) + length(2, big-endian) + payload.
    /// The length value includes the 2 length bytes themselves.
    fn segment(&mut self) -> Result<&'a [u8], JpegError> {
        const SHORT: JpegError = JpegError::Truncated("a segment runs past the end of the file");
        let rest = self.data.get(self.pos..).unwrap_or_default();
        let &[high, low, ..] = rest else {
            return Err(SHORT);
        };
        let len = usize::from(u16::from_be_bytes([high, low]));
        if len < 2 {
            return Err(malformed("segment length below 2"));
        }
        let payload = rest.get(2..len).ok_or(SHORT)?;
        self.pos = self.pos.saturating_add(len);
        Ok(payload)
    }

    /// Skip a segment nobody reads. libjpeg forgives a length below 2 here.
    fn skip_segment(&mut self) -> Result<&'a [u8], JpegError> {
        if matches!(self.data.get(self.pos..), Some([0, 0 | 1, ..])) {
            self.pos = self.pos.saturating_add(2);
            return Ok(&[]);
        }
        self.segment()
    }
}

// ---------------------------------------------------------------------------
// Main decoder entry point
// ---------------------------------------------------------------------------

/// Counts the work of searching the file for markers, so that a test can
/// hold those searches linear in the file (CWE-407). A wall clock is too
/// noisy for that.
///
/// These searches report how many bytes they looked at, once per search:
///
/// - each search for the next marker, before the scan, at restart resync, at
///   the end of the scan and after it;
/// - each run of `FF` fill bytes met while reading the scan's bits.
///
/// Segments skipped by their length, the bytes read as bits and the
/// identifiers looked at in a segment are not searches and are not reported.
///
/// Nothing is read back, so a meter cannot change the result. A panic in the
/// meter propagates to the caller; the decoder holds no state across calls,
/// so the next call is unaffected.
pub trait WorkMeter {
    /// `bytes` of the scan have just been looked at.
    fn scanned(&self, bytes: usize);
}

/// The meter of every decode that is not being measured: it does nothing.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoMeter;

impl WorkMeter for NoMeter {
    fn scanned(&self, _bytes: usize) {}
}

/// Decode a JPEG/JFIF byte stream into (width, height, RGBA pixels), within
/// the default [`DecodeLimits`].
pub fn decode_jpeg_inner(data: &[u8]) -> Result<(u32, u32, Vec<u8>), JpegError> {
    let raster = decode_within(data, &DecodeLimits::default(), &NoMeter)?;
    Ok((raster.width, raster.height, raster.rgba))
}

/// Decode with the caller's resource limits.
pub(crate) fn decode_within<'a>(
    data: &'a [u8],
    limits: &DecodeLimits,
    meter: &'a dyn WorkMeter,
) -> Result<Raster, JpegError> {
    if data.len() > limits.max_input_bytes {
        return Err(JpegError::InputTooLarge {
            len: data.len(),
            limit: limits.max_input_bytes,
        });
    }
    // Verify SOI marker (always FF D8).
    if !data.starts_with(&[0xFF, M_SOI]) {
        return Err(malformed("expected SOI (FF D8) at the start"));
    }

    let mut state = DecoderState::default();
    let mut stream = Stream {
        data,
        pos: 2, // Skip past SOI
        meter,
    };

    // Parse segments until we hit SOS.
    loop {
        let marker = stream
            .marker(&mut state.warnings)
            .ok_or(JpegError::Truncated("the file ends before the scan"))?;
        match marker {
            M_EOI => return Err(malformed("hit EOI before SOS: no image data")),
            M_SOF0 | M_SOF1 => parse_sof(stream.segment()?, limits, &mut state)?,
            M_SOS => {
                let header = stream.segment()?;
                // `stream.pos` is now the first byte of entropy-coded data.
                return decode_scan(header, stream, state);
            }
            _ => parse_misc(marker, &mut stream, &mut state)?,
        }
    }
}

/// Handle a marker that may stand before or after the scan.
fn parse_misc(marker: u8, stream: &mut Stream, state: &mut DecoderState) -> Result<(), JpegError> {
    match marker {
        M_DQT => parse_dqt(stream.segment()?, state),
        M_DHT => parse_dht(stream.segment()?, state),
        M_DRI => parse_dri(stream.segment()?, state),
        // Markers without a segment.
        M_TEM | M_RST0..=M_RST7 => Ok(()),
        M_APP0..=M_APP15 | M_COM | M_DNL | M_DAC => {
            let segment = stream.skip_segment()?;
            if marker == M_APP0 && segment.len() >= 14 && segment.starts_with(b"JFIF\0") {
                state.jfif = true;
            }
            if marker == M_APP14 && segment.starts_with(b"Adobe") {
                state.adobe_transform = segment.get(11).copied();
            }
            Ok(())
        }
        M_SOI => Err(malformed("a second SOI marker")),
        _ => Err(match feature_name(marker) {
            Some(name) => unsupported(name),
            None => malformed(format!("unexpected marker FF {marker:02X}")),
        }),
    }
}

// ---------------------------------------------------------------------------
// Segment parsers
// ---------------------------------------------------------------------------

/// Parse an SOF0 or SOF1 segment.
///
/// Layout: precision(1), height(2), width(2), count(1), then
/// `[id, sampling, qtable]` per component. The frame size is judged here,
/// before anything is sized from it.
fn parse_sof(seg: &[u8], limits: &DecodeLimits, state: &mut DecoderState) -> Result<(), JpegError> {
    if state.frame.is_some() {
        return Err(malformed("a second SOF0 segment"));
    }
    let &[precision, h_high, h_low, w_high, w_low, count, ref specs @ ..] = seg else {
        return Err(malformed("SOF0 segment too short"));
    };
    if precision != 8 {
        return Err(unsupported(format!("{precision}-bit samples")));
    }
    let height = u16::from_be_bytes([h_high, h_low]);
    let width = u16::from_be_bytes([w_high, w_low]);
    if width == 0 || height == 0 {
        return Err(malformed("zero dimensions in SOF0"));
    }
    if count != 1 && count != 3 {
        return Err(unsupported(format!(
            "{count} components (only 1 or 3 are read)"
        )));
    }
    if specs.len() != usize::from(count).saturating_mul(3) {
        return Err(malformed("SOF0 length does not match its component count"));
    }

    let mut components = Vec::with_capacity(usize::from(count));
    for &[id, factors, qtable] in specs.as_chunks::<3>().0 {
        let sampling = Sampling::from_byte(factors)
            .ok_or_else(|| malformed(format!("bad sampling factors {factors:02X}")))?;
        components.push(Component {
            id,
            sampling,
            qtable,
        });
    }
    // A lone component is never interleaved: its MCU is one block, whatever
    // factors it states.
    if let [lone] = components.as_mut_slice() {
        lone.sampling = Sampling { h: 1, v: 1 };
    }
    let factors: Vec<Sampling> = components.iter().map(|c| c.sampling).collect();
    let max = mcu_shape(&factors).ok_or_else(|| unsupported("these sampling factors"))?;
    state.frame = Some(Frame {
        layout: FrameLayout::plan(width, height, max, limits)?,
        components,
    });
    Ok(())
}

/// Parse a DQT segment, storing one or more 8- or 16-bit quantization tables.
fn parse_dqt(mut seg: &[u8], state: &mut DecoderState) -> Result<(), JpegError> {
    while let Some((&head, rest)) = seg.split_first() {
        let id = usize::from(head & 0x0F);
        if id >= 4 {
            return Err(malformed(format!("DQT: invalid table ID {id}")));
        }
        let size: usize = if head >> 4 == 0 { 1 } else { 2 };
        let length = size.saturating_mul(64);
        let Some((values, rest)) = rest.split_at_checked(length) else {
            return Err(malformed("DQT: table data cut short"));
        };
        // The file stores values in zigzag order; we store them in row-major order.
        let mut table = [0u16; 64];
        // `ZIGZAG[natural]` is where the file put that step.
        for (step, &at) in table.iter_mut().zip(&ZIGZAG) {
            let bytes = values.chunks(size).nth(at).into_iter().flatten();
            *step = bytes.fold(0, |acc, &byte| acc.wrapping_shl(8) | u16::from(byte));
        }
        // `id` is under 4, so this writes exactly its slot.
        for slot in state.qtables.iter_mut().skip(id).take(1) {
            *slot = Some(table);
        }
        seg = rest;
    }
    Ok(())
}

/// Parse a DHT segment, storing one or more Huffman tables.
fn parse_dht(mut seg: &[u8], state: &mut DecoderState) -> Result<(), JpegError> {
    while let Some((&head, rest)) = seg.split_first() {
        let class = usize::from(head >> 4); // 0 = DC, 1 = AC
        let id = usize::from(head & 0x0F);
        if class > 1 || id > 3 {
            return Err(malformed(format!(
                "DHT: unsupported table class/id {class}/{id}"
            )));
        }
        let Some((&bits, rest)) = rest.split_first_chunk::<16>() else {
            return Err(malformed("DHT: BITS array cut short"));
        };
        let total = bits
            .iter()
            .fold(0usize, |sum, &b| sum.saturating_add(b.into()));
        let split = rest.split_at_checked(total).filter(|_| total <= 256);
        let Some((huffval, rest)) = split else {
            return Err(malformed("DHT: HUFFVAL array cut short or too long"));
        };
        let mut table = Some(TableSpec {
            bits,
            values: huffval.to_vec(),
        });
        let tables = if class == 0 {
            &mut state.dc_tables
        } else {
            &mut state.ac_tables
        };
        // `id` is at most 3, so this writes exactly its slot.
        for slot in tables.iter_mut().skip(id).take(1) {
            *slot = table.take();
        }
        seg = rest;
    }
    Ok(())
}

/// Parse a DRI segment: the number of MCUs in a restart interval.
fn parse_dri(seg: &[u8], state: &mut DecoderState) -> Result<(), JpegError> {
    let &[high, low] = seg else {
        return Err(malformed("DRI segment is not 2 bytes"));
    };
    state.restart_interval = usize::from(u16::from_be_bytes([high, low]));
    Ok(())
}

/// Parse the SOS header of the one scan of a sequential file.
///
/// Layout: count(1), `[component id, Td<<4 | Ta]` per component, then
/// Ss, Se, Ah<<4 | Al. Returns the table ids for each frame component.
fn parse_sos(
    seg: &[u8],
    components: &[Component],
    warnings: &mut JpegWarnings,
) -> Result<Vec<ScanSelectors>, JpegError> {
    let count = usize::from(seg.first().copied().unwrap_or(0));
    let (pairs, parameters) = match seg {
        [_, pairs @ .., start, end, approximation]
            if (1..=4).contains(&count) && pairs.len() == count.saturating_mul(2) =>
        {
            (pairs, [*start, *end, *approximation])
        }
        _ => return Err(malformed("SOS length does not match its component count")),
    };
    if count != components.len() {
        return Err(unsupported("a scan without all the components"));
    }
    // A sequential scan has no use for these, so libjpeg only warns.
    warnings.corrupt |= parameters != [0, 63, 0];

    let mut selectors = Vec::with_capacity(count);
    for (&[id, tables], component) in pairs.as_chunks::<2>().0.iter().zip(components) {
        // libjpeg-turbo, too, only takes the frame's order.
        if id != component.id {
            return Err(malformed("SOS components do not match the frame's"));
        }
        selectors.push(ScanSelectors {
            dc: usize::from(tables >> 4),
            ac: usize::from(tables & 0x0F),
        });
    }
    Ok(selectors)
}

/// Make the lookup table for the scan's DC (`dc`) or AC table number `id`.
///
/// Ids 0 and 1 that no DHT defined mean the Annex K tables, as in
/// libjpeg-turbo (Motion-JPEG frames rely on it). A table must be a prefix
/// code, and a DC symbol, being a count of bits to read, at most 15.
fn scan_table(
    specs: &[Option<TableSpec>; 4],
    id: usize,
    dc: bool,
) -> Result<HuffmanTable, JpegError> {
    if let Some(spec) = specs.get(id).and_then(Option::as_ref) {
        if !is_prefix_code(&spec.bits) {
            return Err(malformed("DHT: over-subscribed Huffman code lengths"));
        }
        if let Some(category) = spec.values.iter().find(|&&v| dc && v > MAX_DC_CATEGORY) {
            return Err(malformed(format!(
                "DHT: DC category {category} out of range"
            )));
        }
        return Ok(HuffmanTable::new(&spec.bits, &spec.values));
    }
    let (bits, values) = match (id, dc) {
        (0, true) => (&LUMA_DC_BITS, LUMA_DC_HUFFVAL),
        (1, true) => (&CHROMA_DC_BITS, CHROMA_DC_HUFFVAL),
        (0, false) => (&LUMA_AC_BITS, LUMA_AC_HUFFVAL),
        (1, false) => (&CHROMA_AC_BITS, CHROMA_AC_HUFFVAL),
        _ => return Err(malformed(format!("Huffman table {id} not defined"))),
    };
    Ok(HuffmanTable::new(bits, values))
}

/// Is the data RGB rather than YCbCr? The same precedence libjpeg uses.
fn is_rgb(state: &DecoderState, components: &[Component]) -> bool {
    if state.jfif {
        return false;
    }
    match state.adobe_transform {
        Some(transform) => transform == 0,
        None => components.iter().map(|c| c.id).eq(*b"RGB"),
    }
}

// ---------------------------------------------------------------------------
// Scan decoder
// ---------------------------------------------------------------------------

/// Everything needed to decode the blocks of one component.
struct BlockDecoder {
    qtable: [u16; 64],
    dc: HuffmanTable,
    ac: HuffmanTable,
    sampling: Sampling,
    /// The DC difference is relative to this component's previous block.
    predictor: i32,
    /// The samples, padded to whole MCUs. Blocks never decoded stay grey.
    plane: Vec<u8>,
}

impl BlockDecoder {
    /// Decode one block and write its 8x8 samples at `plane[origin..]`.
    fn decode_block(&mut self, reader: &mut BitReader, idct: &Idct, origin: usize, stride: usize) {
        // libjpeg keeps the sum in an int and the coefficient in 16 bits,
        // both wrapping; only nonsense data gets that far.
        let diff = decode_dc(reader, &self.dc);
        self.predictor = self.predictor.wrapping_add(i32::from(diff));

        let mut ac = [0i16; 63];
        decode_ac(reader, &mut ac, &self.ac);

        // Inverse zigzag to row-major order, dequantizing on the way.
        let [low, high, ..] = self.predictor.to_le_bytes();
        let mut zigzag = [0i16; 64];
        let decoded = std::iter::once(i16::from_le_bytes([low, high])).chain(ac);
        for (slot, value) in zigzag.iter_mut().zip(decoded) {
            *slot = value;
        }
        let mut coefficients = [[0.0f32; 8]; 8];
        let flat = coefficients.as_flattened_mut();
        for ((out, &at), &step) in flat.iter_mut().zip(&ZIGZAG).zip(&self.qtable) {
            *out = dequantize(zigzag.get(at).copied().unwrap_or_default(), step);
        }

        // Level un-shift: the encoder subtracted 128 to centre the samples.
        for (row, values) in idct.transform(&coefficients).iter().enumerate() {
            let start = origin.saturating_add(row.saturating_mul(stride));
            // In range for every block of the frame (proved in limits/proofs.rs).
            let row_of_block = self.plane.iter_mut().skip(start).take(8);
            for (sample, &value) in row_of_block.zip(values) {
                *sample = clamp_u8(value + 128.0);
            }
        }
    }
}

/// Where the block at (`block_row`, `block_column`) of the MCU at (`row`,
/// `column`) starts in its component's plane.
pub(crate) fn block_origin(
    (row, column): (usize, usize),
    (block_row, block_column): (usize, usize),
    sampling: Sampling,
    stride: usize,
) -> usize {
    let line = row
        .saturating_mul(sampling.v)
        .saturating_add(block_row)
        .saturating_mul(8);
    let across = column
        .saturating_mul(sampling.h)
        .saturating_add(block_column)
        .saturating_mul(8);
    line.saturating_mul(stride).saturating_add(across)
}

/// Decode the scan that follows the SOS header, then the rest of the file.
fn decode_scan(
    header: &[u8],
    mut stream: Stream,
    mut state: DecoderState,
) -> Result<Raster, JpegError> {
    let frame = state
        .frame
        .take()
        .ok_or_else(|| malformed("no SOF0 frame header before the scan"))?;
    let selectors = parse_sos(header, &frame.components, &mut state.warnings)?;
    let rgb = is_rgb(&state, &frame.components);
    let layout = frame.layout;

    // Judge every table before allocating the planes.
    let mut decoders = Vec::with_capacity(frame.components.len());
    for (component, selected) in frame.components.iter().zip(selectors) {
        let id = component.qtable;
        decoders.push(BlockDecoder {
            qtable: state
                .qtables
                .get(usize::from(id))
                .copied()
                .flatten()
                .ok_or_else(|| malformed(format!("quantization table {id} not defined")))?,
            dc: scan_table(&state.dc_tables, selected.dc, true)?,
            ac: scan_table(&state.ac_tables, selected.ac, false)?,
            sampling: component.sampling,
            predictor: 0,
            plane: Vec::new(),
        });
    }
    for decoder in &mut decoders {
        decoder.plane = filled(layout.plane_len(decoder.sampling), 128)?;
    }

    let scan = stream.data.get(stream.pos..).unwrap_or_default();
    let mut reader = BitReader::new(scan).with_meter(stream.meter);
    let idct = Idct::new();
    let mcus = layout.mcus_wide.saturating_mul(layout.mcus_tall);
    for mcu in 0..mcus {
        // Between intervals: a restart marker, numbered modulo 8, after
        // which the bits are byte aligned and the predictors start again.
        // An interval of 0 means none: the remainder is then `None`.
        if mcu != 0 && mcu.checked_rem(state.restart_interval) == Some(0) {
            let intervals = mcu.checked_div(state.restart_interval).unwrap_or(0);
            let number = intervals.saturating_sub(1) & 7;
            reader.restart(u8::try_from(number).unwrap_or(0));
            for decoder in &mut decoders {
                decoder.predictor = 0;
            }
        }
        // Once the data has run out, the rest of the interval stays grey.
        if reader.starved {
            continue;
        }

        let row = mcu.checked_div(layout.mcus_wide).unwrap_or(0);
        let column = mcu.checked_rem(layout.mcus_wide).unwrap_or(0);
        for decoder in &mut decoders {
            let Sampling { h: across, v: down } = decoder.sampling;
            let stride = layout.mcus_wide.saturating_mul(across).saturating_mul(8);
            for block_row in 0..down {
                for block_column in 0..across {
                    let origin = block_origin(
                        (row, column),
                        (block_row, block_column),
                        decoder.sampling,
                        stride,
                    );
                    decoder.decode_block(&mut reader, &idct, origin, stride);
                }
            }
        }
    }

    // The file should end here with EOI. libjpeg reads on to find it, so a
    // second frame or scan is still an error; running out is only a warning.
    let mut marker = reader.take_marker();
    stream.pos = stream.pos.saturating_add(reader.position());
    state.warnings.truncated |= reader.truncated;
    state.warnings.corrupt |= reader.corrupt;
    while marker != M_EOI {
        let parsed = match marker {
            M_SOF0 | M_SOF1 => Err(malformed("a second SOF0 segment")),
            M_SOS => Err(unsupported("a second scan")),
            _ => parse_misc(marker, &mut stream, &mut state),
        };
        match parsed {
            // A comment or APP segment cut off by the end of the file costs
            // nothing. A cut-off table is refused, as libjpeg refuses it.
            Err(JpegError::Truncated(_))
                if matches!(marker, M_APP0..=M_APP15 | M_COM | M_DNL | M_DAC) =>
            {
                state.warnings.truncated = true
            }
            other => other?,
        }
        marker = stream.marker(&mut state.warnings).unwrap_or_else(|| {
            state.warnings.truncated = true;
            M_EOI
        });
    }

    let rgba = to_rgba(&layout, &decoders, rgb)?;
    Ok(Raster {
        width: layout.width,
        height: layout.height,
        rgba,
        warnings: state.warnings,
    })
}

/// Upsample the planes, convert to RGB and crop to the image size.
fn to_rgba(
    layout: &FrameLayout,
    decoders: &[BlockDecoder],
    rgb: bool,
) -> Result<Vec<u8>, JpegError> {
    let width = usize::try_from(layout.width).map_err(|_| JpegError::SizeOverflow)?;
    let height = usize::try_from(layout.height).map_err(|_| JpegError::SizeOverflow)?;
    let planes: Vec<Plane> = decoders
        .iter()
        .map(|decoder| {
            // Image pixels per sample of this component.
            let h = layout.max.h.checked_div(decoder.sampling.h).unwrap_or(1);
            let v = layout.max.v.checked_div(decoder.sampling.v).unwrap_or(1);
            Plane {
                samples: &decoder.plane,
                stride: layout
                    .mcus_wide
                    .saturating_mul(decoder.sampling.h)
                    .saturating_mul(8),
                width: width.div_ceil(h.max(1)),
                height: height.div_ceil(v.max(1)),
                h,
                v,
            }
        })
        .collect();

    let mut rgba = filled(layout.rgba_len, 255)?; // alpha stays 255
                                                  // One scratch row a plane, in one buffer.
    let mut scratch = filled(width.saturating_mul(planes.len()), 0)?;
    for (y, pixels) in rgba.chunks_mut(width.saturating_mul(4).max(4)).enumerate() {
        for (plane, row) in planes.iter().zip(scratch.chunks_mut(width.max(1))) {
            plane.expand_row(y, row);
        }
        let mut rows = scratch.chunks(width.max(1));
        let first = rows.next().unwrap_or_default();
        match (rows.next(), rows.next()) {
            (Some(second), Some(third)) => {
                let samples = first.iter().zip(second).zip(third);
                for (pixel, ((&a, &b), &c)) in pixels.as_chunks_mut::<4>().0.iter_mut().zip(samples)
                {
                    let (r, g, blue) = if rgb {
                        (a, b, c)
                    } else {
                        ycbcr_to_rgb(a.into(), b.into(), c.into())
                    };
                    *pixel = [r, g, blue, 255];
                }
            }
            // One component: grey.
            _ => {
                for (pixel, &grey) in pixels.as_chunks_mut::<4>().0.iter_mut().zip(first) {
                    *pixel = [grey, grey, grey, 255];
                }
            }
        }
    }
    Ok(rgba)
}
