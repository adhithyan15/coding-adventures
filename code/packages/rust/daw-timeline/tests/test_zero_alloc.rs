//! Zero-heap-allocation guarantee test for real-time scheduling paths (`DAW04`).
//!
//! Installs a `#[global_allocator]` counting wrapper around `std::alloc::System`
//! and proves that `Timeline::schedule_block` and `Timeline::advance_block`
//! perform strictly zero heap allocations or reallocations across MIDI notes,
//! audio clip slices, automation breakpoints, Indian Tala markers, tempo ramps,
//! and multi-wrap transport loops.

use daw_timeline::{
    AudioClip, AutomationClip, AutomationPoint, ClipSourceKind, MidiClip, NoteEvent,
    PlacementPolicy, ScheduledEvent, ScheduledEventKind, TalaGrid, TalaPreset, TempoCurve,
    TempoMap, TempoPoint, Timeline, TrackKind, TransportState,
};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

struct CountingAlloc;

static TRACKING: AtomicBool = AtomicBool::new(false);
static ALLOC_COUNT: AtomicUsize = AtomicUsize::new(0);
static ALLOC_BYTES: AtomicUsize = AtomicUsize::new(0);

#[global_allocator]
static GLOBAL: CountingAlloc = CountingAlloc;

unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if TRACKING.load(Ordering::Relaxed) {
            ALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
            ALLOC_BYTES.fetch_add(layout.size(), Ordering::Relaxed);
        }
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        if TRACKING.load(Ordering::Relaxed) {
            ALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
            ALLOC_BYTES.fetch_add(layout.size(), Ordering::Relaxed);
        }
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if TRACKING.load(Ordering::Relaxed) {
            ALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
            ALLOC_BYTES.fetch_add(new_size, Ordering::Relaxed);
        }
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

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
        .register_source(ClipSourceKind::Midi(MidiClip::new(960, vec![n1, n2]).unwrap()))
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

    ALLOC_COUNT.store(0, Ordering::SeqCst);
    ALLOC_BYTES.store(0, Ordering::SeqCst);
    TRACKING.store(true, Ordering::SeqCst);

    // Multi-wrap block: 60,000 frames (> 2.5 loops at 120..150 BPM).
    let n_sched = tl.schedule_block(60_000, &mut out).unwrap();
    // advance_block delegates to schedule_block with zero allocations as well.
    let n_adv = tl.advance_block(1_024, &mut out).unwrap();

    TRACKING.store(false, Ordering::SeqCst);

    let count = ALLOC_COUNT.load(Ordering::SeqCst);
    let bytes = ALLOC_BYTES.load(Ordering::SeqCst);
    assert!(n_sched > 0, "expected scheduled events");
    let _ = n_adv;
    assert_eq!(
        count, 0,
        "schedule_block/advance_block performed {count} heap allocations ({bytes} bytes)"
    );
    assert_eq!(bytes, 0);
}
