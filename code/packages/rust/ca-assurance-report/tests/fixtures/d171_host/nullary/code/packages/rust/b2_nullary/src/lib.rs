use std::sync::atomic::{AtomicUsize, Ordering};

pub static START_CALLS: AtomicUsize = AtomicUsize::new(0);
pub static BAD_CALLS: AtomicUsize = AtomicUsize::new(0);
pub static PANIC_CALLS: AtomicUsize = AtomicUsize::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct State {
    pub live: bool,
}

pub fn start() -> State {
    START_CALLS.fetch_add(1, Ordering::Relaxed);
    State { live: true }
}

pub fn bad() -> State {
    BAD_CALLS.fetch_add(1, Ordering::Relaxed);
    State { live: false }
}

pub fn explode() -> State {
    PANIC_CALLS.fetch_add(1, Ordering::Relaxed);
    panic!("intentional nullary initializer panic fixture");
}
