//! # Zero-CVE Audio Containers & Metadata Codecs (`AUD06`)
//!
//! `audio-containers` provides pure, deterministic, `#![forbid(unsafe_code)]`,
//! `#![warn(rust_2018_idioms)]`, zero-regex, zero-recursion parsers and encoders
//! for uncompressed and lossless audio container formats and track metadata:
//!
//! - **WAV / RF64 / BWF (`wav_rf64`)**: `RIFF` and 64-bit `RF64` (`ds64`),
//!   PCM 16/24/32-bit + IEEE float 32/64-bit + `WAVE_FORMAT_EXTENSIBLE`,
//!   EBU `bext` Broadcast Wave metadata, `cue ` + `LIST/adtl/labl`, and `LIST/INFO`.
//! - **AIFF / AIFC (`aiff`)**: `FORM` + `AIFF`/`AIFC` (`COMM`, `SSND`, `MARK`,
//!   `NAME`, `AUTH`) with overflow-proof 80-bit IEEE 754 extended float codecs.
//! - **AU / SND (`au`)**: `.snd` (`PCM_S8`, `PCM_S16`, `PCM_S24`, `PCM_S32`,
//!   `IEEE_F32`, `IEEE_F64`, ITU-T G.711 mu-law and A-law + annotation bytes).
//! - **Lossless FLAC Subset (`flac`)**: Pure-Rust `BitReader`/`BitWriter`,
//!   CRC-8/CRC-16/MD5 verification, `CONSTANT`/`VERBATIM`/`FIXED`/`LPC` subframes,
//!   `RICE`/`RICE2` residuals, and `LEFT_SIDE`/`RIGHT_SIDE`/`MID_SIDE` stereo.
//! - **Audacity Label Track `.txt` (`labels`)**: Zero-regex bounded parser and
//!   formatter for `start_sec\tend_sec\tlabel` tracks.
//! - **Exact-Domain Warrant Operations (`warrant_ops`)**: 8 pure integer-domain
//!   validation functions formalized in `code/specs/audio-containers.warrant`.

#![forbid(unsafe_code)]
#![warn(rust_2018_idioms)]

pub mod aiff;
pub mod au;
pub mod capabilities;
pub mod error;
pub mod flac;
pub mod labels;
pub mod warrant_ops;
pub mod wav_rf64;

pub use aiff::{
    decode_extended_80, encode_aiff, encode_extended_80, parse_aiff, AiffCompression, AiffFile,
    AiffMarker, AiffVariant,
};
pub use au::{
    alaw_to_linear, encode_au, linear_to_alaw, linear_to_ulaw, parse_au, ulaw_to_linear,
    AuEncoding, AuFile,
};
pub use error::{
    validate_channel_count, validate_clean_text, validate_finite_f32, validate_finite_f64,
    validate_sample_rate, ContainerError, MAX_CHANNELS, MAX_CHUNKS, MAX_CONTAINER_BYTES,
    MAX_FLAC_BLOCK_SIZE, MAX_FLAC_LPC_ORDER, MAX_FRAMES, MAX_LABELS, MAX_SAMPLE_RATE_HZ,
    MAX_TEXT_BYTES, MAX_WORK_BUDGET, MIN_CHANNELS, MIN_SAMPLE_RATE_HZ,
};
pub use flac::{
    encode_flac, flac_crc16, flac_crc8, parse_flac, BitReader, BitWriter, FlacFile, StreamInfo,
};
pub use labels::{
    format_audacity_labels, parse_audacity_labels, parse_audacity_labels_bytes, AudioLabel,
};
pub use warrant_ops::{
    checked_riff_chunk_end, validate_au_header_bounds, validate_audio_frame_bytes,
    validate_chunk_budget, validate_container_bytes, validate_flac_block_bounds,
    validate_flac_rice_partition, validate_label_count, AudioByteCount, ChunkCount, ContainerSize,
    LabelCount, PartitionCount, AU_UNKNOWN_DATA_SIZE,
};
pub use wav_rf64::{
    encode_wav_rf64, parse_wav_rf64, BextMetadata, CuePoint, Ds64ChunkEntry, Ds64Table, InfoTag,
    RiffVariant, WavFile, WavSampleFormat,
};

/// Planar multi-channel audio buffer (`[channel][frame]`) shared across codecs.
#[derive(Debug, Clone, PartialEq)]
pub enum AudioSamples {
    /// Signed integer PCM samples (`bits_per_sample` in `{8, 12, 16, 20, 24, 32}`).
    Int {
        /// Bit depth per sample.
        bits_per_sample: u8,
        /// Planar `[channel][frame]` integer samples.
        channels: Vec<Vec<i32>>,
    },
    /// Finite 32-bit IEEE 754 float samples (`[channel][frame]`).
    Float32(Vec<Vec<f32>>),
    /// Finite 64-bit IEEE 754 float samples (`[channel][frame]`).
    Float64(Vec<Vec<f64>>),
}

impl AudioSamples {
    /// Validate uniform channel lengths and channel/frame bounds, returning `(channels, frames)`.
    pub fn dimensions(&self) -> Result<(usize, usize), ContainerError> {
        let (ch_count, frame_count, same_len) = match self {
            Self::Int { channels, .. } => {
                let c = validate_channel_count(channels.len())?;
                let f = channels[0].len();
                let same = channels.iter().all(|ch| ch.len() == f);
                (c, f, same)
            }
            Self::Float32(channels) => {
                let c = validate_channel_count(channels.len())?;
                let f = channels[0].len();
                let same = channels.iter().all(|ch| ch.len() == f);
                (c, f, same)
            }
            Self::Float64(channels) => {
                let c = validate_channel_count(channels.len())?;
                let f = channels[0].len();
                let same = channels.iter().all(|ch| ch.len() == f);
                (c, f, same)
            }
        };
        if !same_len {
            return Err(ContainerError::InvalidParameter {
                field: "channels",
                reason: "all channels must have identical frame count".to_string(),
            });
        }
        if (frame_count as u64) > MAX_FRAMES {
            return Err(ContainerError::LimitExceeded {
                limit: "MAX_FRAMES",
                actual: frame_count as u64,
                max: MAX_FRAMES,
            });
        }
        Ok((ch_count, frame_count))
    }

    /// Convert planar container samples into normalized `f64` channels in `[-1.0, 1.0]`.
    pub fn to_normalized_f64(&self) -> Result<Vec<Vec<f64>>, ContainerError> {
        let (ch_count, frame_count) = self.dimensions()?;
        match self {
            Self::Int {
                bits_per_sample,
                channels,
            } => {
                if !matches!(*bits_per_sample, 8 | 12 | 16 | 20 | 24 | 32) {
                    return Err(ContainerError::UnsupportedFormat {
                        detail: format!("unsupported integer bit depth {bits_per_sample}"),
                    });
                }
                let min_val = -(1i64 << (*bits_per_sample - 1));
                let max_val = (1i64 << (*bits_per_sample - 1)) - 1;
                let neg_scale = (1u64 << (*bits_per_sample - 1)) as f64;
                let pos_scale = ((1u64 << (*bits_per_sample - 1)) - 1) as f64;
                let mut out = Vec::with_capacity(ch_count);
                for ch in channels {
                    let mut v = Vec::with_capacity(frame_count);
                    for &s in ch {
                        let s64 = i64::from(s);
                        if s64 < min_val || s64 > max_val {
                            return Err(ContainerError::InvalidParameter {
                                field: "sample",
                                reason: format!(
                                    "integer sample {s} out of {bits_per_sample}-bit range [{min_val}, {max_val}]"
                                ),
                            });
                        }
                        let norm = if s >= 0 {
                            f64::from(s) / pos_scale
                        } else {
                            f64::from(s) / neg_scale
                        };
                        v.push(norm);
                    }
                    out.push(v);
                }
                Ok(out)
            }
            Self::Float32(channels) => {
                let mut out = Vec::with_capacity(ch_count);
                for ch in channels {
                    let mut v = Vec::with_capacity(frame_count);
                    for &s in ch {
                        v.push(f64::from(validate_finite_f32(s)?));
                    }
                    out.push(v);
                }
                Ok(out)
            }
            Self::Float64(channels) => {
                let mut out = Vec::with_capacity(ch_count);
                for ch in channels {
                    let mut v = Vec::with_capacity(frame_count);
                    for &s in ch {
                        v.push(validate_finite_f64(s)?);
                    }
                    out.push(v);
                }
                Ok(out)
            }
        }
    }

    /// Bridge container samples into a `pcm-audio` [`pcm_audio::PcmAudio`] 16-bit buffer.
    pub fn to_pcm_audio(&self, sample_rate_hz: u32) -> Result<pcm_audio::PcmAudio, ContainerError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let (channels, frame_count) = self.dimensions()?;
        let ch_u16 = u16::try_from(channels).map_err(|_| ContainerError::LimitExceeded {
            limit: "MAX_CHANNELS",
            actual: channels as u64,
            max: MAX_CHANNELS as u64,
        })?;
        let fmt = pcm_audio::PcmFormat::new(
            f64::from(sr),
            ch_u16,
            16,
            pcm_audio::DEFAULT_FULL_SCALE_VOLTAGE,
        )
        .map_err(|e| ContainerError::PcmExportError(e.to_string()))?;
        let norm = self.to_normalized_f64()?;
        let total_samples = frame_count
            .checked_mul(channels)
            .ok_or(ContainerError::ArithmeticOverflow {
                context: "interleaved pcm_audio sample count",
            })?;
        let mut interleaved = Vec::with_capacity(total_samples);
        for f in 0..frame_count {
            for ch in &norm {
                interleaved.push(ch[f]);
            }
        }
        pcm_audio::PcmAudio::from_f64_slice(&interleaved, fmt, 0.0)
            .map_err(|e| ContainerError::PcmExportError(e.to_string()))
    }

    /// Construct planar 16-bit integer [`AudioSamples`] from a [`pcm_audio::PcmAudio`] buffer.
    pub fn from_pcm_audio(audio: &pcm_audio::PcmAudio) -> Result<(u32, Self), ContainerError> {
        let sr = audio
            .format()
            .integer_sample_rate()
            .map_err(|e| ContainerError::PcmExportError(e.to_string()))?;
        let _ = validate_sample_rate(sr)?;
        let ch_count = validate_channel_count(usize::from(audio.format().channel_count()))?;
        let samples = audio.samples();
        if !samples.len().is_multiple_of(ch_count) {
            return Err(ContainerError::PcmExportError(
                "interleaved PcmAudio length not divisible by channel count".to_string(),
            ));
        }
        let frame_count = samples.len() / ch_count;
        let mut chs = vec![Vec::with_capacity(frame_count); ch_count];
        for frame in samples.chunks_exact(ch_count) {
            for (c, &s) in frame.iter().enumerate() {
                chs[c].push(i32::from(s));
            }
        }
        Ok((
            sr,
            Self::Int {
                bits_per_sample: 16,
                channels: chs,
            },
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_wav_rf64_bwf_cue_info_aiff_au_flac_labels_and_pcm_bridge() {
        let ch0 = vec![0i32, 1000, -1000, 12345, -23456, 32767, -32768, 500];
        let ch1 = vec![100i32, -200, 300, -400, 500, -600, 700, -800];
        let samples = AudioSamples::Int {
            bits_per_sample: 16,
            channels: vec![ch0.clone(), ch1.clone()],
        };

        // 1. WAV + BWF + cue + INFO
        let wav = WavFile {
            variant: RiffVariant::Rf64,
            sample_format: WavSampleFormat::Pcm16,
            sample_rate_hz: 48_000,
            ds64: None,
            bext: Some(BextMetadata {
                description: "Studio take 1".to_string(),
                originator: "Antigravity".to_string(),
                originator_ref: "REF001".to_string(),
                origination_date: "2026-12-23".to_string(),
                origination_time: "12:00:00".to_string(),
                time_reference: 48_000,
                version: 2,
                umid: [0x42; 64],
                loudness_value: -1400,
                loudness_range: 600,
                max_true_peak_level: -100,
                max_momentary_loudness: -1200,
                max_short_term_loudness: -1300,
                coding_history: "A=PCM,F=48000,W=16,M=stereo".to_string(),
            }),
            cues: vec![CuePoint {
                id: 1,
                position: 2,
                data_chunk_id: *b"data",
                chunk_start: 0,
                block_start: 0,
                sample_offset: 2,
                label: Some("Chorus".to_string()),
                note: Some("Downbeat".to_string()),
            }],
            info_tags: vec![InfoTag {
                id: *b"INAM",
                value: "Container Test".to_string(),
            }],
            samples: samples.clone(),
        };
        let rf64_bytes = encode_wav_rf64(&wav).unwrap();
        let parsed_wav = parse_wav_rf64(&rf64_bytes).unwrap();
        assert_eq!(parsed_wav.variant, RiffVariant::Rf64);
        assert_eq!(parsed_wav.samples, samples);
        assert_eq!(parsed_wav.bext.as_ref().unwrap().description, "Studio take 1");
        assert_eq!(parsed_wav.cues[0].label.as_deref(), Some("Chorus"));
        assert_eq!(parsed_wav.info_tags[0].value, "Container Test");

        // 2. AIFF + MARK + NAME + AUTH
        let aiff = AiffFile {
            variant: AiffVariant::Aifc,
            compression: AiffCompression::Sowt,
            sample_rate_hz: 44_100,
            name: Some("Track".to_string()),
            author: Some("Composer".to_string()),
            markers: vec![AiffMarker {
                id: 7,
                position: 4,
                name: "Bridge".to_string(),
            }],
            samples: samples.clone(),
        };
        let aiff_bytes = encode_aiff(&aiff).unwrap();
        let parsed_aiff = parse_aiff(&aiff_bytes).unwrap();
        assert_eq!(parsed_aiff.samples, samples);
        assert_eq!(parsed_aiff.markers[0].name, "Bridge");

        // 3. AU/SND
        let au = AuFile {
            sample_rate_hz: 48_000,
            encoding: AuEncoding::PcmS16,
            annotation: "AU annotation".to_string(),
            samples: samples.clone(),
        };
        let au_bytes = encode_au(&au).unwrap();
        let parsed_au = parse_au(&au_bytes).unwrap();
        assert_eq!(parsed_au.samples, samples);
        assert_eq!(parsed_au.annotation, "AU annotation");

        // 4. FLAC subset
        let flac_bytes = encode_flac(48_000, &samples).unwrap();
        let parsed_flac = parse_flac(&flac_bytes).unwrap();
        assert_eq!(parsed_flac.samples, samples);

        // 5. Audacity labels
        let labels = vec![
            AudioLabel::new(0.0, 1.25, "Intro").unwrap(),
            AudioLabel::new(1.25, 3.5, "Verse 1").unwrap(),
        ];
        let txt = format_audacity_labels(&labels).unwrap();
        let parsed_labels = parse_audacity_labels_bytes(txt.as_bytes()).unwrap();
        assert_eq!(parsed_labels, labels);

        // 6. pcm-audio bridge
        let pcm = samples.to_pcm_audio(48_000).unwrap();
        let (sr, back) = AudioSamples::from_pcm_audio(&pcm).unwrap();
        assert_eq!(sr, 48_000);
        assert_eq!(back, samples);
    }
}
