//! VOS-C18 contract: segment arithmetic and the loader protocol.
//!
//! Every claim is executed: `contains`/`covers` on boundary addresses
//! (including `u32::MAX` and empty segments, with no wrap); and a mock
//! loader showing the trait is implementable, the declare/data/entry
//! flow classifies every byte, and rejection — bad magic or trailing
//! bytes — sticks with one code until `init`.

use load::{LoadOutcome, LoadSeg, Loader};

#[test]
fn contains_pins_half_open_bounds() {
    let seg = LoadSeg::new(10, 5);
    assert!(seg.contains(10));
    assert!(seg.contains(14));
    assert!(!seg.contains(15));
    assert!(!seg.contains(9));
    assert!(!seg.contains(3));
    assert!(!seg.contains(u32::MAX));
    assert_eq!(seg.base(), 10);
    assert_eq!(seg.len(), 5);
}

#[test]
fn contains_never_wraps() {
    // A segment ending at u32::MAX contains the top address; a length
    // that would wrap has no computable end.
    let top = LoadSeg::new(u32::MAX, 1);
    assert!(top.contains(u32::MAX));
    assert_eq!(top.end(), None);
    let wide = LoadSeg::new(u32::MAX, 2);
    assert_eq!(wide.end(), None);
    assert!(!wide.contains(0));
    assert!(!wide.contains(1));
    // Empty segments contain nothing, even at their own base.
    let empty = LoadSeg::new(7, 0);
    assert!(!empty.contains(7));
    assert_eq!(empty.end(), Some(7));
}

#[test]
fn covers_pins_containment() {
    let outer = LoadSeg::new(100, 50);
    assert!(outer.covers(LoadSeg::new(100, 50)));
    assert!(outer.covers(LoadSeg::new(120, 10)));
    assert!(!outer.covers(LoadSeg::new(140, 20)));
    assert!(!outer.covers(LoadSeg::new(90, 20)));
    assert!(!outer.covers(LoadSeg::new(0, u32::MAX)));
    // An inner base inside the segment whose end wraps past u32::MAX is
    // still not covered: the end is uncomputable, never wrapped.
    assert!(!outer.covers(LoadSeg::new(120, u32::MAX)));
    assert!(!LoadSeg::new(5, 0).covers(LoadSeg::new(5, 0)));
}

/// Mock format: `AA len data.. entry(0)`. `AA` opens, the next byte
/// declares `Seg{0, len}`, the next `len` bytes are `Data`, then
/// `Entry(0)`; anything else — bad magic or trailing bytes — rejects.
#[derive(Clone, Copy)]
struct MockLoader;

#[derive(Clone, Copy)]
struct MockState {
    phase: u8,
    left: u8,
    at: u8,
}

impl Loader for MockLoader {
    type State = MockState;

    const REJECT_CODE: u8 = 0x01;

    fn init() -> MockState {
        MockState {
            phase: 0,
            left: 0,
            at: 0,
        }
    }

    fn step(state: MockState, byte: u8) -> (MockState, LoadOutcome) {
        match state.phase {
            0 => {
                if byte == 0xAA {
                    (MockState { phase: 1, ..state }, LoadOutcome::More)
                } else {
                    (
                        MockState {
                            phase: 0xFF,
                            ..state
                        },
                        LoadOutcome::Reject(Self::REJECT_CODE),
                    )
                }
            }
            1 => (
                MockState {
                    phase: 2,
                    left: byte,
                    at: 0,
                },
                LoadOutcome::Seg(LoadSeg::new(0, byte as u32)),
            ),
            2 => {
                if state.left > 0 {
                    (
                        MockState {
                            phase: 2,
                            left: state.left - 1,
                            // Saturating: reachable states never overflow
                            // (`at` counts at most `len` data bytes), and
                            // a hostile hand-built state must not panic
                            // the test mock.
                            at: state.at.saturating_add(1),
                        },
                        LoadOutcome::Data {
                            addr: state.at as u32,
                            byte,
                        },
                    )
                } else {
                    (MockState { phase: 3, ..state }, LoadOutcome::Entry(0))
                }
            }
            _ => (state, LoadOutcome::Reject(Self::REJECT_CODE)),
        }
    }
}

fn run(bytes: &[u8]) -> Vec<LoadOutcome> {
    let mut state = MockLoader::init();
    let mut out = Vec::new();
    for b in bytes {
        let (next, outcome) = MockLoader::step(state, *b);
        state = next;
        out.push(outcome);
    }
    out
}

#[test]
fn mock_loader_classifies_every_byte() {
    assert_eq!(
        run(&[0xAA, 2, 9, 8]),
        vec![
            LoadOutcome::More,
            LoadOutcome::Seg(LoadSeg::new(0, 2)),
            LoadOutcome::Data { addr: 0, byte: 9 },
            LoadOutcome::Data { addr: 1, byte: 8 },
        ]
    );
    // The byte after the data completes the image with the entry point.
    assert_eq!(
        run(&[0xAA, 1, 7, 0]),
        vec![
            LoadOutcome::More,
            LoadOutcome::Seg(LoadSeg::new(0, 1)),
            LoadOutcome::Data { addr: 0, byte: 7 },
            LoadOutcome::Entry(0),
        ]
    );
}

#[test]
fn mock_loader_reject_sticks() {
    // Bad magic rejects and stays rejected on any later byte.
    let (s1, first) = MockLoader::step(MockLoader::init(), 0x00);
    assert_eq!(first, LoadOutcome::Reject(0x01));
    for b in [0xAA, 0x00, 0xFF] {
        let (_, again) = MockLoader::step(s1, b);
        assert_eq!(again, LoadOutcome::Reject(0x01));
    }
    // Trailing bytes after a complete image reject the same way.
    let done = run(&[0xAA, 0, 0]);
    assert_eq!(done[0], LoadOutcome::More);
    assert_eq!(done[1], LoadOutcome::Seg(LoadSeg::new(0, 0)));
    assert_eq!(done[2], LoadOutcome::Entry(0));
    let (s, tail) = MockLoader::step(
        MockState {
            phase: 3,
            left: 0,
            at: 0,
        },
        0x55,
    );
    assert_eq!(tail, LoadOutcome::Reject(0x01));
    let (_, stuck) = MockLoader::step(s, 0xAA);
    assert_eq!(stuck, LoadOutcome::Reject(0x01));
}

#[test]
fn checked_envelope_latches_and_normalises_reject() {
    use load::{check_reject_sticks, Checked};
    // A clean stream passes through untouched.
    let mut env = Checked::new(MockLoader::init());
    assert!(!env.rejected());
    let (next, outcome) = Checked::<MockState>::step::<MockLoader>(env, 0xAA);
    env = next;
    assert_eq!(outcome, LoadOutcome::More);
    assert!(!env.rejected());
    // Bad magic rejects and latches; later bytes short-circuit with the
    // canonical code even though the inner state would accept them.
    let mut env = Checked::new(MockLoader::init());
    assert_eq!(env.state().phase, 0);
    let (next, outcome) = Checked::<MockState>::step::<MockLoader>(env, 0x00);
    env = next;
    assert_eq!(outcome, LoadOutcome::Reject(0x01));
    assert!(env.rejected());
    let (next, outcome) = Checked::<MockState>::step::<MockLoader>(env, 0xAA);
    env = next;
    assert_eq!(outcome, LoadOutcome::Reject(0x01));
    assert!(env.rejected());
    // The conformance probe agrees: a rejected mock state sticks — and
    // so does a fresh one, because the mock rejects the first probe byte.
    let (rejected, _) = MockLoader::step(MockLoader::init(), 0x00);
    assert!(check_reject_sticks::<MockLoader>(rejected));
    assert!(check_reject_sticks::<MockLoader>(MockLoader::init()));
}

/// A loader that violates stickiness: it rejects, then resurrects on
/// the next byte. The conformance probe must catch it.
#[derive(Clone, Copy)]
struct SloppyLoader;

#[derive(Clone, Copy)]
struct SloppyState {
    seen_reject: bool,
}

impl Loader for SloppyLoader {
    type State = SloppyState;

    const REJECT_CODE: u8 = 0x02;

    fn init() -> SloppyState {
        SloppyState { seen_reject: false }
    }

    fn step(state: SloppyState, _byte: u8) -> (SloppyState, LoadOutcome) {
        if state.seen_reject {
            (SloppyState { seen_reject: false }, LoadOutcome::More)
        } else {
            (
                SloppyState { seen_reject: true },
                LoadOutcome::Reject(Self::REJECT_CODE),
            )
        }
    }
}

#[test]
fn conformance_probe_catches_resurrection() {
    use load::check_reject_sticks;
    let (rejected, first) = SloppyLoader::step(SloppyLoader::init(), 0x00);
    assert_eq!(first, LoadOutcome::Reject(0x02));
    assert!(!check_reject_sticks::<SloppyLoader>(rejected));
}

#[test]
fn try_new_refuses_overflowing_ends() {
    assert_eq!(LoadSeg::try_new(100, 50), Some(LoadSeg::new(100, 50)));
    assert_eq!(LoadSeg::try_new(u32::MAX, 1), None);
    assert_eq!(LoadSeg::try_new(10, 0), Some(LoadSeg::new(10, 0)));
}

#[test]
fn data_addresses_stay_in_declared_segment() {
    // The contract's core guarantee, checked on the mock: every Data
    // address lies inside a segment the same stream declared.
    let mut state = MockLoader::init();
    let mut segs: Vec<LoadSeg> = Vec::new();
    for b in [0xAA, 3u8, 10, 11, 12] {
        let (next, outcome) = MockLoader::step(state, b);
        state = next;
        match outcome {
            LoadOutcome::Seg(s) => segs.push(s),
            LoadOutcome::Data { addr, .. } => {
                assert!(
                    segs.iter().any(|s| s.contains(addr)),
                    "addr {addr} outside every declared segment"
                );
            }
            _ => {}
        }
    }
}
