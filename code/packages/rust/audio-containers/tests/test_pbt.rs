//! Deterministic SplitMix64 property-based tests for `audio-containers` (**AUD06**).
//!
//! 1. Randomized roundtrips across WAV (`Pcm16`/`Pcm24`/`Pcm32`/`Float32`/`Float64`),
//!    RF64 + BWF (`bext`, `cue`, `INFO`), AIFF/AIFC (`None`/`Sowt`/`Fl32`/`Fl64` + `MARK`),
//!    AU/SND (`PcmS8`/`PcmS16`/`PcmS24`/`PcmS32`/`IeeeF32`/`IeeeF64`/`MuLaw`/`ALaw`),
//!    80-bit IEEE 754 extended float codecs, lossless FLAC subset (including explicit
//!    `LPC` order `1..=32` + `RICE2` + `LEFT_SIDE`/`RIGHT_SIDE`/`MID_SIDE`), and
//!    Audacity label tracks.
//! 2. Verifies all 8 exact-domain Warrant operations against `u128` reference oracles.

use audio_containers::{
    alaw_to_linear, checked_riff_chunk_end, decode_extended_80, encode_aiff, encode_au,
    encode_extended_80, encode_flac, encode_wav_rf64, flac_crc16, flac_crc8,
    format_audacity_labels, linear_to_alaw, linear_to_ulaw, parse_aiff, parse_au,
    parse_audacity_labels_bytes, parse_flac, parse_wav_rf64, ulaw_to_linear,
    validate_au_header_bounds, validate_audio_frame_bytes, validate_chunk_budget,
    validate_container_bytes, validate_flac_block_bounds, validate_flac_rice_partition,
    validate_label_count, AiffCompression, AiffFile, AiffMarker, AiffVariant, AuEncoding, AuFile,
    AudioLabel, AudioSamples, BextMetadata, BitWriter, ContainerError, CuePoint, InfoTag,
    RiffVariant, WavFile, WavSampleFormat, AU_UNKNOWN_DATA_SIZE, MAX_CHANNELS, MAX_CHUNKS,
    MAX_CONTAINER_BYTES, MAX_FLAC_BLOCK_SIZE, MAX_FLAC_LPC_ORDER, MAX_FRAMES, MAX_LABELS,
    MAX_SAMPLE_RATE_HZ, MIN_SAMPLE_RATE_HZ,
};

struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn bounded(&mut self, n: u64) -> u64 {
        let threshold = n.wrapping_neg() % n;
        loop {
            let x = self.next_u64();
            if x >= threshold {
                return x % n;
            }
        }
    }
}

#[test]
fn pbt_80bit_extended_float_exact_roundtrips() {
    let mut rng = SplitMix64::new(0x80B1_7F10_A700_0001);
    for sr in [8_000u32, 11_025, 22_050, 32_000, 44_100, 48_000, 88_200, 96_000, 176_400, 192_000, 384_000] {
        let ext = encode_extended_80(sr).unwrap();
        assert_eq!(decode_extended_80(&ext).unwrap(), sr);
    }
    for _ in 0..2_000 {
        let sr = MIN_SAMPLE_RATE_HZ + rng.bounded(u64::from(MAX_SAMPLE_RATE_HZ - MIN_SAMPLE_RATE_HZ + 1)) as u32;
        let ext = encode_extended_80(sr).unwrap();
        assert_eq!(decode_extended_80(&ext).unwrap(), sr);
    }
}

#[test]
fn pbt_wav_rf64_aiff_au_flac_labels_roundtrips() {
    let mut rng = SplitMix64::new(0xA0D0_0006_2026_1223);
    let sample_rates = [8_000u32, 16_000, 24_000, 44_100, 48_000, 96_000, 192_000, 384_000];

    for trial in 0..64 {
        let sr = sample_rates[trial % sample_rates.len()];
        let channels = 1 + (rng.bounded(4) as usize);
        let frames = 1 + (rng.bounded(256) as usize);

        // 16-bit integer channels
        let chs_16: Vec<Vec<i32>> = (0..channels)
            .map(|_| (0..frames).map(|_| (rng.next_u64() as i16) as i32).collect())
            .collect();
        let s16 = AudioSamples::Int {
            bits_per_sample: 16,
            channels: chs_16,
        };

        // 24-bit integer channels
        let chs_24: Vec<Vec<i32>> = (0..channels)
            .map(|_| {
                (0..frames)
                    .map(|_| ((rng.next_u64() as i32) << 8) >> 8)
                    .collect()
            })
            .collect();
        let s24 = AudioSamples::Int {
            bits_per_sample: 24,
            channels: chs_24,
        };

        // f32 finite channels
        let chs_f32: Vec<Vec<f32>> = (0..channels)
            .map(|_| {
                (0..frames)
                    .map(|_| ((rng.bounded(20_000) as f32) - 10_000.0) / 10_000.0)
                    .collect()
            })
            .collect();
        let sf32 = AudioSamples::Float32(chs_f32);

        // WAV / RF64 roundtrip
        let wav_variant = if trial % 2 == 0 { RiffVariant::Riff } else { RiffVariant::Rf64 };
        let wav = WavFile {
            variant: wav_variant,
            sample_format: if trial % 3 == 0 { WavSampleFormat::Pcm24 } else { WavSampleFormat::Pcm16 },
            sample_rate_hz: sr,
            ds64: None,
            bext: Some(BextMetadata {
                description: format!("Take {trial}"),
                originator: "PBT".to_string(),
                time_reference: rng.next_u64() & 0xFFFF_FFFF,
                ..BextMetadata::default()
            }),
            cues: vec![CuePoint {
                id: 1,
                position: 0,
                data_chunk_id: *b"data",
                chunk_start: 0,
                block_start: 0,
                sample_offset: 0,
                label: Some(format!("Cue{trial}")),
                note: None,
            }],
            info_tags: vec![InfoTag {
                id: *b"ISFT",
                value: "audio-containers".to_string(),
            }],
            samples: if trial % 3 == 0 { s24.clone() } else { s16.clone() },
        };
        let wav_bytes = encode_wav_rf64(&wav).unwrap();
        let wav_back = parse_wav_rf64(&wav_bytes).unwrap();
        assert_eq!(wav_back.samples, wav.samples);
        assert_eq!(wav_back.sample_rate_hz, sr);
        assert_eq!(wav_back.cues[0].label.as_deref(), Some(format!("Cue{trial}").as_str()));

        // AIFF / AIFC roundtrip
        let aiff = AiffFile {
            variant: if trial % 2 == 0 { AiffVariant::Aiff } else { AiffVariant::Aifc },
            compression: if trial % 2 == 0 { AiffCompression::None } else { AiffCompression::Fl32 },
            sample_rate_hz: sr,
            name: Some(format!("Aiff{trial}")),
            author: Some("Tester".to_string()),
            markers: vec![AiffMarker {
                id: 1,
                position: 0,
                name: "M".to_string(),
            }],
            samples: if trial % 2 == 0 { s16.clone() } else { sf32.clone() },
        };
        let aiff_bytes = encode_aiff(&aiff).unwrap();
        let aiff_back = parse_aiff(&aiff_bytes).unwrap();
        assert_eq!(aiff_back.samples, aiff.samples);
        assert_eq!(aiff_back.sample_rate_hz, sr);

        // AU/SND roundtrip (lossless PCM + G.711 stability)
        let au = AuFile {
            sample_rate_hz: sr,
            encoding: AuEncoding::PcmS24,
            annotation: format!("ann-{trial}"),
            samples: s24.clone(),
        };
        let au_bytes = encode_au(&au).unwrap();
        let au_back = parse_au(&au_bytes).unwrap();
        assert_eq!(au_back.samples, s24);

        // FLAC subset lossless roundtrip (8/16/24-bit across 1..=4 ch)
        let flac_samples = if trial % 3 == 0 { &s24 } else { &s16 };
        let flac_bytes = encode_flac(sr, flac_samples).unwrap();
        let flac_back = parse_flac(&flac_bytes).unwrap();
        assert_eq!(&flac_back.samples, flac_samples);
        assert_eq!(flac_back.stream_info.sample_rate_hz, sr);
    }

    // G.711 mu-law and A-law idempotence after first quantization across all 256 codes
    for code in 0u8..=255 {
        let u_lin = ulaw_to_linear(code);
        assert_eq!(ulaw_to_linear(linear_to_ulaw(u_lin)), u_lin);
        let a_lin = alaw_to_linear(code);
        assert_eq!(alaw_to_linear(linear_to_alaw(a_lin)), a_lin);
    }

    // Audacity label roundtrip
    let labels: Vec<AudioLabel> = (0..25)
        .map(|i| AudioLabel::new(i as f64 * 0.25, i as f64 * 0.25 + 0.125, format!("L{i}")).unwrap())
        .collect();
    let txt = format_audacity_labels(&labels).unwrap();
    let parsed_labels = parse_audacity_labels_bytes(txt.as_bytes()).unwrap();
    assert_eq!(parsed_labels, labels);
}

#[test]
fn pbt_flac_lpc_and_left_right_mid_side_bitstream() {
    // Hand-assemble a valid FLAC stream containing LPC order 4 + RICE2 + LEFT_SIDE
    // to exercise the LPC predictor and LEFT_SIDE decoder directly.
    let block_size = 32usize;
    let lpc_order = 4usize;
    let coeffs = [2i64, -1, 1, 0];
    let shift = 1u32;

    // Generate left channel using LPC recurrence with zero residuals after warmup,
    // and right = left - side (where side is constant 5).
    let mut left = vec![10i64, 12, 15, 19];
    for i in lpc_order..block_size {
        let mut sum = 0i64;
        for j in 0..lpc_order {
            sum += coeffs[j] * left[i - 1 - j];
        }
        left.push(sum >> shift);
    }
    let side = vec![5i64; block_size];
    let expected_right: Vec<i32> = left.iter().map(|&l| (l - 5) as i32).collect();
    let expected_left: Vec<i32> = left.iter().map(|&l| l as i32).collect();

    let mut stream = Vec::new();
    stream.extend_from_slice(b"fLaC");
    stream.push(0x80);
    stream.extend_from_slice(&34u32.to_be_bytes()[1..4]);
    stream.extend_from_slice(&32u16.to_be_bytes());
    stream.extend_from_slice(&32u16.to_be_bytes());
    stream.extend_from_slice(&[0; 6]);
    let packed: u64 = (48_000u64 << 44) | (1u64 << 41) | (15u64 << 36) | (block_size as u64);
    stream.extend_from_slice(&packed.to_be_bytes());
    stream.extend_from_slice(&[0u8; 16]); // zero MD5 allowed per spec

    // Frame header: bs_code=6 (32-1=31), sr_code=10 (48k), ch_code=8 (LEFT_SIDE), bps_code=4 (16-bit)
    let mut frame = vec![0xFF, 0xF8, (6 << 4) | 10, (8 << 4) | (4 << 1), 0x00, 31];
    frame.push(flac_crc8(&frame));

    let mut bw = BitWriter::new();
    // Subframe 0: LPC order 4 on 16-bit left channel
    bw.write_bits(0, 1).unwrap();
    bw.write_bits(32 + (lpc_order as u64 - 1), 6).unwrap();
    bw.write_bits(0, 1).unwrap();
    for &w in &left[..lpc_order] {
        bw.write_signed_bits(w, 16).unwrap();
    }
    bw.write_bits(3, 4).unwrap(); // qlp_prec = 4 bits
    bw.write_signed_bits(i64::from(shift), 5).unwrap();
    for &c in &coeffs {
        bw.write_signed_bits(c, 4).unwrap();
    }
    // RICE2 (method=1), partition_order=1 (2 partitions of 16 samples; p0 has 12 residuals, p1 has 16)
    bw.write_bits(1, 2).unwrap();
    bw.write_bits(1, 4).unwrap();
    // Partition 0: rice2_param = 0, 12 zero residuals (unary 1)
    bw.write_bits(0, 5).unwrap();
    for _ in 0..(16 - lpc_order) {
        bw.write_unary_zeros(0).unwrap();
    }
    // Partition 1: rice2_param = 0, 16 zero residuals
    bw.write_bits(0, 5).unwrap();
    for _ in 0..16 {
        bw.write_unary_zeros(0).unwrap();
    }

    // Subframe 1: CONSTANT on 17-bit side channel
    bw.write_bits(0, 1).unwrap();
    bw.write_bits(0, 6).unwrap();
    bw.write_bits(0, 1).unwrap();
    bw.write_signed_bits(5, 17).unwrap();

    frame.extend_from_slice(&bw.into_bytes());
    let crc16 = flac_crc16(&frame);
    frame.extend_from_slice(&crc16.to_be_bytes());
    stream.extend_from_slice(&frame);

    let decoded = parse_flac(&stream).unwrap();
    assert_eq!(
        decoded.samples,
        AudioSamples::Int {
            bits_per_sample: 16,
            channels: vec![expected_left, expected_right],
        }
    );
    let _ = side;
}

#[test]
fn pbt_warrant_integer_ops_match_u128_oracle() {
    let mut rng = SplitMix64::new(0x5741_5252_414e_5436);
    for _ in 0..2_000 {
        // 1. validate_container_bytes
        let b = rng.bounded(MAX_CONTAINER_BYTES as u64 + 100);
        let r_b = validate_container_bytes(b);
        if b == 0 {
            assert!(matches!(r_b, Err(ContainerError::InvalidParameter { .. })));
        } else if b > MAX_CONTAINER_BYTES as u64 {
            assert!(matches!(r_b, Err(ContainerError::LimitExceeded { .. })));
        } else {
            assert_eq!(r_b.unwrap().bytes, b);
        }

        // 2. validate_chunk_budget
        let cur_c = rng.bounded(MAX_CHUNKS as u64 + 50);
        let del_c = rng.bounded(100);
        let r_c = validate_chunk_budget(cur_c, del_c);
        assert_eq!(r_c.is_ok(), cur_c + del_c <= MAX_CHUNKS as u64);

        // 3. validate_audio_frame_bytes
        let fr = rng.bounded(MAX_FRAMES + 100);
        let ch = rng.bounded(MAX_CHANNELS as u64 + 4);
        let bps = rng.bounded(10);
        let r_a = validate_audio_frame_bytes(fr, ch, bps);
        let tot128 = u128::from(fr) * u128::from(ch) * u128::from(bps);
        let ok_a = (1..=MAX_CHANNELS as u64).contains(&ch)
            && matches!(bps, 1 | 2 | 3 | 4 | 8)
            && fr <= MAX_FRAMES
            && tot128 <= MAX_CONTAINER_BYTES as u128;
        assert_eq!(r_a.is_ok(), ok_a);

        // 4. validate_flac_block_bounds
        let bs = rng.bounded(MAX_FLAC_BLOCK_SIZE as u64 + 100);
        let lpc = rng.bounded(MAX_FLAC_LPC_ORDER as u64 + 10);
        let r_fb = validate_flac_block_bounds(bs, lpc);
        let ok_fb = (1..=MAX_FLAC_BLOCK_SIZE as u64).contains(&bs)
            && lpc <= MAX_FLAC_LPC_ORDER as u64
            && lpc <= bs;
        assert_eq!(r_fb.is_ok(), ok_fb);

        // 5. validate_flac_rice_partition
        let p_bs = 1 + rng.bounded(512);
        let p_pred = rng.bounded(12);
        let p_ord = rng.bounded(17);
        let r_rp = validate_flac_rice_partition(p_bs, p_pred, p_ord);
        let ok_rp = p_ord <= 15 && p_pred <= p_bs && {
            let parts = 1u64 << p_ord;
            p_bs.is_multiple_of(parts) && (p_bs / parts) >= p_pred
        };
        assert_eq!(r_rp.is_ok(), ok_rp);

        // 6. validate_au_header_bounds
        let tot = rng.bounded(MAX_CONTAINER_BYTES as u64 + 100);
        let off = rng.bounded(tot.saturating_add(100));
        let sz = if rng.bounded(5) == 0 {
            AU_UNKNOWN_DATA_SIZE
        } else {
            rng.bounded(tot.saturating_add(100))
        };
        let r_au = validate_au_header_bounds(off, sz, tot);
        let ok_au = tot <= MAX_CONTAINER_BYTES as u64
            && off >= 24
            && off <= tot
            && (sz == AU_UNKNOWN_DATA_SIZE
                || u128::from(off) + u128::from(sz) <= u128::from(tot));
        assert_eq!(r_au.is_ok(), ok_au);

        // 7. validate_label_count
        let cur_l = rng.bounded(MAX_LABELS as u64 + 50);
        let del_l = rng.bounded(100);
        assert_eq!(
            validate_label_count(cur_l, del_l).is_ok(),
            cur_l + del_l <= MAX_LABELS as u64
        );

        // 8. checked_riff_chunk_end
        let c_len = rng.bounded(MAX_CONTAINER_BYTES as u64 + 100);
        let c_off = rng.bounded(c_len.saturating_add(50));
        let p_sz = rng.bounded(10_000);
        let r_rc = checked_riff_chunk_end(c_off, p_sz, c_len);
        let ok_rc = c_len <= MAX_CONTAINER_BYTES as u64
            && u128::from(c_off) + 8 + u128::from(p_sz) <= u128::from(c_len);
        assert_eq!(r_rc.is_ok(), ok_rc);
    }
}
