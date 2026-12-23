//! VER08b runtime capability conformance for `audio-containers`.
//!
//! `required_capabilities.json` declares `"capabilities": []` (pure
//! computation). This test proves it at run time: the full public API is
//! exercised inside a process sandboxed to the minimal armed baseline.
//!
//! On non-Linux hosts (including Windows) the gate reports `NOT-LIVE` (RCG010);
//! set `RCG_STRICT=1` on Linux to turn not-live into failure.

use audio_containers::{
    checked_riff_chunk_end, decode_extended_80, encode_aiff, encode_au, encode_extended_80,
    encode_flac, encode_wav_rf64, format_audacity_labels, parse_aiff, parse_au,
    parse_audacity_labels_bytes, parse_flac, parse_wav_rf64, validate_au_header_bounds,
    validate_audio_frame_bytes, validate_chunk_budget, validate_container_bytes,
    validate_flac_block_bounds, validate_flac_rice_partition, validate_label_count,
    AiffCompression, AiffFile, AiffMarker, AiffVariant, AuEncoding, AuFile, AudioLabel,
    AudioSamples, BextMetadata, CuePoint, InfoTag, RiffVariant, WavFile, WavSampleFormat,
};
use capability_runtime_conformance::{
    run_package_gate, Check, Exercise, GateConfig, PolicyOptions, Rings,
};
use std::path::PathBuf;

fn check(name: &str, ok: bool) -> Check {
    Check {
        name: name.to_string(),
        ok,
    }
}

fn prepare() -> Exercise {
    let samples = AudioSamples::Int {
        bits_per_sample: 16,
        channels: vec![
            vec![0, 1000, -1000, 12345, -23456, 32767, -32768, 500],
            vec![100, -200, 300, -400, 500, -600, 700, -800],
        ],
    };

    Box::new(move || {
        let mut checks = Vec::new();

        checks.push(check(
            "warrant integer ops valid & hostile",
            validate_container_bytes(44).map(|c| c.bytes == 44).unwrap_or(false)
                && validate_container_bytes(0).is_err()
                && validate_chunk_budget(10, 2).map(|c| c.chunks == 12).unwrap_or(false)
                && validate_audio_frame_bytes(100, 2, 3)
                    .map(|b| b.bytes == 600)
                    .unwrap_or(false)
                && validate_flac_block_bounds(4096, 12) == Ok((4096, 12))
                && validate_flac_rice_partition(4096, 4, 4)
                    .map(|p| p.partitions == 16)
                    .unwrap_or(false)
                && validate_au_header_bounds(24, 512, 1024) == Ok((24, 512))
                && validate_label_count(10, 5).map(|l| l.count == 15).unwrap_or(false)
                && checked_riff_chunk_end(12, 5, 100) == Ok((25, 26)),
        ));

        let wav = WavFile {
            variant: RiffVariant::Rf64,
            sample_format: WavSampleFormat::Pcm16,
            sample_rate_hz: 48_000,
            ds64: None,
            bext: Some(BextMetadata {
                description: "CapCheck".to_string(),
                ..BextMetadata::default()
            }),
            cues: vec![CuePoint {
                id: 1,
                position: 2,
                data_chunk_id: *b"data",
                chunk_start: 0,
                block_start: 0,
                sample_offset: 2,
                label: Some("Cue1".to_string()),
                note: None,
            }],
            info_tags: vec![InfoTag {
                id: *b"INAM",
                value: "Title".to_string(),
            }],
            samples: samples.clone(),
        };
        let wav_ok = encode_wav_rf64(&wav)
            .and_then(|b| parse_wav_rf64(&b))
            .map(|p| p.samples == samples)
            .unwrap_or(false);

        let aiff = AiffFile {
            variant: AiffVariant::Aifc,
            compression: AiffCompression::None,
            sample_rate_hz: 44_100,
            name: Some("Name".to_string()),
            author: Some("Auth".to_string()),
            markers: vec![AiffMarker {
                id: 1,
                position: 1,
                name: "M1".to_string(),
            }],
            samples: samples.clone(),
        };
        let aiff_ok = encode_extended_80(44_100)
            .and_then(|b| decode_extended_80(&b))
            .map(|sr| sr == 44_100)
            .unwrap_or(false)
            && encode_aiff(&aiff)
                .and_then(|b| parse_aiff(&b))
                .map(|p| p.samples == samples)
                .unwrap_or(false);

        let au = AuFile {
            sample_rate_hz: 48_000,
            encoding: AuEncoding::PcmS16,
            annotation: "AU".to_string(),
            samples: samples.clone(),
        };
        let au_ok = encode_au(&au)
            .and_then(|b| parse_au(&b))
            .map(|p| p.samples == samples)
            .unwrap_or(false);

        let flac_ok = encode_flac(48_000, &samples)
            .and_then(|b| parse_flac(&b))
            .map(|p| p.samples == samples)
            .unwrap_or(false);

        let lbl = vec![AudioLabel::new(0.0, 1.5, "Start").unwrap()];
        let label_ok = format_audacity_labels(&lbl)
            .and_then(|s| parse_audacity_labels_bytes(s.as_bytes()))
            .map(|parsed| parsed == lbl)
            .unwrap_or(false);

        let pcm_ok = samples
            .to_pcm_audio(48_000)
            .and_then(|pcm| AudioSamples::from_pcm_audio(&pcm))
            .map(|(sr, s)| sr == 48_000 && s == samples)
            .unwrap_or(false);

        checks.push(check(
            "all audio container codecs & pcm-audio bridge",
            wav_ok && aiff_ok && au_ok && flac_ok && label_ok && pcm_ok,
        ));

        checks
    })
}

fn main() {
    let evidence_dir = option_env!("CARGO_TARGET_TMPDIR")
        .map(PathBuf::from)
        .map(|dir| dir.join("capability-runtime"));
    let config = GateConfig {
        package: "rust/audio-containers",
        manifest_json: include_str!("../required_capabilities.json"),
        evidence_dir,
        prepare,
        options: PolicyOptions::default(),
        rings: Rings::ALL,
    };
    std::process::exit(run_package_gate(&config));
}
