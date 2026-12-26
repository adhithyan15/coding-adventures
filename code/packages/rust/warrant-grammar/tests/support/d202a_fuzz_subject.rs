use std::sync::atomic::{AtomicUsize, Ordering};

static ECHO_ENTRIES: AtomicUsize = AtomicUsize::new(0);
static SAME_BYTES_ENTRIES: AtomicUsize = AtomicUsize::new(0);
static NEVER_ENTRIES: AtomicUsize = AtomicUsize::new(0);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub ok: bool,
    pub tag: u64,
}

pub fn reset_entries() {
    ECHO_ENTRIES.store(0, Ordering::SeqCst);
    SAME_BYTES_ENTRIES.store(0, Ordering::SeqCst);
    NEVER_ENTRIES.store(0, Ordering::SeqCst);
}

pub fn echo_entries() -> usize {
    ECHO_ENTRIES.load(Ordering::SeqCst)
}

pub fn same_bytes_entries() -> usize {
    SAME_BYTES_ENTRIES.load(Ordering::SeqCst)
}

pub fn never_entries() -> usize {
    NEVER_ENTRIES.load(Ordering::SeqCst)
}

pub fn echo(value: bool) -> Outcome {
    ECHO_ENTRIES.fetch_add(1, Ordering::SeqCst);
    Outcome { ok: value, tag: 0 }
}

pub fn same_bytes(a: &[u8], b: &[u8]) -> bool {
    SAME_BYTES_ENTRIES.fetch_add(1, Ordering::SeqCst);
    a == b
}

pub fn never(value: bool) -> Outcome {
    NEVER_ENTRIES.fetch_add(1, Ordering::SeqCst);
    Outcome { ok: value, tag: 0 }
}
