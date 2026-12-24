use std::sync::atomic::{AtomicUsize, Ordering};

static LEFT_00: AtomicUsize = AtomicUsize::new(0);
static LEFT_22: AtomicUsize = AtomicUsize::new(0);
static LEFT_30_31: AtomicUsize = AtomicUsize::new(0);
static RIGHT_00: AtomicUsize = AtomicUsize::new(0);
static RIGHT_BB: AtomicUsize = AtomicUsize::new(0);
static RIGHT_11: AtomicUsize = AtomicUsize::new(0);
static RIGHT_40_41: AtomicUsize = AtomicUsize::new(0);
static ADD_CALLS: AtomicUsize = AtomicUsize::new(0);

pub fn reset() {
    for counter in [
        &LEFT_00,
        &LEFT_22,
        &LEFT_30_31,
        &RIGHT_00,
        &RIGHT_BB,
        &RIGHT_11,
        &RIGHT_40_41,
        &ADD_CALLS,
    ] {
        counter.store(0, Ordering::SeqCst);
    }
}

pub fn counts() -> [usize; 8] {
    [
        LEFT_00.load(Ordering::SeqCst),
        LEFT_22.load(Ordering::SeqCst),
        LEFT_30_31.load(Ordering::SeqCst),
        RIGHT_00.load(Ordering::SeqCst),
        RIGHT_BB.load(Ordering::SeqCst),
        RIGHT_11.load(Ordering::SeqCst),
        RIGHT_40_41.load(Ordering::SeqCst),
        ADD_CALLS.load(Ordering::SeqCst),
    ]
}

pub fn left(a: &[u8], b: &[u8]) -> bool {
    if a.len() == 2 && b.len() == 2 && a[0] == 0x00 && b[0] == 0x00 {
        LEFT_00.fetch_add(1, Ordering::SeqCst);
    } else if a.len() == 2 && b.len() == 2 && a[0] == 0x22 && b[0] == 0x22 {
        LEFT_22.fetch_add(1, Ordering::SeqCst);
    } else if a.len() == 2 && b.len() == 2 && a[0] == 0x30 && b[0] == 0x30 {
        LEFT_30_31.fetch_add(1, Ordering::SeqCst);
    }
    a == b
}

pub fn right(a: &[u8], b: &[u8]) -> bool {
    if a.len() == 2 && b.len() == 2 && a[0] == 0x00 && b[0] == 0x00 {
        RIGHT_00.fetch_add(1, Ordering::SeqCst);
    } else if a.len() == 2 && b.len() == 2 && a[0] == 0xbb && b[0] == 0xbb {
        RIGHT_BB.fetch_add(1, Ordering::SeqCst);
    } else if a.len() == 2 && b.len() == 2 && a[0] == 0x11 && b[0] == 0x11 {
        RIGHT_11.fetch_add(1, Ordering::SeqCst);
    } else if a.len() == 2 && b.len() == 2 && a[0] == 0x40 && b[0] == 0x40 {
        RIGHT_40_41.fetch_add(1, Ordering::SeqCst);
    }
    a == b
}

pub fn add(a: u8, b: u8) -> u8 {
    ADD_CALLS.fetch_add(1, Ordering::SeqCst);
    a.wrapping_add(b)
}
