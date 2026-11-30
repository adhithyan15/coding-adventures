use std::sync::atomic::{AtomicUsize, Ordering};

pub static START_CALLS: AtomicUsize = AtomicUsize::new(0);
pub static ADVANCE_CALLS: AtomicUsize = AtomicUsize::new(0);
pub static MARKER_CALLS: AtomicUsize = AtomicUsize::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct State {
    pub live: bool,
    pub code: u8,
}

pub type AdvanceResult = (u8, State);

pub fn start(config: u8) -> State {
    START_CALLS.fetch_add(1, Ordering::Relaxed);
    State {
        live: true,
        code: config,
    }
}

pub fn advance(state: State, mode: bool) -> AdvanceResult {
    ADVANCE_CALLS.fetch_add(1, Ordering::Relaxed);
    (
        0,
        State {
            live: state.live,
            code: u8::from(mode),
        },
    )
}

pub fn marker(value: u8) -> State {
    MARKER_CALLS.fetch_add(1, Ordering::Relaxed);
    State {
        live: true,
        code: value,
    }
}
