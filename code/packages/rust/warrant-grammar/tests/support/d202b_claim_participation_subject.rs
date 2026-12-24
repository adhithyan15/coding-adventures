use std::sync::atomic::{AtomicUsize, Ordering};

static LEFT_22: AtomicUsize = AtomicUsize::new(0);
static LEFT_00: AtomicUsize = AtomicUsize::new(0);
static LEFT_30: AtomicUsize = AtomicUsize::new(0);
static RIGHT_22: AtomicUsize = AtomicUsize::new(0);
static RIGHT_00: AtomicUsize = AtomicUsize::new(0);
static RIGHT_11: AtomicUsize = AtomicUsize::new(0);
static RIGHT_40: AtomicUsize = AtomicUsize::new(0);
static RIGHT_BB: AtomicUsize = AtomicUsize::new(0);
static RIGHT_50: AtomicUsize = AtomicUsize::new(0);
static ADD_CALLS: AtomicUsize = AtomicUsize::new(0);

pub fn reset() {
    for counter in [
        &LEFT_22, &LEFT_00, &LEFT_30, &RIGHT_22, &RIGHT_00, &RIGHT_11, &RIGHT_40, &RIGHT_BB,
        &RIGHT_50, &ADD_CALLS,
    ] {
        counter.store(0, Ordering::SeqCst);
    }
}

pub fn counts() -> [usize; 10] {
    [
        LEFT_22.load(Ordering::SeqCst),
        LEFT_00.load(Ordering::SeqCst),
        LEFT_30.load(Ordering::SeqCst),
        RIGHT_22.load(Ordering::SeqCst),
        RIGHT_00.load(Ordering::SeqCst),
        RIGHT_11.load(Ordering::SeqCst),
        RIGHT_40.load(Ordering::SeqCst),
        RIGHT_BB.load(Ordering::SeqCst),
        RIGHT_50.load(Ordering::SeqCst),
        ADD_CALLS.load(Ordering::SeqCst),
    ]
}

fn has_tag(a: &[u8], b: &[u8], tag: u8) -> bool {
    a.len() == 2 && b.len() == 2 && a[0] == tag && b[0] == tag
}

fn left_impl(a: &[u8], b: &[u8]) -> bool {
    if has_tag(a, b, 0x22) {
        LEFT_22.fetch_add(1, Ordering::SeqCst);
    } else if has_tag(a, b, 0x00) {
        LEFT_00.fetch_add(1, Ordering::SeqCst);
    } else if has_tag(a, b, 0x30) {
        LEFT_30.fetch_add(1, Ordering::SeqCst);
    }
    a == b
}

fn right_impl(a: &[u8], b: &[u8]) -> bool {
    if has_tag(a, b, 0x22) {
        RIGHT_22.fetch_add(1, Ordering::SeqCst);
    } else if has_tag(a, b, 0x00) {
        RIGHT_00.fetch_add(1, Ordering::SeqCst);
    } else if has_tag(a, b, 0x11) {
        RIGHT_11.fetch_add(1, Ordering::SeqCst);
    } else if has_tag(a, b, 0x40) {
        RIGHT_40.fetch_add(1, Ordering::SeqCst);
    } else if has_tag(a, b, 0xbb) {
        RIGHT_BB.fetch_add(1, Ordering::SeqCst);
    } else if has_tag(a, b, 0x50) {
        RIGHT_50.fetch_add(1, Ordering::SeqCst);
    }
    a == b
}

pub fn add(a: u8, b: u8) -> u8 {
    ADD_CALLS.fetch_add(1, Ordering::SeqCst);
    a.wrapping_add(b)
}

// These bare export spellings intentionally overlap former generator helper names.
pub fn claim_selected_ops_bool_domain_eval(a: &[u8], b: &[u8]) -> bool {
    left_impl(a, b)
}

pub fn claim_selected_ops_bool_domain_neg_case(a: &[u8], b: &[u8]) -> bool {
    right_impl(a, b)
}

pub fn claim_cross_case_right_no_donor_eval(a: &[u8], b: &[u8]) -> bool {
    left_impl(a, b)
}

pub fn claim_cross_case_right_no_donor_neg_case(a: &[u8], b: &[u8]) -> bool {
    right_impl(a, b)
}
