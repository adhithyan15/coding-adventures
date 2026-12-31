//! VOS-C18 `load-flat`: the header/segment/data/entry walk.
//!
//! Every claim is executed: a well-formed image classifies byte by byte
//! into More/Seg/Data/Entry; bad magic, an overflowing segment, and
//! trailing bytes reject sticky with one code; Data addresses always
//! land inside the declared segment; and the contract conformance probe
//! accepts this loader.

use load::{check_reject_sticks, Checked, LoadOutcome, LoadSeg, Loader};
use load_flat::{FlatLoader, FlatState, REJECT_CODE};

fn run(bytes: &[u8]) -> Vec<LoadOutcome> {
    let mut state = FlatLoader::init();
    let mut out = Vec::new();
    for b in bytes {
        let (next, outcome) = FlatLoader::step(state, *b);
        state = next;
        out.push(outcome);
    }
    out
}

fn image(base: u32, data: &[u8], entry: u32) -> Vec<u8> {
    let mut v = vec![0x46, 0x4C];
    v.extend_from_slice(&base.to_le_bytes());
    v.extend_from_slice(&(data.len() as u32).to_le_bytes());
    v.extend_from_slice(data);
    v.extend_from_slice(&entry.to_le_bytes());
    v
}

#[test]
fn well_formed_image_classifies_every_byte() {
    let out = run(&image(0x1000, &[9, 8, 7], 0x1000));
    assert_eq!(out.len(), 2 + 4 + 4 + 3 + 4);
    // Magic, base, and the first three length bytes are silent; the
    // segment declares itself on the fourth length byte.
    for o in &out[0..9] {
        assert_eq!(*o, LoadOutcome::More);
    }
    assert_eq!(out[9], LoadOutcome::Seg(LoadSeg::new(0x1000, 3)));
    assert_eq!(
        out[10],
        LoadOutcome::Data {
            addr: 0x1000,
            byte: 9
        }
    );
    assert_eq!(
        out[11],
        LoadOutcome::Data {
            addr: 0x1001,
            byte: 8
        }
    );
    assert_eq!(
        out[12],
        LoadOutcome::Data {
            addr: 0x1002,
            byte: 7
        }
    );
    for o in &out[13..16] {
        assert_eq!(*o, LoadOutcome::More);
    }
    assert_eq!(out[16], LoadOutcome::Entry(0x1000));
}

#[test]
fn bad_magic_rejects_on_either_byte() {
    assert_eq!(run(&[0x00])[0], LoadOutcome::Reject(REJECT_CODE));
    assert_eq!(run(&[0x46, 0x00])[1], LoadOutcome::Reject(REJECT_CODE));
}

#[test]
fn overflowing_segment_rejects_at_length() {
    // base u32::MAX with len 2: the end wraps, so try_new refuses.
    let mut img = vec![0x46, 0x4C];
    img.extend_from_slice(&u32::MAX.to_le_bytes());
    img.extend_from_slice(&2u32.to_le_bytes());
    let out = run(&img);
    assert_eq!(out[out.len() - 1], LoadOutcome::Reject(REJECT_CODE));
}

#[test]
fn trailing_byte_after_entry_rejects() {
    let mut img = image(0, &[1], 0);
    img.push(0xFF);
    let out = run(&img);
    assert_eq!(out[out.len() - 2], LoadOutcome::Entry(0));
    assert_eq!(out[out.len() - 1], LoadOutcome::Reject(REJECT_CODE));
}

#[test]
fn reject_sticks_and_conformance_probe_passes() {
    let (mut state, first) = FlatLoader::step(FlatLoader::init(), 0x00);
    assert_eq!(first, LoadOutcome::Reject(REJECT_CODE));
    for b in [0x46u8, 0x4C, 0x00] {
        let (next, outcome) = FlatLoader::step(state, b);
        state = next;
        assert_eq!(outcome, LoadOutcome::Reject(REJECT_CODE));
    }
    let (rejected, _) = FlatLoader::step(FlatLoader::init(), 0x00);
    assert!(check_reject_sticks::<FlatLoader>(rejected));
    // The envelope latches too.
    let env = Checked::new(FlatLoader::init());
    let (env, _) = Checked::<FlatState>::step::<FlatLoader>(env, 0x00);
    assert!(env.rejected());
}

#[test]
fn data_never_leaves_the_declared_segment() {
    let mut state = FlatLoader::init();
    let mut seg: Option<LoadSeg> = None;
    for b in image(0x2000, &[1, 2, 3, 4], 0x2000) {
        let (next, outcome) = FlatLoader::step(state, b);
        state = next;
        match outcome {
            LoadOutcome::Seg(s) => seg = Some(s),
            LoadOutcome::Data { addr, .. } => {
                let s = seg.expect("data before any segment");
                assert!(s.contains(addr), "addr {addr} outside {s:?}");
            }
            _ => {}
        }
    }
}

#[test]
fn empty_segment_skips_straight_to_entry() {
    let out = run(&image(0x3000, &[], 0x3000));
    // 2 magic + 4 base + 4 len + 0 data + 4 entry.
    assert_eq!(out.len(), 14);
    assert_eq!(out[9], LoadOutcome::Seg(LoadSeg::new(0x3000, 0)));
    for o in &out[10..13] {
        assert_eq!(*o, LoadOutcome::More);
    }
    assert_eq!(out[13], LoadOutcome::Entry(0x3000));
}
