//! WAV / RF64 / Broadcast Wave Format (BWF) parser and encoder (**AUD06**).
//!
//! Supports:
//! - Standard `RIFF` + `WAVE` and 64-bit `RF64` + `WAVE` (`ds64` size table)
//! - `fmt ` chunk: PCM `16`/`24`/`32`-bit, IEEE float `32`/`64`-bit, and
//!   `WAVE_FORMAT_EXTENSIBLE` (`0xFFFE`) with PCM / IEEE-float subformat GUIDs
//! - `bext` Broadcast Wave metadata (EBU Tech 3285)
//! - `cue ` cue points paired with `LIST/adtl/labl` (and `note`) labels
//! - `LIST/INFO` metadata tags (`INAM`, `IART`, `ICRD`, `ICMT`, `ISFT`, etc.)
//! - `data` audio chunk with checked `u64` / `usize` bounds and zero-CVE
//!   duplicate, truncation, overlap, and alignment rejections.

use crate::error::{
    charge_work, checked_alloc_len, decode_nul_trimmed_text, validate_channel_count,
    validate_clean_text, validate_finite_f32, validate_finite_f64, validate_sample_rate,
    ContainerError, MAX_FRAMES, MAX_TEXT_BYTES,
};
use crate::warrant_ops::{
    checked_riff_chunk_end, validate_audio_frame_bytes, validate_chunk_budget,
    validate_container_bytes, validate_label_count,
};
use crate::AudioSamples;
use std::collections::BTreeMap;

const RIFF_MAGIC: [u8; 4] = *b"RIFF";
const RF64_MAGIC: [u8; 4] = *b"RF64";
const WAVE_TYPE: [u8; 4] = *b"WAVE";

const FORMAT_PCM: u16 = 1;
const FORMAT_IEEE_FLOAT: u16 = 3;
const FORMAT_EXTENSIBLE: u16 = 0xFFFE;

const KSDATAFORMAT_SUBTYPE_PCM: [u8; 16] = [
    0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71,
];
const KSDATAFORMAT_SUBTYPE_IEEE_FLOAT: [u8; 16] = [
    0x03, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71,
];

/// Container framing variant (`RIFF` or `RF64`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RiffVariant {
    /// Standard 32-bit `RIFF`/`WAVE`.
    Riff,
    /// 64-bit `RF64`/`WAVE` with mandatory `ds64` chunk.
    Rf64,
}

/// Wire sample encoding inside a WAV/RF64 `data` chunk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WavSampleFormat {
    /// Signed 16-bit little-endian linear PCM.
    Pcm16,
    /// Signed 24-bit little-endian linear PCM.
    Pcm24,
    /// Signed 32-bit little-endian linear PCM.
    Pcm32,
    /// 32-bit little-endian IEEE 754 float.
    IeeeFloat32,
    /// 64-bit little-endian IEEE 754 float.
    IeeeFloat64,
}

impl WavSampleFormat {
    /// Bits per sample on disk.
    pub const fn bits_per_sample(self) -> u16 {
        match self {
            Self::Pcm16 => 16,
            Self::Pcm24 => 24,
            Self::Pcm32 | Self::IeeeFloat32 => 32,
            Self::IeeeFloat64 => 64,
        }
    }

    /// Bytes per sample on disk.
    pub const fn bytes_per_sample(self) -> u16 {
        self.bits_per_sample() / 8
    }

    /// Standard `wFormatTag` (`1` for PCM, `3` for IEEE float).
    pub const fn format_tag(self) -> u16 {
        match self {
            Self::Pcm16 | Self::Pcm24 | Self::Pcm32 => FORMAT_PCM,
            Self::IeeeFloat32 | Self::IeeeFloat64 => FORMAT_IEEE_FLOAT,
        }
    }
}

/// Extra 64-bit chunk size entry inside an RF64 `ds64` table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ds64ChunkEntry {
    /// FourCC chunk identifier.
    pub chunk_id: [u8; 4],
    /// 64-bit payload length in bytes.
    pub chunk_size: u64,
}

/// Parsed RF64 `ds64` 64-bit size table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ds64Table {
    /// Total 64-bit RF64 payload size (`file_size - 8`).
    pub riff_size_64: u64,
    /// Total 64-bit `data` chunk payload size in bytes.
    pub data_size_64: u64,
    /// Total 64-bit sample frame count.
    pub sample_count_64: u64,
    /// Optional auxiliary 64-bit chunk sizes.
    pub entries: Vec<Ds64ChunkEntry>,
}

/// Broadcast Wave Format (`bext`) chunk metadata (EBU Tech 3285).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BextMetadata {
    /// ASCII description (up to 256 bytes).
    pub description: String,
    /// ASCII originator name (up to 32 bytes).
    pub originator: String,
    /// ASCII originator reference (up to 32 bytes).
    pub originator_ref: String,
    /// Origination date (`YYYY-MM-DD`, up to 10 bytes).
    pub origination_date: String,
    /// Origination time (`HH:MM:SS`, up to 8 bytes).
    pub origination_time: String,
    /// Sample count since midnight (`u64`).
    pub time_reference: u64,
    /// BWF version (`0`, `1`, or `2`).
    pub version: u16,
    /// Optional SMPTE UMID (`64` bytes).
    pub umid: [u8; 64],
    /// Integrated loudness value (EBU R128, scaled by 100 in v2).
    pub loudness_value: i16,
    /// Loudness range (scaled by 100 in v2).
    pub loudness_range: i16,
    /// Max true peak level (scaled by 100 in v2).
    pub max_true_peak_level: i16,
    /// Max momentary loudness (scaled by 100 in v2).
    pub max_momentary_loudness: i16,
    /// Max short-term loudness (scaled by 100 in v2).
    pub max_short_term_loudness: i16,
    /// Optional CodingHistory text (`<= MAX_TEXT_BYTES`).
    pub coding_history: String,
}

impl Default for BextMetadata {
    fn default() -> Self {
        Self {
            description: String::new(),
            originator: String::new(),
            originator_ref: String::new(),
            origination_date: String::new(),
            origination_time: String::new(),
            time_reference: 0,
            version: 1,
            umid: [0u8; 64],
            loudness_value: 0,
            loudness_range: 0,
            max_true_peak_level: 0,
            max_momentary_loudness: 0,
            max_short_term_loudness: 0,
            coding_history: String::new(),
        }
    }
}

/// Cue point parsed from `cue ` paired with optional `LIST/adtl/labl` or `note` text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CuePoint {
    /// Unique cue point ID.
    pub id: u32,
    /// Play order position in frames.
    pub position: u32,
    /// Referenced data chunk FourCC (typically `*b"data"`).
    pub data_chunk_id: [u8; 4],
    /// Byte offset of data chunk in wave-list.
    pub chunk_start: u32,
    /// Byte offset of block start.
    pub block_start: u32,
    /// Sample frame offset inside the data chunk.
    pub sample_offset: u32,
    /// Optional cue label from `LIST/adtl/labl`.
    pub label: Option<String>,
    /// Optional cue note from `LIST/adtl/note`.
    pub note: Option<String>,
}

/// Metadata tag entry inside `LIST/INFO`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InfoTag {
    /// FourCC tag identifier (e.g., `*b"INAM"`, `*b"IART"`, `*b"ISFT"`).
    pub id: [u8; 4],
    /// Tag text value (`<= MAX_TEXT_BYTES`).
    pub value: String,
}

/// Decoded or encodable WAV / RF64 / BWF container.
#[derive(Debug, Clone, PartialEq)]
pub struct WavFile {
    /// `Riff` or `Rf64`.
    pub variant: RiffVariant,
    /// Wire sample format.
    pub sample_format: WavSampleFormat,
    /// Sample rate in Hertz (`8000..=384000`).
    pub sample_rate_hz: u32,
    /// Optional RF64 `ds64` table (populated when `variant == RiffVariant::Rf64`).
    pub ds64: Option<Ds64Table>,
    /// Optional Broadcast Wave `bext` metadata.
    pub bext: Option<BextMetadata>,
    /// Cue points and associated `adtl` labels/notes.
    pub cues: Vec<CuePoint>,
    /// `LIST/INFO` tags.
    pub info_tags: Vec<InfoTag>,
    /// Planar audio samples (`[channel][frame]`).
    pub samples: AudioSamples,
}

#[derive(Clone, Copy)]
struct FmtInfo {
    sample_format: WavSampleFormat,
    channels: usize,
    sample_rate_hz: u32,
    block_align: usize,
}

fn parse_ds64(payload: &[u8]) -> Result<Ds64Table, ContainerError> {
    if payload.len() < 28 {
        return Err(ContainerError::TruncatedInput {
            context: "RF64 ds64 chunk",
            needed: 28,
            available: payload.len(),
        });
    }
    let riff_size_64 = u64::from_le_bytes(payload[0..8].try_into().unwrap());
    let data_size_64 = u64::from_le_bytes(payload[8..16].try_into().unwrap());
    let sample_count_64 = u64::from_le_bytes(payload[16..24].try_into().unwrap());
    let table_len = u32::from_le_bytes(payload[24..28].try_into().unwrap());

    let _ = validate_chunk_budget(0, u64::from(table_len))?;
    let expected_len = 28usize
        .checked_add(
            (table_len as usize)
                .checked_mul(12)
                .ok_or(ContainerError::ArithmeticOverflow {
                    context: "ds64 table length",
                })?,
        )
        .ok_or(ContainerError::ArithmeticOverflow {
            context: "ds64 payload length",
        })?;
    if payload.len() != expected_len {
        return Err(ContainerError::MalformedChunk {
            chunk_id: "ds64".to_string(),
            reason: format!("ds64 length {} does not match table_len {table_len}", payload.len()),
        });
    }

    let mut entries = Vec::with_capacity(table_len as usize);
    for i in 0..(table_len as usize) {
        let off = 28 + i * 12;
        let chunk_id = [payload[off], payload[off + 1], payload[off + 2], payload[off + 3]];
        let chunk_size = u64::from_le_bytes(payload[off + 4..off + 12].try_into().unwrap());
        entries.push(Ds64ChunkEntry {
            chunk_id,
            chunk_size,
        });
    }

    Ok(Ds64Table {
        riff_size_64,
        data_size_64,
        sample_count_64,
        entries,
    })
}

fn parse_fmt(payload: &[u8]) -> Result<FmtInfo, ContainerError> {
    if payload.len() < 16 {
        return Err(ContainerError::TruncatedInput {
            context: "WAV fmt chunk",
            needed: 16,
            available: payload.len(),
        });
    }
    let format_tag = u16::from_le_bytes([payload[0], payload[1]]);
    let channels_u16 = u16::from_le_bytes([payload[2], payload[3]]);
    let channels = validate_channel_count(usize::from(channels_u16))?;
    let sample_rate_hz = validate_sample_rate(u32::from_le_bytes([
        payload[4], payload[5], payload[6], payload[7],
    ]))?;
    let byte_rate = u32::from_le_bytes([payload[8], payload[9], payload[10], payload[11]]);
    let block_align = u16::from_le_bytes([payload[12], payload[13]]);
    let bits_per_sample = u16::from_le_bytes([payload[14], payload[15]]);

    let effective_tag = if format_tag == FORMAT_EXTENSIBLE {
        if payload.len() < 40 {
            return Err(ContainerError::TruncatedInput {
                context: "WAV WAVE_FORMAT_EXTENSIBLE fmt chunk",
                needed: 40,
                available: payload.len(),
            });
        }
        let cb_size = u16::from_le_bytes([payload[16], payload[17]]);
        if cb_size < 22 {
            return Err(ContainerError::MalformedChunk {
                chunk_id: "fmt ".to_string(),
                reason: format!("WAVE_FORMAT_EXTENSIBLE cbSize {cb_size} < 22"),
            });
        }
        let subformat: [u8; 16] = payload[24..40].try_into().unwrap();
        if subformat == KSDATAFORMAT_SUBTYPE_PCM {
            FORMAT_PCM
        } else if subformat == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT {
            FORMAT_IEEE_FLOAT
        } else {
            return Err(ContainerError::UnsupportedFormat {
                detail: "unsupported WAVE_FORMAT_EXTENSIBLE subformat GUID".to_string(),
            });
        }
    } else {
        format_tag
    };

    let sample_format = match (effective_tag, bits_per_sample) {
        (FORMAT_PCM, 16) => WavSampleFormat::Pcm16,
        (FORMAT_PCM, 24) => WavSampleFormat::Pcm24,
        (FORMAT_PCM, 32) => WavSampleFormat::Pcm32,
        (FORMAT_IEEE_FLOAT, 32) => WavSampleFormat::IeeeFloat32,
        (FORMAT_IEEE_FLOAT, 64) => WavSampleFormat::IeeeFloat64,
        _ => {
            return Err(ContainerError::UnsupportedFormat {
                detail: format!(
                    "unsupported WAV format_tag={effective_tag} bits_per_sample={bits_per_sample}"
                ),
            });
        }
    };

    let expected_block_align = channels_u16
        .checked_mul(sample_format.bytes_per_sample())
        .ok_or(ContainerError::ArithmeticOverflow {
            context: "WAV block_align",
        })?;
    if block_align != expected_block_align {
        return Err(ContainerError::MalformedChunk {
            chunk_id: "fmt ".to_string(),
            reason: format!(
                "invalid block_align {block_align}, expected {expected_block_align}"
            ),
        });
    }
    let expected_byte_rate = sample_rate_hz
        .checked_mul(u32::from(expected_block_align))
        .ok_or(ContainerError::ArithmeticOverflow {
            context: "WAV byte_rate",
        })?;
    if byte_rate != expected_byte_rate {
        return Err(ContainerError::MalformedChunk {
            chunk_id: "fmt ".to_string(),
            reason: format!("invalid byte_rate {byte_rate}, expected {expected_byte_rate}"),
        });
    }

    Ok(FmtInfo {
        sample_format,
        channels,
        sample_rate_hz,
        block_align: usize::from(block_align),
    })
}

fn parse_bext(payload: &[u8]) -> Result<BextMetadata, ContainerError> {
    if payload.len() < 602 {
        return Err(ContainerError::TruncatedInput {
            context: "BWF bext chunk",
            needed: 602,
            available: payload.len(),
        });
    }
    let coding_slice = &payload[602..];
    if coding_slice.len() > MAX_TEXT_BYTES {
        return Err(ContainerError::LimitExceeded {
            limit: "MAX_TEXT_BYTES",
            actual: coding_slice.len() as u64,
            max: MAX_TEXT_BYTES as u64,
        });
    }

    let description = decode_nul_trimmed_text("bext.description", &payload[0..256])?;
    let originator = decode_nul_trimmed_text("bext.originator", &payload[256..288])?;
    let originator_ref = decode_nul_trimmed_text("bext.originator_ref", &payload[288..320])?;
    let origination_date = decode_nul_trimmed_text("bext.origination_date", &payload[320..330])?;
    let origination_time = decode_nul_trimmed_text("bext.origination_time", &payload[330..338])?;

    let time_ref_lo = u32::from_le_bytes(payload[338..342].try_into().unwrap());
    let time_ref_hi = u32::from_le_bytes(payload[342..346].try_into().unwrap());
    let time_reference = (u64::from(time_ref_hi) << 32) | u64::from(time_ref_lo);
    let version = u16::from_le_bytes([payload[346], payload[347]]);
    let umid: [u8; 64] = payload[348..412].try_into().unwrap();

    let loudness_value = i16::from_le_bytes([payload[412], payload[413]]);
    let loudness_range = i16::from_le_bytes([payload[414], payload[415]]);
    let max_true_peak_level = i16::from_le_bytes([payload[416], payload[417]]);
    let max_momentary_loudness = i16::from_le_bytes([payload[418], payload[419]]);
    let max_short_term_loudness = i16::from_le_bytes([payload[420], payload[421]]);
    // bytes 422..602 are reserved zeros
    let coding_history = decode_nul_trimmed_text("bext.coding_history", coding_slice)?;

    Ok(BextMetadata {
        description,
        originator,
        originator_ref,
        origination_date,
        origination_time,
        time_reference,
        version,
        umid,
        loudness_value,
        loudness_range,
        max_true_peak_level,
        max_momentary_loudness,
        max_short_term_loudness,
        coding_history,
    })
}

fn parse_cue(payload: &[u8]) -> Result<Vec<CuePoint>, ContainerError> {
    if payload.len() < 4 {
        return Err(ContainerError::TruncatedInput {
            context: "WAV cue chunk",
            needed: 4,
            available: payload.len(),
        });
    }
    let count = u32::from_le_bytes([payload[0], payload[1], payload[2], payload[3]]);
    let _ = validate_label_count(0, u64::from(count))?;
    let expected = 4usize
        .checked_add(
            (count as usize)
                .checked_mul(24)
                .ok_or(ContainerError::ArithmeticOverflow {
                    context: "cue chunk length",
                })?,
        )
        .ok_or(ContainerError::ArithmeticOverflow {
            context: "cue chunk length",
        })?;
    if payload.len() != expected {
        return Err(ContainerError::MalformedChunk {
            chunk_id: "cue ".to_string(),
            reason: format!("cue chunk length {} != expected {expected}", payload.len()),
        });
    }
    let mut cues = Vec::with_capacity(count as usize);
    for i in 0..(count as usize) {
        let off = 4 + i * 24;
        cues.push(CuePoint {
            id: u32::from_le_bytes(payload[off..off + 4].try_into().unwrap()),
            position: u32::from_le_bytes(payload[off + 4..off + 8].try_into().unwrap()),
            data_chunk_id: payload[off + 8..off + 12].try_into().unwrap(),
            chunk_start: u32::from_le_bytes(payload[off + 12..off + 16].try_into().unwrap()),
            block_start: u32::from_le_bytes(payload[off + 16..off + 20].try_into().unwrap()),
            sample_offset: u32::from_le_bytes(payload[off + 20..off + 24].try_into().unwrap()),
            label: None,
            note: None,
        });
    }
    Ok(cues)
}

struct AdtlEntry {
    cue_id: u32,
    is_note: bool,
    text: String,
}

fn parse_list_chunk(
    payload: &[u8],
    chunk_count: &mut u64,
    work: &mut u64,
    info_tags: &mut Vec<InfoTag>,
    adtl_entries: &mut Vec<AdtlEntry>,
) -> Result<(), ContainerError> {
    if payload.len() < 4 {
        return Err(ContainerError::TruncatedInput {
            context: "WAV LIST chunk",
            needed: 4,
            available: payload.len(),
        });
    }
    let list_type = [payload[0], payload[1], payload[2], payload[3]];
    let list_len = payload.len() as u64;
    let mut pos = 4u64;
    let mut labl_count = 0u64;
    let mut note_count = 0u64;
    let mut other_adtl_count = 0u64;

    while pos < list_len {
        charge_work(work, 1)?;
        if &list_type != b"adtl" {
            *chunk_count = validate_chunk_budget(*chunk_count, 1)?.chunks;
        }

        let p_usize = checked_alloc_len(pos, "LIST subchunk offset")?;
        if p_usize + 8 > payload.len() {
            return Err(ContainerError::TruncatedInput {
                context: "WAV LIST subchunk header",
                needed: p_usize + 8,
                available: payload.len(),
            });
        }
        let sub_id = [
            payload[p_usize],
            payload[p_usize + 1],
            payload[p_usize + 2],
            payload[p_usize + 3],
        ];
        let sub_size = u64::from(u32::from_le_bytes([
            payload[p_usize + 4],
            payload[p_usize + 5],
            payload[p_usize + 6],
            payload[p_usize + 7],
        ]));
        let (sub_end_u64, next_pos) = checked_riff_chunk_end(pos, sub_size, list_len)?;
        let sub_end = checked_alloc_len(sub_end_u64, "LIST subchunk end")?;
        let sub_payload = &payload[p_usize + 8..sub_end];

        if &list_type == b"INFO" {
            let value = decode_nul_trimmed_text("LIST/INFO tag", sub_payload)?;
            info_tags.push(InfoTag { id: sub_id, value });
        } else if &list_type == b"adtl" {
            if &sub_id == b"labl" || &sub_id == b"note" {
                if sub_payload.len() < 4 {
                    return Err(ContainerError::TruncatedInput {
                        context: "LIST/adtl cue text",
                        needed: 4,
                        available: sub_payload.len(),
                    });
                }
                if &sub_id == b"note" {
                    note_count = validate_label_count(note_count, 1)?.count;
                } else {
                    labl_count = validate_label_count(labl_count, 1)?.count;
                }
                let cue_id = u32::from_le_bytes(sub_payload[0..4].try_into().unwrap());
                let text = decode_nul_trimmed_text("LIST/adtl text", &sub_payload[4..])?;
                adtl_entries.push(AdtlEntry {
                    cue_id,
                    is_note: &sub_id == b"note",
                    text,
                });
            } else {
                other_adtl_count = validate_chunk_budget(other_adtl_count, 1)?.chunks;
            }
        }

        if next_pos <= pos {
            return Err(ContainerError::MalformedChunk {
                chunk_id: String::from_utf8_lossy(&sub_id).into_owned(),
                reason: "zero-progress LIST subchunk".to_string(),
            });
        }
        pos = next_pos;
    }

    Ok(())
}

/// Parse a `RIFF`/`RF64` + `WAVE` byte slice into a validated [`WavFile`].
pub fn parse_wav_rf64(input: &[u8]) -> Result<WavFile, ContainerError> {
    let _ = validate_container_bytes(input.len() as u64)?;
    if input.len() < 12 {
        return Err(ContainerError::TruncatedInput {
            context: "WAV header",
            needed: 12,
            available: input.len(),
        });
    }
    let magic = [input[0], input[1], input[2], input[3]];
    let variant = if magic == RIFF_MAGIC {
        RiffVariant::Riff
    } else if magic == RF64_MAGIC {
        RiffVariant::Rf64
    } else {
        return Err(ContainerError::InvalidMagic {
            expected: "RIFF/RF64",
            actual: magic,
        });
    };
    let form_type = [input[8], input[9], input[10], input[11]];
    if form_type != WAVE_TYPE {
        return Err(ContainerError::InvalidMagic {
            expected: "WAVE",
            actual: form_type,
        });
    }

    let header_size = u32::from_le_bytes([input[4], input[5], input[6], input[7]]);
    let mut container_len = match variant {
        RiffVariant::Riff => {
            if header_size < 4 {
                return Err(ContainerError::MalformedChunk {
                    chunk_id: "RIFF".to_string(),
                    reason: format!("RIFF size {header_size} < 4"),
                });
            }
            let total = u64::from(header_size) + 8;
            if total > input.len() as u64 {
                return Err(ContainerError::TruncatedInput {
                    context: "RIFF container",
                    needed: usize::try_from(total).unwrap_or(usize::MAX),
                    available: input.len(),
                });
            }
            total
        }
        RiffVariant::Rf64 => {
            if header_size != 0xFFFF_FFFF {
                return Err(ContainerError::MalformedChunk {
                    chunk_id: "RF64".to_string(),
                    reason: format!(
                        "RF64 header size must be 0xFFFF_FFFF sentinel, got 0x{header_size:08x}"
                    ),
                });
            }
            input.len() as u64
        }
    };

    let mut work = 0u64;
    let mut chunk_count = 0u64;
    let mut offset = 12u64;

    let mut ds64: Option<Ds64Table> = None;
    let mut fmt: Option<FmtInfo> = None;
    let mut bext: Option<BextMetadata> = None;
    let mut cues: Option<Vec<CuePoint>> = None;
    let mut info_tags: Vec<InfoTag> = Vec::new();
    let mut adtl_entries: Vec<AdtlEntry> = Vec::new();
    let mut data_span: Option<(usize, usize)> = None;
    let mut first_chunk = true;

    while offset < container_len {
        charge_work(&mut work, 1)?;
        chunk_count = validate_chunk_budget(chunk_count, 1)?.chunks;

        let off_usize = checked_alloc_len(offset, "WAV chunk offset")?;
        if off_usize + 8 > input.len() {
            return Err(ContainerError::TruncatedInput {
                context: "WAV chunk header",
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
        let raw_size = u32::from_le_bytes([
            input[off_usize + 4],
            input[off_usize + 5],
            input[off_usize + 6],
            input[off_usize + 7],
        ]);

        if variant == RiffVariant::Rf64 && first_chunk && &id != b"ds64" {
            return Err(ContainerError::MalformedChunk {
                chunk_id: String::from_utf8_lossy(&id).into_owned(),
                reason: "RF64 requires ds64 as the first chunk after WAVE".to_string(),
            });
        }
        first_chunk = false;

        let payload_size = if raw_size == 0xFFFF_FFFF {
            if variant != RiffVariant::Rf64 {
                return Err(ContainerError::MalformedChunk {
                    chunk_id: String::from_utf8_lossy(&id).into_owned(),
                    reason: "0xFFFF_FFFF chunk size sentinel is only valid in RF64".to_string(),
                });
            }
            let table = ds64.as_ref().ok_or_else(|| ContainerError::MalformedChunk {
                chunk_id: String::from_utf8_lossy(&id).into_owned(),
                reason: "0xFFFF_FFFF chunk encountered before ds64".to_string(),
            })?;
            if &id == b"data" {
                table.data_size_64
            } else {
                table
                    .entries
                    .iter()
                    .find(|e| e.chunk_id == id)
                    .map(|e| e.chunk_size)
                    .ok_or_else(|| ContainerError::MalformedChunk {
                        chunk_id: String::from_utf8_lossy(&id).into_owned(),
                        reason: "chunk missing from ds64 size table".to_string(),
                    })?
            }
        } else {
            u64::from(raw_size)
        };

        let (payload_end_u64, next_off) =
            checked_riff_chunk_end(offset, payload_size, container_len)?;
        let payload_start = off_usize + 8;
        let payload_end = checked_alloc_len(payload_end_u64, "WAV chunk payload end")?;
        let payload = &input[payload_start..payload_end];

        match &id {
            b"ds64" => {
                if ds64.is_some() {
                    return Err(ContainerError::DuplicateChunk { chunk_id: id });
                }
                let table = parse_ds64(payload)?;
                if variant == RiffVariant::Rf64 && header_size == 0xFFFF_FFFF {
                    let declared = table.riff_size_64.checked_add(8).ok_or(
                        ContainerError::ArithmeticOverflow {
                            context: "ds64 riff_size_64",
                        },
                    )?;
                    if declared > input.len() as u64 {
                        return Err(ContainerError::TruncatedInput {
                            context: "RF64 ds64 declared container",
                            needed: usize::try_from(declared).unwrap_or(usize::MAX),
                            available: input.len(),
                        });
                    }
                    if declared < payload_end_u64 {
                        return Err(ContainerError::MalformedChunk {
                            chunk_id: "ds64".to_string(),
                            reason: "ds64 riff_size_64 smaller than ds64 chunk itself".to_string(),
                        });
                    }
                    container_len = declared;
                }
                ds64 = Some(table);
            }
            b"fmt " => {
                if fmt.is_some() {
                    return Err(ContainerError::DuplicateChunk { chunk_id: id });
                }
                fmt = Some(parse_fmt(payload)?);
            }
            b"bext" => {
                if bext.is_some() {
                    return Err(ContainerError::DuplicateChunk { chunk_id: id });
                }
                bext = Some(parse_bext(payload)?);
            }
            b"cue " => {
                if cues.is_some() {
                    return Err(ContainerError::DuplicateChunk { chunk_id: id });
                }
                cues = Some(parse_cue(payload)?);
            }
            b"LIST" => {
                parse_list_chunk(
                    payload,
                    &mut chunk_count,
                    &mut work,
                    &mut info_tags,
                    &mut adtl_entries,
                )?;
            }
            b"data" => {
                if data_span.is_some() {
                    return Err(ContainerError::DuplicateChunk { chunk_id: id });
                }
                data_span = Some((payload_start, payload.len()));
            }
            _ => {}
        }

        if next_off <= offset {
            return Err(ContainerError::MalformedChunk {
                chunk_id: String::from_utf8_lossy(&id).into_owned(),
                reason: "zero-progress WAV chunk".to_string(),
            });
        }
        offset = next_off;
    }

    if variant == RiffVariant::Rf64 && ds64.is_none() {
        return Err(ContainerError::MalformedChunk {
            chunk_id: "RF64".to_string(),
            reason: "missing required ds64 chunk".to_string(),
        });
    }
    let fmt = fmt.ok_or_else(|| ContainerError::MalformedChunk {
        chunk_id: "WAVE".to_string(),
        reason: "missing required fmt chunk".to_string(),
    })?;
    let (data_start, data_len) = data_span.ok_or_else(|| ContainerError::MalformedChunk {
        chunk_id: "WAVE".to_string(),
        reason: "missing required data chunk".to_string(),
    })?;

    if data_len % fmt.block_align != 0 {
        return Err(ContainerError::MalformedChunk {
            chunk_id: "data".to_string(),
            reason: format!(
                "data chunk size {data_len} is not a multiple of block_align {}",
                fmt.block_align
            ),
        });
    }
    let frame_count = data_len / fmt.block_align;
    if (frame_count as u64) > MAX_FRAMES {
        return Err(ContainerError::LimitExceeded {
            limit: "MAX_FRAMES",
            actual: frame_count as u64,
            max: MAX_FRAMES,
        });
    }
    let _ = validate_audio_frame_bytes(
        frame_count as u64,
        fmt.channels as u64,
        u64::from(fmt.sample_format.bytes_per_sample()),
    )?;

    if let Some(ref table) = ds64 {
        if table.data_size_64 != data_len as u64 {
            return Err(ContainerError::MalformedChunk {
                chunk_id: "ds64".to_string(),
                reason: format!(
                    "ds64 data_size_64 ({}) != data chunk bytes ({data_len})",
                    table.data_size_64
                ),
            });
        }
        if table.sample_count_64 != frame_count as u64 {
            return Err(ContainerError::MalformedChunk {
                chunk_id: "ds64".to_string(),
                reason: format!(
                    "ds64 sample_count_64 ({}) != frame_count ({frame_count})",
                    table.sample_count_64
                ),
            });
        }
    }

    charge_work(&mut work, (frame_count as u64) * (fmt.channels as u64))?;
    let data_bytes = &input[data_start..data_start + data_len];

    let samples = match fmt.sample_format {
        WavSampleFormat::Pcm16 | WavSampleFormat::Pcm24 | WavSampleFormat::Pcm32 => {
            let mut chs = vec![Vec::with_capacity(frame_count); fmt.channels];
            let mut pos = 0usize;
            for _ in 0..frame_count {
                for ch in chs.iter_mut() {
                    let s: i32 = match fmt.sample_format {
                        WavSampleFormat::Pcm16 => {
                            let v = i16::from_le_bytes([data_bytes[pos], data_bytes[pos + 1]]);
                            pos += 2;
                            i32::from(v)
                        }
                        WavSampleFormat::Pcm24 => {
                            let sign_ext =
                                if (data_bytes[pos + 2] & 0x80) != 0 { 0xFF } else { 0x00 };
                            let v = i32::from_le_bytes([
                                data_bytes[pos],
                                data_bytes[pos + 1],
                                data_bytes[pos + 2],
                                sign_ext,
                            ]);
                            pos += 3;
                            v
                        }
                        WavSampleFormat::Pcm32 => {
                            let v = i32::from_le_bytes([
                                data_bytes[pos],
                                data_bytes[pos + 1],
                                data_bytes[pos + 2],
                                data_bytes[pos + 3],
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
                bits_per_sample: fmt.sample_format.bits_per_sample() as u8,
                channels: chs,
            }
        }
        WavSampleFormat::IeeeFloat32 => {
            let mut chs = vec![Vec::with_capacity(frame_count); fmt.channels];
            let mut pos = 0usize;
            for _ in 0..frame_count {
                for ch in chs.iter_mut() {
                    let raw = f32::from_le_bytes([
                        data_bytes[pos],
                        data_bytes[pos + 1],
                        data_bytes[pos + 2],
                        data_bytes[pos + 3],
                    ]);
                    ch.push(validate_finite_f32(raw)?);
                    pos += 4;
                }
            }
            AudioSamples::Float32(chs)
        }
        WavSampleFormat::IeeeFloat64 => {
            let mut chs = vec![Vec::with_capacity(frame_count); fmt.channels];
            let mut pos = 0usize;
            for _ in 0..frame_count {
                for ch in chs.iter_mut() {
                    let raw = f64::from_le_bytes([
                        data_bytes[pos],
                        data_bytes[pos + 1],
                        data_bytes[pos + 2],
                        data_bytes[pos + 3],
                        data_bytes[pos + 4],
                        data_bytes[pos + 5],
                        data_bytes[pos + 6],
                        data_bytes[pos + 7],
                    ]);
                    ch.push(validate_finite_f64(raw)?);
                    pos += 8;
                }
            }
            AudioSamples::Float64(chs)
        }
    };

    let mut final_cues = cues.unwrap_or_default();
    if !adtl_entries.is_empty() && !final_cues.is_empty() {
        let mut cue_index = BTreeMap::new();
        for (idx, cue) in final_cues.iter().enumerate() {
            cue_index.entry(cue.id).or_insert(idx);
        }
        for entry in adtl_entries {
            if let Some(&idx) = cue_index.get(&entry.cue_id) {
                if entry.is_note {
                    final_cues[idx].note = Some(entry.text);
                } else {
                    final_cues[idx].label = Some(entry.text);
                }
            }
        }
    }

    Ok(WavFile {
        variant,
        sample_format: fmt.sample_format,
        sample_rate_hz: fmt.sample_rate_hz,
        ds64,
        bext,
        cues: final_cues,
        info_tags,
        samples,
    })
}

fn push_riff_chunk(out: &mut Vec<u8>, id: &[u8; 4], payload: &[u8]) -> Result<(), ContainerError> {
    let sz = u32::try_from(payload.len()).map_err(|_| ContainerError::ArithmeticOverflow {
        context: "WAV chunk size",
    })?;
    out.extend_from_slice(id);
    out.extend_from_slice(&sz.to_le_bytes());
    out.extend_from_slice(payload);
    if (payload.len() & 1) == 1 {
        out.push(0);
    }
    Ok(())
}

fn write_fixed_ascii(dst: &mut Vec<u8>, text: &str, width: usize, field: &'static str) -> Result<(), ContainerError> {
    validate_clean_text(field, text)?;
    let b = text.as_bytes();
    if b.len() > width {
        return Err(ContainerError::LimitExceeded {
            limit: field,
            actual: b.len() as u64,
            max: width as u64,
        });
    }
    dst.extend_from_slice(b);
    for _ in b.len()..width {
        dst.push(0);
    }
    Ok(())
}

/// Encode a [`WavFile`] into canonical `RIFF`/`WAVE` or `RF64`/`WAVE` bytes.
pub fn encode_wav_rf64(file: &WavFile) -> Result<Vec<u8>, ContainerError> {
    let sr = validate_sample_rate(file.sample_rate_hz)?;
    let (channels, frame_count) = file.samples.dimensions()?;
    let bps = file.sample_format.bytes_per_sample();

    match (file.sample_format, &file.samples) {
        (WavSampleFormat::Pcm16, AudioSamples::Int { bits_per_sample: 16, .. })
        | (WavSampleFormat::Pcm24, AudioSamples::Int { bits_per_sample: 24, .. })
        | (WavSampleFormat::Pcm32, AudioSamples::Int { bits_per_sample: 32, .. })
        | (WavSampleFormat::IeeeFloat32, AudioSamples::Float32(_))
        | (WavSampleFormat::IeeeFloat64, AudioSamples::Float64(_)) => {}
        _ => {
            return Err(ContainerError::InvalidParameter {
                field: "samples",
                reason: "AudioSamples variant does not match WavSampleFormat".to_string(),
            });
        }
    }

    let data_bytes_u64 =
        validate_audio_frame_bytes(frame_count as u64, channels as u64, u64::from(bps))?.bytes;
    let data_len = checked_alloc_len(data_bytes_u64, "WAV data payload")?;

    let mut body = Vec::new();
    body.extend_from_slice(&WAVE_TYPE);
    let mut chunk_count = 0u64;

    // Reserve ds64 slot if RF64 (patched after total size is known).
    let ds64_payload_offset = if file.variant == RiffVariant::Rf64 {
        chunk_count = validate_chunk_budget(chunk_count, 1)?.chunks;
        body.extend_from_slice(b"ds64");
        body.extend_from_slice(&28u32.to_le_bytes());
        let off = body.len();
        body.resize(off + 28, 0);
        Some(off)
    } else {
        None
    };

    // 1. fmt  chunk
    chunk_count = validate_chunk_budget(chunk_count, 1)?.chunks;
    let block_align = (channels as u16) * bps;
    let byte_rate = sr * u32::from(block_align);
    let mut fmt_payload = Vec::with_capacity(16);
    fmt_payload.extend_from_slice(&file.sample_format.format_tag().to_le_bytes());
    fmt_payload.extend_from_slice(&(channels as u16).to_le_bytes());
    fmt_payload.extend_from_slice(&sr.to_le_bytes());
    fmt_payload.extend_from_slice(&byte_rate.to_le_bytes());
    fmt_payload.extend_from_slice(&block_align.to_le_bytes());
    fmt_payload.extend_from_slice(&file.sample_format.bits_per_sample().to_le_bytes());
    push_riff_chunk(&mut body, b"fmt ", &fmt_payload)?;

    // 2. Optional bext chunk
    if let Some(ref b) = file.bext {
        chunk_count = validate_chunk_budget(chunk_count, 1)?.chunks;
        validate_clean_text("bext.coding_history", &b.coding_history)?;
        let mut bext_buf = Vec::with_capacity(602 + b.coding_history.len() + 1);
        write_fixed_ascii(&mut bext_buf, &b.description, 256, "bext.description")?;
        write_fixed_ascii(&mut bext_buf, &b.originator, 32, "bext.originator")?;
        write_fixed_ascii(&mut bext_buf, &b.originator_ref, 32, "bext.originator_ref")?;
        write_fixed_ascii(&mut bext_buf, &b.origination_date, 10, "bext.origination_date")?;
        write_fixed_ascii(&mut bext_buf, &b.origination_time, 8, "bext.origination_time")?;
        bext_buf.extend_from_slice(&(b.time_reference as u32).to_le_bytes());
        bext_buf.extend_from_slice(&((b.time_reference >> 32) as u32).to_le_bytes());
        bext_buf.extend_from_slice(&b.version.to_le_bytes());
        bext_buf.extend_from_slice(&b.umid);
        bext_buf.extend_from_slice(&b.loudness_value.to_le_bytes());
        bext_buf.extend_from_slice(&b.loudness_range.to_le_bytes());
        bext_buf.extend_from_slice(&b.max_true_peak_level.to_le_bytes());
        bext_buf.extend_from_slice(&b.max_momentary_loudness.to_le_bytes());
        bext_buf.extend_from_slice(&b.max_short_term_loudness.to_le_bytes());
        bext_buf.resize(602, 0);
        if !b.coding_history.is_empty() {
            bext_buf.extend_from_slice(b.coding_history.as_bytes());
            bext_buf.push(0);
        }
        push_riff_chunk(&mut body, b"bext", &bext_buf)?;
    }

    // 3. Optional LIST/INFO
    if !file.info_tags.is_empty() {
        chunk_count = validate_chunk_budget(chunk_count, 1)?.chunks;
        chunk_count = validate_chunk_budget(chunk_count, file.info_tags.len() as u64)?.chunks;
        let mut list_buf = Vec::new();
        list_buf.extend_from_slice(b"INFO");
        for tag in &file.info_tags {
            validate_clean_text("LIST/INFO tag", &tag.value)?;
            let mut v = Vec::with_capacity(tag.value.len() + 1);
            v.extend_from_slice(tag.value.as_bytes());
            v.push(0);
            push_riff_chunk(&mut list_buf, &tag.id, &v)?;
        }
        push_riff_chunk(&mut body, b"LIST", &list_buf)?;
    }

    // 4. Optional cue  + LIST/adtl
    if !file.cues.is_empty() {
        chunk_count = validate_chunk_budget(chunk_count, 1)?.chunks;
        let _ = validate_label_count(0, file.cues.len() as u64)?;
        let mut cue_buf = Vec::with_capacity(4 + file.cues.len() * 24);
        cue_buf.extend_from_slice(&(file.cues.len() as u32).to_le_bytes());
        let mut adtl_buf = Vec::new();
        adtl_buf.extend_from_slice(b"adtl");
        let mut has_adtl = false;

        for c in &file.cues {
            cue_buf.extend_from_slice(&c.id.to_le_bytes());
            cue_buf.extend_from_slice(&c.position.to_le_bytes());
            cue_buf.extend_from_slice(&c.data_chunk_id);
            cue_buf.extend_from_slice(&c.chunk_start.to_le_bytes());
            cue_buf.extend_from_slice(&c.block_start.to_le_bytes());
            cue_buf.extend_from_slice(&c.sample_offset.to_le_bytes());

            if let Some(ref lbl) = c.label {
                validate_clean_text("LIST/adtl/labl", lbl)?;
                let mut p = Vec::with_capacity(5 + lbl.len());
                p.extend_from_slice(&c.id.to_le_bytes());
                p.extend_from_slice(lbl.as_bytes());
                p.push(0);
                push_riff_chunk(&mut adtl_buf, b"labl", &p)?;
                has_adtl = true;
            }
            if let Some(ref note) = c.note {
                validate_clean_text("LIST/adtl/note", note)?;
                let mut p = Vec::with_capacity(5 + note.len());
                p.extend_from_slice(&c.id.to_le_bytes());
                p.extend_from_slice(note.as_bytes());
                p.push(0);
                push_riff_chunk(&mut adtl_buf, b"note", &p)?;
                has_adtl = true;
            }
        }
        push_riff_chunk(&mut body, b"cue ", &cue_buf)?;
        if has_adtl {
            chunk_count = validate_chunk_budget(chunk_count, 1)?.chunks;
            push_riff_chunk(&mut body, b"LIST", &adtl_buf)?;
        }
    }

    // 5. data chunk
    let _ = validate_chunk_budget(chunk_count, 1)?;
    body.extend_from_slice(b"data");
    if file.variant == RiffVariant::Rf64 {
        body.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
    } else {
        body.extend_from_slice(&(data_len as u32).to_le_bytes());
    }

    match (file.sample_format, &file.samples) {
        (WavSampleFormat::Pcm16, AudioSamples::Int { channels: chs, .. }) => {
            for f in 0..frame_count {
                for ch in chs {
                    let s = i16::try_from(ch[f]).map_err(|_| ContainerError::InvalidParameter {
                        field: "sample",
                        reason: "PCM16 sample out of i16 range".to_string(),
                    })?;
                    body.extend_from_slice(&s.to_le_bytes());
                }
            }
        }
        (WavSampleFormat::Pcm24, AudioSamples::Int { channels: chs, .. }) => {
            for f in 0..frame_count {
                for ch in chs {
                    let s = ch[f];
                    if !(-8_388_608..=8_388_607).contains(&s) {
                        return Err(ContainerError::InvalidParameter {
                            field: "sample",
                            reason: "PCM24 sample out of 24-bit range".to_string(),
                        });
                    }
                    let b = s.to_le_bytes();
                    body.extend_from_slice(&b[0..3]);
                }
            }
        }
        (WavSampleFormat::Pcm32, AudioSamples::Int { channels: chs, .. }) => {
            for f in 0..frame_count {
                for ch in chs {
                    body.extend_from_slice(&ch[f].to_le_bytes());
                }
            }
        }
        (WavSampleFormat::IeeeFloat32, AudioSamples::Float32(chs)) => {
            for f in 0..frame_count {
                for ch in chs {
                    let v = validate_finite_f32(ch[f])?;
                    body.extend_from_slice(&v.to_le_bytes());
                }
            }
        }
        (WavSampleFormat::IeeeFloat64, AudioSamples::Float64(chs)) => {
            for f in 0..frame_count {
                for ch in chs {
                    let v = validate_finite_f64(ch[f])?;
                    body.extend_from_slice(&v.to_le_bytes());
                }
            }
        }
        _ => unreachable!(),
    }
    if (data_len & 1) == 1 {
        body.push(0);
    }

    let total_bytes = (body.len() as u64)
        .checked_add(8)
        .ok_or(ContainerError::ArithmeticOverflow {
            context: "WAV total size",
        })?;
    let _ = validate_container_bytes(total_bytes)?;

    if let Some(off) = ds64_payload_offset {
        let riff_size_64 = body.len() as u64;
        body[off..off + 8].copy_from_slice(&riff_size_64.to_le_bytes());
        body[off + 8..off + 16].copy_from_slice(&data_bytes_u64.to_le_bytes());
        body[off + 16..off + 24].copy_from_slice(&(frame_count as u64).to_le_bytes());
        body[off + 24..off + 28].copy_from_slice(&0u32.to_le_bytes());
    }

    let mut out = Vec::with_capacity(8 + body.len());
    match file.variant {
        RiffVariant::Riff => {
            out.extend_from_slice(&RIFF_MAGIC);
            out.extend_from_slice(&(body.len() as u32).to_le_bytes());
        }
        RiffVariant::Rf64 => {
            out.extend_from_slice(&RF64_MAGIC);
            out.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
        }
    }
    out.extend_from_slice(&body);
    Ok(out)
}
