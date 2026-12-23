//! AIFF / AIFC (`FORM`) container parser and encoder (**AUD06**).
//!
//! Supports:
//! - Standard big-endian `AIFF` PCM (`8`, `16`, `24`, `32`-bit)
//! - Compressed/extended `AIFC`: `NONE` (big-endian PCM), `sowt` (little-endian PCM),
//!   `fl32` / `FL32` (32-bit big-endian IEEE float), `fl64` / `FL64` (64-bit big-endian IEEE float)
//! - Chunks: `COMM`, `SSND` (`offset`, `block_size`), `MARK` markers (`<= MAX_LABELS`),
//!   `NAME`, and `AUTH`
//! - Safe, zero-`unsafe`, overflow-proof 80-bit IEEE 754 extended-precision float
//!   sample-rate decoder & encoder (rejecting `NaN`, `±Inf`, subnormals, negative,
//!   unnormalized mantissas, and out-of-range rates without bit shifts `> 63`).

use crate::error::{
    charge_work, checked_alloc_len, validate_channel_count, validate_clean_text,
    validate_finite_f32, validate_finite_f64, validate_sample_rate, ContainerError, MAX_FRAMES,
    MAX_LABELS, MAX_TEXT_BYTES,
};
use crate::warrant_ops::{
    checked_riff_chunk_end, validate_audio_frame_bytes, validate_chunk_budget,
    validate_container_bytes, validate_label_count,
};
use crate::AudioSamples;

const FORM_MAGIC: [u8; 4] = *b"FORM";
const FORM_AIFF: [u8; 4] = *b"AIFF";
const FORM_AIFC: [u8; 4] = *b"AIFC";

/// AIFF container variant (`FORM` form type).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AiffVariant {
    /// Uncompressed big-endian `AIFF`.
    Aiff,
    /// Extended `AIFC` supporting `NONE`, `sowt`, `fl32`, and `fl64`.
    Aifc,
}

/// Supported `AIFC` / `AIFF` compression encodings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AiffCompression {
    /// `NONE` — big-endian signed integer PCM (`8`, `16`, `24`, `32`-bit).
    None,
    /// `sowt` — little-endian signed integer PCM (`16`, `24`, `32`-bit).
    Sowt,
    /// `fl32` — big-endian 32-bit IEEE 754 float.
    Fl32,
    /// `fl64` — big-endian 64-bit IEEE 754 float.
    Fl64,
}

impl AiffCompression {
    /// FourCC tag written in `AIFC` `COMM` chunks.
    pub const fn fourcc(self) -> [u8; 4] {
        match self {
            Self::None => *b"NONE",
            Self::Sowt => *b"sowt",
            Self::Fl32 => *b"fl32",
            Self::Fl64 => *b"fl64",
        }
    }
}

/// A single AIFF `MARK` marker entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AiffMarker {
    /// Unique marker identifier.
    pub id: u16,
    /// Sample frame position.
    pub position: u32,
    /// Marker name (UTF-8, `<= 255` bytes per AIFF Pascal string).
    pub name: String,
}

/// Decoded or encodable AIFF / AIFC container.
#[derive(Debug, Clone, PartialEq)]
pub struct AiffFile {
    /// `AIFF` or `AIFC`.
    pub variant: AiffVariant,
    /// Sample compression mode (`None` for plain `AIFF`).
    pub compression: AiffCompression,
    /// Sample rate in Hertz (`8000..=384000`).
    pub sample_rate_hz: u32,
    /// Optional `NAME` chunk text.
    pub name: Option<String>,
    /// Optional `AUTH` chunk text.
    pub author: Option<String>,
    /// Optional `MARK` chunk markers.
    pub markers: Vec<AiffMarker>,
    /// Planar audio samples (`[channel][frame]`).
    pub samples: AudioSamples,
}

/// Safely decode an 80-bit IEEE 754 big-endian extended-precision float sample rate
/// into an exact `u32` Hertz value in `[8000, 384000]`.
///
/// Rejects negative sign, `NaN`, `±Inf`, zero, subnormals, pseudo-denormals
/// (explicit integer bit 63 == 0), fractional rates, and out-of-range rates,
/// never executing a bit shift `>= 64`.
pub fn decode_extended_80(bytes: &[u8; 10]) -> Result<u32, ContainerError> {
    let sign = (bytes[0] >> 7) & 1;
    if sign != 0 {
        return Err(ContainerError::InvalidParameter {
            field: "sample_rate",
            reason: "80-bit extended sample rate cannot be negative".to_string(),
        });
    }
    let exp = u16::from_be_bytes([bytes[0] & 0x7F, bytes[1]]);
    let mant = u64::from_be_bytes([
        bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7], bytes[8], bytes[9],
    ]);

    if exp == 0x7FFF {
        return Err(ContainerError::InvalidParameter {
            field: "sample_rate",
            reason: "80-bit extended sample rate is NaN or Inf".to_string(),
        });
    }
    if exp == 0 {
        return Err(ContainerError::InvalidParameter {
            field: "sample_rate",
            reason: "80-bit extended sample rate is zero or subnormal".to_string(),
        });
    }
    if (mant >> 63) == 0 {
        return Err(ContainerError::InvalidParameter {
            field: "sample_rate",
            reason: "80-bit extended sample rate has unnormalized mantissa".to_string(),
        });
    }

    let unbiased_exp = i32::from(exp) - 16_383;
    // Sample rates in [8000, 384000] span 2^12 .. 2^19, so unbiased_exp is strictly in 12..=18.
    if !(12..=18).contains(&unbiased_exp) {
        return Err(ContainerError::InvalidParameter {
            field: "sample_rate",
            reason: format!("80-bit extended exponent {unbiased_exp} out of [12, 18]"),
        });
    }

    let shift = (63 - unbiased_exp) as u32; // strictly in 45..=51 (< 64)
    let int_part = mant >> shift;
    let frac_mask = (1u64 << shift) - 1;
    if (mant & frac_mask) != 0 {
        return Err(ContainerError::InvalidParameter {
            field: "sample_rate",
            reason: "80-bit extended sample rate must be an exact integer Hz value".to_string(),
        });
    }

    let rate = u32::try_from(int_part).map_err(|_| ContainerError::ArithmeticOverflow {
        context: "80-bit extended sample rate",
    })?;
    validate_sample_rate(rate)
}

/// Encode a validated sample rate (`8000..=384000` Hz) into canonical 80-bit
/// IEEE 754 big-endian extended-precision float bytes without floating-point
/// math or bit shifts `>= 64`.
pub fn encode_extended_80(sample_rate_hz: u32) -> Result<[u8; 10], ContainerError> {
    let rate = validate_sample_rate(sample_rate_hz)?;
    let val = u64::from(rate);
    let lz = val.leading_zeros(); // strictly in 45..=51 (< 64)
    let unbiased_exp = 63 - lz;
    let exp = (16_383 + unbiased_exp) as u16;
    let mant = val << lz;
    let mant_bytes = mant.to_be_bytes();
    Ok([
        ((exp >> 8) & 0x7F) as u8,
        (exp & 0xFF) as u8,
        mant_bytes[0],
        mant_bytes[1],
        mant_bytes[2],
        mant_bytes[3],
        mant_bytes[4],
        mant_bytes[5],
        mant_bytes[6],
        mant_bytes[7],
    ])
}

#[derive(Clone, Copy)]
struct CommInfo {
    channels: usize,
    num_frames: u32,
    sample_size: u16,
    sample_rate_hz: u32,
    compression: AiffCompression,
}

fn parse_comm(variant: AiffVariant, payload: &[u8]) -> Result<CommInfo, ContainerError> {
    let min_len = match variant {
        AiffVariant::Aiff => 18,
        AiffVariant::Aifc => 22,
    };
    if payload.len() < min_len {
        return Err(ContainerError::TruncatedInput {
            context: "AIFF COMM chunk",
            needed: min_len,
            available: payload.len(),
        });
    }
    if variant == AiffVariant::Aiff && payload.len() != 18 {
        return Err(ContainerError::MalformedChunk {
            chunk_id: "COMM".to_string(),
            reason: format!("AIFF COMM chunk must be 18 bytes, got {}", payload.len()),
        });
    }

    let raw_ch = i16::from_be_bytes([payload[0], payload[1]]);
    if raw_ch <= 0 {
        return Err(ContainerError::InvalidParameter {
            field: "channels",
            reason: format!("AIFF COMM channels must be >= 1, got {raw_ch}"),
        });
    }
    let channels = validate_channel_count(raw_ch as usize)?;
    let num_frames = u32::from_be_bytes([payload[2], payload[3], payload[4], payload[5]]);
    if u64::from(num_frames) > MAX_FRAMES {
        return Err(ContainerError::LimitExceeded {
            limit: "MAX_FRAMES",
            actual: u64::from(num_frames),
            max: MAX_FRAMES,
        });
    }
    let raw_bits = i16::from_be_bytes([payload[6], payload[7]]);
    if raw_bits <= 0 {
        return Err(ContainerError::InvalidParameter {
            field: "sample_size",
            reason: format!("AIFF COMM sample_size must be > 0, got {raw_bits}"),
        });
    }
    let sample_size = raw_bits as u16;
    let sr_bytes: [u8; 10] = [
        payload[8],
        payload[9],
        payload[10],
        payload[11],
        payload[12],
        payload[13],
        payload[14],
        payload[15],
        payload[16],
        payload[17],
    ];
    let sample_rate_hz = decode_extended_80(&sr_bytes)?;

    let compression = if variant == AiffVariant::Aiff {
        if !matches!(sample_size, 8 | 16 | 24 | 32) {
            return Err(ContainerError::UnsupportedFormat {
                detail: format!("unsupported AIFF PCM sample_size {sample_size}"),
            });
        }
        AiffCompression::None
    } else {
        let comp_tag = [payload[18], payload[19], payload[20], payload[21]];
        let comp = match &comp_tag {
            b"NONE" => {
                if !matches!(sample_size, 8 | 16 | 24 | 32) {
                    return Err(ContainerError::UnsupportedFormat {
                        detail: format!("unsupported AIFC NONE sample_size {sample_size}"),
                    });
                }
                AiffCompression::None
            }
            b"sowt" => {
                if !matches!(sample_size, 8 | 16 | 24 | 32) {
                    return Err(ContainerError::UnsupportedFormat {
                        detail: format!("unsupported AIFC sowt sample_size {sample_size}"),
                    });
                }
                AiffCompression::Sowt
            }
            b"fl32" | b"FL32" => {
                if sample_size != 32 {
                    return Err(ContainerError::MalformedChunk {
                        chunk_id: "COMM".to_string(),
                        reason: format!("AIFC fl32 requires sample_size 32, got {sample_size}"),
                    });
                }
                AiffCompression::Fl32
            }
            b"fl64" | b"FL64" => {
                if sample_size != 64 {
                    return Err(ContainerError::MalformedChunk {
                        chunk_id: "COMM".to_string(),
                        reason: format!("AIFC fl64 requires sample_size 64, got {sample_size}"),
                    });
                }
                AiffCompression::Fl64
            }
            other => {
                return Err(ContainerError::UnsupportedFormat {
                    detail: format!("unsupported AIFC compression {other:?}"),
                });
            }
        };
        if payload.len() > 22 {
            let p_len = usize::from(payload[22]);
            let needed = 23 + p_len;
            if needed > payload.len() {
                return Err(ContainerError::TruncatedInput {
                    context: "AIFC compression name",
                    needed,
                    available: payload.len(),
                });
            }
        }
        comp
    };

    Ok(CommInfo {
        channels,
        num_frames,
        sample_size,
        sample_rate_hz,
        compression,
    })
}

fn parse_mark(payload: &[u8]) -> Result<Vec<AiffMarker>, ContainerError> {
    if payload.len() < 2 {
        return Err(ContainerError::TruncatedInput {
            context: "AIFF MARK chunk",
            needed: 2,
            available: payload.len(),
        });
    }
    let count = usize::from(u16::from_be_bytes([payload[0], payload[1]]));
    let _ = validate_label_count(0, count as u64)?;
    let mut markers = Vec::with_capacity(count);
    let mut pos = 2usize;
    for _ in 0..count {
        if pos + 7 > payload.len() {
            return Err(ContainerError::TruncatedInput {
                context: "AIFF MARK entry",
                needed: pos + 7,
                available: payload.len(),
            });
        }
        let id = u16::from_be_bytes([payload[pos], payload[pos + 1]]);
        let position = u32::from_be_bytes([
            payload[pos + 2],
            payload[pos + 3],
            payload[pos + 4],
            payload[pos + 5],
        ]);
        let p_len = usize::from(payload[pos + 6]);
        let str_start = pos + 7;
        let str_end = str_start + p_len;
        if str_end > payload.len() {
            return Err(ContainerError::TruncatedInput {
                context: "AIFF MARK marker name",
                needed: str_end,
                available: payload.len(),
            });
        }
        let name_str =
            std::str::from_utf8(&payload[str_start..str_end]).map_err(|e| ContainerError::InvalidText {
                context: "AIFF MARK marker name",
                reason: format!("invalid UTF-8: {e}"),
            })?;
        validate_clean_text("AIFF MARK marker name", name_str)?;
        markers.push(AiffMarker {
            id,
            position,
            name: name_str.to_string(),
        });
        // Pascal string total length is (1 + p_len), padded to even byte count.
        let total_p = 1 + p_len;
        let pad = total_p & 1;
        pos = str_end + pad;
        if pos > payload.len() {
            return Err(ContainerError::TruncatedInput {
                context: "AIFF MARK marker padding",
                needed: pos,
                available: payload.len(),
            });
        }
    }
    Ok(markers)
}

fn parse_aiff_text(context: &'static str, payload: &[u8]) -> Result<String, ContainerError> {
    if payload.len() > MAX_TEXT_BYTES {
        return Err(ContainerError::LimitExceeded {
            limit: "MAX_TEXT_BYTES",
            actual: payload.len() as u64,
            max: MAX_TEXT_BYTES as u64,
        });
    }
    let s = std::str::from_utf8(payload).map_err(|e| ContainerError::InvalidText {
        context,
        reason: format!("invalid UTF-8: {e}"),
    })?;
    validate_clean_text(context, s)?;
    Ok(s.to_string())
}

/// Parse an `AIFF` or `AIFC` byte slice into a validated [`AiffFile`].
pub fn parse_aiff(input: &[u8]) -> Result<AiffFile, ContainerError> {
    let _ = validate_container_bytes(input.len() as u64)?;
    if input.len() < 12 {
        return Err(ContainerError::TruncatedInput {
            context: "AIFF FORM header",
            needed: 12,
            available: input.len(),
        });
    }
    let magic = [input[0], input[1], input[2], input[3]];
    if magic != FORM_MAGIC {
        return Err(ContainerError::InvalidMagic {
            expected: "FORM",
            actual: magic,
        });
    }
    let form_size = u32::from_be_bytes([input[4], input[5], input[6], input[7]]);
    if form_size < 4 {
        return Err(ContainerError::MalformedChunk {
            chunk_id: "FORM".to_string(),
            reason: format!("FORM size {form_size} < 4"),
        });
    }
    let declared_total = u64::from(form_size)
        .checked_add(8)
        .ok_or(ContainerError::ArithmeticOverflow {
            context: "FORM total size",
        })?;
    if declared_total > input.len() as u64 {
        return Err(ContainerError::TruncatedInput {
            context: "FORM container",
            needed: usize::try_from(declared_total).unwrap_or(usize::MAX),
            available: input.len(),
        });
    }
    let container_len = declared_total;
    let form_type = [input[8], input[9], input[10], input[11]];
    let variant = if form_type == FORM_AIFF {
        AiffVariant::Aiff
    } else if form_type == FORM_AIFC {
        AiffVariant::Aifc
    } else {
        return Err(ContainerError::InvalidMagic {
            expected: "AIFF/AIFC",
            actual: form_type,
        });
    };

    let mut work = 0u64;
    let mut comm: Option<CommInfo> = None;
    let mut ssnd_slice: Option<(usize, usize)> = None;
    let mut markers: Option<Vec<AiffMarker>> = None;
    let mut name: Option<String> = None;
    let mut author: Option<String> = None;
    let mut chunk_count = 0u64;
    let mut offset = 12u64;

    while offset < container_len {
        charge_work(&mut work, 1)?;
        chunk_count = validate_chunk_budget(chunk_count, 1)?.chunks;

        let off_usize = checked_alloc_len(offset, "AIFF chunk offset")?;
        if off_usize + 8 > input.len() {
            return Err(ContainerError::TruncatedInput {
                context: "AIFF chunk header",
                needed: off_usize + 8,
                available: input.len(),
            });
        }
        let id = [
            input[off_usize],
            input[off_usize + 1],
            input[off_usize + 2],
            input[off_usize + 3],
        ];
        let payload_size = u64::from(u32::from_be_bytes([
            input[off_usize + 4],
            input[off_usize + 5],
            input[off_usize + 6],
            input[off_usize + 7],
        ]));
        let (payload_end_u64, next_off) =
            checked_riff_chunk_end(offset, payload_size, container_len)?;
        let payload_start = off_usize + 8;
        let payload_end = checked_alloc_len(payload_end_u64, "AIFF chunk payload end")?;
        let payload = &input[payload_start..payload_end];

        match &id {
            b"COMM" => {
                if comm.is_some() {
                    return Err(ContainerError::DuplicateChunk { chunk_id: id });
                }
                comm = Some(parse_comm(variant, payload)?);
            }
            b"SSND" => {
                if ssnd_slice.is_some() {
                    return Err(ContainerError::DuplicateChunk { chunk_id: id });
                }
                if payload.len() < 8 {
                    return Err(ContainerError::TruncatedInput {
                        context: "AIFF SSND chunk",
                        needed: 8,
                        available: payload.len(),
                    });
                }
                let ssnd_off =
                    u32::from_be_bytes([payload[0], payload[1], payload[2], payload[3]]) as usize;
                let _block_size =
                    u32::from_be_bytes([payload[4], payload[5], payload[6], payload[7]]);
                let audio_start_rel =
                    8usize
                        .checked_add(ssnd_off)
                        .ok_or(ContainerError::ArithmeticOverflow {
                            context: "SSND offset",
                        })?;
                if audio_start_rel > payload.len() {
                    return Err(ContainerError::OutOfBounds {
                        context: "SSND offset exceeds SSND chunk",
                    });
                }
                ssnd_slice = Some((payload_start + audio_start_rel, payload.len() - audio_start_rel));
            }
            b"MARK" => {
                if markers.is_some() {
                    return Err(ContainerError::DuplicateChunk { chunk_id: id });
                }
                markers = Some(parse_mark(payload)?);
            }
            b"NAME" => {
                if name.is_some() {
                    return Err(ContainerError::DuplicateChunk { chunk_id: id });
                }
                name = Some(parse_aiff_text("AIFF NAME", payload)?);
            }
            b"AUTH" => {
                if author.is_some() {
                    return Err(ContainerError::DuplicateChunk { chunk_id: id });
                }
                author = Some(parse_aiff_text("AIFF AUTH", payload)?);
            }
            _ => {}
        }

        if next_off <= offset {
            return Err(ContainerError::MalformedChunk {
                chunk_id: String::from_utf8_lossy(&id).into_owned(),
                reason: "zero-progress AIFF chunk".to_string(),
            });
        }
        offset = next_off;
    }

    let comm = comm.ok_or_else(|| ContainerError::MalformedChunk {
        chunk_id: "FORM".to_string(),
        reason: "missing required COMM chunk".to_string(),
    })?;

    let bps = u64::from(comm.sample_size / 8);
    let expected_audio_bytes =
        validate_audio_frame_bytes(u64::from(comm.num_frames), comm.channels as u64, bps)?.bytes;
    let frame_count = comm.num_frames as usize;

    let audio_bytes = if frame_count == 0 {
        &[][..]
    } else {
        let (audio_start, audio_len) = ssnd_slice.ok_or_else(|| ContainerError::MalformedChunk {
            chunk_id: "FORM".to_string(),
            reason: "missing required SSND chunk".to_string(),
        })?;
        let needed = checked_alloc_len(expected_audio_bytes, "AIFF audio payload")?;
        if audio_len < needed {
            return Err(ContainerError::TruncatedInput {
                context: "AIFF SSND audio data",
                needed,
                available: audio_len,
            });
        }
        &input[audio_start..audio_start + needed]
    };

    charge_work(&mut work, (frame_count as u64) * (comm.channels as u64))?;

    let samples = match comm.compression {
        AiffCompression::None | AiffCompression::Sowt => {
            let little_endian = comm.compression == AiffCompression::Sowt;
            let mut chs = vec![Vec::with_capacity(frame_count); comm.channels];
            let mut pos = 0usize;
            for _ in 0..frame_count {
                for ch in chs.iter_mut() {
                    let v: i32 = match comm.sample_size {
                        8 => {
                            let val = i32::from(audio_bytes[pos] as i8);
                            pos += 1;
                            val
                        }
                        16 => {
                            let val = if little_endian {
                                i16::from_le_bytes([audio_bytes[pos], audio_bytes[pos + 1]])
                            } else {
                                i16::from_be_bytes([audio_bytes[pos], audio_bytes[pos + 1]])
                            };
                            pos += 2;
                            i32::from(val)
                        }
                        24 => {
                            let (b0, b1, b2) = if little_endian {
                                (audio_bytes[pos + 2], audio_bytes[pos + 1], audio_bytes[pos])
                            } else {
                                (audio_bytes[pos], audio_bytes[pos + 1], audio_bytes[pos + 2])
                            };
                            let sign_ext = if (b0 & 0x80) != 0 { 0xFF } else { 0x00 };
                            let val = i32::from_be_bytes([sign_ext, b0, b1, b2]);
                            pos += 3;
                            val
                        }
                        32 => {
                            let val = if little_endian {
                                i32::from_le_bytes([
                                    audio_bytes[pos],
                                    audio_bytes[pos + 1],
                                    audio_bytes[pos + 2],
                                    audio_bytes[pos + 3],
                                ])
                            } else {
                                i32::from_be_bytes([
                                    audio_bytes[pos],
                                    audio_bytes[pos + 1],
                                    audio_bytes[pos + 2],
                                    audio_bytes[pos + 3],
                                ])
                            };
                            pos += 4;
                            val
                        }
                        _ => unreachable!(),
                    };
                    ch.push(v);
                }
            }
            AudioSamples::Int {
                bits_per_sample: comm.sample_size as u8,
                channels: chs,
            }
        }
        AiffCompression::Fl32 => {
            let mut chs = vec![Vec::with_capacity(frame_count); comm.channels];
            let mut pos = 0usize;
            for _ in 0..frame_count {
                for ch in chs.iter_mut() {
                    let raw = f32::from_be_bytes([
                        audio_bytes[pos],
                        audio_bytes[pos + 1],
                        audio_bytes[pos + 2],
                        audio_bytes[pos + 3],
                    ]);
                    ch.push(validate_finite_f32(raw)?);
                    pos += 4;
                }
            }
            AudioSamples::Float32(chs)
        }
        AiffCompression::Fl64 => {
            let mut chs = vec![Vec::with_capacity(frame_count); comm.channels];
            let mut pos = 0usize;
            for _ in 0..frame_count {
                for ch in chs.iter_mut() {
                    let raw = f64::from_be_bytes([
                        audio_bytes[pos],
                        audio_bytes[pos + 1],
                        audio_bytes[pos + 2],
                        audio_bytes[pos + 3],
                        audio_bytes[pos + 4],
                        audio_bytes[pos + 5],
                        audio_bytes[pos + 6],
                        audio_bytes[pos + 7],
                    ]);
                    ch.push(validate_finite_f64(raw)?);
                    pos += 8;
                }
            }
            AudioSamples::Float64(chs)
        }
    };

    Ok(AiffFile {
        variant,
        compression: comm.compression,
        sample_rate_hz: comm.sample_rate_hz,
        name,
        author,
        markers: markers.unwrap_or_default(),
        samples,
    })
}

fn push_iff_chunk(out: &mut Vec<u8>, id: &[u8; 4], payload: &[u8]) -> Result<(), ContainerError> {
    let len_u32 = u32::try_from(payload.len()).map_err(|_| ContainerError::ArithmeticOverflow {
        context: "AIFF chunk size",
    })?;
    out.extend_from_slice(id);
    out.extend_from_slice(&len_u32.to_be_bytes());
    out.extend_from_slice(payload);
    if (payload.len() & 1) == 1 {
        out.push(0);
    }
    Ok(())
}

/// Encode an [`AiffFile`] into canonical `AIFF` or `AIFC` bytes.
pub fn encode_aiff(file: &AiffFile) -> Result<Vec<u8>, ContainerError> {
    let sr_bytes = encode_extended_80(file.sample_rate_hz)?;
    let (channels, frame_count) = file.samples.dimensions()?;
    let frame_u32 = u32::try_from(frame_count).map_err(|_| ContainerError::LimitExceeded {
        limit: "MAX_FRAMES",
        actual: frame_count as u64,
        max: MAX_FRAMES,
    })?;

    if file.variant == AiffVariant::Aiff && file.compression != AiffCompression::None {
        return Err(ContainerError::InvalidParameter {
            field: "compression",
            reason: "plain AIFF requires AiffCompression::None".to_string(),
        });
    }

    let sample_size: u16 = match (&file.compression, &file.samples) {
        (AiffCompression::None | AiffCompression::Sowt, AudioSamples::Int { bits_per_sample, .. }) => {
            if !matches!(bits_per_sample, 8 | 16 | 24 | 32) {
                return Err(ContainerError::UnsupportedFormat {
                    detail: format!("unsupported AIFF bit depth {bits_per_sample}"),
                });
            }
            u16::from(*bits_per_sample)
        }
        (AiffCompression::Fl32, AudioSamples::Float32(_)) => 32,
        (AiffCompression::Fl64, AudioSamples::Float64(_)) => 64,
        _ => {
            return Err(ContainerError::InvalidParameter {
                field: "samples",
                reason: "AudioSamples variant does not match AiffCompression".to_string(),
            });
        }
    };

    let bps = u64::from(sample_size / 8);
    let audio_bytes = validate_audio_frame_bytes(frame_count as u64, channels as u64, bps)?.bytes;
    let audio_len = checked_alloc_len(audio_bytes, "AIFF SSND audio")?;

    let mut body = Vec::new();
    let form_tag = match file.variant {
        AiffVariant::Aiff => FORM_AIFF,
        AiffVariant::Aifc => FORM_AIFC,
    };
    body.extend_from_slice(&form_tag);

    // 1. COMM chunk
    let mut comm_payload = Vec::with_capacity(32);
    comm_payload.extend_from_slice(&(channels as i16).to_be_bytes());
    comm_payload.extend_from_slice(&frame_u32.to_be_bytes());
    comm_payload.extend_from_slice(&(sample_size as i16).to_be_bytes());
    comm_payload.extend_from_slice(&sr_bytes);
    if file.variant == AiffVariant::Aifc {
        comm_payload.extend_from_slice(&file.compression.fourcc());
        let cname = match file.compression {
            AiffCompression::None => b"not compressed".as_slice(),
            AiffCompression::Sowt => b"little-endian".as_slice(),
            AiffCompression::Fl32 => b"32-bit float".as_slice(),
            AiffCompression::Fl64 => b"64-bit float".as_slice(),
        };
        comm_payload.push(cname.len() as u8);
        comm_payload.extend_from_slice(cname);
        if ((1 + cname.len()) & 1) == 1 {
            comm_payload.push(0);
        }
    }
    push_iff_chunk(&mut body, b"COMM", &comm_payload)?;

    // 2. Optional NAME / AUTH / MARK chunks
    if let Some(ref n) = file.name {
        validate_clean_text("AIFF NAME", n)?;
        push_iff_chunk(&mut body, b"NAME", n.as_bytes())?;
    }
    if let Some(ref a) = file.author {
        validate_clean_text("AIFF AUTH", a)?;
        push_iff_chunk(&mut body, b"AUTH", a.as_bytes())?;
    }
    if !file.markers.is_empty() {
        if file.markers.len() > MAX_LABELS {
            return Err(ContainerError::LimitExceeded {
                limit: "MAX_LABELS",
                actual: file.markers.len() as u64,
                max: MAX_LABELS as u64,
            });
        }
        let mut mark_payload = Vec::new();
        mark_payload.extend_from_slice(&(file.markers.len() as u16).to_be_bytes());
        for m in &file.markers {
            validate_clean_text("AIFF MARK marker name", &m.name)?;
            if m.name.len() > 255 {
                return Err(ContainerError::LimitExceeded {
                    limit: "AIFF_PASCAL_STRING",
                    actual: m.name.len() as u64,
                    max: 255,
                });
            }
            mark_payload.extend_from_slice(&m.id.to_be_bytes());
            mark_payload.extend_from_slice(&m.position.to_be_bytes());
            mark_payload.push(m.name.len() as u8);
            mark_payload.extend_from_slice(m.name.as_bytes());
            if ((1 + m.name.len()) & 1) == 1 {
                mark_payload.push(0);
            }
        }
        push_iff_chunk(&mut body, b"MARK", &mark_payload)?;
    }

    // 3. SSND chunk
    let ssnd_payload_len = 8usize
        .checked_add(audio_len)
        .ok_or(ContainerError::ArithmeticOverflow {
            context: "AIFF SSND size",
        })?;
    let ssnd_u32 = u32::try_from(ssnd_payload_len).map_err(|_| ContainerError::ArithmeticOverflow {
        context: "AIFF SSND size u32",
    })?;
    body.extend_from_slice(b"SSND");
    body.extend_from_slice(&ssnd_u32.to_be_bytes());
    body.extend_from_slice(&0u32.to_be_bytes()); // offset
    body.extend_from_slice(&0u32.to_be_bytes()); // block_size

    match (&file.compression, &file.samples) {
        (AiffCompression::None | AiffCompression::Sowt, AudioSamples::Int { bits_per_sample, channels: chs }) => {
            let le = file.compression == AiffCompression::Sowt;
            for f in 0..frame_count {
                for ch in chs {
                    let s = ch[f];
                    match bits_per_sample {
                        8 => {
                            let v = i8::try_from(s).map_err(|_| ContainerError::InvalidParameter {
                                field: "sample",
                                reason: "8-bit AIFF sample out of [-128, 127]".to_string(),
                            })?;
                            body.push(v as u8);
                        }
                        16 => {
                            let v = i16::try_from(s).map_err(|_| ContainerError::InvalidParameter {
                                field: "sample",
                                reason: "16-bit AIFF sample out of i16 range".to_string(),
                            })?;
                            if le {
                                body.extend_from_slice(&v.to_le_bytes());
                            } else {
                                body.extend_from_slice(&v.to_be_bytes());
                            }
                        }
                        24 => {
                            if !(-8_388_608..=8_388_607).contains(&s) {
                                return Err(ContainerError::InvalidParameter {
                                    field: "sample",
                                    reason: "24-bit AIFF sample out of range".to_string(),
                                });
                            }
                            let b = s.to_be_bytes();
                            if le {
                                body.extend_from_slice(&[b[3], b[2], b[1]]);
                            } else {
                                body.extend_from_slice(&b[1..4]);
                            }
                        }
                        32 => {
                            if le {
                                body.extend_from_slice(&s.to_le_bytes());
                            } else {
                                body.extend_from_slice(&s.to_be_bytes());
                            }
                        }
                        _ => unreachable!(),
                    }
                }
            }
        }
        (AiffCompression::Fl32, AudioSamples::Float32(chs)) => {
            for f in 0..frame_count {
                for ch in chs {
                    let v = validate_finite_f32(ch[f])?;
                    body.extend_from_slice(&v.to_be_bytes());
                }
            }
        }
        (AiffCompression::Fl64, AudioSamples::Float64(chs)) => {
            for f in 0..frame_count {
                for ch in chs {
                    let v = validate_finite_f64(ch[f])?;
                    body.extend_from_slice(&v.to_be_bytes());
                }
            }
        }
        _ => unreachable!(),
    }
    if (ssnd_payload_len & 1) == 1 {
        body.push(0);
    }

    let total_bytes = (body.len() as u64)
        .checked_add(8)
        .ok_or(ContainerError::ArithmeticOverflow {
            context: "AIFF total size",
        })?;
    let _ = validate_container_bytes(total_bytes)?;
    let form_size = u32::try_from(body.len()).map_err(|_| ContainerError::ArithmeticOverflow {
        context: "AIFF FORM size",
    })?;

    let mut out = Vec::with_capacity(8 + body.len());
    out.extend_from_slice(&FORM_MAGIC);
    out.extend_from_slice(&form_size.to_be_bytes());
    out.extend_from_slice(&body);
    Ok(out)
}
