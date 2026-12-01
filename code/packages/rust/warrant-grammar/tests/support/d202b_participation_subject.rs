use std::sync::atomic::{AtomicUsize, Ordering};

static LEFT_00: AtomicUsize = AtomicUsize::new(0);
static LEFT_22: AtomicUsize = AtomicUsize::new(0);
static RIGHT_00: AtomicUsize = AtomicUsize::new(0);
static RIGHT_BB: AtomicUsize = AtomicUsize::new(0);
static RIGHT_11: AtomicUsize = AtomicUsize::new(0);
static ADD_CALLS: AtomicUsize = AtomicUsize::new(0);

pub fn reset() {
    for counter in [
        &LEFT_00, &LEFT_22, &RIGHT_00, &RIGHT_BB, &RIGHT_11, &ADD_CALLS,
    ] {
        counter.store(0, Ordering::SeqCst);
    }
}

pub fn counts() -> [usize; 6] {
    [
        LEFT_00.load(Ordering::SeqCst),
        LEFT_22.load(Ordering::SeqCst),
        RIGHT_00.load(Ordering::SeqCst),
        RIGHT_BB.load(Ordering::SeqCst),
        RIGHT_11.load(Ordering::SeqCst),
        ADD_CALLS.load(Ordering::SeqCst),
    ]
}

pub fn left(a: &[u8], b: &[u8]) -> bool {
    if a == b"00" && b == b"00" {
        LEFT_00.fetch_add(1, Ordering::SeqCst);
    } else if a == b"22" && b == b"22" {
        LEFT_22.fetch_add(1, Ordering::SeqCst);
    }
    a == b
}

pub fn right(a: &[u8], b: &[u8]) -> bool {
    if a == b"00" && b == b"00" {
        RIGHT_00.fetch_add(1, Ordering::SeqCst);
    } else if a == b"bb" && b == b"bb" {
        RIGHT_BB.fetch_add(1, Ordering::SeqCst);
    } else if a == b"11" && b == b"11" {
        RIGHT_11.fetch_add(1, Ordering::SeqCst);
    }
    a == b
}

pub fn add(a: u8, b: u8) -> u8 {
    ADD_CALLS.fetch_add(1, Ordering::SeqCst);
    a.wrapping_add(b)
}
