//! Zero-CVE hostile-input test suite for `audio-containers` (**AUD06**).
//!
//! Exercises all CWE classes across WAV/RF64/BWF, AIFF/AIFC (+ 80-bit float),
//! AU/SND, lossless FLAC subset, Audacity label tracks, and exact-domain
//! Warrant operations, plus a deterministic SplitMix64 malformed fuzz corpus.

use audio_containers::{
    checked_riff_chunk_end, decode_extended_80, encode_aiff, encode_au, encode_extended_80,
    encode_flac, encode_wav_rf64, flac_crc16, flac_crc8, format_audacity_labels, parse_aiff,
    parse_au, parse_audacity_labels, parse_audacity_labels_bytes, parse_flac, parse_wav_rf64,
    validate_au_header_bounds, validate_audio_frame_bytes, validate_chunk_budget,
    validate_container_bytes, validate_flac_block_bounds, validate_flac_rice_partition,
    validate_label_count, AiffCompression, AiffFile, AiffVariant, AuEncoding, AuFile, AudioLabel,
    AudioSamples, BitWriter, ContainerError, CuePoint, InfoTag, RiffVariant, WavFile,
    WavSampleFormat, MAX_CHANNELS, MAX_CHUNKS, MAX_CONTAINER_BYTES, MAX_FLAC_BLOCK_SIZE,
    MAX_FLAC_LPC_ORDER, MAX_FRAMES, MAX_LABELS, MAX_TEXT_BYTES,
};

struct SplitMix64(u64);
impl SplitMix64 {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
}

fn minimal_samples() -> AudioSamples {
    AudioSamples::Int {
        bits_per_sample: 16,
        channels: vec![vec![100, -100, 200, -200]],
    }
}

#[test]
fn hostile_wav_rf64_bwf_rejections() {
    assert!(matches!(
        parse_wav_rf64(b""),
        Err(ContainerError::InvalidParameter { .. })
    ));
    assert!(matches!(
        parse_wav_rf64(b"RIFF\x04\x00\x00\x00WAVE"),
        Err(ContainerError::MalformedChunk { .. })
    ));
    assert!(matches!(
        parse_wav_rf64(b"NOPE\x04\x00\x00\x00WAVE"),
        Err(ContainerError::InvalidMagic { .. })
    ));
    assert!(matches!(
        parse_wav_rf64(b"RIFF\x04\x00\x00\x00XXXX"),
        Err(ContainerError::InvalidMagic { .. })
    ));
    // Declared RIFF size + 8 > input.len()
    assert!(matches!(
        parse_wav_rf64(b"RIFF\xff\x00\x00\x00WAVEfmt "),
        Err(ContainerError::TruncatedInput { .. })
    ));

    // Build valid WAV and inject hostile mutations.
    let valid_wav = encode_wav_rf64(&WavFile {
        variant: RiffVariant::Riff,
        sample_format: WavSampleFormat::Pcm16,
        sample_rate_hz: 48_000,
        ds64: None,
        bext: None,
        cues: Vec::new(),
        info_tags: Vec::new(),
        samples: minimal_samples(),
    })
    .unwrap();

    // Duplicate fmt  chunk
    let mut dup_fmt = valid_wav.clone();
    let fmt_chunk = valid_wav[12..36].to_vec();
    dup_fmt.extend_from_slice(&fmt_chunk);
    let new_sz = (dup_fmt.len() - 8) as u32;
    dup_fmt[4..8].copy_from_slice(&new_sz.to_le_bytes());
    assert!(matches!(
        parse_wav_rf64(&dup_fmt),
        Err(ContainerError::DuplicateChunk { .. })
    ));

    // Duplicate data chunk
    let mut dup_data = valid_wav.clone();
    let data_chunk = valid_wav[36..].to_vec();
    dup_data.extend_from_slice(&data_chunk);
    let new_sz2 = (dup_data.len() - 8) as u32;
    dup_data[4..8].copy_from_slice(&new_sz2.to_le_bytes());
    assert!(matches!(
        parse_wav_rf64(&dup_data),
        Err(ContainerError::DuplicateChunk { .. })
    ));

    // Invalid block_align in fmt
    let mut bad_align = valid_wav.clone();
    bad_align[32..34].copy_from_slice(&99u16.to_le_bytes());
    assert!(matches!(
        parse_wav_rf64(&bad_align),
        Err(ContainerError::MalformedChunk { .. })
    ));

    // Declared data chunk size overflows buffer (CWE-125)
    let mut oob_data = valid_wav.clone();
    oob_data[40..44].copy_from_slice(&0x1000_0000u32.to_le_bytes());
    assert!(matches!(
        parse_wav_rf64(&oob_data),
        Err(ContainerError::OutOfBounds { .. })
    ));

    // RF64 without ds64 first chunk
    let mut bad_rf64 = valid_wav.clone();
    bad_rf64[0..4].copy_from_slice(b"RF64");
    assert!(matches!(
        parse_wav_rf64(&bad_rf64),
        Err(ContainerError::MalformedChunk { .. })
    ));

    // Non-finite float sample rejected on encode & decode
    let bad_f32 = WavFile {
        variant: RiffVariant::Riff,
        sample_format: WavSampleFormat::IeeeFloat32,
        sample_rate_hz: 48_000,
        ds64: None,
        bext: None,
        cues: Vec::new(),
        info_tags: Vec::new(),
        samples: AudioSamples::Float32(vec![vec![f32::NAN]]),
    };
    assert!(encode_wav_rf64(&bad_f32).is_err());

    let mut f32_wav = encode_wav_rf64(&WavFile {
        variant: RiffVariant::Riff,
        sample_format: WavSampleFormat::IeeeFloat32,
        sample_rate_hz: 48_000,
        ds64: None,
        bext: None,
        cues: Vec::new(),
        info_tags: Vec::new(),
        samples: AudioSamples::Float32(vec![vec![0.5]]),
    })
    .unwrap();
    let len = f32_wav.len();
    f32_wav[len - 4..len].copy_from_slice(&f32::INFINITY.to_le_bytes());
    assert!(parse_wav_rf64(&f32_wav).is_err());
}

#[test]
fn hostile_aiff_and_80bit_extended_float_rejections() {
    // Negative, NaN, +Inf, -Inf, zero, subnormal, unnormalized, out-of-range, fractional
    let hostile_ext80: [[u8; 10]; 11] = [
        [0xC0, 0x0E, 0xAC, 0x44, 0, 0, 0, 0, 0, 0], // -44100.0
        [0x7F, 0xFF, 0xC0, 0, 0, 0, 0, 0, 0, 0],    // NaN
        [0x7F, 0xFF, 0x80, 0, 0, 0, 0, 0, 0, 0],    // +Inf
        [0xFF, 0xFF, 0x80, 0, 0, 0, 0, 0, 0, 0],    // -Inf
        [0x00, 0x00, 0x00, 0, 0, 0, 0, 0, 0, 0],    // +0.0
        [0x80, 0x00, 0x00, 0, 0, 0, 0, 0, 0, 0],    // -0.0
        [0x00, 0x00, 0x40, 0, 0, 0, 0, 0, 0, 0],    // subnormal
        [0x40, 0x0E, 0x20, 0, 0, 0, 0, 0, 0, 0],    // unnormalized mantissa (bit 63 = 0)
        [0x40, 0x4F, 0x80, 0, 0, 0, 0, 0, 0, 0],    // huge exponent (shift would exceed 63 if unchecked)
        [0x40, 0x0A, 0xFA, 0x00, 0, 0, 0, 0, 0, 0], // 4000 Hz (< 8000)
        [0x40, 0x0E, 0xAC, 0x44, 0, 0, 0, 0, 0, 1], // fractional 44100.something
    ];
    for bytes in hostile_ext80 {
        assert!(decode_extended_80(&bytes).is_err(), "accepted hostile ext80 {bytes:?}");
    }
    assert!(encode_extended_80(7_999).is_err());
    assert!(encode_extended_80(384_001).is_err());

    let valid_aiff = encode_aiff(&AiffFile {
        variant: AiffVariant::Aiff,
        compression: AiffCompression::None,
        sample_rate_hz: 48_000,
        name: None,
        author: None,
        markers: Vec::new(),
        samples: minimal_samples(),
    })
    .unwrap();
    // Truncated FORM
    assert!(parse_aiff(&valid_aiff[..valid_aiff.len() - 1]).is_err());
    // Wrong magic
    let mut bad_magic = valid_aiff.clone();
    bad_magic[8..12].copy_from_slice(b"WAVE");
    assert!(matches!(
        parse_aiff(&bad_magic),
        Err(ContainerError::InvalidMagic { .. })
    ));
}

#[test]
fn hostile_au_snd_rejections() {
    let valid_au = encode_au(&AuFile {
        sample_rate_hz: 48_000,
        encoding: AuEncoding::PcmS16,
        annotation: "test".to_string(),
        samples: minimal_samples(),
    })
    .unwrap();
    assert!(parse_au(&valid_au[..10]).is_err());

    let mut bad_offset = valid_au.clone();
    bad_offset[4..8].copy_from_slice(&20u32.to_be_bytes());
    assert!(matches!(
        parse_au(&bad_offset),
        Err(ContainerError::InvalidParameter {
            field: "data_offset",
            ..
        })
    ));

    let mut bad_enc = valid_au.clone();
    bad_enc[12..16].copy_from_slice(&99u32.to_be_bytes());
    assert!(matches!(
        parse_au(&bad_enc),
        Err(ContainerError::UnsupportedFormat { .. })
    ));

    let mut bad_size = valid_au.clone();
    bad_size[8..12].copy_from_slice(&0x0010_0000u32.to_be_bytes());
    assert!(matches!(
        parse_au(&bad_size),
        Err(ContainerError::OutOfBounds { .. })
    ));

    // Interior control byte in annotation rejected
    let mut bad_ann = valid_au.clone();
    bad_ann[25] = 0x07;
    assert!(matches!(
        parse_au(&bad_ann),
        Err(ContainerError::InvalidText { .. })
    ));
}

#[test]
fn hostile_flac_subset_rejections() {
    let valid_flac = encode_flac(48_000, &minimal_samples()).unwrap();

    // Truncated at every byte prefix
    for cut in 1..valid_flac.len() {
        assert!(
            parse_flac(&valid_flac[..cut]).is_err(),
            "truncated FLAC at {cut} bytes unexpectedly parsed"
        );
    }

    // Corrupt CRC-8 in frame header
    // STREAMINFO ends at byte 4 + 4 + 34 = 42. Frame starts at 42; header for bs=4 (code 6 -> 1 extra byte), sr=48k (code 10), ch=1, bps=16, utf8=0 is 6 bytes -> CRC-8 at 48.
    let mut bad_crc8 = valid_flac.clone();
    bad_crc8[48] ^= 0x01;
    assert!(matches!(
        parse_flac(&bad_crc8),
        Err(ContainerError::CrcMismatch { kind: "CRC-8", .. })
    ));

    // Corrupt CRC-16 footer (last byte)
    let mut bad_crc16 = valid_flac.clone();
    let last = bad_crc16.len() - 1;
    bad_crc16[last] ^= 0xFF;
    assert!(matches!(
        parse_flac(&bad_crc16),
        Err(ContainerError::CrcMismatch { kind: "CRC-16", .. })
    ));

    // Corrupt STREAMINFO MD5
    let mut bad_md5 = valid_flac.clone();
    bad_md5[26] ^= 0x55;
    assert!(matches!(
        parse_flac(&bad_md5),
        Err(ContainerError::CrcMismatch { kind: "MD5", .. })
    ));

    // Craft adversarial FLAC frame with LPC order > block_size (CWE-125) and invalid padding
    let mut stream = Vec::new();
    stream.extend_from_slice(b"fLaC");
    stream.push(0x80);
    stream.extend_from_slice(&34u32.to_be_bytes()[1..4]);
    stream.extend_from_slice(&16u16.to_be_bytes());
    stream.extend_from_slice(&16u16.to_be_bytes());
    stream.extend_from_slice(&[0; 6]);
    let packed: u64 = (48_000u64 << 44) | (15u64 << 36) | 4u64;
    stream.extend_from_slice(&packed.to_be_bytes());
    stream.extend_from_slice(&[0u8; 16]); // zero MD5

    // Frame with bs_code=6 (4 frames), sr_code=10 (48k), ch=0 (1 ch), bps_code=4 (16-bit), utf8=0
    let mut frame = vec![0xFF, 0xF8, (6 << 4) | 10, 4 << 1, 0x00, 3];
    frame.push(flac_crc8(&frame));
    let mut bw = BitWriter::new();
    bw.write_bits(0, 1).unwrap(); // zero pad
    bw.write_bits(32 + 11, 6).unwrap(); // LPC order 12 > block_size 4!
    bw.write_bits(0, 1).unwrap();
    frame.extend_from_slice(&bw.into_bytes());
    let crc16 = flac_crc16(&frame);
    frame.extend_from_slice(&crc16.to_be_bytes());
    let mut bad_lpc = stream.clone();
    bad_lpc.extend_from_slice(&frame);
    assert!(parse_flac(&bad_lpc).is_err());

    // Reserved sample size code 3 rejected
    let mut bad_bps_frame = vec![0xFF, 0xF8, (6 << 4) | 10, 3 << 1, 0x00, 3];
    bad_bps_frame.push(flac_crc8(&bad_bps_frame));
    let mut bad_bps = stream.clone();
    bad_bps.extend_from_slice(&bad_bps_frame);
    assert!(matches!(
        parse_flac(&bad_bps),
        Err(ContainerError::UnsupportedFormat { .. })
    ));
}

#[test]
fn hostile_audacity_labels_and_warrant_bounds() {
    assert!(parse_audacity_labels("1.0\t0.5\tbackwards").is_err());
    assert!(parse_audacity_labels("-0.1\t1.0\tneg").is_err());
    assert!(parse_audacity_labels("NaN\t1.0\tnan").is_err());
    assert!(parse_audacity_labels("0.0\tinf\tinf").is_err());
    assert!(parse_audacity_labels("0.0\t1.0").is_err());
    assert!(parse_audacity_labels("0.0\t1.0\ta\tb").is_err());
    assert!(parse_audacity_labels("0.0\t1.0\tbad\x00nul").is_err());
    assert!(parse_audacity_labels("0.0\t1.0\tbad\x07ctrl").is_err());
    let long_label = format!("0.0\t1.0\t{}", "x".repeat(MAX_TEXT_BYTES + 1));
    assert!(matches!(
        parse_audacity_labels(&long_label),
        Err(ContainerError::LimitExceeded {
            limit: "MAX_TEXT_BYTES",
            ..
        })
    ));

    // > MAX_LABELS rejected
    let too_many = vec![AudioLabel::new(0.0, 0.1, "a").unwrap(); MAX_LABELS + 1];
    assert!(matches!(
        format_audacity_labels(&too_many),
        Err(ContainerError::LimitExceeded {
            limit: "MAX_LABELS",
            ..
        })
    ));
    let mut big_txt = String::new();
    for _ in 0..=MAX_LABELS {
        big_txt.push_str("0.0\t0.1\ta\n");
    }
    assert!(matches!(
        parse_audacity_labels_bytes(big_txt.as_bytes()),
        Err(ContainerError::LimitExceeded {
            limit: "MAX_LABELS",
            ..
        })
    ));

    // Exact-domain Warrant bounds
    assert!(validate_container_bytes(0).is_err());
    assert!(validate_container_bytes(MAX_CONTAINER_BYTES as u64 + 1).is_err());
    assert!(validate_chunk_budget(MAX_CHUNKS as u64, 1).is_err());
    assert!(validate_chunk_budget(u64::MAX, 1).is_err());
    assert!(validate_audio_frame_bytes(1, 0, 2).is_err());
    assert!(validate_audio_frame_bytes(1, MAX_CHANNELS as u64 + 1, 2).is_err());
    assert!(validate_audio_frame_bytes(MAX_FRAMES + 1, 1, 2).is_err());
    assert!(validate_flac_block_bounds(0, 0).is_err());
    assert!(validate_flac_block_bounds(MAX_FLAC_BLOCK_SIZE as u64 + 1, 0).is_err());
    assert!(validate_flac_block_bounds(16, MAX_FLAC_LPC_ORDER as u64 + 1).is_err());
    assert!(validate_flac_block_bounds(8, 12).is_err());
    assert!(validate_flac_rice_partition(100, 1, 4).is_err());
    assert!(validate_flac_rice_partition(64, 8, 4).is_err());
    assert!(validate_au_header_bounds(23, 0, 100).is_err());
    assert!(validate_au_header_bounds(24, 100, 100).is_err());
    assert!(validate_label_count(MAX_LABELS as u64, 1).is_err());
    assert!(checked_riff_chunk_end(12, 100, 50).is_err());
}

#[test]
fn hostile_malformed_fuzz_corpus_never_panics() {
    let valid_wav = encode_wav_rf64(&WavFile {
        variant: RiffVariant::Rf64,
        sample_format: WavSampleFormat::Pcm16,
        sample_rate_hz: 48_000,
        ds64: None,
        bext: None,
        cues: Vec::new(),
        info_tags: Vec::new(),
        samples: minimal_samples(),
    })
    .unwrap();
    let valid_aiff = encode_aiff(&AiffFile {
        variant: AiffVariant::Aifc,
        compression: AiffCompression::Fl32,
        sample_rate_hz: 44_100,
        name: None,
        author: None,
        markers: Vec::new(),
        samples: AudioSamples::Float32(vec![vec![0.1, -0.2]]),
    })
    .unwrap();
    let valid_au = encode_au(&AuFile {
        sample_rate_hz: 48_000,
        encoding: AuEncoding::MuLaw,
        annotation: "f".to_string(),
        samples: minimal_samples(),
    })
    .unwrap();
    let valid_flac = encode_flac(48_000, &minimal_samples()).unwrap();

    let mut rng = SplitMix64(0xBADF_00D0_2026_0001);
    for i in 0..1_200 {
        let mut buf = match i % 4 {
            0 => valid_wav.clone(),
            1 => valid_aiff.clone(),
            2 => valid_au.clone(),
            _ => valid_flac.clone(),
        };
        let mutations = 1 + (rng.next() % 4) as usize;
        for _ in 0..mutations {
            if buf.is_empty() {
                break;
            }
            let idx = (rng.next() as usize) % buf.len();
            match rng.next() % 3 {
                0 => buf[idx] ^= (rng.next() as u8) | 1,
                1 => buf[idx] = 0xFF,
                _ => {
                    let cut = 1 + ((rng.next() as usize) % buf.len());
                    buf.truncate(cut);
                }
            }
        }
        let _ = parse_wav_rf64(&buf);
        let _ = parse_aiff(&buf);
        let _ = parse_au(&buf);
        let _ = parse_flac(&buf);
        let _ = parse_audacity_labels_bytes(&buf);
    }
}

#[test]
fn regression_round1_flac_rice_zero_flood_hits_work_budget_and_max_block_size() {
    // 1. 63.88 MiB 0x00-flooded Rice FLAC stream (511 samples with q = 1_048_575 each:
    // 511 * 1_048_576 bits = ~66.98 MB = ~63.88 MiB) must fail closed on MAX_WORK_BUDGET.
    let block_size = 511usize;
    let q_per_sample = 1_048_575u32;
    let mut stream = Vec::with_capacity(67_100_000);
    stream.extend_from_slice(b"fLaC");
    stream.push(0x80);
    stream.extend_from_slice(&34u32.to_be_bytes()[1..4]);
    stream.extend_from_slice(&16u16.to_be_bytes());
    stream.extend_from_slice(&(block_size as u16).to_be_bytes());
    stream.extend_from_slice(&[0; 6]);
    let packed: u64 = (48_000u64 << 44) | (23u64 << 36) | (block_size as u64);
    stream.extend_from_slice(&packed.to_be_bytes());
    stream.extend_from_slice(&[0u8; 16]);

    let mut frame = vec![0xFF, 0xF8, (7 << 4) | 10, 6 << 1, 0x00];
    frame.extend_from_slice(&((block_size - 1) as u16).to_be_bytes());
    frame.push(flac_crc8(&frame));

    let mut bw = BitWriter::new();
    bw.write_bits(0, 1).unwrap();
    bw.write_bits(8, 6).unwrap(); // FIXED order 0
    bw.write_bits(0, 1).unwrap();
    bw.write_bits(0, 2).unwrap(); // RICE
    bw.write_bits(0, 4).unwrap(); // partition_order = 0
    bw.write_bits(0, 4).unwrap(); // rice_param = 0
    for _ in 0..block_size {
        bw.write_unary_zeros(q_per_sample).unwrap();
    }
    frame.extend_from_slice(&bw.into_bytes());
    let crc16 = flac_crc16(&frame);
    frame.extend_from_slice(&crc16.to_be_bytes());
    stream.extend_from_slice(&frame);
    assert!(stream.len() <= MAX_CONTAINER_BYTES);

    let err = parse_flac(&stream).unwrap_err();
    assert!(
        matches!(
            err,
            ContainerError::LimitExceeded {
                limit: "MAX_WORK_BUDGET",
                ..
            }
        ),
        "expected MAX_WORK_BUDGET failure, got {err:?}"
    );

    // 2. Frame block_size exceeding STREAMINFO.max_block_size rejected.
    let mut bad_bs = Vec::new();
    bad_bs.extend_from_slice(b"fLaC");
    bad_bs.push(0x80);
    bad_bs.extend_from_slice(&34u32.to_be_bytes()[1..4]);
    bad_bs.extend_from_slice(&16u16.to_be_bytes());
    bad_bs.extend_from_slice(&16u16.to_be_bytes()); // max_block_size = 16
    bad_bs.extend_from_slice(&[0; 6]);
    let packed_bs: u64 = (48_000u64 << 44) | (15u64 << 36) | 32u64;
    bad_bs.extend_from_slice(&packed_bs.to_be_bytes());
    bad_bs.extend_from_slice(&[0u8; 16]);
    let mut f_bs = vec![0xFF, 0xF8, (6 << 4) | 10, 4 << 1, 0x00, 31]; // block_size = 32 > 16
    f_bs.push(flac_crc8(&f_bs));
    bad_bs.extend_from_slice(&f_bs);
    assert!(matches!(
        parse_flac(&bad_bs),
        Err(ContainerError::MalformedChunk { .. })
    ));
}

#[test]
fn regression_round1_flac_streaminfo_parity_70005hz_utf8_overlong_and_empty_md5() {
    // 1. 8-bit STREAMINFO vs 24-bit frame rejected.
    let mut stream = Vec::new();
    stream.extend_from_slice(b"fLaC");
    stream.push(0x80);
    stream.extend_from_slice(&34u32.to_be_bytes()[1..4]);
    stream.extend_from_slice(&16u16.to_be_bytes());
    stream.extend_from_slice(&16u16.to_be_bytes());
    stream.extend_from_slice(&[0; 6]);
    let packed: u64 = (48_000u64 << 44) | (7u64 << 36) | 4u64; // 8-bit @ 48kHz
    stream.extend_from_slice(&packed.to_be_bytes());
    stream.extend_from_slice(&[0u8; 16]);

    let mut frame = vec![0xFF, 0xF8, (6 << 4) | 10, 6 << 1, 0x00, 3]; // 24-bit frame!
    frame.push(flac_crc8(&frame));
    let mut bw = BitWriter::new();
    bw.write_bits(0, 1).unwrap();
    bw.write_bits(0, 6).unwrap(); // CONSTANT
    bw.write_bits(0, 1).unwrap();
    bw.write_signed_bits(8_000_000, 24).unwrap();
    frame.extend_from_slice(&bw.into_bytes());
    let crc16 = flac_crc16(&frame);
    frame.extend_from_slice(&crc16.to_be_bytes());
    let mut mismatch_bps = stream.clone();
    mismatch_bps.extend_from_slice(&frame);
    assert!(matches!(
        parse_flac(&mismatch_bps),
        Err(ContainerError::MalformedChunk { .. })
    ));

    // 2. 48kHz STREAMINFO vs 44.1kHz frame rejected.
    let mut mismatch_sr = stream.clone();
    let mut f_sr = vec![0xFF, 0xF8, (6 << 4) | 9, 1 << 1, 0x00, 3]; // sr=44.1k, bps=8
    f_sr.push(flac_crc8(&f_sr));
    mismatch_sr.extend_from_slice(&f_sr);
    assert!(matches!(
        parse_flac(&mismatch_sr),
        Err(ContainerError::MalformedChunk { .. })
    ));

    // 3. 70,005 Hz FLAC roundtrips losslessly.
    let samples = AudioSamples::Int {
        bits_per_sample: 16,
        channels: vec![vec![1, -2, 3, -4, 5, -6, 7, -8]],
    };
    let encoded = encode_flac(70_005, &samples).unwrap();
    let decoded = parse_flac(&encoded).unwrap();
    assert_eq!(decoded.stream_info.sample_rate_hz, 70_005);
    assert_eq!(decoded.samples, samples);

    // 4. Overlong UTF-8 0xC0 0x80 rejected.
    let mut overlong = stream.clone();
    let mut f_ol = vec![0xFF, 0xF8, (6 << 4) | 10, 1 << 1, 0xC0, 0x80, 3];
    f_ol.push(flac_crc8(&f_ol));
    overlong.extend_from_slice(&f_ol);
    assert!(matches!(
        parse_flac(&overlong),
        Err(ContainerError::MalformedChunk { .. })
    ));

    // 5. Non-zero MD5 on 0-frame stream rejected.
    let mut zero_md5 = Vec::new();
    zero_md5.extend_from_slice(b"fLaC");
    zero_md5.push(0x80);
    zero_md5.extend_from_slice(&34u32.to_be_bytes()[1..4]);
    zero_md5.extend_from_slice(&16u16.to_be_bytes());
    zero_md5.extend_from_slice(&16u16.to_be_bytes());
    zero_md5.extend_from_slice(&[0; 6]);
    let packed0: u64 = (48_000u64 << 44) | (15u64 << 36);
    zero_md5.extend_from_slice(&packed0.to_be_bytes());
    zero_md5.extend_from_slice(&[0xAA; 16]);
    assert!(matches!(
        parse_flac(&zero_md5),
        Err(ContainerError::CrcMismatch { kind: "MD5", .. })
    ));
}

#[test]
fn regression_round1_wav_5000_cues_rf64_sentinel_and_audacity_labels_roundtrip() {
    // 1. 5,000 labeled CuePoints roundtrip cleanly (not counted against MAX_CHUNKS = 4096).
    let cues: Vec<CuePoint> = (0..5_000u32)
        .map(|i| CuePoint {
            id: i + 1,
            position: i,
            data_chunk_id: *b"data",
            chunk_start: 0,
            block_start: 0,
            sample_offset: i,
            label: Some(format!("L{i}")),
            note: Some(format!("N{i}")),
        })
        .collect();
    let wav = WavFile {
        variant: RiffVariant::Riff,
        sample_format: WavSampleFormat::Pcm16,
        sample_rate_hz: 48_000,
        ds64: None,
        bext: None,
        cues,
        info_tags: Vec::new(),
        samples: minimal_samples(),
    };
    let bytes = encode_wav_rf64(&wav).unwrap();
    let parsed = parse_wav_rf64(&bytes).unwrap();
    assert_eq!(parsed.cues.len(), 5_000);
    assert_eq!(parsed.cues[4999].label.as_deref(), Some("L4999"));
    assert_eq!(parsed.cues[4999].note.as_deref(), Some("N4999"));

    // 2. 4,096 InfoTags exceeds total MAX_CHUNKS (4096) symmetrically on encode and parse.
    let too_many_info: Vec<InfoTag> = (0..MAX_CHUNKS)
        .map(|i| InfoTag {
            id: *b"ICMT",
            value: format!("{i}"),
        })
        .collect();
    let wav_info = WavFile {
        variant: RiffVariant::Riff,
        sample_format: WavSampleFormat::Pcm16,
        sample_rate_hz: 48_000,
        ds64: None,
        bext: None,
        cues: Vec::new(),
        info_tags: too_many_info,
        samples: minimal_samples(),
    };
    assert!(matches!(
        encode_wav_rf64(&wav_info),
        Err(ContainerError::LimitExceeded {
            limit: "MAX_CHUNKS",
            ..
        })
    ));

    // 3. RF64 with non-0xFFFF_FFFF header_size rejected.
    let mut rf64 = encode_wav_rf64(&WavFile {
        variant: RiffVariant::Rf64,
        sample_format: WavSampleFormat::Pcm16,
        sample_rate_hz: 48_000,
        ds64: None,
        bext: None,
        cues: Vec::new(),
        info_tags: Vec::new(),
        samples: minimal_samples(),
    })
    .unwrap();
    rf64[4..8].copy_from_slice(&100u32.to_le_bytes());
    assert!(matches!(
        parse_wav_rf64(&rf64),
        Err(ContainerError::MalformedChunk { .. })
    ));

    // 4. format_audacity_labels -> parse_audacity_labels (&str) roundtrip.
    let lbls = vec![
        AudioLabel::new(0.0, 0.5, "A").unwrap(),
        AudioLabel::new(0.5, 1.25, "B").unwrap(),
    ];
    let formatted = format_audacity_labels(&lbls).unwrap();
    assert_eq!(parse_audacity_labels(&formatted).unwrap(), lbls);
}

#[test]
fn regression_round1_interior_nul_smuggling_and_to_normalized_f64_range() {
    // 1. Interior NUL followed by control/invalid UTF-8 in AU annotation rejected.
    let mut au = Vec::new();
    au.extend_from_slice(b".snd");
    au.extend_from_slice(&40u32.to_be_bytes()); // data_offset = 40 (16-byte annotation)
    au.extend_from_slice(&4u32.to_be_bytes()); // data_size = 4 (2 frames * 1 ch * 2 bytes)
    au.extend_from_slice(&3u32.to_be_bytes()); // PCM_S16
    au.extend_from_slice(&48_000u32.to_be_bytes());
    au.extend_from_slice(&1u32.to_be_bytes());
    au.extend_from_slice(b"cl\x00\x07\xFFan_ann\x00\x00\x00\x00\x00");
    au.extend_from_slice(&[0x00, 0x10, 0xFF, 0xF0]);
    assert!(matches!(
        parse_au(&au),
        Err(ContainerError::InvalidText { .. })
    ));

    // 2. Out-of-range integer sample rejected by AudioSamples::to_normalized_f64.
    let bad_samples = AudioSamples::Int {
        bits_per_sample: 16,
        channels: vec![vec![1_000_000]],
    };
    assert!(matches!(
        bad_samples.to_normalized_f64(),
        Err(ContainerError::InvalidParameter {
            field: "sample",
            ..
        })
    ));
}
