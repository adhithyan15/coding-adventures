//! Property-based tests for `midi-core` using inline SplitMix64 PRNG (DAW03, zero external deps).

use midi_core::{
    decode_vlq_checked, encode_meend_glide, encode_smf, encode_vlq, micros_to_ticks_checked,
    mpe_note_frequency_hz, mpe_pitch_bend_cents_x1000, parse_smf, samples_to_ticks_checked,
    semitones_to_pitch_bend_14, ticks_to_micros_checked, ticks_to_samples_checked, ChannelMessage,
    MidiEvent, MidiEventKind, MidiFile, MidiTrack, MpeConfiguration, MpeProcessor, MpeZoneConfig,
    MpeZoneKind, SmfFormat, SmpteFps, SysExKind, TempoChange, TempoMap, TimeDivision,
    MAX_VLQ_VALUE, PITCH_BEND_CENTER, PITCH_BEND_MAX,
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
fn pbt_vlq_roundtrip_and_canonical_length() {
    let mut rng = SplitMix64::new(0x4D49_4449_564C_5131);
    for _ in 0..4000 {
        let bucket = rng.bounded(5);
        let val = match bucket {
            0 => rng.bounded(0x80) as u32,
            1 => 0x80 + rng.bounded(0x4000 - 0x80) as u32,
            2 => 0x4000 + rng.bounded(0x20_0000 - 0x4000) as u32,
            3 => 0x20_0000 + rng.bounded(u64::from(MAX_VLQ_VALUE - 0x20_0000 + 1)) as u32,
            _ => rng.bounded(u64::from(MAX_VLQ_VALUE) + 1) as u32,
        };
        let encoded = encode_vlq(val).expect("vlq encode");
        assert!((1..=4).contains(&encoded.len()));
        for &b in &encoded[..encoded.len() - 1] {
            assert_ne!(b & 0x80, 0);
        }
        assert_eq!(encoded[encoded.len() - 1] & 0x80, 0);
        let decoded = decode_vlq_checked(&encoded).expect("vlq decode");
        assert_eq!(decoded.value, val);
        assert_eq!(usize::from(decoded.consumed), encoded.len());
    }
}

#[test]
fn pbt_smf_encode_parse_roundtrip_and_running_status() {
    let mut rng = SplitMix64::new(0x534D_465F_524F_554E);
    for case in 0..200 {
        let format = match rng.bounded(3) {
            0 => SmfFormat::SingleTrack,
            1 => SmfFormat::MultiTrackSync,
            _ => SmfFormat::MultiTrackAsync,
        };
        let track_count = if format == SmfFormat::SingleTrack {
            1
        } else {
            1 + rng.bounded(6) as usize
        };
        let division = if case % 5 == 0 {
            let fps = match rng.bounded(4) {
                0 => SmpteFps::Fps24,
                1 => SmpteFps::Fps25,
                2 => SmpteFps::Fps29Drop,
                _ => SmpteFps::Fps30,
            };
            TimeDivision::Smpte {
                fps,
                ticks_per_frame: 1 + rng.bounded(80) as u8,
            }
        } else {
            TimeDivision::TicksPerQuarter(1 + rng.bounded(1920) as u16)
        };

        let mut tracks = Vec::with_capacity(track_count);
        for _ in 0..track_count {
            let ev_count = 1 + rng.bounded(24) as usize;
            let mut events = Vec::with_capacity(ev_count + 1);
            for _ in 0..ev_count {
                let delta_ticks = rng.bounded(50_000) as u32;
                let ch = rng.bounded(16) as u8;
                let kind = match rng.bounded(9) {
                    0 => MidiEventKind::Channel(ChannelMessage::NoteOff {
                        channel: ch,
                        note: rng.bounded(128) as u8,
                        velocity: rng.bounded(128) as u8,
                    }),
                    1 => MidiEventKind::Channel(ChannelMessage::NoteOn {
                        channel: ch,
                        note: rng.bounded(128) as u8,
                        velocity: rng.bounded(128) as u8,
                    }),
                    2 => MidiEventKind::Channel(ChannelMessage::PolyAftertouch {
                        channel: ch,
                        note: rng.bounded(128) as u8,
                        pressure: rng.bounded(128) as u8,
                    }),
                    3 => MidiEventKind::Channel(ChannelMessage::ControlChange {
                        channel: ch,
                        controller: rng.bounded(128) as u8,
                        value: rng.bounded(128) as u8,
                    }),
                    4 => MidiEventKind::Channel(ChannelMessage::ProgramChange {
                        channel: ch,
                        program: rng.bounded(128) as u8,
                    }),
                    5 => MidiEventKind::Channel(ChannelMessage::ChannelPressure {
                        channel: ch,
                        pressure: rng.bounded(128) as u8,
                    }),
                    6 => MidiEventKind::Channel(ChannelMessage::PitchBend {
                        channel: ch,
                        value: rng.bounded(u64::from(PITCH_BEND_MAX) + 1) as u16,
                    }),
                    7 => {
                        let plen = rng.bounded(32) as usize;
                        let payload: Vec<u8> =
                            (0..plen).map(|_| rng.bounded(128) as u8).collect();
                        MidiEventKind::SysEx {
                            kind: if rng.bounded(2) == 0 {
                                SysExKind::F0
                            } else {
                                SysExKind::F7
                            },
                            data: payload,
                        }
                    }
                    _ => {
                        let us = 200_000 + rng.bounded(800_000) as u32;
                        MidiEventKind::Meta {
                            meta_type: 0x51,
                            data: vec![(us >> 16) as u8, (us >> 8) as u8, us as u8],
                        }
                    }
                };
                events.push(MidiEvent { delta_ticks, kind });
            }
            events.push(MidiEvent {
                delta_ticks: rng.bounded(480) as u32,
                kind: MidiEventKind::Meta {
                    meta_type: 0x2F,
                    data: Vec::new(),
                },
            });
            tracks.push(MidiTrack { events });
        }

        let file = MidiFile::new(format, division, tracks).expect("valid random SMF");
        let encoded = encode_smf(&file).expect("encode SMF");
        let reparsed = parse_smf(&encoded).expect("reparse SMF");
        assert_eq!(reparsed, file);
    }
}

#[test]
fn pbt_tempo_map_monotonicity_and_inverse_bounds() {
    let mut rng = SplitMix64::new(0x5445_4D50_4F5F_4D41);
    for _ in 0..250 {
        let ppqn = 1 + rng.bounded(1920) as u16;
        let sample_rate_hz = 8_000 + rng.bounded(184_000) as u32;
        let n_changes = 1 + rng.bounded(8) as usize;
        let mut tick = 0u64;
        let mut changes = Vec::with_capacity(n_changes);
        for _ in 0..n_changes {
            let us = 100_000 + rng.bounded(1_500_000) as u32;
            changes.push(TempoChange {
                tick,
                microseconds_per_quarter: us,
            });
            tick += 1 + rng.bounded(10_000);
        }
        let map = TempoMap::new(ppqn, changes).expect("tempo map");
        let mut prev_us = 0u64;
        let mut prev_smp = 0u64;
        for step in 0..16 {
            let t = (step as u64) * 1500 + rng.bounded(500);
            let us = map.tick_to_micros(t).expect("tick_to_micros");
            let smp = map.tick_to_samples(t, sample_rate_hz).expect("tick_to_samples");
            assert!(us >= prev_us);
            assert!(smp >= prev_smp);
            prev_us = us;
            prev_smp = smp;
            let back_from_us = map.micros_to_tick(us).expect("micros_to_tick");
            let back_from_smp = map
                .samples_to_tick(smp, sample_rate_hz)
                .expect("samples_to_tick");
            assert!(back_from_us <= t);
            assert!(back_from_smp <= t);
        }

        // Single-segment helpers agree with TempoMap on constant tempo
        let us0 = map.changes()[0].microseconds_per_quarter;
        let const_map = TempoMap::new(
            ppqn,
            vec![TempoChange {
                tick: 0,
                microseconds_per_quarter: us0,
            }],
        )
        .unwrap();
        let probe = rng.bounded(100_000);
        assert_eq!(
            ticks_to_micros_checked(probe, ppqn, us0).unwrap(),
            const_map.tick_to_micros(probe).unwrap()
        );
        assert_eq!(
            ticks_to_samples_checked(probe, ppqn, us0, sample_rate_hz).unwrap(),
            const_map.tick_to_samples(probe, sample_rate_hz).unwrap()
        );
        let us_probe = ticks_to_micros_checked(probe, ppqn, us0).unwrap();
        assert!(micros_to_ticks_checked(us_probe, ppqn, us0).unwrap() <= probe);
        let smp_probe = ticks_to_samples_checked(probe, ppqn, us0, sample_rate_hz).unwrap();
        assert!(samples_to_ticks_checked(smp_probe, ppqn, us0, sample_rate_hz).unwrap() <= probe);
    }
}

#[test]
fn pbt_mpe_pitch_bend_and_processor_invariants() {
    let mut rng = SplitMix64::new(0x4D50_455F_4741_4D41);
    for _ in 0..500 {
        let range = rng.bounded(97) as u8;
        let b1 = rng.bounded(u64::from(PITCH_BEND_MAX)) as u16;
        let b2 = b1 + 1 + rng.bounded(u64::from(PITCH_BEND_MAX - b1)) as u16;
        let c1 = mpe_pitch_bend_cents_x1000(b1, range).unwrap();
        let c2 = mpe_pitch_bend_cents_x1000(b2, range).unwrap();
        assert!(c2 >= c1);
        assert_eq!(mpe_pitch_bend_cents_x1000(PITCH_BEND_CENTER, range).unwrap(), 0);

        let note = rng.bounded(128) as u8;
        let freq = mpe_note_frequency_hz(note, b1, range, 440.0).unwrap();
        assert!(freq.is_finite() && freq > 0.0);

        if range >= 1 {
            let offset = (c1 as f64) / 100_000.0;
            let q = semitones_to_pitch_bend_14(offset, range).unwrap();
            assert!((i32::from(q) - i32::from(b1)).abs() <= 1);
        }
    }

    // MPE dual-zone configuration + processor tracking + meend glide
    let lower = MpeZoneConfig::new(MpeZoneKind::Lower, 7).unwrap();
    let upper = MpeZoneConfig::new(MpeZoneKind::Upper, 7).unwrap();
    let cfg = MpeConfiguration::new(Some(lower), Some(upper)).unwrap();
    let mut proc = MpeProcessor::new(cfg);

    for _ in 0..300 {
        let ch = rng.bounded(16) as u8;
        let msg = match rng.bounded(4) {
            0 => ChannelMessage::NoteOn {
                channel: ch,
                note: rng.bounded(128) as u8,
                velocity: 1 + rng.bounded(127) as u8,
            },
            1 => ChannelMessage::PitchBend {
                channel: ch,
                value: rng.bounded(u64::from(PITCH_BEND_MAX) + 1) as u16,
            },
            2 => ChannelMessage::ControlChange {
                channel: ch,
                controller: 74,
                value: rng.bounded(128) as u8,
            },
            _ => ChannelMessage::ChannelPressure {
                channel: ch,
                pressure: rng.bounded(128) as u8,
            },
        };
        proc.process_message(msg).unwrap();
        let st = proc.channel_state(ch).unwrap();
        assert!(st.pitch_bend_14 <= PITCH_BEND_MAX);
        assert!(st.slide_cc74 <= 127);
        assert!(st.pressure <= 127);
    }

    let glide = encode_meend_glide(1, 0.0, 2.5, 48, 16, 15).unwrap();
    assert_eq!(glide.len(), 16);
}

#[test]
fn pbt_random_mutated_bytes_never_panic() {
    let mut rng = SplitMix64::new(0xDEAF_BEEF_CAFE_BABE);
    for _ in 0..1000 {
        let len = rng.bounded(96) as usize;
        let mut buf: Vec<u8> = (0..len).map(|_| rng.next_u64() as u8).collect();
        if len >= 14 && rng.bounded(2) == 0 {
            buf[0..8].copy_from_slice(b"MThd\x00\x00\x00\x06");
        }
        let _ = decode_vlq_checked(&buf);
        let _ = parse_smf(&buf);
    }
}
