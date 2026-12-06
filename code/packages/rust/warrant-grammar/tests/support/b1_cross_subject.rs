use std::sync::atomic::{AtomicUsize, Ordering};

pub static TAG_CALLS: AtomicUsize = AtomicUsize::new(0);
pub static MEASURE_CALLS: AtomicUsize = AtomicUsize::new(0);

pub enum Tag {
    Off,
    On,
}

pub fn tag(value: bool) -> Tag {
    TAG_CALLS.fetch_add(1, Ordering::Relaxed);
    if value {
        Tag::On
    } else {
        Tag::Off
    }
}

pub fn measure(data: &[u8], _mode: u8) -> Vec<u8> {
    MEASURE_CALLS.fetch_add(1, Ordering::Relaxed);
    data.to_vec()
}

/// An unmonitored enum identity operation for the empty mixed-roster case.
pub fn tag_identity(value: Tag) -> Tag {
    match value {
        Tag::Off => Tag::Off,
        Tag::On => Tag::On,
    }
}
