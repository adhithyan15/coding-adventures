use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RowEntries {
    pub transition: usize,
    pub abstraction: usize,
}

static DUPLICATE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();

static ROW_ENTRIES: Mutex<BTreeMap<usize, RowEntries>> = Mutex::new(BTreeMap::new());

fn lock_rows() -> MutexGuard<'static, BTreeMap<usize, RowEntries>> {
    ROW_ENTRIES
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn record_entry(abstraction: bool) {
    let ordinal = crate::harness::completed_rows();
    assert!(
        ordinal < crate::REGISTRATIONS.len(),
        "D197 completed-row ordinal exceeded the fixed registration roster"
    );
    let mut rows = lock_rows();
    let entry = rows
        .get_mut(&ordinal)
        .expect("ordinal was initialized from the expected run roster");
    if abstraction {
        entry.abstraction = entry
            .abstraction
            .checked_add(1)
            .expect("D197 abstraction counter overflow");
    } else {
        entry.transition = entry
            .transition
            .checked_add(1)
            .expect("D197 transition counter overflow");
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reply {
    Rejected,
    Chosen { value: u8 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Image {
    pub first: u8,
    pub last: u8,
    pub ready: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Summary {
    pub last: u8,
    pub ready: bool,
}

pub struct Subject;

pub trait NativeTransition {
    fn step(image: Image, selector: bool) -> (Reply, Image);
}

impl NativeTransition for Subject {
    fn step(image: Image, selector: bool) -> (Reply, Image) {
        record_entry(false);
        let post = Image {
            first: image.first + 1,
            last: image.last + 5,
            ready: selector,
        };
        (Reply::Chosen { value: 7 }, post)
    }
}

pub fn advance(image: Image, selector: bool) -> (Reply, Image) {
    let first = <Subject as NativeTransition>::step(image, selector);
    if *DUPLICATE.get_or_init(|| std::env::var_os("D197_DUPLICATE_TRANSITION").is_some()) {
        <Subject as NativeTransition>::step(image, selector)
    } else {
        first
    }
}

pub fn alpha_w(image: Image) -> Summary {
    record_entry(true);
    Summary {
        last: image.last,
        ready: image.ready,
    }
}

pub fn reset_counters(expected_rows: usize) {
    let mut rows = lock_rows();
    rows.clear();
    for ordinal in 0..expected_rows {
        assert!(rows.insert(ordinal, RowEntries::default()).is_none());
    }
}

pub fn counters() -> BTreeMap<usize, RowEntries> {
    lock_rows().clone()
}
