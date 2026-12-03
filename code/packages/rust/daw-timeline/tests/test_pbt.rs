//! Property-based tests for `daw-timeline` using inline SplitMix64 PRNG (DAW04, zero external deps).

use daw_timeline::{
    quantize_tick_swung_checked, split_clip_bounds, tala_position_at_tick, tick_to_bar_beat_tick,
    ticks_to_sample_count, ClipSourceKind, MidiClip, NoteEvent, PlacementPolicy, ScheduledEvent,
    ScheduledEventKind, TalaGrid, TalaPreset, TempoCurve, TempoMap, TempoPoint, TimeSignature,
    Timeline, TrackKind, TransportState, MAX_GRID_TICKS,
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
fn pbt_ticks_to_sample_count_monotone_and_exact() {
    let mut rng = SplitMix64::new(0x4441_5730_3450_4254);
    for _ in 0..2_000 {
        let ppqn = 1 + rng.bounded(32_767) as u16;
        let bpm_x100 = 2_000 + rng.bounded(38_001) as u32;
        let sr = 8_000 + rng.bounded(376_001) as u32;
        let t1 = rng.bounded(10_000_000);
        let t2 = t1 + rng.bounded(10_000_000);

        let s1 = ticks_to_sample_count(t1, ppqn, bpm_x100, sr).unwrap();
        let s2 = ticks_to_sample_count(t2, ppqn, bpm_x100, sr).unwrap();
        assert!(s2.samples >= s1.samples);

        let exact1 = (u128::from(t1) * 6_000u128 * u128::from(sr))
            / (u128::from(ppqn) * u128::from(bpm_x100));
        assert_eq!(u128::from(s1.samples), exact1);
    }
}

#[test]
fn pbt_bar_beat_tick_bijection_across_all_valid_signatures() {
    let mut rng = SplitMix64::new(0x4242_545f_5042_5431);
    let dens = [1u8, 2, 4, 8, 16, 32];
    for _ in 0..2_000 {
        let ppqn = 16 + rng.bounded(1_920) as u16; // guarantees tpb >= 1 for den <= 32
        let num = 1 + rng.bounded(64) as u8;
        let den = dens[rng.bounded(dens.len() as u64) as usize];
        let tick = rng.bounded(100_000_000);

        let sig = TimeSignature::new(num, den).unwrap();
        let tpb = sig.ticks_per_beat(ppqn).unwrap();
        let tpbar = sig.ticks_per_bar(ppqn).unwrap();

        let bbt = tick_to_bar_beat_tick(tick, ppqn, num, den).unwrap();
        assert!(bbt.bar >= 1);
        assert!((1..=u64::from(num)).contains(&bbt.beat));
        assert!(bbt.tick < tpb);

        let reconstructed = (bbt.bar - 1) * tpbar + (bbt.beat - 1) * tpb + bbt.tick;
        assert_eq!(reconstructed, tick);
    }
}

#[test]
fn pbt_tala_cycle_reconstruction_and_sam_invariant() {
    let mut rng = SplitMix64::new(0x5441_4c41_5f50_4254);
    let presets = [
        TalaPreset::Teental,
        TalaPreset::Jhaptaal,
        TalaPreset::Rupak,
        TalaPreset::Adi,
        TalaPreset::Ektaal,
        TalaPreset::Dadra,
        TalaPreset::Keherwa,
    ];
    for _ in 0..2_000 {
        let preset = presets[rng.bounded(presets.len() as u64) as usize];
        let matra_ticks = 1 + rng.bounded(2_000);
        let grid = TalaGrid::from_preset(preset, matra_ticks).unwrap();
        let tick = rng.bounded(1_000_000);

        let step = tala_position_at_tick(tick, matra_ticks, grid.total_matras()).unwrap();
        let pos = grid.position_at_tick(tick).unwrap();
        assert_eq!(step.avartan, pos.avartan);
        assert_eq!(step.matra, pos.matra);
        assert_eq!(step.tick_in_matra, pos.tick_in_matra);

        let cycle = matra_ticks * u64::from(grid.total_matras());
        let reconstructed =
            (pos.avartan - 1) * cycle + u64::from(pos.matra - 1) * matra_ticks + pos.tick_in_matra;
        assert_eq!(reconstructed, tick);
        assert_eq!(pos.is_sam, pos.matra == 1 && pos.tick_in_matra == 0);
    }
}

#[test]
fn pbt_quantize_swung_is_monotone_and_idempotent() {
    let mut rng = SplitMix64::new(0x5155_414e_545f_5357);
    for _ in 0..2_000 {
        let grid = 1 + rng.bounded(10_000.min(MAX_GRID_TICKS));
        let swing_milli = rng.bounded(751) as u16;
        let t1 = rng.bounded(50_000);
        let t2 = t1 + rng.bounded(50_000);

        let (q1, _) = quantize_tick_swung_checked(t1, grid, 1_000, swing_milli).unwrap();
        let (q1_again, _) = quantize_tick_swung_checked(q1, grid, 1_000, swing_milli).unwrap();
        let (q2, _) = quantize_tick_swung_checked(t2, grid, 1_000, swing_milli).unwrap();

        assert_eq!(q1, q1_again, "not idempotent for t1={t1}, grid={grid}, swing={swing_milli}");
        assert!(q1 <= q2, "not monotone: q({t1})={q1} > q({t2})={q2}");
    }
}

#[test]
fn pbt_non_destructive_split_preserves_source_and_duration() {
    let mut rng = SplitMix64::new(0x5350_4c49_545f_4e44);
    for _ in 0..500 {
        let mut tl = Timeline::new(480, 48_000.0, 120.0).unwrap();
        let track = tl
            .add_track("M", TrackKind::Midi, PlacementPolicy::NonOverlapping)
            .unwrap();
        let src_len = 100 + rng.bounded(2_000);
        let note = NoteEvent::new(0, 50, 0, 60, 100, 0.0, 0.5, 0.5).unwrap();
        let src_kind = ClipSourceKind::Midi(MidiClip::new(src_len, vec![note]).unwrap());
        let src_id = tl.register_source(src_kind.clone()).unwrap();

        let start = rng.bounded(5_000);
        let src_off = rng.bounded(src_len - 1);
        let max_valid_dur = src_len - src_off;
        let dur = 2 + rng.bounded(max_valid_dur.saturating_sub(2).max(1));
        let clip_id = tl.place_clip(track, src_id, start, dur, src_off, 1.0).unwrap();

        let split_tick = start + 1 + rng.bounded(dur - 1);
        let (expected_left, expected_right_off) =
            split_clip_bounds(start, dur, src_off, split_tick).unwrap();
        if expected_right_off >= src_len {
            // Non-looped clip cannot have a right half starting past source end.
            let snap = tl.clone();
            assert!(tl.split_clip(track, clip_id, split_tick).is_err());
            assert_eq!(tl.tracks()[0].clips(), snap.tracks()[0].clips());
            continue;
        }
        let (left_id, right_id) = tl.split_clip(track, clip_id, split_tick).unwrap();

        let clips = tl.tracks()[0].clips();
        assert_eq!(clips.len(), 2);
        assert_eq!(clips[0].clip_id, left_id);
        assert_eq!(clips[0].timeline_duration_ticks, expected_left);
        assert_eq!(clips[1].clip_id, right_id);
        assert_eq!(clips[1].source_offset_ticks, expected_right_off);
        assert_eq!(
            clips[0].timeline_duration_ticks + clips[1].timeline_duration_ticks,
            dur
        );
        assert_eq!(tl.get_source(src_id).unwrap().kind, src_kind);
    }
}

#[test]
fn pbt_block_scheduler_across_tempo_ramp_and_partitioning() {
    let mut rng = SplitMix64::new(0x5343_4845_445f_424c);
    for _ in 0..100 {
        let bpm0 = 60.0 + (rng.bounded(120) as f64);
        let bpm1 = 60.0 + (rng.bounded(120) as f64);
        let tm = TempoMap::from_points(vec![
            TempoPoint::new(0, bpm0, TempoCurve::LinearRamp).unwrap(),
            TempoPoint::new(960, bpm1, TempoCurve::Constant).unwrap(),
        ])
        .unwrap();

        let mut tl_single = Timeline::new(480, 48_000.0, bpm0).unwrap();
        tl_single.transport.set_tempo_map(tm.clone()).unwrap();
        let trk = tl_single
            .add_track("Lead", TrackKind::Midi, PlacementPolicy::NonOverlapping)
            .unwrap();
        let n1 = NoteEvent::new(0, 120, 0, 60, 100, 0.0, 0.25, 0.5).unwrap();
        let n2 = NoteEvent::new(240, 120, 0, 64, 110, 0.0, 0.5, 0.75).unwrap();
        let src_id = tl_single
            .register_source(ClipSourceKind::Midi(MidiClip::new(960, vec![n1, n2]).unwrap()))
            .unwrap();
        tl_single.place_clip(trk, src_id, 0, 960, 0, 1.0).unwrap();

        let mut tl_chunked = tl_single.clone();
        tl_single.transport.set_state(TransportState::Playing);
        tl_chunked.transport.set_state(TransportState::Playing);

        let dummy = ScheduledEvent {
            sample_offset: 0,
            track_id: 0,
            clip_id: 0,
            tick: 0,
            kind: ScheduledEventKind::NoteOff {
                channel: 0,
                note: 0,
            },
        };
        let mut buf_single = [dummy; 128];
        let mut buf_chunk = [dummy; 128];

        let total_frames = 8_000usize;
        let single_count = tl_single.schedule_block(total_frames, &mut buf_single).unwrap();

        let mut chunk_total = 0usize;
        let mut rem = total_frames;
        while rem > 0 {
            let step = (1 + rng.bounded(512) as usize).min(rem);
            let n = tl_chunked.schedule_block(step, &mut buf_chunk).unwrap();
            chunk_total += n;
            rem -= step;
        }

        assert_eq!(single_count, chunk_total);
        assert_eq!(
            tl_single.transport.position_samples(),
            tl_chunked.transport.position_samples()
        );
        assert_eq!(
            tl_single.transport.position_ticks(),
            tl_chunked.transport.position_ticks()
        );
    }
}
