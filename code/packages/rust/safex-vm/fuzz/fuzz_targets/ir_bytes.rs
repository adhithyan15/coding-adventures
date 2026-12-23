//! Arbitrary bytes, decoded into an IR arena with as little care as possible:
//! wrong indices, shared children, bad ranges, odd policies. Whatever the
//! validator accepts is compiled and run.

#![no_main]

mod common;

use common::{limits, operations, Bytes};
use libfuzzer_sys::fuzz_target;
use safex_vm::ir::{
    AmbiguityPolicy, CaseMode, LineFamily, MatchPolicy, NotInM1, PositionKind, ValueModifier,
};
use safex_vm::{CheckedPattern, Extent, Ir, NodeId, NodeKind};

/// Mostly an unused earlier node (so that trees happen), sometimes anything.
fn child(b: &mut Bytes, free: &mut Vec<usize>, count: usize) -> NodeId {
    let roll = b.byte();
    if roll < 240 && !free.is_empty() {
        return NodeId(free.swap_remove(usize::from(roll) % free.len()));
    }
    NodeId(match roll {
        255 => usize::MAX,
        _ => usize::from(b.byte()) % (count + 2),
    })
}

fn scalar(b: &mut Bytes) -> u32 {
    match b.byte() {
        0 => 0xD7FF,
        1 => 0xD800,
        2 => 0xE000,
        3 => 0x10_FFFF,
        4 => 0x11_0000,
        5 => u32::MAX,
        6 => 10,
        7 => 13,
        n => u32::from(b'a' + n % 6),
    }
}

fn letters(b: &mut Bytes, longest: u64) -> String {
    let length = b.pick(longest + 1);
    (0..length)
        .map(|_| {
            [
                'a',
                'b',
                'c',
                '\n',
                '\r',
                '\u{301}',
                '\u{10FFFF}',
                '.',
                '0',
                '_',
            ][b.pick(10) as usize]
        })
        .collect()
}

fn line(b: &mut Bytes) -> LineFamily {
    if b.byte() < 250 {
        LineFamily::Safex
    } else {
        LineFamily::Lf
    }
}

fuzz_target!(|data: &[u8]| {
    let mut b = Bytes(data);
    let extent = match b.pick(4) {
        0 => Extent::WholeText,
        1 => Extent::AtStart,
        2 => Extent::Search,
        _ => Extent::EachLine(line(&mut b)),
    };
    let report = b.byte() < 64;
    let text = letters(&mut b, 24);

    let mut ir = Ir::new();
    let mut free: Vec<usize> = Vec::new();
    let count = 1 + b.pick(40) as usize;
    for index in 0..count {
        let kind = match b.pick(16) {
            0..=2 => NodeKind::Literal {
                text: letters(&mut b, 4),
                case: if b.byte() < 250 {
                    CaseMode::Exact
                } else {
                    CaseMode::AsciiFold
                },
            },
            3..=4 => {
                let n = b.pick(4);
                NodeKind::Set {
                    ranges: (0..n).map(|_| (scalar(&mut b), scalar(&mut b))).collect(),
                }
            }
            5..=6 => {
                let n = b.pick(4);
                NodeKind::Seq((0..n).map(|_| child(&mut b, &mut free, index)).collect())
            }
            7..=8 => {
                let n = b.pick(4);
                NodeKind::Choice((0..n).map(|_| child(&mut b, &mut free, index)).collect())
            }
            9..=11 => {
                let min = match b.byte() {
                    255 => u32::MAX,
                    n => u32::from(n % 5),
                };
                let max = match b.byte() {
                    0..=80 => None,
                    255 => Some(u32::MAX),
                    n => Some(min.saturating_add(u32::from(n % 6)).saturating_sub(1)),
                };
                NodeKind::Repeat {
                    child: child(&mut b, &mut free, index),
                    min,
                    max,
                    lazy: b.byte() == 255,
                }
            }
            12..=13 => {
                let name = match b.byte() {
                    0 => Vec::new(),
                    1 => vec![String::new()],
                    2 => vec![letters(&mut b, 3)],
                    3 => vec!["x".into()],
                    n => vec![format!("c{index}"), format!("s{}", n % 3)],
                };
                NodeKind::Capture {
                    name,
                    child: child(&mut b, &mut free, index),
                    modifier: ValueModifier::Raw,
                }
            }
            14 if b.byte() < 64 => NodeKind::Context {
                behind: b.byte() < 128,
                negated: b.byte() < 128,
                child: child(&mut b, &mut free, index),
            },
            14 => NodeKind::Position(match b.pick(7) {
                0 => PositionKind::StartOfText,
                1 => PositionKind::EndOfText,
                2 => PositionKind::StartOfLine(line(&mut b)),
                3 => PositionKind::EndOfLine(line(&mut b)),
                4 => PositionKind::WordBoundary,
                5 => PositionKind::NotWordBoundary,
                _ => PositionKind::EndBeforeFinalNewline(line(&mut b)),
            }),
            _ => match b.byte() {
                0..=119 => NodeKind::Seq(Vec::new()),
                120..=249 => {
                    let n = b.pick(4);
                    NodeKind::ScanUpTo {
                        stops: (0..n).map(|_| letters(&mut b, 4)).collect(),
                        include: b.byte() < 128,
                    }
                }
                250..=252 => NodeKind::SameText {
                    name: match b.byte() {
                        0..=200 => vec![format!("c{}", b.pick(index as u64 + 1)), "s0".into()],
                        _ => vec!["x".into()],
                    },
                },
                253..=254 => NodeKind::Nested {
                    open: letters(&mut b, 2),
                    close: letters(&mut b, 2),
                    depth: match b.byte() {
                        255 => u32::MAX,
                        n => u32::from(n % 6),
                    },
                    content: child(&mut b, &mut free, index),
                },
                _ => NodeKind::NotInM1(NotInM1::Empty),
            },
        };
        free.push(ir.add(kind).0);
    }
    // Usually join what is left over, so the whole arena is one tree.
    let root = if b.byte() < 240 {
        if free.len() > 1 {
            let rest: Vec<NodeId> = free.drain(..).map(NodeId).collect();
            ir.seq(&rest)
        } else {
            NodeId(free[0])
        }
    } else {
        NodeId(b.pick(64) as usize)
    };
    let mut pattern = ir.finish(root, extent);
    if report {
        pattern.policies.ambiguity = AmbiguityPolicy::Report;
    }
    if b.byte() < 64 {
        pattern.policies.match_policy = MatchPolicy::LeftmostFirst;
    }
    if b.byte() == 255 {
        pattern.ir_version = u32::from(b.byte());
    }
    match CheckedPattern::compile(&pattern, limits()) {
        Ok(checked) => operations(&checked, &text),
        // A compiler bug, never the input's fault.
        Err(e) => assert_ne!(e.id.as_str(), "SFX-INT-001", "{pattern:?}"),
    }
});
