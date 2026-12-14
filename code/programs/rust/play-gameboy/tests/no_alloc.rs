//! Verifies zero heap allocations occur during per-frame DMG console stepping.
//!
//! Uses a dedicated integration test binary so the `#[global_allocator]` counter
//! is never perturbed by parallel test threads.

use play_gameboy::{build_demo_rom, DemoRomKind, GbShellHost, GB_BTN_A, GB_BTN_RIGHT};
use sim_gameboy_apu_mbc::GameBoyCartridge;
use sim_gameboy_ppu::DmgPalettePreset;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

struct CountingAlloc;

static TRACKING: AtomicBool = AtomicBool::new(false);
static ALLOC_COUNT: AtomicUsize = AtomicUsize::new(0);

#[allow(unsafe_code)]
#[global_allocator]
static GLOBAL: CountingAlloc = CountingAlloc;

#[allow(unsafe_code)]
unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if TRACKING.load(Ordering::Relaxed) {
            ALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
        }
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if TRACKING.load(Ordering::Relaxed) {
            ALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
        }
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[test]
fn hot_frame_stepping_performs_zero_heap_allocations() {
    for kind in DemoRomKind::all() {
        let bytes = build_demo_rom(kind).expect("rom");
        let cart = GameBoyCartridge::from_rom(&bytes).expect("cart");
        let mut host =
            GbShellHost::new(kind.slug(), cart, 44_100, DmgPalettePreset::DmgGreen, None)
                .expect("host");

        // Warmup frame 0
        host.step_gb_frame_with_pad(0).expect("warmup");

        ALLOC_COUNT.store(0, Ordering::SeqCst);
        TRACKING.store(true, Ordering::SeqCst);
        for _ in 0..4 {
            host.step_gb_frame_with_pad(GB_BTN_RIGHT | GB_BTN_A)
                .expect("step");
        }
        TRACKING.store(false, Ordering::SeqCst);

        let allocs = ALLOC_COUNT.load(Ordering::SeqCst);
        assert_eq!(
            allocs, 0,
            "expected zero heap allocations during hot frame stepping for {kind}, saw {allocs}"
        );
    }
}
