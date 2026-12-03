//! Zero-heap-allocation guarantee test for real-time scheduling paths (`DAW04`).
//!
//! Uses the shared per-thread `#[global_allocator]` counter to prove that the
//! calling thread running `Timeline::schedule_block` and
//! `Timeline::advance_block` performs strictly zero heap allocations or
//! reallocations across MIDI notes, audio clip slices, automation breakpoints,
//! Indian Tala markers, tempo ramps, and multi-wrap transport loops.

use coding_adventures_test_bootstrap::counting_alloc;
use daw_timeline::{
    AudioClip, AutomationClip, AutomationPoint, ClipSourceKind, MidiClip, NoteEvent,
    PlacementPolicy, ScheduledEvent, ScheduledEventKind, TalaGrid, TalaPreset, TempoCurve,
    TempoMap, TempoPoint, Timeline, TrackKind, TransportState,
};
use std::hint::black_box;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

coding_adventures_test_bootstrap::install_counting_allocator!();

fn dummy_event() -> ScheduledEvent {
    ScheduledEvent {
        sample_offset: 0,
        track_id: 0,
        clip_id: 0,
        tick: 0,
        kind: ScheduledEventKind::NoteOff {
            channel: 0,
            note: 0,
        },
    }
}

#[test]
fn counting_allocator_detects_same_thread_allocation() {
    let (probe, stats) = counting_alloc::measure(|| black_box(Box::new(0xB1_u64)));
    let stats = stats.expect("the counting allocator must be installed");
    assert!(
        stats.allocations > 0,
        "same-thread Box allocation was missed"
    );
    assert!(
        stats.bytes_allocated > 0,
        "same-thread Box allocation reported no bytes"
    );
    drop(probe);
}

#[test]
fn foreign_thread_allocation_does_not_pollute_measured_thread() {
    let start = Arc::new(AtomicBool::new(false));
    let ready = Arc::new(AtomicBool::new(false));
    let done = Arc::new(AtomicBool::new(false));
    let worker_allocations = Arc::new(AtomicU64::new(0));
    let worker_bytes = Arc::new(AtomicU64::new(0));

    let worker_start = Arc::clone(&start);
    let worker_ready = Arc::clone(&ready);
    let worker_done = Arc::clone(&done);
    let worker_allocations_out = Arc::clone(&worker_allocations);
    let worker_bytes_out = Arc::clone(&worker_bytes);
    let worker = thread::spawn(move || {
        let before = counting_alloc::thread_stats();
        worker_ready.store(true, Ordering::Release);

        let deadline = Instant::now() + Duration::from_secs(3);
        while !worker_start.load(Ordering::Acquire) && Instant::now() < deadline {
            std::hint::spin_loop();
        }

        if worker_start.load(Ordering::Acquire) {
            black_box(Box::new(0xD2_u64));
            let after = counting_alloc::thread_stats().since(before);
            worker_allocations_out.store(after.allocations, Ordering::Release);
            worker_bytes_out.store(after.bytes_allocated, Ordering::Release);
        }
        worker_done.store(true, Ordering::Release);
    });

    let ready_deadline = Instant::now() + Duration::from_secs(3);
    while !ready.load(Ordering::Acquire) && Instant::now() < ready_deadline {
        std::hint::spin_loop();
    }
    if !ready.load(Ordering::Acquire) {
        start.store(true, Ordering::Release);
        worker
            .join()
            .expect("worker should exit after its bounded wait");
        panic!("foreign allocation worker did not become ready before timeout");
    }

    let (completed, stats) = counting_alloc::measure(|| {
        start.store(true, Ordering::Release);
        let deadline = Instant::now() + Duration::from_secs(3);
        while !done.load(Ordering::Acquire) && Instant::now() < deadline {
            std::hint::spin_loop();
        }
        done.load(Ordering::Acquire)
    });
    worker.join().expect("foreign allocation worker panicked");

    assert!(
        completed,
        "foreign allocation worker did not finish in time"
    );
    assert!(
        worker_allocations.load(Ordering::Acquire) > 0,
        "worker did not prove its own allocation was counted"
    );
    assert!(
        worker_bytes.load(Ordering::Acquire) > 0,
        "worker allocation reported no bytes"
    );
    let stats = stats.expect("the counting allocator must be installed");
    assert_eq!(
        stats.allocations, 0,
        "foreign-thread allocation leaked into this tally"
    );
    assert_eq!(
        stats.bytes_allocated, 0,
        "foreign-thread bytes leaked into this tally"
    );
}

#[test]
fn realtime_schedule_block_and_advance_block_perform_zero_heap_allocations() {
    let mut tl = Timeline::new(480, 48_000.0, 120.0).unwrap();
    tl.set_emit_tala_markers(true);
    tl.transport
        .set_tala(TalaGrid::from_preset(TalaPreset::Teental, 480).unwrap())
        .unwrap();
    tl.transport
        .set_tempo_map(
            TempoMap::from_points(vec![
                TempoPoint::new(0, 120.0, TempoCurve::LinearRamp).unwrap(),
                TempoPoint::new(960, 150.0, TempoCurve::Constant).unwrap(),
            ])
            .unwrap(),
        )
        .unwrap();
    tl.transport.set_loop_region(0, 960).unwrap();
    tl.transport.set_loop_enabled(true).unwrap();

    let t_midi = tl
        .add_track("Midi", TrackKind::Midi, PlacementPolicy::NonOverlapping)
        .unwrap();
    let t_audio = tl
        .add_track("Audio", TrackKind::Audio, PlacementPolicy::NonOverlapping)
        .unwrap();
    let t_auto = tl
        .add_track(
            "Auto",
            TrackKind::Automation,
            PlacementPolicy::NonOverlapping,
        )
        .unwrap();

    let n1 = NoteEvent::new(0, 240, 0, 60, 100, 0.0, 0.5, 0.5).unwrap();
    let n2 = NoteEvent::new(480, 480, 0, 64, 110, 0.0, 0.5, 0.5).unwrap();
    let m_src = tl
        .register_source(ClipSourceKind::Midi(
            MidiClip::new(960, vec![n1, n2]).unwrap(),
        ))
        .unwrap();
    let m_clip = tl.place_clip(t_midi, m_src, 0, 960, 0, 1.0).unwrap();
    tl.set_clip_loop(t_midi, m_clip, true, 0, 480).unwrap();

    let a_src = tl
        .register_source(ClipSourceKind::Audio(
            AudioClip::new(960, 48_000, 48_000.0, 2).unwrap(),
        ))
        .unwrap();
    tl.place_clip(t_audio, a_src, 120, 720, 0, 1.0).unwrap();

    let p1 = AutomationPoint::new(0, 0.25).unwrap();
    let p2 = AutomationPoint::new(240, 0.75).unwrap();
    let auto_src = tl
        .register_source(ClipSourceKind::Automation(
            AutomationClip::new(960, vec![p1, p2]).unwrap(),
        ))
        .unwrap();
    tl.place_clip(t_auto, auto_src, 0, 960, 0, 1.0).unwrap();

    tl.transport.set_state(TransportState::Playing);

    let mut out = [dummy_event(); 128];

    let ((n_sched, n_adv), stats) = counting_alloc::measure(|| {
        // Multi-wrap block: 60,000 frames (> 2.5 loops at 120..150 BPM).
        let n_sched = tl.schedule_block(60_000, &mut out).unwrap();
        // advance_block delegates to schedule_block with zero allocations as well.
        let n_adv = tl.advance_block(1_024, &mut out).unwrap();
        (n_sched, n_adv)
    });
    let stats = stats.expect("the counting allocator must be installed");
    assert!(n_sched > 0, "expected scheduled events");
    let _ = n_adv;
    assert_eq!(
        stats.allocations, 0,
        "schedule_block/advance_block performed {} heap allocations ({} bytes)",
        stats.allocations, stats.bytes_allocated
    );
    assert_eq!(stats.bytes_allocated, 0);
}
