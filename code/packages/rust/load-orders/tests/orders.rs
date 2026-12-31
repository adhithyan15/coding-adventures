//! VOS-C18 `load-orders`: rung-local EDSAC orders on 5-bit tape rows.
//!
//! Every claim is executed against hand-built tapes: a happy image
//! classifies row by row into More/Seg/Data/Entry; every malformation
//! class (bad magic, high bits, unknown opcode, DATA without SEG,
//! overrun, 19-bit fields, trailing rows) rejects sticky with one code;
//! and Data addresses always land inside the declared segment.

use load::{check_reject_sticks, Checked, LoadOutcome, LoadSeg, Loader};
use load_orders::{OrdersLoader, OrdersState, REJECT_CODE};

fn run(bytes: &[u8]) -> Vec<LoadOutcome> {
    let mut state = OrdersLoader::init();
    let mut out = Vec::new();
    for b in bytes {
        let (next, outcome) = OrdersLoader::step(state, *b);
        state = next;
        out.push(outcome);
    }
    out
}

/// Four 5-bit rows, little-endian.
fn rows4(v: u32) -> Vec<u8> {
    vec![
        (v & 31) as u8,
        ((v >> 5) & 31) as u8,
        ((v >> 10) & 31) as u8,
        ((v >> 15) & 31) as u8,
    ]
}

/// Two 5-bit rows encoding one byte.
fn byte_rows(b: u8) -> Vec<u8> {
    vec![b & 31, (b >> 5) & 7]
}

/// SEG base 0x100 len 3, DATA 3 bytes, ENTRY 0x100.
fn happy_tape() -> Vec<u8> {
    let mut v = vec![0x0E, 0x0A];
    v.push(0x01);
    v.extend_from_slice(&rows4(0x100));
    v.extend_from_slice(&rows4(3));
    v.push(0x02);
    v.extend_from_slice(&rows4(3));
    for b in [9u8, 8, 7] {
        v.extend_from_slice(&byte_rows(b));
    }
    v.push(0x03);
    v.extend_from_slice(&rows4(0x100));
    v
}

#[test]
fn happy_tape_classifies_every_row() {
    let out = run(&happy_tape());
    assert_eq!(out.len(), 2 + 1 + 8 + 1 + 4 + 6 + 1 + 4);
    for o in &out[0..10] {
        assert_eq!(*o, LoadOutcome::More);
    }
    assert_eq!(out[10], LoadOutcome::Seg(LoadSeg::new(0x100, 3)));
    for o in &out[11..16] {
        assert_eq!(*o, LoadOutcome::More);
    }
    // Each byte completes on its second row.
    assert_eq!(out[16], LoadOutcome::More);
    assert_eq!(
        out[17],
        LoadOutcome::Data {
            addr: 0x100,
            byte: 9
        }
    );
    assert_eq!(out[18], LoadOutcome::More);
    assert_eq!(
        out[19],
        LoadOutcome::Data {
            addr: 0x101,
            byte: 8
        }
    );
    assert_eq!(out[20], LoadOutcome::More);
    assert_eq!(
        out[21],
        LoadOutcome::Data {
            addr: 0x102,
            byte: 7
        }
    );
    assert_eq!(out[22], LoadOutcome::More);
    for o in &out[23..26] {
        assert_eq!(*o, LoadOutcome::More);
    }
    assert_eq!(out[26], LoadOutcome::Entry(0x100));
}

#[test]
fn data_never_leaves_the_declared_segment() {
    let mut state = OrdersLoader::init();
    let mut segs: Vec<LoadSeg> = Vec::new();
    for b in happy_tape() {
        let (next, outcome) = OrdersLoader::step(state, b);
        state = next;
        match outcome {
            LoadOutcome::Seg(s) => segs.push(s),
            LoadOutcome::Data { addr, .. } => {
                assert!(
                    segs.iter().any(|s| s.contains(addr)),
                    "addr {addr} outside {segs:?}"
                );
            }
            _ => {}
        }
    }
    assert_eq!(segs, vec![LoadSeg::new(0x100, 3)]);
}

#[test]
fn empty_data_run_is_a_no_op() {
    let mut v = vec![0x0E, 0x0A, 0x01];
    v.extend_from_slice(&rows4(0x200));
    v.extend_from_slice(&rows4(2));
    v.push(0x02);
    v.extend_from_slice(&rows4(0));
    v.push(0x03);
    v.extend_from_slice(&rows4(0x200));
    let out = run(&v);
    assert!(out.contains(&LoadOutcome::Seg(LoadSeg::new(0x200, 2))));
    assert_eq!(out[out.len() - 1], LoadOutcome::Entry(0x200));
}

#[test]
fn malformations_reject_sticky() {
    // Bad magic on either row.
    assert_eq!(run(&[0x00])[0], LoadOutcome::Reject(REJECT_CODE));
    assert_eq!(run(&[0x0E, 0x00])[1], LoadOutcome::Reject(REJECT_CODE));
    // High bits set: not a 5-hole row.
    assert_eq!(
        run(&[0x0E, 0x0A, 0x20])[2],
        LoadOutcome::Reject(REJECT_CODE)
    );
    // Unknown opcode.
    assert_eq!(
        run(&[0x0E, 0x0A, 0x04])[2],
        LoadOutcome::Reject(REJECT_CODE)
    );
    // DATA with no prior SEG has no address basis.
    let mut v = vec![0x0E, 0x0A, 0x02];
    v.extend_from_slice(&rows4(1));
    v.extend_from_slice(&byte_rows(9));
    let out = run(&v);
    assert_eq!(out[out.len() - 1], LoadOutcome::Reject(REJECT_CODE));
    // A run longer than the segment's remainder overruns.
    let mut v = vec![0x0E, 0x0A, 0x01];
    v.extend_from_slice(&rows4(0x100));
    v.extend_from_slice(&rows4(1));
    v.push(0x02);
    v.extend_from_slice(&rows4(2));
    v.extend_from_slice(&byte_rows(1));
    v.extend_from_slice(&byte_rows(2));
    let out = run(&v);
    assert_eq!(out[out.len() - 1], LoadOutcome::Reject(REJECT_CODE));
    // A 19-bit base is not an 18-bit word.
    let mut v = vec![0x0E, 0x0A, 0x01, 0, 0, 0, 16];
    v.extend_from_slice(&rows4(1));
    let out = run(&v);
    assert!(out.contains(&LoadOutcome::Reject(REJECT_CODE)));
    // Trailing rows after Entry.
    let mut v = happy_tape();
    v.push(0x01);
    let out = run(&v);
    assert_eq!(out[out.len() - 1], LoadOutcome::Reject(REJECT_CODE));
    // Rejection sticks on any later row.
    let out = run(&[0x00, 0x0E, 0x0A, 0x01]);
    for o in &out {
        assert_eq!(*o, LoadOutcome::Reject(REJECT_CODE));
    }
}

#[test]
fn nineteen_bit_fields_and_oversize_bytes_reject() {
    // A 19-bit length is not an 18-bit word.
    let mut v = vec![0x0E, 0x0A, 0x01];
    v.extend_from_slice(&rows4(0));
    v.extend_from_slice(&[0, 0, 0, 16]);
    let out = run(&v);
    assert!(out.contains(&LoadOutcome::Reject(REJECT_CODE)));
    // A 19-bit DATA count is not an 18-bit word.
    let v = vec![0x0E, 0x0A, 0x02, 0, 0, 0, 16];
    let out = run(&v);
    assert!(out.contains(&LoadOutcome::Reject(REJECT_CODE)));
    // A 19-bit ENTRY address is not an 18-bit word.
    let v = vec![0x0E, 0x0A, 0x03, 0, 0, 0, 16];
    let out = run(&v);
    assert!(out.contains(&LoadOutcome::Reject(REJECT_CODE)));
    // Ten bits encoding 256 or more are not a byte.
    let mut v = vec![0x0E, 0x0A, 0x01];
    v.extend_from_slice(&rows4(0x100));
    v.extend_from_slice(&rows4(1));
    v.push(0x02);
    v.extend_from_slice(&rows4(1));
    v.extend_from_slice(&[0, 8]);
    let out = run(&v);
    assert!(out.contains(&LoadOutcome::Reject(REJECT_CODE)));
}

#[test]
fn segment_must_end_inside_the_word_space() {
    // base 0x3FFFF + len 2 ends at 0x40001, past the 18-bit space.
    let mut v = vec![0x0E, 0x0A, 0x01];
    v.extend_from_slice(&rows4(0x3FFFF));
    v.extend_from_slice(&rows4(2));
    let out = run(&v);
    assert_eq!(out[out.len() - 1], LoadOutcome::Reject(REJECT_CODE));
    // base 0x3FFFF + len 1 ends exactly at the top: admitted.
    let mut v = vec![0x0E, 0x0A, 0x01];
    v.extend_from_slice(&rows4(0x3FFFF));
    v.extend_from_slice(&rows4(1));
    let out = run(&v);
    assert_eq!(
        out[out.len() - 1],
        LoadOutcome::Seg(LoadSeg::new(0x3FFFF, 1))
    );
}

#[test]
fn reject_latches_and_passes_the_probe() {
    let (mut state, first) = OrdersLoader::step(OrdersLoader::init(), 0x00);
    assert_eq!(first, LoadOutcome::Reject(REJECT_CODE));
    for b in [0x0Eu8, 0x0A, 0x01] {
        let (next, outcome) = OrdersLoader::step(state, b);
        state = next;
        assert_eq!(outcome, LoadOutcome::Reject(REJECT_CODE));
    }
    let (rejected, _) = OrdersLoader::step(OrdersLoader::init(), 0x00);
    assert!(check_reject_sticks::<OrdersLoader>(rejected));
    let env = Checked::new(OrdersLoader::init());
    let (env, _) = Checked::<OrdersState>::step::<OrdersLoader>(env, 0x00);
    assert!(env.rejected());
}
