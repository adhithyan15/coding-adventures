//! Shared by the small regression tests: a ledger on a memory medium with
//! clocks the test moves by hand.

#![allow(dead_code)]

use std::cell::Cell;
use std::rc::Rc;

use effect_ledger::*;
use record_log::{Geometry, Log, LogLimits, LogMedium, MemoryMedium};

pub const GEOMETRY: Geometry = Geometry {
    segments: 21,
    segment_bytes: 1024,
    erased: 0xFF,
    write_unit: 1,
};

pub const LIMITS: LogLimits = LogLimits {
    max_record: 600,
    reserve_segments: 10,
};

/// Clocks the test moves by hand.
#[derive(Clone, Default)]
pub struct Clocks {
    pub mono: Rc<Cell<u64>>,
    pub wall: Rc<Cell<Option<u64>>>,
}

impl TimeSource for Clocks {
    fn mono(&mut self) -> Ticks {
        Ticks(self.mono.get())
    }
    fn wall(&mut self) -> Option<WallSecs> {
        self.wall.get().map(WallSecs)
    }
}

/// Fake run numbers: never the same twice in one test process.
pub struct Nonces;

impl NonceSource for Nonces {
    fn nonce(&mut self) -> Option<u64> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Some(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

pub fn config() -> LedgerConfig {
    LedgerConfig {
        max_entries: 4,
        max_meta: 4,
        max_checkpoint: 8,
        max_attempts: 3,
        max_keys: 10,
        retention_secs: 200,
        max_message_age_secs: 100,
        history: 4,
    }
}

pub fn open<M: LogMedium>(medium: M, clocks: &Clocks) -> Ledger<Log<M>>
where
    M::Error: std::fmt::Debug,
{
    Ledger::open(
        medium,
        LIMITS,
        config(),
        Box::new(clocks.clone()),
        &mut Nonces,
    )
    .expect("opens")
    .0
}

pub fn medium() -> MemoryMedium {
    MemoryMedium::new(GEOMETRY)
}

pub fn key(n: u8) -> Key {
    Key::new(&[b'k', n]).unwrap()
}

pub fn request<'a>(n: u8) -> Begin<'a> {
    Begin {
        message: key(n),
        fingerprint: Fingerprint([0; 32]),
        scope: Scope::new(&[b'a' + n]).unwrap(),
        on_in_doubt: OnInDoubt::Block,
        policy_rev: 1,
        published: Some(WallSecs(1_000)),
        within_secs: None,
        confirm_within: None,
        meta: b"",
    }
}

pub fn token(begun: Begun) -> Token {
    match begun {
        Begun::Token(t) => t,
        other => panic!("expected a token, got {other:?}"),
    }
}

pub fn confirmed() -> Ended {
    Ended::Confirmed(Confirmation {
        kind: ConfirmKind::Device,
        evidence: Outcome::empty(),
    })
}

/// Flips one bit of the last byte written: rot in the log's last record.
pub fn rot_last_byte(medium: &mut MemoryMedium) {
    // One segment is enough for these short scripts.
    let at = medium
        .segment(0)
        .iter()
        .rposition(|&b| b != GEOMETRY.erased)
        .expect("something was written");
    medium.flip_bit(0, at as u32, 0);
}
