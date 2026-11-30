use std::sync::atomic::{AtomicUsize, Ordering};

pub static START_CALLS: AtomicUsize = AtomicUsize::new(0);
pub static ADVANCE_CALLS: AtomicUsize = AtomicUsize::new(0);
pub static MARKER_CALLS: AtomicUsize = AtomicUsize::new(0);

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

pub fn advance(state: State, mode: u8) -> (u8, State) {
    ADVANCE_CALLS.fetch_add(1, Ordering::Relaxed);
    (u8::from(mode == 1), state)
}

pub fn marker(value: u8) -> State {
    MARKER_CALLS.fetch_add(1, Ordering::Relaxed);
    State {
        live: value != 1,
        code: value,
    }
}
