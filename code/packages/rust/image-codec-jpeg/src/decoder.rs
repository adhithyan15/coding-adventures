// # decoder.rs — JPEG baseline decoder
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
//   3. Upsample the chroma planes to full size
//   4. Convert YCbCr → RGB, output as RGBA (alpha = 255)
//
// ## What is accepted
//
// Baseline sequential DCT (SOF0), 8-bit samples, three YCbCr components in
// one interleaved scan, 4:4:4, 4:2:2, 4:4:0 or 4:2:0 sampling, and restart
// intervals. Everything else is refused by name. Nothing is guessed: data that
// ends early or breaks a rule is an error, never a partly filled image.
//
// ## The shape of a file
//
// ```text
//   FFD8 │ FFxx len payload │ ... │ FFDA len header │ entropy data │ FFD9
//   SOI  │ header segments        │ SOS             │ (RSTn inside)│ EOI
// ```

use std::collections::HashMap;

use dsp_dct::{idct_2d, DctNorm, DctType};

use crate::color::ycbcr_to_rgb;
use crate::entropy::{
    build_decode_table, decode_ac, decode_dc, is_prefix_code, BitReader, CHROMA_AC_BITS,
    CHROMA_AC_HUFFVAL, CHROMA_DC_BITS, CHROMA_DC_HUFFVAL, LUMA_AC_BITS, LUMA_AC_HUFFVAL,
    LUMA_DC_BITS, LUMA_DC_HUFFVAL, MAX_AC_CATEGORY, MAX_DC_CATEGORY,
};
use crate::error::{malformed, unsupported, JpegError};
use crate::limits::{DecodeLimits, FrameLayout, Sampling};
use crate::quantize::{dequantize, IZIGZAG};
use crate::upsample::Chroma;

// ---------------------------------------------------------------------------
// JPEG marker constants
// ---------------------------------------------------------------------------

const M_SOF0: u8 = 0xC0;
const M_DHT: u8 = 0xC4;
const M_SOI: u8 = 0xD8;
const M_EOI: u8 = 0xD9;
const M_SOS: u8 = 0xDA;
const M_DQT: u8 = 0xDB;
const M_DRI: u8 = 0xDD;
const M_APP0: u8 = 0xE0;
const M_APP14: u8 = 0xEE;
const M_APP15: u8 = 0xEF;
const M_COM: u8 = 0xFE;

/// The first of the eight restart markers.
const M_RST0: u8 = 0xD0;

/// What a marker this decoder does not read means, for the error message.
fn feature_name(marker: u8) -> Option<&'static str> {
    Some(match marker {
        0xC1 => "extended sequential JPEG (SOF1)",
        0xC2 => "progressive JPEG (SOF2)",
        0xC3 => "lossless JPEG (SOF3)",
        0xC5..=0xC7 => "hierarchical JPEG (SOF5-SOF7)",
        0xC9..=0xCB | 0xCD..=0xCF => "arithmetic-coded JPEG (SOF9-SOF15)",
        0xCC => "arithmetic coding conditioning (DAC)",
        0xDC => "a late line count (DNL)",
        0xDE | 0xDF => "hierarchical JPEG (DHP/EXP)",
        _ => return None,
    })
}

// ---------------------------------------------------------------------------
// Decoder state
// ---------------------------------------------------------------------------

type HuffmanTable = HashMap<(u16, u8), u8>;

/// One colour component as SOF0 describes it.
#[derive(Clone, Copy)]
struct Component {
    id: u8,
    qtable: usize,
}

/// A frame that has passed every check SOF0 allows.
struct Frame {
    layout: FrameLayout,
    components: [Component; 3],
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
    dc_tables: [Option<HuffmanTable>; 2],
    ac_tables: [Option<HuffmanTable>; 2],
    /// MCUs between restart markers; 0 means none.
    restart_interval: usize,
    /// An APP0 segment announced JFIF, which fixes the colour space.
    jfif: bool,
    /// The colour transform byte of an Adobe APP14 segment.
    adobe_transform: Option<u8>,
}

// ---------------------------------------------------------------------------
// Main decoder entry point
// ---------------------------------------------------------------------------

/// Decode a JPEG/JFIF byte stream into (width, height, RGBA pixels), within
/// the default [`DecodeLimits`].
pub fn decode_jpeg_inner(data: &[u8]) -> Result<(u32, u32, Vec<u8>), JpegError> {
    decode_within(data, &DecodeLimits::default())
}

/// [`decode_jpeg_inner`] with the caller's resource limits.
pub(crate) fn decode_within(
    data: &[u8],
    limits: &DecodeLimits,
) -> Result<(u32, u32, Vec<u8>), JpegError> {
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
    let mut pos = 2; // Skip past SOI

    // Parse segments until we hit SOS.
    loop {
        let marker = read_marker(data, &mut pos)?;
        match marker {
            M_EOI => return Err(malformed("hit EOI before SOS: no image data")),
            M_SOF0 => parse_sof0(read_segment(data, &mut pos)?, limits, &mut state)?,
            M_DQT => parse_dqt(read_segment(data, &mut pos)?, &mut state)?,
            M_DHT => parse_dht(read_segment(data, &mut pos)?, &mut state)?,
            M_DRI => parse_dri(read_segment(data, &mut pos)?, &mut state)?,
            M_SOS => {
                let header = read_segment(data, &mut pos)?;
                // `pos` is now the first byte of entropy-coded data.
                return decode_scan(header, &data[pos..], &state);
            }
            M_APP0..=M_APP15 | M_COM => {
                let segment = read_segment(data, &mut pos)?;
                if marker == M_APP0 && segment.starts_with(b"JFIF\0") {
                    state.jfif = true;
                }
                if marker == M_APP14 && segment.starts_with(b"Adobe") {
                    state.adobe_transform = segment.get(11).copied();
                }
            }
            _ => {
                return Err(match feature_name(marker) {
                    Some(name) => unsupported(name),
                    None => malformed(format!("unexpected marker FF {marker:02X}")),
                })
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Segment parsers
// ---------------------------------------------------------------------------

/// Read `FF xx`, allowing any number of extra `FF` fill bytes.
fn read_marker(data: &[u8], pos: &mut usize) -> Result<u8, JpegError> {
    const SHORT: JpegError = JpegError::Truncated("the file ends before the scan");
    let first = *data.get(*pos).ok_or(SHORT)?;
    if first != 0xFF {
        return Err(malformed(format!(
            "expected a marker at byte {}, found {first:02X}",
            *pos
        )));
    }
    while data.get(*pos) == Some(&0xFF) {
        *pos += 1;
    }
    let marker = *data.get(*pos).ok_or(SHORT)?;
    *pos += 1;
    Ok(marker)
}

/// Read a length-prefixed segment payload (not including the marker).
///
/// JPEG segment layout: marker(2) + length(2, big-endian) + payload.
/// The length value includes the 2 length bytes themselves.
fn read_segment<'a>(data: &'a [u8], pos: &mut usize) -> Result<&'a [u8], JpegError> {
    const SHORT: JpegError = JpegError::Truncated("a segment runs past the end of the file");
    let rest = &data[*pos..];
    let &[high, low, ..] = rest else {
        return Err(SHORT);
    };
    let len = usize::from(u16::from_be_bytes([high, low]));
    if len < 2 {
        return Err(malformed("segment length below 2"));
    }
    let payload = rest.get(2..len).ok_or(SHORT)?;
    *pos += len;
    Ok(payload)
}

/// Parse an SOF0 segment.
///
/// Layout: precision(1), height(2), width(2), count(1), then
/// `[id, sampling, qtable]` per component. The frame size is judged here,
/// before anything is sized from it.
fn parse_sof0(
    seg: &[u8],
    limits: &DecodeLimits,
    state: &mut DecoderState,
) -> Result<(), JpegError> {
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
    if count != 3 {
        return Err(unsupported(format!("{count} components (only 3 are read)")));
    }
    let Ok::<[u8; 9], _>([id0, s0, q0, id1, s1, q1, id2, s2, q2]) = specs.try_into() else {
        return Err(malformed("SOF0 length does not match its component count"));
    };
    if id0 == id1 || id0 == id2 || id1 == id2 {
        return Err(malformed("duplicate component id in SOF0"));
    }
    let sampling = Sampling::from_bytes(s0, s1, s2)
        .ok_or_else(|| unsupported(format!("sampling factors {s0:02X} {s1:02X} {s2:02X}")))?;
    // There are four table slots; the id is later used to pick one.
    if let Some(id) = [q0, q1, q2].into_iter().find(|&id| id > 3) {
        return Err(malformed(format!("invalid quantization table ID {id}")));
    }
    let component = |id, qtable| Component {
        id,
        qtable: usize::from(qtable),
    };
    state.frame = Some(Frame {
        layout: FrameLayout::plan(width, height, sampling, limits)?,
        components: [component(id0, q0), component(id1, q1), component(id2, q2)],
    });
    Ok(())
}

/// Parse a DQT segment, storing one or more 8-bit quantization tables.
fn parse_dqt(mut seg: &[u8], state: &mut DecoderState) -> Result<(), JpegError> {
    while let Some((&head, rest)) = seg.split_first() {
        let id = usize::from(head & 0x0F);
        if id >= 4 {
            return Err(malformed(format!("DQT: invalid table ID {id}")));
        }
        if head >> 4 != 0 {
            return Err(unsupported("16-bit quantization tables"));
        }
        if rest.len() < 64 {
            return Err(malformed("DQT: table data cut short"));
        }
        let (values, rest) = rest.split_at(64);
        if values.contains(&0) {
            return Err(malformed("DQT: a quantization value of zero"));
        }
        // The file stores values in zigzag order; we store them in row-major order.
        let mut table = [0u16; 64];
        for (zz_pos, &value) in values.iter().enumerate() {
            table[IZIGZAG[zz_pos]] = u16::from(value);
        }
        state.qtables[id] = Some(table);
        seg = rest;
    }
    Ok(())
}

/// Parse a DHT segment, storing one or more Huffman decode tables.
fn parse_dht(mut seg: &[u8], state: &mut DecoderState) -> Result<(), JpegError> {
    while let Some((&head, rest)) = seg.split_first() {
        let class = usize::from(head >> 4); // 0 = DC, 1 = AC
        let id = usize::from(head & 0x0F);
        if class > 1 || id > 1 {
            return Err(malformed(format!(
                "DHT: unsupported table class/id {class}/{id}"
            )));
        }
        if rest.len() < 16 {
            return Err(malformed("DHT: BITS array cut short"));
        }
        let (counts, rest) = rest.split_at(16);
        let mut bits = [0u8; 16];
        bits.copy_from_slice(counts);
        let total: usize = bits.iter().map(|&b| usize::from(b)).sum();
        if rest.len() < total {
            return Err(malformed("DHT: HUFFVAL array cut short"));
        }
        let (huffval, rest) = rest.split_at(total);
        validate_huffman_table(class, &bits, huffval)?;
        let table = Some(build_decode_table(&bits, huffval));
        if class == 0 {
            state.dc_tables[id] = table;
        } else {
            state.ac_tables[id] = table;
        }
        seg = rest;
    }
    Ok(())
}

/// Refuse a table that is not a prefix code, that lists a symbol twice, or
/// that names a category no 8-bit baseline stream can contain.
///
/// A DC symbol is a category. An AC symbol is `run << 4 | category`.
fn validate_huffman_table(class: usize, bits: &[u8; 16], huffval: &[u8]) -> Result<(), JpegError> {
    if !is_prefix_code(bits) {
        return Err(malformed("DHT: over-subscribed Huffman code lengths"));
    }
    let (kind, mask, max) = if class == 0 {
        ("DC", 0xFF, MAX_DC_CATEGORY)
    } else {
        ("AC", 0x0F, MAX_AC_CATEGORY)
    };
    let mut seen = [false; 256];
    for &symbol in huffval {
        let category = symbol & mask;
        if category > max {
            return Err(malformed(format!(
                "DHT: {kind} category {category} out of range"
            )));
        }
        if std::mem::replace(&mut seen[usize::from(symbol)], true) {
            return Err(malformed(format!(
                "DHT: symbol 0x{symbol:02X} listed twice"
            )));
        }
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

/// Parse the SOS header of the one interleaved scan of a baseline file.
///
/// Layout: count(1), `[component id, Td<<4 | Ta]` per component, then
/// Ss, Se, Ah<<4 | Al. Returns the table ids for each frame component.
fn parse_sos(seg: &[u8], components: &[Component; 3]) -> Result<[ScanSelectors; 3], JpegError> {
    if seg.first() != Some(&3) {
        return Err(unsupported("a scan without all three components"));
    }
    let Ok::<[u8; 10], _>([_, c0, t0, c1, t1, c2, t2, ss, se, approx]) = seg.try_into() else {
        return Err(malformed("SOS length does not match its component count"));
    };
    if [ss, se, approx] != [0, 63, 0] {
        return Err(malformed(
            "SOS spectral selection is not that of a sequential scan",
        ));
    }
    let mut selectors = [ScanSelectors { dc: 0, ac: 0 }; 3];
    for ((slot, component), (id, tables)) in
        selectors
            .iter_mut()
            .zip(components)
            .zip([(c0, t0), (c1, t1), (c2, t2)])
    {
        // T.81 requires the scan to list components in frame order.
        if id != component.id {
            return Err(malformed("SOS components do not match the frame's"));
        }
        let (dc, ac) = (usize::from(tables >> 4), usize::from(tables & 0x0F));
        if dc > 1 || ac > 1 {
            return Err(malformed("SOS names a Huffman table id above 1"));
        }
        *slot = ScanSelectors { dc, ac };
    }
    Ok(selectors)
}

/// Is the data RGB rather than YCbCr? The same precedence libjpeg uses.
fn is_rgb(state: &DecoderState, components: &[Component; 3]) -> bool {
    if state.jfif {
        return false;
    }
    match state.adobe_transform {
        Some(transform) => transform == 0,
        None => components.map(|c| c.id) == *b"RGB",
    }
}

// ---------------------------------------------------------------------------
// Scan decoder
// ---------------------------------------------------------------------------

/// Everything needed to decode the blocks of one component.
struct BlockDecoder<'a> {
    qtable: &'a [u16; 64],
    dc: &'a HuffmanTable,
    ac: &'a HuffmanTable,
    /// The DC difference is relative to this component's previous block.
    predictor: i16,
}

impl BlockDecoder<'_> {
    /// Decode one block and write its 8x8 samples at `plane[origin..]`.
    fn decode_into(
        &mut self,
        reader: &mut BitReader,
        plane: &mut [u8],
        origin: usize,
        stride: usize,
    ) -> Result<(), JpegError> {
        // The predictor accumulates across a whole interval, so a file can
        // walk it past 16 bits one legal step at a time.
        let diff = decode_dc(reader, self.dc)?;
        self.predictor = self
            .predictor
            .checked_add(diff)
            .ok_or_else(|| malformed("DC predictor overflow"))?;

        let mut ac = [0i16; 63];
        decode_ac(reader, &mut ac, self.ac)?;

        // Inverse zigzag to row-major order, dequantizing on the way.
        let mut coefficients = [0.0f32; 64];
        let zigzag = std::iter::once(self.predictor).chain(ac);
        for (zz_pos, value) in zigzag.enumerate() {
            let pos = IZIGZAG[zz_pos];
            coefficients[pos] = dequantize(value, self.qtable[pos]);
        }

        let spatial = idct_2d(&coefficients, 8, 8, DctType::III, DctNorm::Ortho)
            .expect("an 8x8 block is a valid transform size");

        // Level un-shift: the encoder subtracted 128 to centre the samples.
        for (row, values) in spatial.chunks_exact(8).enumerate() {
            let out = &mut plane[origin + row * stride..][..8];
            for (sample, &value) in out.iter_mut().zip(values) {
                *sample = (value + 128.0).round().clamp(0.0, 255.0) as u8;
            }
        }
        Ok(())
    }
}

/// Decode the scan that follows the SOS header into RGBA pixels.
fn decode_scan(
    header: &[u8],
    data: &[u8],
    state: &DecoderState,
) -> Result<(u32, u32, Vec<u8>), JpegError> {
    let frame = state
        .frame
        .as_ref()
        .ok_or_else(|| malformed("no SOF0 frame header before the scan"))?;
    let selectors = parse_sos(header, &frame.components)?;
    if is_rgb(state, &frame.components) {
        return Err(unsupported("RGB colour space"));
    }
    let layout = frame.layout;
    // Before allocating: the file must be long enough to hold every block.
    if data.len() < layout.min_scan_bytes {
        return Err(JpegError::Truncated(
            "the scan is too short for the declared size",
        ));
    }

    // A table id no DHT defined means the Annex K table for that id, as
    // libjpeg-turbo does for Motion-JPEG frames.
    let standard_dc = [
        build_decode_table(&LUMA_DC_BITS, LUMA_DC_HUFFVAL),
        build_decode_table(&CHROMA_DC_BITS, CHROMA_DC_HUFFVAL),
    ];
    let standard_ac = [
        build_decode_table(&LUMA_AC_BITS, LUMA_AC_HUFFVAL),
        build_decode_table(&CHROMA_AC_BITS, CHROMA_AC_HUFFVAL),
    ];
    let block_decoder = |index: usize| -> Result<BlockDecoder, JpegError> {
        let id = frame.components[index].qtable;
        let selected = selectors[index];
        Ok(BlockDecoder {
            qtable: state.qtables[id]
                .as_ref()
                .ok_or_else(|| malformed(format!("quantization table {id} not defined")))?,
            dc: state.dc_tables[selected.dc]
                .as_ref()
                .unwrap_or(&standard_dc[selected.dc]),
            ac: state.ac_tables[selected.ac]
                .as_ref()
                .unwrap_or(&standard_ac[selected.ac]),
            predictor: 0,
        })
    };
    let mut decoders = [block_decoder(0)?, block_decoder(1)?, block_decoder(2)?];

    let Sampling { h, v } = layout.sampling;
    let mut planes = [
        vec![0u8; layout.luma_len],
        vec![0u8; layout.chroma_len],
        vec![0u8; layout.chroma_len],
    ];
    // Luma blocks per MCU in each direction; chroma has one.
    let blocks = [(h, v), (1, 1), (1, 1)];

    let mut reader = BitReader::new(data);
    let mcus = layout.mcus_wide * layout.mcus_tall;
    for mcu in 0..mcus {
        // Between intervals: a restart marker, numbered modulo 8, after
        // which the bits are byte aligned and the predictors start again.
        if state.restart_interval != 0 && mcu != 0 && mcu % state.restart_interval == 0 {
            let number = (mcu / state.restart_interval - 1) % 8;
            let expected = M_RST0 + number as u8;
            match reader.take_marker()? {
                marker if marker == expected => {}
                M_EOI => return Err(JpegError::Truncated("EOI before the last restart interval")),
                marker => {
                    return Err(malformed(format!(
                        "expected restart marker FF {expected:02X}, found FF {marker:02X}"
                    )))
                }
            }
            for decoder in &mut decoders {
                decoder.predictor = 0;
            }
        }

        let (row, column) = (mcu / layout.mcus_wide, mcu % layout.mcus_wide);
        for ((decoder, plane), (across, down)) in decoders.iter_mut().zip(&mut planes).zip(blocks) {
            let stride = layout.mcus_wide * across * 8;
            for block_row in 0..down {
                for block_column in 0..across {
                    let origin = (row * down + block_row) * 8 * stride
                        + (column * across + block_column) * 8;
                    decoder.decode_into(&mut reader, plane, origin, stride)?;
                }
            }
        }
    }

    // Only EOI may follow the last block. Bytes after EOI are ignored.
    match reader.take_marker()? {
        M_EOI => {}
        marker => {
            return Err(malformed(format!(
                "expected EOI after the scan, found FF {marker:02X}"
            )))
        }
    }

    Ok((layout.width, layout.height, to_rgba(&layout, &planes)))
}

/// Upsample the chroma planes, convert to RGB and crop to the image size.
fn to_rgba(layout: &FrameLayout, planes: &[Vec<u8>; 3]) -> Vec<u8> {
    let (width, height) = (layout.width as usize, layout.height as usize);
    let Sampling { h, v } = layout.sampling;
    let chroma = |samples| Chroma {
        samples,
        stride: layout.mcus_wide * 8,
        width: width.div_ceil(h),
        height: height.div_ceil(v),
        h,
        v,
    };
    let (blue, red) = (chroma(&planes[1]), chroma(&planes[2]));
    let luma_stride = layout.mcus_wide * h * 8;

    let mut rgba = vec![255u8; layout.rgba_len]; // alpha stays 255
    let mut cb = vec![0u8; width];
    let mut cr = vec![0u8; width];
    for (row, pixels) in rgba.chunks_exact_mut(width * 4).enumerate() {
        blue.expand_row(row, &mut cb);
        red.expand_row(row, &mut cr);
        let luma = &planes[0][row * luma_stride..][..width];
        for ((pixel, &y), (&cb, &cr)) in
            pixels.chunks_exact_mut(4).zip(luma).zip(cb.iter().zip(&cr))
        {
            let (r, g, b) = ycbcr_to_rgb(y.into(), cb.into(), cr.into());
            pixel[..3].copy_from_slice(&[r, g, b]);
        }
    }
    rgba
}
