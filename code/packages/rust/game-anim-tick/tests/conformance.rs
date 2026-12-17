//! Conformance and determinism suite for `game-anim-tick` (`GBL-056` / `ITEM-29b`).

#![forbid(unsafe_code)]

use game_anim_tick::{
    validate_bank_clip_count, validate_bank_total_frames, validate_clip_frame_count,
    validate_frame_duration, validate_speed_ratio, validate_state_count, validate_step_ticks,
    validate_transition_count, AnimBank, AnimBox, AnimClip, AnimError, AnimEvent, AnimFrame,
    AnimPlayer, AnimStateMachine, AnimStateSpec, LoopMode, MAX_CLIPS, MAX_FRAMES_PER_CLIP,
    MAX_SPEED_RATIO, MAX_STATES, MAX_STEP_TICKS, MAX_TOTAL_FRAMES, MAX_TRANSITIONS,
    MIN_SPEED_RATIO, NO_EVENT_TAG,
};

fn make_frame(tile: u16, dur: u16, event_tag: u16) -> AnimFrame {
    AnimFrame::new(
        tile,
        dur,
        tile as i16 * 2,
        -(tile as i16),
        tile.is_multiple_of(2),
        false,
        event_tag,
        AnimBox::new(-4, -8, 8 + tile, 16),
    )
    .expect("valid test frame")
}

fn blank_event() -> AnimEvent {
    AnimEvent {
        clip_id: 0,
        frame_index: 0,
        event_tag: 0,
        tick_offset: 0,
    }
}

#[test]
fn warrant_scalar_validators_match_domain_boundaries() {
    assert_eq!(validate_frame_duration(1), Ok(true));
    assert_eq!(validate_frame_duration(u16::MAX), Ok(true));
    assert_eq!(
        validate_frame_duration(0),
        Err(AnimError::ZeroFrameDuration)
    );

    assert_eq!(validate_clip_frame_count(1), Ok(true));
    assert_eq!(validate_clip_frame_count(MAX_FRAMES_PER_CLIP), Ok(true));
    assert_eq!(validate_clip_frame_count(0), Err(AnimError::EmptyClip));
    assert_eq!(
        validate_clip_frame_count(MAX_FRAMES_PER_CLIP + 1),
        Err(AnimError::TooManyFramesInClip)
    );

    assert_eq!(validate_bank_clip_count(0), Ok(true));
    assert_eq!(validate_bank_clip_count(MAX_CLIPS), Ok(true));
    assert_eq!(
        validate_bank_clip_count(MAX_CLIPS + 1),
        Err(AnimError::TooManyClips)
    );

    assert_eq!(validate_bank_total_frames(0), Ok(true));
    assert_eq!(validate_bank_total_frames(MAX_TOTAL_FRAMES), Ok(true));
    assert_eq!(
        validate_bank_total_frames(MAX_TOTAL_FRAMES + 1),
        Err(AnimError::TooManyTotalFrames)
    );

    assert_eq!(validate_step_ticks(0), Ok(true));
    assert_eq!(validate_step_ticks(MAX_STEP_TICKS), Ok(true));
    assert_eq!(
        validate_step_ticks(MAX_STEP_TICKS + 1),
        Err(AnimError::StepTicksTooLarge)
    );

    assert_eq!(
        validate_speed_ratio(MIN_SPEED_RATIO, MAX_SPEED_RATIO),
        Ok(true)
    );
    assert_eq!(
        validate_speed_ratio(MAX_SPEED_RATIO, MIN_SPEED_RATIO),
        Ok(true)
    );
    assert_eq!(
        validate_speed_ratio(0, 1),
        Err(AnimError::InvalidSpeedRatio)
    );
    assert_eq!(
        validate_speed_ratio(1, 0),
        Err(AnimError::InvalidSpeedRatio)
    );
    assert_eq!(
        validate_speed_ratio(MAX_SPEED_RATIO + 1, 1),
        Err(AnimError::InvalidSpeedRatio)
    );
    assert_eq!(
        validate_speed_ratio(1, MAX_SPEED_RATIO + 1),
        Err(AnimError::InvalidSpeedRatio)
    );

    assert_eq!(validate_state_count(1), Ok(true));
    assert_eq!(validate_state_count(MAX_STATES), Ok(true));
    assert_eq!(validate_state_count(0), Err(AnimError::EmptyStateMachine));
    assert_eq!(
        validate_state_count(MAX_STATES + 1),
        Err(AnimError::TooManyStates)
    );

    assert_eq!(validate_transition_count(0), Ok(true));
    assert_eq!(validate_transition_count(MAX_TRANSITIONS), Ok(true));
    assert_eq!(
        validate_transition_count(MAX_TRANSITIONS + 1),
        Err(AnimError::TooManyTransitions)
    );
}

#[test]
fn player_is_compact_copy_and_preserves_frame_metadata() {
    assert!(core::mem::size_of::<AnimPlayer>() <= 64);

    let clip = AnimClip::new(
        LoopMode::OnceHold,
        &[
            AnimFrame::new(10, 2, -3, 5, true, false, 77, AnimBox::new(-5, -10, 10, 20)).unwrap(),
            AnimFrame::new(11, 3, 4, -2, false, true, 88, AnimBox::new(0, 0, 0, 0)).unwrap(),
        ],
    )
    .unwrap();
    assert_eq!(clip.total_duration_ticks(), 5);

    let bank = AnimBank::from_clips(&[clip]).unwrap();
    let mut p1 = AnimPlayer::new(&bank, 0).unwrap();
    let p2 = p1; // Copy semantics

    let f0 = p1.current_frame(&bank).unwrap();
    assert_eq!(f0.sprite_tile, 10);
    assert_eq!(f0.offset_x_px, -3);
    assert_eq!(f0.offset_y_px, 5);
    assert!(f0.flip_x);
    assert!(!f0.flip_y);
    assert!(!f0.hitbox.is_empty());

    let mut events = [blank_event(); 4];
    let s = p1.step(&bank, 2, &mut events).unwrap();
    assert_eq!(s.frame_index, 1);
    assert_eq!(s.events_emitted, 1);
    assert_eq!(events[0].event_tag, 88);

    let f1 = p1.current_frame(&bank).unwrap();
    assert!(f1.flip_y);
    assert!(f1.hitbox.is_empty());
    assert_eq!(p2.frame_index(), 0);
}

#[test]
fn once_hold_multi_frame_and_single_frame() {
    let mut bank = AnimBank::new();
    let multi = bank
        .add_clip(
            LoopMode::OnceHold,
            &[
                make_frame(10, 2, 100),
                make_frame(11, 3, 200),
                make_frame(12, 1, 300),
            ],
        )
        .unwrap();
    let single = bank
        .add_clip(LoopMode::OnceHold, &[make_frame(20, 3, 400)])
        .unwrap();

    let mut p = AnimPlayer::new(&bank, multi).unwrap();
    let mut events = [blank_event(); 8];

    // Total duration = 2 + 3 + 1 = 6 ticks.
    let mut observed_frames = Vec::new();
    let mut observed_tags = Vec::new();
    for _ in 0..10 {
        let s = p.step(&bank, 1, &mut events).unwrap();
        observed_frames.push((s.frame_index, s.finished, s.cycle_count));
        for ev in events.iter().take(s.events_emitted) {
            observed_tags.push(ev.event_tag);
        }
    }

    assert_eq!(
        observed_frames,
        vec![
            (0, false, 0), // tick 1: frame 0 tick 1/2
            (1, false, 0), // tick 2: enter frame 1
            (1, false, 0), // tick 3: frame 1 tick 1/3
            (1, false, 0), // tick 4: frame 1 tick 2/3
            (2, false, 0), // tick 5: enter frame 2
            (2, true, 1),  // tick 6: finish & hold on frame 2
            (2, true, 1),
            (2, true, 1),
            (2, true, 1),
            (2, true, 1),
        ]
    );
    assert_eq!(observed_tags, vec![200, 300]);

    // Single-frame OnceHold finishes at tick 3 and holds without re-emitting event 400.
    let mut ps = AnimPlayer::new(&bank, single).unwrap();
    let s1 = ps.step(&bank, 2, &mut events).unwrap();
    assert!(!s1.finished);
    assert_eq!(s1.events_emitted, 0);
    let s2 = ps.step(&bank, 5, &mut events).unwrap();
    assert!(s2.finished);
    assert_eq!(s2.cycle_count, 1);
    assert_eq!(s2.anim_ticks_advanced, 1);
    assert_eq!(s2.events_emitted, 0);
}

#[test]
fn loop_mode_wraps_and_emits_frame_zero_on_wrap() {
    let mut bank = AnimBank::new();
    let loop3 = bank
        .add_clip(
            LoopMode::Loop,
            &[
                make_frame(0, 2, 10),
                make_frame(1, 2, NO_EVENT_TAG),
                make_frame(2, 2, 30),
            ],
        )
        .unwrap();
    let loop1 = bank
        .add_clip(LoopMode::Loop, &[make_frame(9, 2, 99)])
        .unwrap();

    let mut p = AnimPlayer::new(&bank, loop3).unwrap();
    let ev0 = p.play(&bank, loop3, true).unwrap();
    assert_eq!(ev0.map(|e| e.event_tag), Some(10));

    let mut events = [blank_event(); 16];
    let s = p.step(&bank, 12, &mut events).unwrap();
    assert_eq!(s.frame_index, 0);
    assert_eq!(s.cycle_count, 2);
    assert!(!s.finished);
    // Cycle 1: enter 1 (none), enter 2 (30, t=3), wrap 0 (10, t=5)
    // Cycle 2: enter 1 (none), enter 2 (30, t=9), wrap 0 (10, t=11)
    let emitted: Vec<(u16, u16, u32)> = events[..s.events_emitted]
        .iter()
        .map(|e| (e.frame_index, e.event_tag, e.tick_offset))
        .collect();
    assert_eq!(
        emitted,
        vec![(2, 30, 3), (0, 10, 5), (2, 30, 9), (0, 10, 11)]
    );

    // 1-frame Loop wraps every 2 ticks and emits event_tag on each re-entry.
    let mut p1 = AnimPlayer::new(&bank, loop1).unwrap();
    let s1 = p1.step(&bank, 7, &mut events).unwrap();
    assert_eq!(s1.frame_index, 0);
    assert_eq!(p1.ticks_in_frame(), 1);
    assert_eq!(s1.cycle_count, 3);
    assert_eq!(s1.events_emitted, 3);
}

#[test]
fn ping_pong_1_frame_2_frame_and_n_frame_edge_cases() {
    let mut bank = AnimBank::new();
    let pp1 = bank
        .add_clip(LoopMode::PingPong, &[make_frame(1, 2, 11)])
        .unwrap();
    let pp2 = bank
        .add_clip(
            LoopMode::PingPong,
            &[make_frame(10, 1, 101), make_frame(11, 1, 102)],
        )
        .unwrap();
    let pp4 = bank
        .add_clip(
            LoopMode::PingPong,
            &[
                make_frame(0, 1, 1),
                make_frame(1, 1, 2),
                make_frame(2, 1, 3),
                make_frame(3, 1, 4),
            ],
        )
        .unwrap();

    let mut events = [blank_event(); 16];

    // 1-frame PingPong: never underflows/loops infinitely.
    let mut p1 = AnimPlayer::new(&bank, pp1).unwrap();
    let s1 = p1.step(&bank, 5, &mut events).unwrap();
    assert_eq!(s1.frame_index, 0);
    assert_eq!(s1.cycle_count, 2);
    assert_eq!(s1.events_emitted, 2);
    assert_eq!(p1.direction(), 1);

    // 2-frame PingPong: alternates 0 -> 1 -> 0 -> 1 -> 0 without double-playing endpoints.
    let mut p2 = AnimPlayer::new(&bank, pp2).unwrap();
    let mut seq2 = Vec::new();
    for _ in 0..6 {
        let s = p2.step(&bank, 1, &mut events).unwrap();
        seq2.push((s.frame_index, p2.direction(), s.cycle_count));
    }
    assert_eq!(
        seq2,
        vec![
            (1, -1, 0),
            (0, 1, 1),
            (1, -1, 1),
            (0, 1, 2),
            (1, -1, 2),
            (0, 1, 3),
        ]
    );

    // 4-frame PingPong: 0 -> 1 -> 2 -> 3 -> 2 -> 1 -> 0 -> 1
    let mut p4 = AnimPlayer::new(&bank, pp4).unwrap();
    let mut seq4 = Vec::new();
    let mut tags4 = Vec::new();
    for _ in 0..7 {
        let s = p4.step(&bank, 1, &mut events).unwrap();
        seq4.push(s.frame_index);
        for ev in events.iter().take(s.events_emitted) {
            tags4.push(ev.event_tag);
        }
    }
    assert_eq!(seq4, vec![1, 2, 3, 2, 1, 0, 1]);
    assert_eq!(tags4, vec![2, 3, 4, 3, 2, 1, 2]);
    assert_eq!(p4.cycle_count(), 1);
}

#[test]
fn multi_tick_event_ordering_and_direct_buffer_path_over_32_events() {
    let mut bank = AnimBank::new();
    let clip = bank
        .add_clip(
            LoopMode::Loop,
            &[
                make_frame(0, 1, 10),
                make_frame(1, 1, 20),
                make_frame(2, 1, 30),
            ],
        )
        .unwrap();

    // Emit 45 events in one step (> STACK_EVENT_STAGE = 32) to exercise the direct pass too.
    let mut p = AnimPlayer::new(&bank, clip).unwrap();
    let mut events = [blank_event(); 64];
    let s = p.step(&bank, 45, &mut events).unwrap();
    assert_eq!(s.events_emitted, 45);
    assert_eq!(s.cycle_count, 15);
    for (idx, ev) in events.iter().take(45).enumerate() {
        assert_eq!(ev.tick_offset, idx as u32);
        let expected_frame = ((idx + 1) % 3) as u16;
        assert_eq!(ev.frame_index, expected_frame);
        assert_eq!(ev.event_tag, (expected_frame + 1) * 10);
    }
}

#[test]
fn rational_speed_scaling_and_tick_split_determinism() {
    let mut bank = AnimBank::new();
    let clip = bank
        .add_clip(
            LoopMode::Loop,
            &[
                make_frame(0, 2, 100),
                make_frame(1, 3, 200),
                make_frame(2, 1, 300),
            ],
        )
        .unwrap();

    for (num, den) in [(1, 1), (2, 1), (1, 2), (3, 2), (5, 3), (16, 1), (1, 16)] {
        let mut single_step = AnimPlayer::new_with_speed(&bank, clip, num, den).unwrap();
        let mut batch_step = AnimPlayer::new_with_speed(&bank, clip, num, den).unwrap();

        let mut single_events = Vec::new();
        let mut scratch = [blank_event(); 64];
        for _ in 0..37 {
            let s = single_step.step(&bank, 1, &mut scratch).unwrap();
            for ev in scratch.iter().take(s.events_emitted) {
                single_events.push((ev.clip_id, ev.frame_index, ev.event_tag));
            }
        }

        let mut batch_buf = [blank_event(); 1024];
        let bs = batch_step.step(&bank, 37, &mut batch_buf).unwrap();
        let batch_events: Vec<(u16, u16, u16)> = batch_buf[..bs.events_emitted]
            .iter()
            .map(|ev| (ev.clip_id, ev.frame_index, ev.event_tag))
            .collect();

        assert_eq!(
            single_step, batch_step,
            "player state diverged at speed {num}/{den}"
        );
        assert_eq!(
            single_events, batch_events,
            "event stream diverged at speed {num}/{den}"
        );
    }
}

#[test]
fn pause_resume_preserves_phase_and_blocks_events() {
    let mut bank = AnimBank::new();
    let clip = bank
        .add_clip(
            LoopMode::Loop,
            &[make_frame(0, 2, 10), make_frame(1, 2, 20)],
        )
        .unwrap();

    let mut p = AnimPlayer::new_with_speed(&bank, clip, 1, 2).unwrap();
    let mut events = [blank_event(); 4];

    // 3 ticks at 1/2 speed -> 1 anim tick, accum = 1.
    let s1 = p.step(&bank, 3, &mut events).unwrap();
    assert_eq!(s1.anim_ticks_advanced, 1);
    assert_eq!(p.ticks_in_frame(), 1);
    assert_eq!(p.speed_accum(), 1);

    p.set_paused(true);
    assert!(p.is_paused());
    let sp = p.step(&bank, 100, &mut events).unwrap();
    assert_eq!(sp.anim_ticks_advanced, 0);
    assert_eq!(sp.events_emitted, 0);
    assert_eq!(p.ticks_in_frame(), 1);
    assert_eq!(p.speed_accum(), 1);

    p.set_paused(false);
    // 1 more sim tick at 1/2 speed with accum=1 -> 1 anim tick -> transitions to frame 1!
    let s2 = p.step(&bank, 1, &mut events).unwrap();
    assert_eq!(s2.anim_ticks_advanced, 1);
    assert_eq!(s2.frame_index, 1);
    assert_eq!(s2.events_emitted, 1);
    assert_eq!(events[0].event_tag, 20);
}

#[test]
fn state_machine_triggers_restart_policy_and_on_finish_auto_return() {
    const IDLE: u16 = 0;
    const RUN: u16 = 1;
    const ATTACK: u16 = 2;
    const TRIG_RUN: u16 = 10;
    const TRIG_IDLE: u16 = 11;
    const TRIG_ATTACK: u16 = 12;

    let mut bank = AnimBank::new();
    let idle_clip = bank
        .add_clip(
            LoopMode::Loop,
            &[make_frame(0, 3, 100), make_frame(1, 3, 101)],
        )
        .unwrap();
    let run_clip = bank
        .add_clip(
            LoopMode::Loop,
            &[make_frame(10, 2, 200), make_frame(11, 2, 201)],
        )
        .unwrap();
    let attack_clip = bank
        .add_clip(
            LoopMode::OnceHold,
            &[make_frame(20, 2, 300), make_frame(21, 2, 301)],
        )
        .unwrap();

    let mut sm = AnimStateMachine::new(
        &bank,
        &[
            AnimStateSpec::new(idle_clip, None),
            AnimStateSpec::new(run_clip, None),
            AnimStateSpec::new(attack_clip, Some(IDLE)),
        ],
        IDLE,
    )
    .unwrap();
    sm.add_transition(&bank, IDLE, TRIG_RUN, RUN, run_clip, false)
        .unwrap();
    sm.add_transition(&bank, RUN, TRIG_RUN, RUN, run_clip, false)
        .unwrap();
    sm.add_transition(&bank, RUN, TRIG_IDLE, IDLE, idle_clip, false)
        .unwrap();
    sm.add_transition(&bank, IDLE, TRIG_ATTACK, ATTACK, attack_clip, true)
        .unwrap();
    sm.add_transition(&bank, RUN, TRIG_ATTACK, ATTACK, attack_clip, true)
        .unwrap();

    let mut player = sm.sync_player(&bank).unwrap();
    let mut events = [blank_event(); 16];

    // Unhandled trigger in IDLE is a clean no-op.
    let noop = sm.trigger(&mut player, &bank, 999).unwrap();
    assert!(!noop.transitioned);
    assert_eq!(noop.state, IDLE);

    // Transition IDLE -> RUN.
    let to_run = sm.trigger(&mut player, &bank, TRIG_RUN).unwrap();
    assert!(to_run.transitioned);
    assert_eq!(to_run.state, RUN);
    assert_eq!(to_run.event.map(|e| e.event_tag), Some(200));

    // Step 1 tick into RUN, then re-trigger RUN with restart_if_same = false -> keeps tick 1.
    let _ = sm
        .step_with_auto_transition(&mut player, &bank, 1, &mut events)
        .unwrap();
    assert_eq!(player.ticks_in_frame(), 1);
    let same = sm.trigger(&mut player, &bank, TRIG_RUN).unwrap();
    assert!(same.transitioned);
    assert_eq!(same.event, None);
    assert_eq!(player.ticks_in_frame(), 1);

    // Trigger RUN -> ATTACK (OnceHold, 4 ticks total, on_finish_state = IDLE).
    let to_atk = sm.trigger(&mut player, &bank, TRIG_ATTACK).unwrap();
    assert_eq!(to_atk.state, ATTACK);
    assert_eq!(to_atk.event.map(|e| e.event_tag), Some(300));

    // Compare single 7-tick step vs 7x 1-tick steps: must be bit-identical!
    let mut sm_a = sm;
    let mut p_a = player;
    let mut ev_a = [blank_event(); 16];
    let sum_a = sm_a
        .step_with_auto_transition(&mut p_a, &bank, 7, &mut ev_a)
        .unwrap();

    let mut sm_b = sm;
    let mut p_b = player;
    let mut tags_b = Vec::new();
    for _ in 0..7 {
        let sb = sm_b
            .step_with_auto_transition(&mut p_b, &bank, 1, &mut events)
            .unwrap();
        for ev in events.iter().take(sb.events_emitted) {
            tags_b.push((ev.clip_id, ev.frame_index, ev.event_tag));
        }
    }

    let tags_a: Vec<(u16, u16, u16)> = ev_a[..sum_a.events_emitted]
        .iter()
        .map(|ev| (ev.clip_id, ev.frame_index, ev.event_tag))
        .collect();

    assert_eq!(sm_a, sm_b);
    assert_eq!(p_a, p_b);
    assert_eq!(sm_a.current_state(), IDLE);
    assert_eq!(p_a.clip_id(), idle_clip);
    assert_eq!(p_a.frame_index(), 1);
    assert_eq!(p_a.ticks_in_frame(), 0);
    assert_eq!(tags_a, tags_b);
    // Attack enters frame 1 (301), auto-transitions to Idle frame 0 (100), then enters Idle frame 1 (101).
    assert_eq!(tags_a, vec![(2, 1, 301), (0, 0, 100), (0, 1, 101)]);
}
