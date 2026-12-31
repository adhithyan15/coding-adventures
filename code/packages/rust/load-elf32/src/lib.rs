//! # load-elf32: the ELF32 image decoder (VOS-C18, implementation `i2`)
//!
//! A streaming [`load::Loader`] for 32-bit little-endian ELF files with
//! up to [`MAX_PHNUM`] program headers. Layout (all integers LE):
//!
//! ```text
//! offset  size  meaning
//! 0       16    e_ident: 7F 45 4C 46, class 1, data 1, version 1, rest ignored
//! 16      36    e_type/machine ignored; version == 1; e_entry stored;
//!               e_phoff stored; shoff/flags/ehsize ignored;
//!               phentsize == 32; phnum <= 4 stored; rest ignored
//! phoff   32*N  program headers: type, offset, vaddr, paddr ignored,
//!               filesz, memsz, flags/align ignored
//! ...     ...   segment bytes: pos in a LOAD range emits Data;
//!               first pos past every LOAD byte emits Entry(e_entry);
//!               later bytes are ignored (section tables, alignment)
//! ```
//!
//! Anything else — bad magic/class/endianness/version, `phentsize != 32`,
//! `phnum > 4`, an overflowing or backward (`memsz < filesz`) segment, a
//! LOAD range overlapping already-consumed bytes or another LOAD range —
//! reports [`load::LoadOutcome::Reject`] with [`REJECT_CODE`], sticky per
//! the contract. Only `PT_LOAD` segments declare, announced as
//! [`load::LoadOutcome::Seg`] on the header byte that admits them (header
//! bytes are not image data, so nothing is lost); `memsz` beyond `filesz`
//! is the composer's zero-fill (bss), never synthesized here.
//!
//! A stream that simply ends is *incomplete*, not malformed: the composer
//! notices the missing [`load::LoadOutcome::Entry`].
//!
//! Class **C** (EMU00 3.3): fixed state, total steps, literal shifts
//! only, no `unsafe`, no heap, no floats.

#![no_std]
#![forbid(unsafe_code)]
#![deny(clippy::arithmetic_side_effects)]

use load::{LoadOutcome, LoadSeg, Loader};

/// Refusal code: the file is not a loadable ELF32 image.
pub const REJECT_CODE: u8 = 0x01;

/// Maximum program headers a single image may declare.
pub const MAX_PHNUM: u8 = 4;

/// Program-header size the decoder parses.
const PHENT_SIZE: u32 = 32;
/// `PT_LOAD`: the only segment type that declares memory.
const PT_LOAD: u32 = 1;

/// Parser phases.
const PH_IDENT: u8 = 0;
const PH_EHDR: u8 = 1;
const PH_PHPAD: u8 = 2;
const PH_PHDRS: u8 = 3;
const PH_DATA: u8 = 4;

/// One LOAD range: file bytes `[offset, end)` land at `vaddr`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct LoadRange {
    offset: u32,
    end: u32,
    vaddr: u32,
}

const NO_RANGE: LoadRange = LoadRange {
    offset: 0,
    end: 0,
    vaddr: 0,
};

/// Parser state. Fixed size, `Copy`, no heap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Elf32State {
    phase: u8,
    /// Byte index within the ident/header area, or pad counter.
    idx: u8,
    /// Current field length and bytes still missing in it.
    flen: u8,
    remaining: u8,
    /// Field accumulator.
    acc: u32,
    /// Field index within the current header (ehdr or one phdr).
    field: u8,
    /// Program-header index being parsed.
    hdr_idx: u8,
    /// Stream position of the current byte.
    pos: u32,
    e_entry: u32,
    e_phoff: u32,
    phnum: u8,
    max_extent: u32,
    /// Staging for the program header under parse.
    cur_type: u32,
    cur_offset: u32,
    cur_vaddr: u32,
    cur_filesz: u32,
    cur_memsz: u32,
    /// End of the program-header table (data starts here).
    phdrs_end: u32,
    segs: [LoadRange; MAX_PHNUM as usize],
    /// Entry already emitted. Latched because `pos` saturates: at
    /// `max_extent == u32::MAX` the position would otherwise stick and
    /// re-emit Entry forever instead of exactly once then More.
    entered: bool,
    rejected: bool,
}

/// The ELF32 decoder (namespace struct; state is [`Elf32State`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Elf32Loader;

impl Loader for Elf32Loader {
    type State = Elf32State;

    const REJECT_CODE: u8 = REJECT_CODE;

    fn init() -> Elf32State {
        Elf32State {
            phase: PH_IDENT,
            idx: 0,
            flen: 1,
            remaining: 1,
            acc: 0,
            field: 0,
            hdr_idx: 0,
            pos: 0,
            e_entry: 0,
            e_phoff: 0,
            phnum: 0,
            max_extent: 0,
            cur_type: 0,
            cur_offset: 0,
            cur_vaddr: 0,
            cur_filesz: 0,
            cur_memsz: 0,
            phdrs_end: 0,
            segs: [NO_RANGE; MAX_PHNUM as usize],
            entered: false,
            rejected: false,
        }
    }

    fn step(state: Elf32State, byte: u8) -> (Elf32State, LoadOutcome) {
        if state.rejected {
            return (state, LoadOutcome::Reject(Self::REJECT_CODE));
        }
        // `pos` is the current byte's stream position; every arm builds
        // its successor with the advanced position. Saturating: a real
        // stream never reaches u32::MAX, and totality beats panicking.
        let next_pos = state.pos.saturating_add(1);
        let (next, outcome) = match state.phase {
            PH_IDENT => step_ident(state, byte),
            PH_EHDR => step_ehdr(state, byte),
            PH_PHDRS => step_phdrs(state, byte),
            PH_PHPAD => step_phpad(state, byte),
            PH_DATA => step_data(state, byte),
            // Unreachable: only phases 0-4 are ever entered. A hostile
            // phase fails closed instead of classifying as data.
            _ => reject(state),
        };
        (
            Elf32State {
                pos: next_pos,
                ..next
            },
            outcome,
        )
    }
}

/// Latch rejection.
fn reject(state: Elf32State) -> (Elf32State, LoadOutcome) {
    (
        Elf32State {
            rejected: true,
            ..state
        },
        LoadOutcome::Reject(Elf32Loader::REJECT_CODE),
    )
}

/// Fold one little-endian byte into the field accumulator. Shifts are
/// literal per arm (SH9); the `remaining <= 1` test doubles as the
/// field-complete signal, so no subtraction is needed.
fn feed(state: Elf32State, byte: u8) -> (u32, bool) {
    let part: u32 = match (state.flen, state.remaining) {
        (4, 4) | (2, 2) | (1, 1) => byte as u32,
        (4, 3) | (2, 1) => (byte as u32) << 8,
        (4, 2) => (byte as u32) << 16,
        (4, 1) => (byte as u32) << 24,
        // Unreachable: callers only set flen 1/2/4 with
        // 1 <= remaining <= flen. Fail soft with no contribution.
        _ => 0,
    };
    (state.acc | part, state.remaining <= 1)
}

/// Advance within a field. Only runs while `remaining > 1` (completion
/// resets it), so saturation is the identity on reachable states.
fn fed(state: Elf32State, acc: u32) -> Elf32State {
    Elf32State {
        acc,
        remaining: state.remaining.saturating_sub(1),
        ..state
    }
}

/// Expect one ident byte.
fn step_ident(state: Elf32State, byte: u8) -> (Elf32State, LoadOutcome) {
    let want: Option<u8> = match state.idx {
        0 => Some(0x7F),
        1 => Some(0x45),
        2 => Some(0x4C),
        3 => Some(0x46),
        4..=6 => Some(1),
        7..=15 => None,
        // Unreachable: idx resets after byte 15.
        _ => return reject(state),
    };
    match want {
        Some(w) if byte != w => reject(state),
        _ => {
            if state.idx >= 15 {
                // Ident complete: first ehdr field is e_type (u16).
                (
                    Elf32State {
                        phase: PH_EHDR,
                        idx: 0,
                        flen: 2,
                        remaining: 2,
                        acc: 0,
                        field: 0,
                        ..state
                    },
                    LoadOutcome::More,
                )
            } else {
                (
                    Elf32State {
                        idx: state.idx.saturating_add(1),
                        ..state
                    },
                    LoadOutcome::More,
                )
            }
        }
    }
}

/// ELF header field lengths by field index: e_type, e_machine, e_version,
/// e_entry, e_phoff, e_shoff, e_flags, e_ehsize, e_phentsize, e_phnum,
/// e_shentsize, e_shnum, e_shstrndx.
fn ehdr_flen(field: u8) -> u8 {
    match field {
        2..=6 => 4,
        _ => 2,
    }
}

fn step_ehdr(state: Elf32State, byte: u8) -> (Elf32State, LoadOutcome) {
    let (acc, done) = feed(state, byte);
    if !done {
        return (fed(state, acc), LoadOutcome::More);
    }
    // Field complete: validate, store, move to the next field.
    let next = match state.field {
        // e_version must be EV_CURRENT.
        2 if acc != 1 => return reject(state),
        3 => Elf32State {
            e_entry: acc,
            ..state
        },
        4 => Elf32State {
            e_phoff: acc,
            ..state
        },
        // e_phentsize must be the ELF32 program-header size.
        8 if acc != PHENT_SIZE => return reject(state),
        9 if acc > MAX_PHNUM as u32 => return reject(state),
        9 => Elf32State {
            phnum: acc as u8,
            ..state
        },
        _ => state,
    };
    if state.field >= 12 {
        // Header complete: pad (or parse) up to e_phoff.
        (
            Elf32State {
                phase: PH_PHPAD,
                idx: 0,
                flen: 1,
                remaining: 1,
                acc: 0,
                field: 0,
                ..next
            },
            LoadOutcome::More,
        )
    } else {
        let field = state.field.saturating_add(1);
        let flen = ehdr_flen(field);
        (
            Elf32State {
                field,
                flen,
                remaining: flen,
                acc: 0,
                ..next
            },
            LoadOutcome::More,
        )
    }
}

fn step_phpad(state: Elf32State, byte: u8) -> (Elf32State, LoadOutcome) {
    if state.pos < state.e_phoff {
        (state, LoadOutcome::More)
    } else if state.pos == state.e_phoff {
        // This byte is already past the ELF header: entering header
        // parsing must feed it to field 0 (or classify it as data when
        // there are no headers) — never swallow it as a silent
        // transition, or every field boundary shifts by one.
        let next = begin_phdrs_state(state);
        if next.rejected {
            reject(next)
        } else if next.phase == PH_DATA {
            step_data(next, byte)
        } else {
            step_phdrs(next, byte)
        }
    } else {
        // e_phoff pointed inside already-consumed bytes: malformed.
        reject(state)
    }
}

/// Enter header parsing, or finish immediately when there are none.
fn begin_phdrs_state(state: Elf32State) -> Elf32State {
    match state.e_phoff.checked_add((state.phnum as u32) << 5) {
        Some(end) => {
            let state = Elf32State {
                phdrs_end: end,
                max_extent: end,
                ..state
            };
            if state.phnum == 0 {
                Elf32State {
                    phase: PH_DATA,
                    ..state
                }
            } else {
                Elf32State {
                    phase: PH_PHDRS,
                    hdr_idx: 0,
                    field: 0,
                    flen: 4,
                    remaining: 4,
                    acc: 0,
                    ..state
                }
            }
        }
        // Unreachable: phnum <= 4, so the table end always fits.
        // Fail closed on a hostile state by latching rejection.
        None => Elf32State {
            rejected: true,
            ..state
        },
    }
}

fn step_phdrs(state: Elf32State, byte: u8) -> (Elf32State, LoadOutcome) {
    let (acc, done) = feed(state, byte);
    if !done {
        return (fed(state, acc), LoadOutcome::More);
    }
    // Field complete: stage it (paddr/flags/align are ignored).
    let next = match state.field {
        0 => Elf32State {
            cur_type: acc,
            ..state
        },
        1 => Elf32State {
            cur_offset: acc,
            ..state
        },
        2 => Elf32State {
            cur_vaddr: acc,
            ..state
        },
        4 => Elf32State {
            cur_filesz: acc,
            ..state
        },
        5 => Elf32State {
            cur_memsz: acc,
            ..state
        },
        _ => state,
    };
    if state.field >= 7 {
        finish_header(next)
    } else {
        let field = state.field.saturating_add(1);
        (
            Elf32State {
                field,
                flen: 4,
                remaining: 4,
                acc: 0,
                ..next
            },
            LoadOutcome::More,
        )
    }
}

/// One program header is complete: admit it or reject it.
fn finish_header(state: Elf32State) -> (Elf32State, LoadOutcome) {
    let next_hdr = state.hdr_idx.saturating_add(1);
    if state.cur_type != PT_LOAD {
        return after_header(state, next_hdr);
    }
    // A LOAD range must not start inside already-consumed bytes: the
    // streaming decoder cannot re-emit them as Data.
    if state.cur_offset < state.phdrs_end {
        return reject(state);
    }
    let end = match state.cur_offset.checked_add(state.cur_filesz) {
        Some(e) => e,
        None => return reject(state),
    };
    if state.cur_memsz < state.cur_filesz {
        return reject(state);
    }
    if LoadSeg::try_new(state.cur_vaddr, state.cur_memsz).is_none() {
        return reject(state);
    }
    let candidate = LoadRange {
        offset: state.cur_offset,
        end,
        vaddr: state.cur_vaddr,
    };
    if overlaps_any(state.segs, candidate) {
        return reject(state);
    }
    let placed = place_range(state.segs, state.hdr_idx, candidate);
    let max_extent = if end > state.max_extent {
        end
    } else {
        state.max_extent
    };
    // Announce on the admitting header byte: headers precede every data
    // byte, so each Seg always precedes its Data, and no image byte is
    // spent on the announcement.
    let (next, _) = after_header(
        Elf32State {
            segs: placed,
            max_extent,
            ..state
        },
        next_hdr,
    );
    (
        next,
        LoadOutcome::Seg(LoadSeg::new(state.cur_vaddr, state.cur_memsz)),
    )
}

/// Advance to the next header, or to the data phase after the last one.
fn after_header(state: Elf32State, next_hdr: u8) -> (Elf32State, LoadOutcome) {
    if next_hdr >= state.phnum {
        (
            Elf32State {
                phase: PH_DATA,
                ..state
            },
            LoadOutcome::More,
        )
    } else {
        (
            Elf32State {
                hdr_idx: next_hdr,
                field: 0,
                flen: 4,
                remaining: 4,
                acc: 0,
                cur_type: 0,
                cur_offset: 0,
                cur_vaddr: 0,
                cur_filesz: 0,
                cur_memsz: 0,
                ..state
            },
            LoadOutcome::More,
        )
    }
}

/// Whether the candidate file range overlaps any stored range. Empty
/// ranges never overlap, so unused slots need no special case.
fn overlaps_any(segs: [LoadRange; MAX_PHNUM as usize], candidate: LoadRange) -> bool {
    // SH6/SH8 require this shape; clippy's iterator suggestion is banned.
    #[allow(clippy::needless_range_loop)]
    for i in 0..4 {
        let s = segs[i];
        if candidate.offset < s.end && s.offset < candidate.end {
            return true;
        }
    }
    false
}

/// Store the range in its header's slot. Destructured, never indexed
/// (SH8): hdr_idx < phnum <= 4 on every reachable state, and slot 3
/// also catches a hostile index without panicking.
fn place_range(
    segs: [LoadRange; MAX_PHNUM as usize],
    hdr_idx: u8,
    candidate: LoadRange,
) -> [LoadRange; MAX_PHNUM as usize] {
    let [a, b, c, d] = segs;
    match hdr_idx {
        0 => [candidate, b, c, d],
        1 => [a, candidate, c, d],
        2 => [a, b, candidate, d],
        _ => [a, b, c, candidate],
    }
}

fn step_data(state: Elf32State, byte: u8) -> (Elf32State, LoadOutcome) {
    if state.pos < state.max_extent {
        // SH6/SH8 require this shape; clippy's iterator suggestion is banned.
        #[allow(clippy::needless_range_loop)]
        for i in 0..4 {
            let s = state.segs[i];
            if s.offset <= state.pos && state.pos < s.end {
                match state.pos.checked_sub(s.offset) {
                    Some(d) => match s.vaddr.checked_add(d) {
                        Some(addr) => {
                            return (state, LoadOutcome::Data { addr, byte });
                        }
                        // Unreachable: admitted segments satisfy
                        // vaddr + memsz <= u32::MAX with d < filesz.
                        None => return reject(state),
                    },
                    // Unreachable: guarded by s.offset <= pos above.
                    None => return reject(state),
                }
            }
        }
        (state, LoadOutcome::More)
    } else if state.pos == state.max_extent {
        // The image is complete. This byte is trailing content
        // (section tables, alignment), so swallowing it loses nothing.
        // The latch keeps exactly one Entry even when `pos` saturates
        // at `max_extent == u32::MAX` and can never move past it.
        if state.entered {
            (state, LoadOutcome::More)
        } else {
            (
                Elf32State {
                    entered: true,
                    ..state
                },
                LoadOutcome::Entry(state.e_entry),
            )
        }
    } else {
        (state, LoadOutcome::More)
    }
}

/// Hostile-state regression tests: white-box construction of states no
/// byte stream can reach (fields are private), proving the defensive
/// arms hold. These cover the llvm-cov-unreachable regions by
/// construction rather than by execution trace.
#[cfg(test)]
mod hostile {
    use super::*;

    /// At `max_extent == u32::MAX` the position saturates and can never
    /// move past the extent: Entry must fire exactly once, then More.
    #[test]
    fn entry_fires_once_at_saturated_extent() {
        let stuck = Elf32State {
            pos: u32::MAX,
            max_extent: u32::MAX,
            phase: PH_DATA,
            ..Elf32Loader::init()
        };
        let (next, first) = Elf32Loader::step(stuck, 0xAA);
        assert_eq!(first, LoadOutcome::Entry(0));
        assert!(next.entered);
        let (next, second) = Elf32Loader::step(next, 0xAA);
        assert_eq!(second, LoadOutcome::More);
        assert!(next.entered);
    }
}
