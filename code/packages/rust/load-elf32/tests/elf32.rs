//! VOS-C18 `load-elf32`: header walk, segment admission, data mapping.
//!
//! Every claim is executed against hand-built ELF32 binaries: a happy
//! image classifies headers as More, announces its LOAD segment on the
//! admitting header byte, streams Data at the mapped addresses, fires
//! Entry at the last LOAD byte, and ignores trailing section bytes; and
//! every malformation class rejects sticky with one code.

use load::{check_reject_sticks, Checked, LoadOutcome, LoadSeg, Loader};
use load_elf32::{Elf32Loader, Elf32State, REJECT_CODE};

fn run(bytes: &[u8]) -> Vec<LoadOutcome> {
    let mut state = Elf32Loader::init();
    let mut out = Vec::new();
    for b in bytes {
        let (next, outcome) = Elf32Loader::step(state, *b);
        state = next;
        out.push(outcome);
    }
    out
}

fn ehdr(entry: u32, phoff: u32, phnum: u16) -> Vec<u8> {
    let mut v = vec![0x7F, b'E', b'L', b'F', 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    v.extend_from_slice(&2u16.to_le_bytes()); // e_type EXEC
    v.extend_from_slice(&40u16.to_le_bytes()); // e_machine ARM
    v.extend_from_slice(&1u32.to_le_bytes()); // e_version
    v.extend_from_slice(&entry.to_le_bytes());
    v.extend_from_slice(&phoff.to_le_bytes());
    v.extend_from_slice(&0u32.to_le_bytes()); // e_shoff
    v.extend_from_slice(&0u32.to_le_bytes()); // e_flags
    v.extend_from_slice(&52u16.to_le_bytes()); // e_ehsize
    v.extend_from_slice(&32u16.to_le_bytes()); // e_phentsize
    v.extend_from_slice(&phnum.to_le_bytes());
    v.extend_from_slice(&0u16.to_le_bytes()); // e_shentsize
    v.extend_from_slice(&0u16.to_le_bytes()); // e_shnum
    v.extend_from_slice(&0u16.to_le_bytes()); // e_shstrndx
    v
}

fn phdr(ptype: u32, offset: u32, vaddr: u32, filesz: u32, memsz: u32) -> Vec<u8> {
    let mut v = Vec::new();
    v.extend_from_slice(&ptype.to_le_bytes());
    v.extend_from_slice(&offset.to_le_bytes());
    v.extend_from_slice(&vaddr.to_le_bytes());
    v.extend_from_slice(&vaddr.to_le_bytes()); // p_paddr mirrors vaddr
    v.extend_from_slice(&filesz.to_le_bytes());
    v.extend_from_slice(&memsz.to_le_bytes());
    v.extend_from_slice(&5u32.to_le_bytes()); // flags R+X
    v.extend_from_slice(&4096u32.to_le_bytes()); // align
    v
}

/// One LOAD segment at file 84, mapped at 0x1000, plus two trailing
/// section-table bytes that the loader must swallow after Entry.
fn happy_image() -> Vec<u8> {
    let mut v = ehdr(0x1000, 52, 1);
    v.extend_from_slice(&phdr(1, 84, 0x1000, 3, 3));
    v.extend_from_slice(&[9, 8, 7]);
    v.extend_from_slice(&[0xAA, 0xBB]);
    v
}

#[test]
fn happy_path_announces_then_streams_then_enters() {
    let out = run(&happy_image());
    assert_eq!(out.len(), 52 + 32 + 3 + 2);
    // Headers are silent; the LOAD admission announces on byte 83.
    for o in &out[0..83] {
        assert_eq!(*o, LoadOutcome::More);
    }
    assert_eq!(out[83], LoadOutcome::Seg(LoadSeg::new(0x1000, 3)));
    assert_eq!(
        out[84],
        LoadOutcome::Data {
            addr: 0x1000,
            byte: 9
        }
    );
    assert_eq!(
        out[85],
        LoadOutcome::Data {
            addr: 0x1001,
            byte: 8
        }
    );
    assert_eq!(
        out[86],
        LoadOutcome::Data {
            addr: 0x1002,
            byte: 7
        }
    );
    // First byte past the last LOAD byte completes the image; the
    // section-table tail is ignored.
    assert_eq!(out[87], LoadOutcome::Entry(0x1000));
    assert_eq!(out[88], LoadOutcome::More);
}

#[test]
fn data_never_leaves_admitted_ranges() {
    let mut state = Elf32Loader::init();
    let mut segs: Vec<LoadSeg> = Vec::new();
    for b in happy_image() {
        let (next, outcome) = Elf32Loader::step(state, b);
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
    assert_eq!(segs, vec![LoadSeg::new(0x1000, 3)]);
}

#[test]
fn header_only_image_enters_after_headers() {
    let out = run(&ehdr(0x2000, 52, 0));
    assert_eq!(out.len(), 52);
    for o in &out {
        assert_eq!(*o, LoadOutcome::More);
    }
    // No program headers: the byte after the headers would enter, but
    // the stream ends — incomplete, not malformed (no Entry, no Reject).
    let out = run(&[ehdr(0x2000, 52, 0), vec![0x00]].concat());
    assert_eq!(out[52], LoadOutcome::Entry(0x2000));
}

#[test]
fn non_load_segments_are_skipped_silently() {
    let mut v = ehdr(0x3000, 52, 2);
    v.extend_from_slice(&phdr(4, 116, 0, 8, 8)); // NOTE: skipped
    v.extend_from_slice(&phdr(1, 116, 0x3000, 1, 1));
    v.extend_from_slice(&[42]);
    let out = run(&v);
    // Only the LOAD admission announces; the NOTE header stays silent.
    let segs: Vec<_> = out
        .iter()
        .filter(|o| matches!(o, LoadOutcome::Seg(_)))
        .collect();
    assert_eq!(segs.len(), 1);
    assert!(out.contains(&LoadOutcome::Seg(LoadSeg::new(0x3000, 1))));
    assert!(out.contains(&LoadOutcome::Data {
        addr: 0x3000,
        byte: 42
    }));
}

#[test]
fn malformations_reject_sticky() {
    // Bad magic, bad class, bad endianness, bad version.
    for (idx, bad) in [(0, 0x00), (4, 0x02), (5, 0x02), (6, 0x02)] {
        let mut img = happy_image();
        img[idx] = bad;
        let out = run(&img);
        assert_eq!(
            out[idx],
            LoadOutcome::Reject(REJECT_CODE),
            "ident byte {idx}"
        );
        assert_eq!(
            out[idx + 1],
            LoadOutcome::Reject(REJECT_CODE),
            "sticky {idx}"
        );
    }
    // phnum above the bound rejects on its second byte (little-endian 5).
    let mut img = ehdr(0, 52, 5);
    img.extend_from_slice(&[0u8; 32]);
    let out = run(&img);
    assert!(out.contains(&LoadOutcome::Reject(REJECT_CODE)));
    // LOAD overlapping already-consumed bytes rejects at admission.
    let mut v = ehdr(0, 52, 1);
    v.extend_from_slice(&phdr(1, 16, 0x4000, 4, 4));
    v.extend_from_slice(&[0u8; 4]);
    let out = run(&v);
    assert_eq!(out[52 + 32 - 1], LoadOutcome::Reject(REJECT_CODE));
    // memsz below filesz rejects at admission.
    let mut v = ehdr(0, 52, 1);
    v.extend_from_slice(&phdr(1, 84, 0x4000, 4, 2));
    let out = run(&v);
    assert_eq!(out[52 + 32 - 1], LoadOutcome::Reject(REJECT_CODE));
    // Overlapping LOAD ranges reject at the second admission.
    let mut v = ehdr(0, 52, 2);
    v.extend_from_slice(&phdr(1, 116, 0x4000, 8, 8));
    v.extend_from_slice(&phdr(1, 120, 0x5000, 8, 8));
    let out = run(&v);
    assert_eq!(out[52 + 64 - 1], LoadOutcome::Reject(REJECT_CODE));
}

#[test]
fn out_of_order_segments_cover_slots_gaps_and_max() {
    // Four headers: a NOTE, then three LOADs admitted out of file
    // order. The second LOAD ends below the running maximum (the
    // max-keep arm), lands in slot 2, and the gaps between ranges
    // classify as More.
    let mut v = ehdr(0x1000, 52, 4);
    v.extend_from_slice(&phdr(4, 300, 0, 8, 8)); // NOTE: skipped
    v.extend_from_slice(&phdr(1, 200, 0x1000, 4, 4));
    v.extend_from_slice(&phdr(1, 180, 0x2000, 2, 2));
    v.extend_from_slice(&phdr(1, 206, 0x3000, 1, 1));
    // File bytes 180..208: image data with two gaps.
    for i in 0..28u32 {
        v.push((180 + i) as u8);
    }
    let out = run(&v);
    assert_eq!(out.len(), 180 + 28);
    // Admissions announce in header order on the last byte of each.
    assert_eq!(out[115], LoadOutcome::Seg(LoadSeg::new(0x1000, 4)));
    assert_eq!(out[147], LoadOutcome::Seg(LoadSeg::new(0x2000, 2)));
    assert_eq!(out[179], LoadOutcome::Seg(LoadSeg::new(0x3000, 1)));
    // First range maps; the gap after it is silent.
    assert_eq!(
        out[180],
        LoadOutcome::Data {
            addr: 0x2000,
            byte: 180
        }
    );
    assert_eq!(
        out[181],
        LoadOutcome::Data {
            addr: 0x2001,
            byte: 181
        }
    );
    assert_eq!(out[182], LoadOutcome::More);
    assert_eq!(out[199], LoadOutcome::More);
    assert_eq!(
        out[200],
        LoadOutcome::Data {
            addr: 0x1000,
            byte: 200
        }
    );
    assert_eq!(
        out[203],
        LoadOutcome::Data {
            addr: 0x1003,
            byte: 203
        }
    );
    assert_eq!(out[204], LoadOutcome::More);
    assert_eq!(out[205], LoadOutcome::More);
    assert_eq!(
        out[206],
        LoadOutcome::Data {
            addr: 0x3000,
            byte: 206
        }
    );
    // Maximum extent is the last range's end.
    assert_eq!(out[207], LoadOutcome::Entry(0x1000));
}

#[test]
fn header_field_malformations_reject() {
    // e_version must be EV_CURRENT (field bytes 20..23).
    let mut img = happy_image();
    img[20] = 9;
    let out = run(&img);
    assert!(out.contains(&LoadOutcome::Reject(REJECT_CODE)));
    // e_phentsize must be 32 (field bytes 42..43).
    let mut img = happy_image();
    img[42] = 33;
    let out = run(&img);
    assert!(out.contains(&LoadOutcome::Reject(REJECT_CODE)));
    // e_phoff inside already-consumed bytes rejects once passed.
    let mut img = ehdr(0, 16, 0);
    img.extend_from_slice(&[0u8; 40]);
    let out = run(&img);
    assert!(out.contains(&LoadOutcome::Reject(REJECT_CODE)));
    // e_phoff past the headers skips the pad silently, then parses.
    let mut v = ehdr(0x1000, 64, 1);
    v.extend_from_slice(&[0u8; 12]);
    v.extend_from_slice(&phdr(1, 96, 0x1000, 1, 1));
    v.extend_from_slice(&[7]);
    let out = run(&v);
    assert!(out.contains(&LoadOutcome::Seg(LoadSeg::new(0x1000, 1))));
    assert!(out.contains(&LoadOutcome::Data {
        addr: 0x1000,
        byte: 7
    }));
    // LOAD file range that wraps past u32::MAX rejects at admission.
    let mut v = ehdr(0, 52, 1);
    v.extend_from_slice(&phdr(1, 0xFFFF_FFF0, 0x4000, 32, 32));
    let out = run(&v);
    assert_eq!(out[52 + 32 - 1], LoadOutcome::Reject(REJECT_CODE));
    // LOAD memory range that wraps past u32::MAX rejects at admission.
    let mut v = ehdr(0, 52, 1);
    v.extend_from_slice(&phdr(1, 84, u32::MAX, 1, 2));
    let out = run(&v);
    assert_eq!(out[52 + 32 - 1], LoadOutcome::Reject(REJECT_CODE));
}

#[test]
fn reject_latches_and_passes_the_probe() {
    let (mut state, first) = Elf32Loader::step(Elf32Loader::init(), 0x00);
    assert_eq!(first, LoadOutcome::Reject(REJECT_CODE));
    for b in [0x7Fu8, 0x45, 0x00] {
        let (next, outcome) = Elf32Loader::step(state, b);
        state = next;
        assert_eq!(outcome, LoadOutcome::Reject(REJECT_CODE));
    }
    let (rejected, _) = Elf32Loader::step(Elf32Loader::init(), 0x00);
    assert!(check_reject_sticks::<Elf32Loader>(rejected));
    let env = Checked::new(Elf32Loader::init());
    let (env, _) = Checked::<Elf32State>::step::<Elf32Loader>(env, 0x00);
    assert!(env.rejected());
}
