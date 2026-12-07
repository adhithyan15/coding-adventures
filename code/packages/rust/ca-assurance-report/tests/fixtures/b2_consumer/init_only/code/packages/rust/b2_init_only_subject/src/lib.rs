use std::sync::atomic::{AtomicUsize, Ordering};

pub static START_CALLS: AtomicUsize = AtomicUsize::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct State {
    pub live: bool,
    pub code: u8,
}

pub fn start(config: u8) -> State {
    START_CALLS.fetch_add(1, Ordering::Relaxed);
    State {
        live: true,
        code: config,
    }
}
