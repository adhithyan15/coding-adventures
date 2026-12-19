// A tiny subject for D202b ordinary-example attribution.

use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemberDetection {
    pub ok: bool,
    pub value: u8,
}

static ECHO_ENTRIES: AtomicUsize = AtomicUsize::new(0);
static BYTE_EQUAL_ENTRIES: AtomicUsize = AtomicUsize::new(0);
static ECHO_ZERO: AtomicUsize = AtomicUsize::new(0);
static ECHO_ONE: AtomicUsize = AtomicUsize::new(0);
static ECHO_TWO: AtomicUsize = AtomicUsize::new(0);
static ECHO_PANIC: AtomicUsize = AtomicUsize::new(0);

pub fn echo_entries() -> usize {
    ECHO_ENTRIES.load(Ordering::SeqCst)
}

pub fn equal_entries() -> usize {
    BYTE_EQUAL_ENTRIES.load(Ordering::SeqCst)
}

pub fn reset_entries() {
    ECHO_ENTRIES.store(0, Ordering::SeqCst);
    BYTE_EQUAL_ENTRIES.store(0, Ordering::SeqCst);
    ECHO_ZERO.store(0, Ordering::SeqCst);
    ECHO_ONE.store(0, Ordering::SeqCst);
    ECHO_TWO.store(0, Ordering::SeqCst);
    ECHO_PANIC.store(0, Ordering::SeqCst);
}

pub fn echo_input_counts() -> [usize; 4] {
    [
        ECHO_ZERO.load(Ordering::SeqCst),
        ECHO_ONE.load(Ordering::SeqCst),
        ECHO_TWO.load(Ordering::SeqCst),
        ECHO_PANIC.load(Ordering::SeqCst),
    ]
}

pub fn eval_example_echo_panics_first(value: u8) -> MemberDetection {
    ECHO_ENTRIES.fetch_add(1, Ordering::SeqCst);
    match value {
        0 => ECHO_ZERO.fetch_add(1, Ordering::SeqCst),
        1 => ECHO_ONE.fetch_add(1, Ordering::SeqCst),
        2 => ECHO_TWO.fetch_add(1, Ordering::SeqCst),
        u8::MAX => ECHO_PANIC.fetch_add(1, Ordering::SeqCst),
        _ => 0,
    };
    if value == u8::MAX {
        panic!("intentional example-only panic input");
    }
    MemberDetection {
        ok: value != 0,
        value,
    }
}

pub fn same_bytes(a: &[u8], b: &[u8]) -> bool {
    BYTE_EQUAL_ENTRIES.fetch_add(1, Ordering::SeqCst);
    if a == [u8::MAX] && b == [u8::MAX] {
        panic!("intentional example-only panic pair");
    }
    a == b
}
