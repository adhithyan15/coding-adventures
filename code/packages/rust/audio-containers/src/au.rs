//! Sun/NeXT AU / `.snd` container parser and encoder (**AUD06**).
//!
//! Layout (all header integers big-endian):
//!
//! | Offset | Size | Field |
//! |---|---|---|
//! | `0` | `4` | Magic `b".snd"` |
//! | `4` | `4` | `data_offset` (`>= 24`) |
//! | `8` | `4` | `data_size` (`0xFFFF_FFFF` = unspecified) |
//! | `12` | `4` | `encoding` (`1` = mu-law, `2` = S8, `3` = S16, `4` = S24, `5` = S32, `6` = F32, `7` = F64, `27` = A-law) |
//! | `16` | `4` | `sample_rate_hz` (`[8000, 384000]`) |
//! | `20` | `4` | `channels` (`1..=16`) |
//! | `24` | `data_offset - 24` | Optional UTF-8 annotation bytes (NUL-padded) |
//! | `data_offset` | `data_size` | Interleaved big-endian audio frames |

use crate::error::{
    checked_alloc_len, decode_nul_trimmed_text, validate_channel_count, validate_clean_text,
    validate_finite_f32, validate_finite_f64, validate_sample_rate, ContainerError, MAX_FRAMES,
    MAX_TEXT_BYTES,
};
use crate::warrant_ops::{
    validate_au_header_bounds, validate_audio_frame_bytes, validate_container_bytes,
};
use crate::AudioSamples;

const AU_MAGIC: [u8; 4] = *b".snd";
const AU_HEADER_SIZE: usize = 24;

/// Supported Sun/NeXT AU encoding codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuEncoding {
    /// Encoding `1`: 8-bit ITU-T G.711 mu-law.
    MuLaw,
    /// Encoding `2`: 8-bit signed linear PCM.
    PcmS8,
    /// Encoding `3`: 16-bit big-endian signed linear PCM.
    PcmS16,
    /// Encoding `4`: 24-bit big-endian signed linear PCM.
    PcmS24,
    /// Encoding `5`: 32-bit big-endian signed linear PCM.
    PcmS32,
    /// Encoding `6`: 32-bit big-endian IEEE 754 float.
    IeeeF32,
    /// Encoding `7`: 64-bit big-endian IEEE 754 float.
    IeeeF64,
    /// Encoding `27`: 8-bit ITU-T G.711 A-law.
    ALaw,
}

impl AuEncoding {
    /// Decode the big-endian `u32` encoding field from an AU header.
    pub fn from_code(code: u32) -> Result<Self, ContainerError> {
        match code {
            1 => Ok(Self::MuLaw),
            2 => Ok(Self::PcmS8),
            3 => Ok(Self::PcmS16),
            4 => Ok(Self::PcmS24),
            5 => Ok(Self::PcmS32),
            6 => Ok(Self::IeeeF32),
            7 => Ok(Self::IeeeF64),
            27 => Ok(Self::ALaw),
            other => Err(ContainerError::UnsupportedFormat {
                detail: format!("unsupported AU encoding code {other}"),
            }),
        }
    }

    /// Return the canonical `u32` AU encoding code.
    pub const fn code(self) -> u32 {
        match self {
            Self::MuLaw => 1,
            Self::PcmS8 => 2,
            Self::PcmS16 => 3,
            Self::PcmS24 => 4,
            Self::PcmS32 => 5,
            Self::IeeeF32 => 6,
            Self::IeeeF64 => 7,
            Self::ALaw => 27,
        }
    }

    /// Bytes per encoded sample on disk.
    pub const fn bytes_per_sample(self) -> usize {
        match self {
            Self::MuLaw | Self::PcmS8 | Self::ALaw => 1,
            Self::PcmS16 => 2,
            Self::PcmS24 => 3,
            Self::PcmS32 | Self::IeeeF32 => 4,
            Self::IeeeF64 => 8,
        }
    }
}

/// Decoded or encodable Sun/NeXT AU container.
#[derive(Debug, Clone, PartialEq)]
pub struct AuFile {
    /// Sample rate in Hertz (`8000..=384000`).
    pub sample_rate_hz: u32,
    /// Wire encoding used in the `.snd` header.
    pub encoding: AuEncoding,
    /// Optional header annotation string (`<= MAX_TEXT_BYTES`).
    pub annotation: String,
    /// Planar audio samples (`[channel][frame]`).
    pub samples: AudioSamples,
}

/// Decode one ITU-T G.711 mu-law byte into signed 16-bit linear PCM.
#[inline]
pub fn ulaw_to_linear(u_val: u8) -> i16 {
    let u = !u_val;
    let sign = u & 0x80;
    let exponent = (u >> 4) & 0x07;
    let mantissa = i32::from(u & 0x0F);
    let mut sample = (mantissa << 3) + 0x84;
    sample <<= exponent;
    sample -= 0x84;
    if sign != 0 {
        -(sample as i16)
    } else {
        sample as i16
    }
}

/// Encode signed 16-bit linear PCM into one ITU-T G.711 mu-law byte.
#[inline]
pub fn linear_to_ulaw(sample: i16) -> u8 {
    const BIAS: i32 = 0x84;
    const CLIP: i32 = 32_635;
    let s = i32::from(sample);
    let sign: u8 = if s < 0 { 0x80 } else { 0x00 };
    let mut mag = s.saturating_abs();
    if mag > CLIP {
        mag = CLIP;
    }
    mag += BIAS;
    let mut exponent = 7u8;
    let mut exp_mask = 0x4000i32;
    while exponent > 0 && (mag & exp_mask) == 0 {
        exponent -= 1;
        exp_mask >>= 1;
    }
    let mantissa = ((mag >> (exponent + 3)) & 0x0F) as u8;
    !(sign | (exponent << 4) | mantissa)
}

/// Decode one ITU-T G.711 A-law byte into signed 16-bit linear PCM.
#[inline]
pub fn alaw_to_linear(a_val: u8) -> i16 {
    let a = a_val ^ 0x55;
    let sign = a & 0x80;
    let exponent = (a >> 4) & 0x07;
    let mantissa = i32::from(a & 0x0F);
    let sample = if exponent == 0 {
        (mantissa << 4) + 8
    } else {
        ((mantissa << 4) + 0x108) << (exponent - 1)
    };
    if sign != 0 {
        sample as i16
    } else {
        -(sample as i16)
    }
}

/// Encode signed 16-bit linear PCM into one ITU-T G.711 A-law byte.
#[inline]
pub fn linear_to_alaw(sample: i16) -> u8 {
    let s = i32::from(sample);
    let mask: u8 = if s >= 0 { 0xD5 } else { 0x55 };
    let mut mag = if s < 0 { (-s).saturating_sub(1) } else { s };
    if mag > 32_767 {
        mag = 32_767;
    }
    let aval: u8 = if mag < 256 {
        (mag >> 4) as u8
    } else {
        let mut exponent = 7u8;
        let mut exp_mask = 0x4000i32;
        while exponent > 1 && (mag & exp_mask) == 0 {
            exponent -= 1;
            exp_mask >>= 1;
        }
        let mantissa = ((mag >> (exponent + 3)) & 0x0F) as u8;
        (exponent << 4) | mantissa
    };
    aval ^ mask
}

#[inline]
fn read_be_u32(buf: &[u8], offset: usize) -> Result<u32, ContainerError> {
    let end = offset
        .checked_add(4)
        .ok_or(ContainerError::ArithmeticOverflow {
            context: "AU u32 read",
        })?;
    let slice = buf
        .get(offset..end)
        .ok_or(ContainerError::TruncatedInput {
            context: "AU header",
            needed: end,
            available: buf.len(),
        })?;
    Ok(u32::from_be_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

/// Parse an AU / `.snd` byte slice into a validated [`AuFile`].
pub fn parse_au(input: &[u8]) -> Result<AuFile, ContainerError> {
    let _ = validate_container_bytes(input.len() as u64)?;
    if input.len() < AU_HEADER_SIZE {
        return Err(ContainerError::TruncatedInput {
            context: "AU header",
            needed: AU_HEADER_SIZE,
            available: input.len(),
        });
    }
    let magic = [input[0], input[1], input[2], input[3]];
    if magic != AU_MAGIC {
        return Err(ContainerError::InvalidMagic {
            expected: ".snd",
            actual: magic,
        });
    }

    let data_offset = read_be_u32(input, 4)?;
    let raw_data_size = read_be_u32(input, 8)?;
    let encoding = AuEncoding::from_code(read_be_u32(input, 12)?)?;
    let sample_rate_hz = validate_sample_rate(read_be_u32(input, 16)?)?;
    let channels_u32 = read_be_u32(input, 20)?;
    let channels = validate_channel_count(usize::try_from(channels_u32).map_err(|_| {
        ContainerError::LimitExceeded {
            limit: "MAX_CHANNELS",
            actual: u64::from(channels_u32),
            max: crate::error::MAX_CHANNELS as u64,
        }
    })?)?;

    let (off_u64, size_u64) = validate_au_header_bounds(
        u64::from(data_offset),
        u64::from(raw_data_size),
        input.len() as u64,
    )?;
    let off = checked_alloc_len(off_u64, "AU data_offset")?;
    let data_len = checked_alloc_len(size_u64, "AU data_size")?;

    let ann_len = off - AU_HEADER_SIZE;
    if ann_len > MAX_TEXT_BYTES {
        return Err(ContainerError::LimitExceeded {
            limit: "MAX_TEXT_BYTES",
            actual: ann_len as u64,
            max: MAX_TEXT_BYTES as u64,
        });
    }
    let annotation = decode_nul_trimmed_text("AU annotation", &input[AU_HEADER_SIZE..off])?;

    let bps = encoding.bytes_per_sample();
    let frame_bytes = channels
        .checked_mul(bps)
        .ok_or(ContainerError::ArithmeticOverflow {
            context: "AU frame stride",
        })?;
    if data_len % frame_bytes != 0 {
        return Err(ContainerError::MalformedChunk {
            chunk_id: ".snd".to_string(),
            reason: format!("data_size {data_len} is not a multiple of frame stride {frame_bytes}"),
        });
    }
    let frame_count = data_len / frame_bytes;
    if (frame_count as u64) > MAX_FRAMES {
        return Err(ContainerError::LimitExceeded {
            limit: "MAX_FRAMES",
            actual: frame_count as u64,
            max: MAX_FRAMES,
        });
    }

    let data_end = off
        .checked_add(data_len)
        .ok_or(ContainerError::ArithmeticOverflow {
            context: "AU payload end",
        })?;
    let payload = input.get(off..data_end).ok_or(ContainerError::TruncatedInput {
        context: "AU audio data",
        needed: data_end,
        available: input.len(),
    })?;

    let samples = match encoding {
        AuEncoding::MuLaw | AuEncoding::ALaw | AuEncoding::PcmS8 | AuEncoding::PcmS16 => {
            let mut chs = vec![Vec::with_capacity(frame_count); channels];
            let mut pos = 0usize;
            for _ in 0..frame_count {
                for ch in chs.iter_mut() {
                    let s: i32 = match encoding {
                        AuEncoding::MuLaw => {
                            let v = i32::from(ulaw_to_linear(payload[pos]));
                            pos += 1;
                            v
                        }
                        AuEncoding::ALaw => {
                            let v = i32::from(alaw_to_linear(payload[pos]));
                            pos += 1;
                            v
                        }
                        AuEncoding::PcmS8 => {
                            let v = i32::from(payload[pos] as i8);
                            pos += 1;
                            v
                        }
                        AuEncoding::PcmS16 => {
                            let v = i32::from(i16::from_be_bytes([payload[pos], payload[pos + 1]]));
                            pos += 2;
                            v
                        }
                        _ => unreachable!(),
                    };
                    ch.push(s);
                }
            }
            let bits = match encoding {
                AuEncoding::PcmS8 => 8,
                AuEncoding::MuLaw | AuEncoding::ALaw | AuEncoding::PcmS16 => 16,
                _ => unreachable!(),
            };
            AudioSamples::Int {
                bits_per_sample: bits,
                channels: chs,
            }
        }
        AuEncoding::PcmS24 | AuEncoding::PcmS32 => {
            let mut chs = vec![Vec::with_capacity(frame_count); channels];
            let mut pos = 0usize;
            for _ in 0..frame_count {
                for ch in chs.iter_mut() {
                    let s: i32 = match encoding {
                        AuEncoding::PcmS24 => {
                            let sign_ext = if (payload[pos] & 0x80) != 0 { 0xFF } else { 0x00 };
                            let v = i32::from_be_bytes([
                                sign_ext,
                                payload[pos],
                                payload[pos + 1],
                                payload[pos + 2],
                            ]);
                            pos += 3;
                            v
                        }
                        AuEncoding::PcmS32 => {
                            let v = i32::from_be_bytes([
                                payload[pos],
                                payload[pos + 1],
                                payload[pos + 2],
                                payload[pos + 3],
                            ]);
                            pos += 4;
                            v
                        }
                        _ => unreachable!(),
                    };
                    ch.push(s);
                }
            }
            AudioSamples::Int {
                bits_per_sample: if matches!(encoding, AuEncoding::PcmS24) {
                    24
                } else {
                    32
                },
                channels: chs,
            }
        }
        AuEncoding::IeeeF32 => {
            let mut chs = vec![Vec::with_capacity(frame_count); channels];
            let mut pos = 0usize;
            for _ in 0..frame_count {
                for ch in chs.iter_mut() {
                    let raw = f32::from_be_bytes([
                        payload[pos],
                        payload[pos + 1],
                        payload[pos + 2],
                        payload[pos + 3],
                    ]);
                    ch.push(validate_finite_f32(raw)?);
                    pos += 4;
                }
            }
            AudioSamples::Float32(chs)
        }
        AuEncoding::IeeeF64 => {
            let mut chs = vec![Vec::with_capacity(frame_count); channels];
            let mut pos = 0usize;
            for _ in 0..frame_count {
                for ch in chs.iter_mut() {
                    let raw = f64::from_be_bytes([
                        payload[pos],
                        payload[pos + 1],
                        payload[pos + 2],
                        payload[pos + 3],
                        payload[pos + 4],
                        payload[pos + 5],
                        payload[pos + 6],
                        payload[pos + 7],
                    ]);
                    ch.push(validate_finite_f64(raw)?);
                    pos += 8;
                }
            }
            AudioSamples::Float64(chs)
        }
    };

    Ok(AuFile {
        sample_rate_hz,
        encoding,
        annotation,
        samples,
    })
}

/// Encode an [`AuFile`] into canonical big-endian `.snd` bytes.
pub fn encode_au(file: &AuFile) -> Result<Vec<u8>, ContainerError> {
    let sample_rate_hz = validate_sample_rate(file.sample_rate_hz)?;
    validate_clean_text("AU annotation", &file.annotation)?;
    let (channels, frame_count) = file.samples.dimensions()?;

    let ann_bytes = file.annotation.as_bytes();
    let padded_ann_len = if ann_bytes.is_empty() {
        0
    } else {
        // Align to 8 bytes with at least 1 trailing NUL terminator.
        let with_nul = ann_bytes
            .len()
            .checked_add(1)
            .ok_or(ContainerError::ArithmeticOverflow {
                context: "AU annotation",
            })?;
        let padded = (with_nul + 7) & !7;
        if padded > MAX_TEXT_BYTES {
            return Err(ContainerError::LimitExceeded {
                limit: "MAX_TEXT_BYTES",
                actual: padded as u64,
                max: MAX_TEXT_BYTES as u64,
            });
        }
        padded
    };
    let data_offset = AU_HEADER_SIZE + padded_ann_len;
    let bps = file.encoding.bytes_per_sample() as u64;
    let data_bytes = validate_audio_frame_bytes(frame_count as u64, channels as u64, bps)?.bytes;
    let total_bytes = (data_offset as u64)
        .checked_add(data_bytes)
        .ok_or(ContainerError::ArithmeticOverflow {
            context: "AU total size",
        })?;
    let total_len = checked_alloc_len(total_bytes, "AU total length")?;

    let mut out = Vec::with_capacity(total_len);
    out.extend_from_slice(&AU_MAGIC);
    out.extend_from_slice(&(data_offset as u32).to_be_bytes());
    out.extend_from_slice(&(data_bytes as u32).to_be_bytes());
    out.extend_from_slice(&file.encoding.code().to_be_bytes());
    out.extend_from_slice(&sample_rate_hz.to_be_bytes());
    out.extend_from_slice(&(channels as u32).to_be_bytes());
    out.extend_from_slice(ann_bytes);
    out.resize(data_offset, 0);

    match (&file.encoding, &file.samples) {
        (AuEncoding::MuLaw, AudioSamples::Int { bits_per_sample: 16, channels: chs }) => {
            for f in 0..frame_count {
                for ch in chs {
                    let s = i16::try_from(ch[f]).map_err(|_| ContainerError::InvalidParameter {
                        field: "sample",
                        reason: "mu-law input sample out of i16 range".to_string(),
                    })?;
                    out.push(linear_to_ulaw(s));
                }
            }
        }
        (AuEncoding::ALaw, AudioSamples::Int { bits_per_sample: 16, channels: chs }) => {
            for f in 0..frame_count {
                for ch in chs {
                    let s = i16::try_from(ch[f]).map_err(|_| ContainerError::InvalidParameter {
                        field: "sample",
                        reason: "A-law input sample out of i16 range".to_string(),
                    })?;
                    out.push(linear_to_alaw(s));
                }
            }
        }
        (AuEncoding::PcmS8, AudioSamples::Int { bits_per_sample: 8, channels: chs }) => {
            for f in 0..frame_count {
                for ch in chs {
                    let s = i8::try_from(ch[f]).map_err(|_| ContainerError::InvalidParameter {
                        field: "sample",
                        reason: "PCM_S8 sample out of [-128, 127]".to_string(),
                    })?;
                    out.push(s as u8);
                }
            }
        }
        (AuEncoding::PcmS16, AudioSamples::Int { bits_per_sample: 16, channels: chs }) => {
            for f in 0..frame_count {
                for ch in chs {
                    let s = i16::try_from(ch[f]).map_err(|_| ContainerError::InvalidParameter {
                        field: "sample",
                        reason: "PCM_S16 sample out of i16 range".to_string(),
                    })?;
                    out.extend_from_slice(&s.to_be_bytes());
                }
            }
        }
        (AuEncoding::PcmS24, AudioSamples::Int { bits_per_sample: 24, channels: chs }) => {
            for f in 0..frame_count {
                for ch in chs {
                    let s = ch[f];
                    if !(-8_388_608..=8_388_607).contains(&s) {
                        return Err(ContainerError::InvalidParameter {
                            field: "sample",
                            reason: "PCM_S24 sample out of 24-bit signed range".to_string(),
                        });
                    }
                    let b = s.to_be_bytes();
                    out.extend_from_slice(&b[1..4]);
                }
            }
        }
        (AuEncoding::PcmS32, AudioSamples::Int { bits_per_sample: 32, channels: chs }) => {
            for f in 0..frame_count {
                for ch in chs {
                    out.extend_from_slice(&ch[f].to_be_bytes());
                }
            }
        }
        (AuEncoding::IeeeF32, AudioSamples::Float32(chs)) => {
            for f in 0..frame_count {
                for ch in chs {
                    let s = validate_finite_f32(ch[f])?;
                    out.extend_from_slice(&s.to_be_bytes());
                }
            }
        }
        (AuEncoding::IeeeF64, AudioSamples::Float64(chs)) => {
            for f in 0..frame_count {
                for ch in chs {
                    let s = validate_finite_f64(ch[f])?;
                    out.extend_from_slice(&s.to_be_bytes());
                }
            }
        }
        _ => {
            return Err(ContainerError::InvalidParameter {
                field: "samples",
                reason: "AudioSamples variant does not match AuEncoding".to_string(),
            });
        }
    }

    Ok(out)
}
