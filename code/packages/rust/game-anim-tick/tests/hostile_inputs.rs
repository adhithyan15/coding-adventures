//! Hostile-input security regression and seeded 2,000-case fuzz suite for `game-anim-tick`.
//!
//! Covers:
//! - `CWE-400`: `MAX_CLIPS`, `MAX_FRAMES_PER_CLIP`, `MAX_TOTAL_FRAMES`, `MAX_STATES`,
//!   `MAX_TRANSITIONS`, empty clips, `duration_ticks == 0`
//! - `CWE-835`: `delta_ticks > MAX_STEP_TICKS (10_000)`, 1-frame Loop/PingPong termination,
//!   self-cyclic `on_finish_state` termination
//! - `CWE-190`: `u32::MAX` `cycle_count` saturation, speed numerator/denominator `0` and `> 16`
//! - `CWE-20`: OOB clip/frame/state IDs, corrupted `AnimPlayer::restore`, undersized
//!   `out_events` atomic preservation of both state and caller buffer sentinels
//! - Seeded 2,000-case hostile fuzz campaign (`SplitMix64`)

#![forbid(unsafe_code)]

use game_anim_tick::{
    AnimBank, AnimBox, AnimClip, AnimError, AnimEvent, AnimFrame, AnimPlayer, AnimStateMachine,
    AnimStateSpec, LoopMode, MAX_CLIPS, MAX_FRAMES_PER_CLIP, MAX_SPEED_RATIO, MAX_STATES,
    MAX_STEP_TICKS, MAX_TOTAL_FRAMES, MAX_TRANSITIONS,
};

struct SplitMix64(u64);

impl SplitMix64 {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn next_u32(&mut self) -> u32 {
        (self.next_u64() >> 32) as u32
    }

    fn next_u16(&mut self) -> u16 {
        (self.next_u64() >> 48) as u16
    }
}

fn frame(tile: u16, dur: u16, event_tag: u16) -> AnimFrame {
    AnimFrame {
        sprite_tile: tile,
        duration_ticks: dur,
        offset_x_px: 0,
        offset_y_px: 0,
        flip_x: false,
        flip_y: false,
        event_tag,
        hitbox: AnimBox::default(),
    }
}

fn sentinel_event(tag: u16) -> AnimEvent {
    AnimEvent {
        clip_id: 0xBEEF,
        frame_index: 0xCAFE,
        event_tag: tag,
        tick_offset: 0xDEAD_BEEF,
    }
}

#[test]
fn cwe400_bounds_on_clips_frames_bank_and_state_machine() {
    // duration_ticks == 0 rejected both by AnimFrame::new and AnimClip / AnimBank::add_clip.
    assert_eq!(
        AnimFrame::new(0, 0, 0, 0, false, false, 0, AnimBox::default()),
        Err(AnimError::ZeroFrameDuration)
    );
    let zero_frame = frame(0, 0, 1);
    assert_eq!(
        AnimClip::new(LoopMode::Loop, &[zero_frame]),
        Err(AnimError::ZeroFrameDuration)
    );
    assert_eq!(
        AnimClip::new(LoopMode::Loop, &[]),
        Err(AnimError::EmptyClip)
    );

    let mut bank = AnimBank::new();
    assert_eq!(
        bank.add_clip(LoopMode::Loop, &[zero_frame]),
        Err(AnimError::ZeroFrameDuration)
    );
    assert_eq!(bank.clip_count(), 0);
    assert_eq!(bank.total_frames(), 0);

    // 257 frames in one clip rejected.
    let over_clip = vec![frame(1, 1, 0); MAX_FRAMES_PER_CLIP + 1];
    assert_eq!(
        AnimClip::new(LoopMode::Loop, &over_clip),
        Err(AnimError::TooManyFramesInClip)
    );
    assert_eq!(
        bank.add_clip(LoopMode::Loop, &over_clip),
        Err(AnimError::TooManyFramesInClip)
    );
    assert_eq!(bank.clip_count(), 0);

    // MAX_CLIPS = 256 accepted, 257th rejected with atomic rollback.
    let one = [frame(1, 1, 0)];
    for i in 0..MAX_CLIPS {
        assert_eq!(bank.add_clip(LoopMode::OnceHold, &one), Ok(i as u16));
    }
    assert_eq!(bank.clip_count(), MAX_CLIPS);
    assert_eq!(
        bank.add_clip(LoopMode::OnceHold, &one),
        Err(AnimError::TooManyClips)
    );
    assert_eq!(bank.clip_count(), MAX_CLIPS);

    // MAX_TOTAL_FRAMES = 16_384 accepted, 16_385th rejected with atomic rollback.
    let mut big_bank = AnimBank::new();
    let max_clip = vec![frame(1, 1, 0); MAX_FRAMES_PER_CLIP]; // 256 frames
    let full_clips = MAX_TOTAL_FRAMES / MAX_FRAMES_PER_CLIP; // 64 clips * 256 = 16_384
    for _ in 0..full_clips {
        assert!(big_bank.add_clip(LoopMode::Loop, &max_clip).is_ok());
    }
    assert_eq!(big_bank.total_frames(), MAX_TOTAL_FRAMES);
    assert_eq!(
        big_bank.add_clip(LoopMode::Loop, &one),
        Err(AnimError::TooManyTotalFrames)
    );
    assert_eq!(big_bank.total_frames(), MAX_TOTAL_FRAMES);
    assert_eq!(big_bank.clip_count(), full_clips);

    // State machine state and transition caps.
    assert_eq!(
        AnimStateMachine::new(&big_bank, &[], 0),
        Err(AnimError::EmptyStateMachine)
    );
    let over_states = vec![AnimStateSpec::new(0, None); MAX_STATES + 1];
    assert_eq!(
        AnimStateMachine::new(&big_bank, &over_states, 0),
        Err(AnimError::TooManyStates)
    );
    let exact_states = vec![AnimStateSpec::new(0, None); MAX_STATES];
    let mut sm = AnimStateMachine::new(&big_bank, &exact_states, 0).unwrap();
    for idx in 0..MAX_TRANSITIONS {
        let from = (idx / 16) as u16;
        let trig = (idx % 16) as u16;
        sm.add_transition(&big_bank, from, trig, 0, 0, false)
            .unwrap();
    }
    assert_eq!(sm.transition_count(), MAX_TRANSITIONS);
    assert_eq!(
        sm.add_transition(&big_bank, 0, 0, 0, 0, false),
        Err(AnimError::DuplicateTransition)
    );
    assert_eq!(
        sm.add_transition(&big_bank, 63, 999, 0, 0, false),
        Err(AnimError::TooManyTransitions)
    );
    assert_eq!(sm.transition_count(), MAX_TRANSITIONS);
}

#[test]
fn cwe835_step_tick_cap_and_bounded_cycles() {
    let mut bank = AnimBank::new();
    let pp1 = bank
        .add_clip(LoopMode::PingPong, &[frame(1, 1, 0)])
        .unwrap();
    let once1 = bank
        .add_clip(LoopMode::OnceHold, &[frame(2, 1, 55)])
        .unwrap();

    let mut player = AnimPlayer::new_with_speed(&bank, pp1, MAX_SPEED_RATIO, 1).unwrap();
    let mut events = [sentinel_event(1); 8];
    let snap = player;

    assert_eq!(
        player.step(&bank, MAX_STEP_TICKS + 1, &mut events),
        Err(AnimError::StepTicksTooLarge)
    );
    assert_eq!(player, snap);
    assert_eq!(
        player.step(&bank, u32::MAX, &mut events),
        Err(AnimError::StepTicksTooLarge)
    );
    assert_eq!(player, snap);

    // 1-frame PingPong at 16/1 for MAX_STEP_TICKS terminates cleanly.
    let summary = player.step(&bank, MAX_STEP_TICKS, &mut events).unwrap();
    assert_eq!(summary.anim_ticks_advanced, MAX_STEP_TICKS * 16);
    assert_eq!(summary.cycle_count, MAX_STEP_TICKS * 16);

    // Self-cyclic OnceHold on_finish_state terminates cleanly in bounded steps.
    let mut sm = AnimStateMachine::new(&bank, &[AnimStateSpec::new(once1, Some(0))], 0).unwrap();
    let mut p_once = sm.sync_player(&bank).unwrap();
    let mut big_buf = vec![sentinel_event(0); MAX_STEP_TICKS as usize];
    let sm_sum = sm
        .step_with_auto_transition(&mut p_once, &bank, MAX_STEP_TICKS, &mut big_buf)
        .unwrap();
    assert_eq!(sm_sum.events_emitted, MAX_STEP_TICKS as usize);
}

#[test]
fn cwe190_cycle_count_saturation_and_speed_denominator_zero() {
    let mut bank = AnimBank::new();
    let clip = bank
        .add_clip(LoopMode::Loop, &[frame(1, 1, 0), frame(2, 1, 0)])
        .unwrap();

    // Speed denominator 0 and out-of-range ratios rejected atomically.
    assert_eq!(
        AnimPlayer::new_with_speed(&bank, clip, 1, 0),
        Err(AnimError::InvalidSpeedRatio)
    );
    assert_eq!(
        AnimPlayer::new_with_speed(&bank, clip, 0, 1),
        Err(AnimError::InvalidSpeedRatio)
    );
    assert_eq!(
        AnimPlayer::new_with_speed(&bank, clip, 17, 1),
        Err(AnimError::InvalidSpeedRatio)
    );

    let mut player =
        AnimPlayer::restore(&bank, clip, 0, 0, 1, false, u32::MAX - 1, false, 1, 1, 0).unwrap();
    let snap = player;
    assert_eq!(player.set_speed(1, 0), Err(AnimError::InvalidSpeedRatio));
    assert_eq!(player, snap);

    // Step across u32::MAX boundary: must saturate at u32::MAX without wrapping or panicking.
    let mut events = [sentinel_event(0); 4];
    let s = player.step(&bank, 10, &mut events).unwrap();
    assert_eq!(s.cycle_count, u32::MAX);
    assert_eq!(player.cycle_count(), u32::MAX);
}

#[test]
fn cwe20_oob_ids_corrupted_restore_and_atomic_event_buffer_rollback() {
    let mut bank = AnimBank::new();
    let clip = bank
        .add_clip(
            LoopMode::Loop,
            &[frame(10, 1, 70), frame(11, 1, 71), frame(12, 1, 72)],
        )
        .unwrap();
    let once = bank
        .add_clip(LoopMode::OnceHold, &[frame(20, 2, 80)])
        .unwrap();

    // OOB clip IDs & frame indices.
    assert_eq!(AnimPlayer::new(&bank, 99), Err(AnimError::InvalidClipId));
    assert_eq!(bank.frame(clip, 3), Err(AnimError::InvalidFrameIndex));
    assert_eq!(bank.frame(99, 0), Err(AnimError::InvalidClipId));

    // Corrupted restore states rejected.
    assert_eq!(
        AnimPlayer::restore(&bank, clip, 3, 0, 1, false, 0, false, 1, 1, 0),
        Err(AnimError::InvalidFrameIndex)
    );
    assert_eq!(
        AnimPlayer::restore(&bank, once, 0, 2, 1, false, 0, false, 1, 1, 0),
        Err(AnimError::InvalidPlayerState)
    );
    assert_eq!(
        AnimPlayer::restore(&bank, clip, 0, 0, 0, false, 0, false, 1, 1, 0),
        Err(AnimError::InvalidPlayerState)
    );
    assert_eq!(
        AnimPlayer::restore(&bank, clip, 0, 0, 1, true, 0, false, 1, 1, 0),
        Err(AnimError::InvalidPlayerState) // Loop clip cannot be finished=true
    );
    assert_eq!(
        AnimPlayer::restore(&bank, clip, 0, 0, 1, false, 0, false, 1, 2, 2),
        Err(AnimError::InvalidPlayerState) // speed_accum >= speed_den
    );

    // Undersized out_events must atomically preserve BOTH player AND out_events sentinels.
    let mut player = AnimPlayer::new(&bank, clip).unwrap();
    let snap = player;
    let initial_buf = [sentinel_event(999), sentinel_event(998)];
    let mut out = initial_buf;

    // 3 ticks emit 3 events; buffer only holds 2 -> Err(EventBufferTooSmall) + byte-exact rollback!
    assert_eq!(
        player.step(&bank, 3, &mut out),
        Err(AnimError::EventBufferTooSmall)
    );
    assert_eq!(player, snap);
    assert_eq!(out, initial_buf);

    // Empty slice also rolls back atomically.
    assert_eq!(
        player.step(&bank, 1, &mut []),
        Err(AnimError::EventBufferTooSmall)
    );
    assert_eq!(player, snap);

    // State machine atomic rollback on undersized buffer.
    let mut sm = AnimStateMachine::new(
        &bank,
        &[
            AnimStateSpec::new(once, Some(1)),
            AnimStateSpec::new(clip, None),
        ],
        0,
    )
    .unwrap();
    let sm_snap = sm;
    let mut p_once = sm.sync_player(&bank).unwrap();
    let p_snap = p_once;
    // 2 ticks finishes `once` and auto-transitions into `clip` frame 0 (emitting tag 70 -> 1 event).
    assert_eq!(
        sm.step_with_auto_transition(&mut p_once, &bank, 2, &mut []),
        Err(AnimError::EventBufferTooSmall)
    );
    assert_eq!(sm, sm_snap);
    assert_eq!(p_once, p_snap);

    // OOB state IDs rejected on AnimStateMachine.
    assert_eq!(
        AnimStateMachine::new(&bank, &[AnimStateSpec::new(clip, None)], 1),
        Err(AnimError::InvalidStateId)
    );
    assert_eq!(
        AnimStateMachine::new(&bank, &[AnimStateSpec::new(clip, Some(1))], 0),
        Err(AnimError::InvalidStateId)
    );
    assert_eq!(
        sm.add_transition(&bank, 0, 1, 2, clip, false),
        Err(AnimError::InvalidStateId)
    );
}

#[test]
fn seeded_2000_case_hostile_fuzz_campaign() {
    let mut rng = SplitMix64(0x5EED_6B10_5600_2026);

    let mut bank = AnimBank::new();
    let c0 = bank
        .add_clip(
            LoopMode::OnceHold,
            &[frame(1, 2, 10), frame(2, 1, 0), frame(3, 3, 11)],
        )
        .unwrap();
    let c1 = bank
        .add_clip(LoopMode::Loop, &[frame(4, 1, 20), frame(5, 2, 21)])
        .unwrap();
    let c2 = bank
        .add_clip(LoopMode::PingPong, &[frame(6, 1, 30)])
        .unwrap();
    let c3 = bank
        .add_clip(LoopMode::PingPong, &[frame(7, 2, 40), frame(8, 2, 41)])
        .unwrap();
    let clips = [c0, c1, c2, c3];

    let mut sm = AnimStateMachine::new(
        &bank,
        &[
            AnimStateSpec::new(c0, Some(1)),
            AnimStateSpec::new(c1, None),
            AnimStateSpec::new(c2, None),
            AnimStateSpec::new(c3, None),
        ],
        0,
    )
    .unwrap();
    sm.add_transition(&bank, 0, 1, 1, c1, false).unwrap();
    sm.add_transition(&bank, 1, 2, 0, c0, true).unwrap();
    sm.add_transition(&bank, 1, 3, 2, c2, false).unwrap();
    sm.add_transition(&bank, 2, 4, 3, c3, true).unwrap();
    sm.add_transition(&bank, 3, 1, 0, c0, true).unwrap();

    let mut player = sm.sync_player(&bank).unwrap();
    let mut events = [sentinel_event(0); 128];

    for case_idx in 0..2_000_u32 {
        match rng.next_u32() % 6 {
            0 => {
                // Random hostile/valid step on player directly.
                let dt = match rng.next_u32() % 5 {
                    0 => 0,
                    1 => MAX_STEP_TICKS + 1 + (rng.next_u32() % 5000),
                    2 => u32::MAX,
                    _ => rng.next_u32() % 64,
                };
                let cap = match rng.next_u32() % 4 {
                    0 => 0,
                    1 => 1,
                    _ => events.len(),
                };
                let p_snap = player;
                let buf_snap: Vec<AnimEvent> = events[..cap].to_vec();
                let res = player.step(&bank, dt, &mut events[..cap]);
                if res.is_err() {
                    assert_eq!(player, p_snap, "fuzz case {case_idx}: player rollback");
                    assert_eq!(
                        events[..cap],
                        buf_snap[..],
                        "fuzz case {case_idx}: buf rollback"
                    );
                }
            }
            1 => {
                // Random state-machine auto-transition step.
                let dt = if rng.next_u32().is_multiple_of(8) {
                    MAX_STEP_TICKS + 1
                } else {
                    rng.next_u32() % 48
                };
                let cap = if rng.next_u32().is_multiple_of(5) {
                    0
                } else {
                    128
                };
                let sm_snap = sm;
                let p_snap = player;
                let res = sm.step_with_auto_transition(&mut player, &bank, dt, &mut events[..cap]);
                if res.is_err() {
                    assert_eq!(sm, sm_snap);
                    assert_eq!(player, p_snap);
                }
            }
            2 => {
                // Random trigger.
                let trig = rng.next_u16() % 8;
                let sm_snap = sm;
                let p_snap = player;
                if sm.trigger(&mut player, &bank, trig).is_err() {
                    assert_eq!(sm, sm_snap);
                    assert_eq!(player, p_snap);
                }
            }
            3 => {
                // Random speed ratio (including hostile 0 and > 16).
                let num = rng.next_u16() % 20;
                let den = rng.next_u16() % 20;
                let p_snap = player;
                let res = player.set_speed(num, den);
                if (1..=MAX_SPEED_RATIO).contains(&num) && (1..=MAX_SPEED_RATIO).contains(&den) {
                    assert!(res.is_ok());
                } else {
                    assert_eq!(res, Err(AnimError::InvalidSpeedRatio));
                    assert_eq!(player, p_snap);
                }
            }
            4 => {
                // Random play (including hostile OOB clip ID).
                let cid = if rng.next_u32().is_multiple_of(4) {
                    rng.next_u16()
                } else {
                    clips[(rng.next_u32() as usize) % clips.len()]
                };
                let restart = (rng.next_u32() & 1) == 1;
                let p_snap = player;
                let res = player.play(&bank, cid, restart);
                if (cid as usize) < bank.clip_count() {
                    assert!(res.is_ok());
                } else {
                    assert_eq!(res, Err(AnimError::InvalidClipId));
                    assert_eq!(player, p_snap);
                }
            }
            _ => {
                // Pause/resume toggle or hostile restore probe.
                player.set_paused((rng.next_u32() & 1) == 1);
                let hostile_restore = AnimPlayer::restore(
                    &bank,
                    rng.next_u16(),
                    rng.next_u16(),
                    rng.next_u16(),
                    (rng.next_u32() % 5) as i8 - 2,
                    (rng.next_u32() & 1) == 1,
                    rng.next_u32(),
                    false,
                    rng.next_u16(),
                    rng.next_u16(),
                    rng.next_u32(),
                );
                if let Ok(restored) = hostile_restore {
                    assert!(restored.current_frame(&bank).is_ok());
                }
            }
        }

        // Universal loop invariant after every fuzz operation.
        assert!(player.current_frame(&bank).is_ok());
        assert!((sm.current_state() as usize) < sm.state_count());
    }
}
