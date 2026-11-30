use std::sync::atomic::{AtomicUsize, Ordering};

pub static TAG_CALLS: AtomicUsize = AtomicUsize::new(0);
pub static MEASURE_CALLS: AtomicUsize = AtomicUsize::new(0);

pub fn tag(value: bool) -> bool {
    TAG_CALLS.fetch_add(1, Ordering::Relaxed);
    value
}

pub fn measure(data: Vec<u8>, _mode: u8) -> Vec<u8> {
    MEASURE_CALLS.fetch_add(1, Ordering::Relaxed);
    data
}
