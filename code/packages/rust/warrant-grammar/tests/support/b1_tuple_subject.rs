use std::sync::atomic::{AtomicUsize, Ordering};

pub static STEP_CALLS: AtomicUsize = AtomicUsize::new(0);
pub static NARROW_CALLS: AtomicUsize = AtomicUsize::new(0);
pub static RAW_CALLS: AtomicUsize = AtomicUsize::new(0);
pub static EXPLODE_CALLS: AtomicUsize = AtomicUsize::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct State {
    pub flag: bool,
}

pub struct Raw {
    pub value: u8,
}

pub enum Status {
    Ready,
    NotReady,
}

impl Drop for Raw {
    fn drop(&mut self) {
        std::hint::black_box(self.value);
    }
}

pub fn step(s: State, mode: u8, _divisor: u8) -> (u8, State) {
    STEP_CALLS.fetch_add(1, Ordering::Relaxed);
    match mode {
        // A result-producing export that allocates while its observed window is open.
        1 | 3 => {
            let scratch = vec![0u8; 64];
            std::hint::black_box(&scratch);
        }
        // No result is available. The observer must record the attempted call without
        // inventing a completed result or counting this as typed host-Unreachable.
        4 => panic!("b1 deliberate export panic"),
        // The hard observer cap is intentionally reached by one named example only.
        5 => {
            let scratch = vec![0u8; 64 * 1024 * 1024 + 1];
            std::hint::black_box(&scratch);
        }
        _ => {}
    }
    let answer = if mode == 2 || mode == 3 {
        mode.wrapping_add(1)
    } else {
        mode
    };
    (answer, State { flag: !s.flag })
}

pub fn narrow(s: State, x: u8) -> (u64, State) {
    NARROW_CALLS.fetch_add(1, Ordering::Relaxed);
    (u64::from(x), State { flag: !s.flag })
}

pub fn raw(value: u8) -> Raw {
    RAW_CALLS.fetch_add(1, Ordering::Relaxed);
    if value == 4 {
        panic!("b1 legitimate raw subject panic");
    }
    Raw { value }
}

pub fn explode(mode: u8) -> Status {
    EXPLODE_CALLS.fetch_add(1, Ordering::Relaxed);
    if mode == 4 {
        panic!("b1 recoverable panic for example/table/property/fuzz telemetry");
    }
    Status::Ready
}
