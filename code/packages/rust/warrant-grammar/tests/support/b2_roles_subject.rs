use std::sync::atomic::{AtomicUsize, Ordering};

pub static START_CALLS: AtomicUsize = AtomicUsize::new(0);
pub static ADVANCE_CALLS: AtomicUsize = AtomicUsize::new(0);
pub static MARKER_CALLS: AtomicUsize = AtomicUsize::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct State {
    pub live: bool,
    pub code: u8,
}

pub fn start(cfg: u8) -> State {
    START_CALLS.fetch_add(1, Ordering::Relaxed);
    State {
        // cfg=1 is admitted by the input refinement but violates state_ok.
        live: cfg != 1,
        code: cfg,
    }
}

pub fn advance(state: State, mode: u8) -> (u8, State) {
    ADVANCE_CALLS.fetch_add(1, Ordering::Relaxed);
    let next = match mode {
        // A genuine closure failure for a true antecedent.
        1 => State {
            live: false,
            code: state.code,
        },
        // The consequence's model evaluation is unavailable at code=255.
        2 => State {
            live: state.live,
            code: 255,
        },
        _ => state,
    };
    let output = if mode == 3 { 1 } else { 0 };
    (output, next)
}

pub fn marker(value: u8) -> State {
    MARKER_CALLS.fetch_add(1, Ordering::Relaxed);
    State {
        live: true,
        code: value,
    }
}
