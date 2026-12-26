//! PM-P1 to PM-P4, PM-P7 of PRN02 and PM-P9 to PM-P13 (DIO09). Each must hold
//! for the code as built and fail for the one switch that brings back the bug.

extern crate std;

use std::format;
use std::string::String;
use std::vec::Vec;

use coding_adventures_test_bootstrap::counting_alloc::measure;
use coding_adventures_test_bootstrap::pbt::{check_property, PbtOptions};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use coding_adventures_test_bootstrap::verdict::Verdict;

use print_media::{
    standard, Colorants, Hmm, Media, MediaForm, MediaName, MediaRequest, MediaShape, Orientation,
    RectHmm, Sides,
};

use crate::compact::{self, printer, word_with, Entry, Frame, Observed};
use crate::status::diff_with;
use crate::*;

coding_adventures_test_bootstrap::install_counting_allocator!();

const SEED: u64 = 0x9207_0001;
const CASES: usize = if cfg!(debug_assertions) {
    1_000
} else {
    10_000
};

fn check<T, P>(gen: impl Fn(&mut SplitMix64) -> T, prop: P) -> Verdict
where
    T: std::fmt::Debug + Clone + 'static,
    P: Fn(&T) -> bool + std::panic::RefUnwindSafe,
{
    let options = PbtOptions {
        num_tests: CASES,
        max_retries: 100,
        max_shrink_steps: 100,
        is_ci: true,
    };
    check_property(SEED, &options, |rng| Ok(gen(rng)), prop, |v, _| (v, 0))
}

fn holds_and_kills<T>(
    gen: fn(&mut SplitMix64) -> T,
    prop: fn(&T, Switches) -> bool,
    mutant: Switches,
) where
    T: std::fmt::Debug + Clone + 'static + std::panic::RefUnwindSafe,
{
    let sound = check(gen, move |c| prop(c, Switches::SOUND));
    assert!(matches!(sound, Verdict::Pass), "{sound:?}");
    let killed = check(gen, move |c| prop(c, mutant));
    assert!(!matches!(killed, Verdict::Pass), "the mutant survived");
}

fn pick<T: Copy>(rng: &mut SplitMix64, from: &[T]) -> T {
    from[rng.bounded(from.len() as u64) as usize]
}

/// One medium of each form, shape and colorant.
fn media_kind(kind: u64) -> Media {
    let mut m = standard::iso_a6();
    match kind {
        0 => {}
        1 => {
            m = standard::continuous_roll(Hmm(6_200), Hmm(10), Hmm(50_000));
            m.colorants = Colorants::BlackRed;
        }
        2 => {
            m.form = MediaForm::DieCutRoll { gap: Hmm(300) };
            m.shape = MediaShape::RoundedRectangle { radius: Hmm(200) };
            m.colorants = Colorants::Gray;
        }
        3 => {
            m.form = MediaForm::MarkedRoll;
            m.shape = MediaShape::Ellipse;
            m.colorants = Colorants::Cmy;
        }
        4 => {
            m.form = MediaForm::FanFold;
            m.shape = MediaShape::Outline {
                safe: RectHmm {
                    x: Hmm(1),
                    y: Hmm(2),
                    width: Hmm(3),
                    height: Hmm(4),
                },
            };
            m.colorants = Colorants::Cmyk;
        }
        _ => m.colorants = Colorants::Rgb,
    }
    m
}

fn ticket(rng: &mut SplitMix64) -> JobTicket {
    let media = match rng.bounded(4) {
        0 => MediaRequest::Loaded,
        1 => MediaRequest::Named(MediaName::new("a_b.c-1").unwrap()),
        2 => MediaRequest::Size {
            width: Hmm(rng.next_u64() as u32),
            length: (rng.bounded(2) == 0).then(|| Hmm(rng.next_u64() as u32)),
        },
        _ => {
            let mut m = media_kind(rng.bounded(6));
            m.margins.left = Hmm(rng.bounded(100) as u32);
            MediaRequest::Exact(m)
        }
    };
    let mut vendor = VendorOptions::default();
    for i in 0..rng.bounded(4) {
        let value: Vec<u8> = (0..rng.bounded(5)).map(|_| rng.next_u64() as u8).collect();
        vendor.insert(&format!("k{i}"), &value).unwrap();
    }
    JobTicket {
        media,
        orientation: pick(
            rng,
            &[
                Orientation::Portrait,
                Orientation::Landscape,
                Orientation::ReversePortrait,
                Orientation::ReverseLandscape,
            ],
        ),
        sides: pick(rng, &[Sides::One, Sides::TwoLongEdge, Sides::TwoShortEdge]),
        copies: 1 + rng.bounded(999) as u16,
        color: pick(
            rng,
            &[
                ColorMode::Auto,
                ColorMode::Monochrome,
                ColorMode::BlackRed,
                ColorMode::Color,
            ],
        ),
        quality: pick(rng, &[Quality::Draft, Quality::Standard, Quality::High]),
        finishing: Finishing {
            cut: pick(
                rng,
                &[CutChoice::EachPage, CutChoice::EndOfJob, CutChoice::None],
            ),
            staple: rng.bounded(2) == 0,
            punch: rng.bounded(2) == 0,
        },
        vendor,
    }
}

#[test]
fn pm_p1_a_ticket_survives_encoding() {
    holds_and_kills(
        ticket,
        |t, s| {
            let mut bytes = Vec::new();
            t.encode_with(&mut bytes, s);
            JobTicket::decode(&bytes).as_ref() == Ok(t)
        },
        Switches {
            swap_sides_orientation: true,
            ..Switches::SOUND
        },
    );
}

#[test]
fn pm_p2_decoding_allocates_little_whatever_the_input() {
    // A valid prefix and then any option count and any tail.
    fn gen(rng: &mut SplitMix64) -> Vec<u8> {
        let mut bytes = Vec::new();
        if rng.bounded(4) > 0 {
            JobTicket::default().encode(&mut bytes);
            bytes.pop();
        }
        for _ in 0..rng.bounded(64) {
            bytes.push(rng.next_u64() as u8);
        }
        bytes
    }
    holds_and_kills(
        gen,
        |bytes, s| {
            let (_, stats) = measure(|| {
                let _ = JobTicket::decode_with(bytes, s);
            });
            stats.is_some_and(|a| a.bytes_allocated <= 4 * 1024)
        },
        Switches {
            trust_length: true,
            ..Switches::SOUND
        },
    );
}

fn reason(rng: &mut SplitMix64) -> Reason {
    Reason {
        kind: pick(rng, &ReasonKind::ALL),
        severity: pick(rng, &[Severity::Report, Severity::Warning, Severity::Error]),
    }
}

fn reasons(rng: &mut SplitMix64) -> Vec<Reason> {
    (0..rng.bounded(30)).map(|_| reason(rng)).collect()
}

#[test]
fn pm_p3_the_worst_severity_wins_and_overflow_is_reported() {
    holds_and_kills(
        reasons,
        |input, s| {
            let mut list = ReasonList::new();
            for &r in input {
                list.insert_with(r, s);
            }
            let worst = |kind| {
                input
                    .iter()
                    .filter(|r| r.kind == kind)
                    .map(|r| r.severity)
                    .max()
            };
            let distinct = ReasonKind::ALL
                .iter()
                .filter(|&&k| worst(k).is_some())
                .count();
            let sorted = list.as_slice().windows(2).all(|w| w[0].kind < w[1].kind);
            sorted
                && list.overflowed() == (distinct > MAX_REASONS)
                && list.as_slice().len() == distinct.min(MAX_REASONS)
                && (list.overflowed()
                    || list
                        .as_slice()
                        .iter()
                        .all(|r| Some(r.severity) == worst(r.kind)))
        },
        Switches {
            last_severity_wins: true,
            ..Switches::SOUND
        },
    );
}

fn status(rng: &mut SplitMix64) -> PrinterStatus {
    let mut s = PrinterStatus {
        state: pick(
            rng,
            &[
                DeviceState::Idle,
                DeviceState::Idle,
                DeviceState::Processing,
                DeviceState::Stopped,
                DeviceState::Unknown,
            ],
        ),
        loaded_media: (rng.bounded(3) == 0).then(standard::iso_a4),
        vendor: VendorStatus::new("t", &[rng.bounded(2) as u8]),
        ..PrinterStatus::default()
    };
    for _ in 0..pick(rng, &[0, 0, 1, 2, 5]) {
        s.reasons.insert(reason(rng));
    }
    s
}

#[test]
fn pm_p4_replaying_differences_rebuilds_the_status() {
    fn gen(rng: &mut SplitMix64) -> Vec<PrinterStatus> {
        (0..2 + rng.bounded(6)).map(|_| status(rng)).collect()
    }
    holds_and_kills(
        gen,
        |sequence, s| {
            let mut seen = sequence[0].clone();
            sequence.windows(2).all(|pair| {
                let changes = diff_with(&pair[0], &pair[1], s);
                let quiet = pair[0] != pair[1] || changes.is_empty();
                for change in changes {
                    match change {
                        DeviceKind::StatusChanged { to, .. } => seen.state = to,
                        DeviceKind::ReasonRaised(r) => {
                            seen.reasons.remove(r.kind);
                            seen.reasons.insert(r);
                        }
                        DeviceKind::ReasonCleared(k) => seen.reasons.remove(k),
                        DeviceKind::MediaChanged(m) => seen.loaded_media = m,
                        DeviceKind::VendorFrame(v) => seen.vendor = v,
                    }
                }
                quiet && seen == pair[1]
            })
        },
        Switches {
            no_cleared: true,
            ..Switches::SOUND
        },
    );
}

#[test]
fn pm_p7_label_text_is_one_to_one() {
    // An identifier and one changed character.
    fn gen(rng: &mut SplitMix64) -> (u64, usize, u8) {
        let id = if rng.bounded(4) == 0 {
            rng.bounded(100)
        } else {
            rng.next_u64()
        };
        (id, rng.bounded(14) as usize, rng.bounded(128) as u8)
    }
    holds_and_kills(
        gen,
        |&(id, at, with), s| {
            let text = LabelId(id).to_text();
            let mut changed = text.as_str().as_bytes().to_vec();
            let same = changed[at] == with;
            changed[at] = with;
            let changed = String::from_utf8(changed).unwrap();
            LabelId::parse_with(text.as_str(), s) == Ok(LabelId(id))
                && (same || LabelId::parse_with(&changed, s) != Ok(LabelId(id)))
        },
        Switches {
            lowercase_alias: true,
            ..Switches::SOUND
        },
    );
}

fn entries(rng: &mut SplitMix64, n: u64) -> Vec<Entry> {
    (0..n)
        .map(|i| Entry {
            slot: (i * 31) as u8,
            word: pick(rng, &[0, 1, 3, 1 << 7, 1 << 18]),
            age: rng.bounded(3) as u8,
        })
        .collect()
}

/// A run of full frames whose slot set sometimes changes.
fn frames(rng: &mut SplitMix64) -> Vec<Frame> {
    let mut n = rng.bounded(4);
    (0..2 + rng.bounded(6))
        .map(|_| {
            if rng.bounded(5) == 0 {
                n = rng.bounded(9);
            }
            let system = pick(rng, &[0, compact::system::HEALTHY, 3]);
            Frame::full(system, &entries(rng, n)).unwrap()
        })
        .collect()
}

#[test]
fn pm_p9_full_plus_changes_reproduces_the_senders_words() {
    holds_and_kills(
        frames,
        |sequence, s| {
            let mut receiver = sequence[0].clone();
            sequence.windows(2).all(|pair| {
                if let Some(frame) = pair[1].changes_since(&pair[0]) {
                    let mut bytes = Vec::new();
                    frame.encode(&mut bytes);
                    receiver.apply_with(&Frame::decode(&bytes).unwrap(), s);
                }
                let words = |f: &Frame| {
                    let mut w: Vec<_> = f.printers().iter().map(|e| (e.slot, e.word)).collect();
                    w.sort_unstable();
                    (f.system(), w)
                };
                words(&receiver) == words(&pair[1])
            })
        },
        Switches {
            apply_drops_system: true,
            ..Switches::SOUND
        },
    );
}

#[test]
fn pm_p10_a_delta_lists_exactly_the_changed_words() {
    holds_and_kills(
        |rng| {
            let n = rng.bounded(9);
            let a = Frame::full(0, &entries(rng, n)).unwrap();
            let b = Frame::full(0, &entries(rng, n)).unwrap();
            (a, b)
        },
        |(a, b), s| {
            let changed: Vec<u8> = b
                .printers()
                .iter()
                .zip(a.printers())
                .filter(|(n, o)| n.word != o.word)
                .map(|(n, _)| n.slot)
                .collect();
            let listed = b.changes_with(a, s).map_or(Vec::new(), |d| {
                d.printers().iter().map(|e| e.slot).collect()
            });
            listed == changed
        },
        Switches {
            delta_by_age: true,
            ..Switches::SOUND
        },
    );
}

type Facts = ([bool; 5], Option<PrinterStatus>);

fn facts(rng: &mut SplitMix64) -> Facts {
    let mut flags = [false; 5];
    flags[0] = rng.bounded(5) > 0;
    for f in &mut flags[1..] {
        *f = rng.bounded(6) == 0;
    }
    (flags, (rng.bounded(8) > 0).then(|| status(rng)))
}

fn observed(f: &Facts) -> Observed<'_> {
    let [connected, job_at_printer, stale, unknown_model, wrong_mode] = f.0;
    Observed {
        connected,
        job_at_printer,
        stale,
        unknown_model,
        wrong_mode,
        status: f.1.as_ref(),
    }
}

#[test]
fn pm_p11_ready_is_never_beside_a_fault_stale_or_printing() {
    holds_and_kills(
        facts,
        |f, s| {
            let word = word_with(&observed(f), s);
            let blocked = printer::FAULTS | printer::STALE | printer::PRINTING;
            word & printer::READY == 0
                || (word & printer::CONNECTED != 0
                    && word & blocked == 0
                    && f.1.as_ref().is_some_and(PrinterStatus::is_ready))
        },
        Switches {
            ready_when_stale: true,
            ..Switches::SOUND
        },
    );
}

#[test]
fn pm_p12_an_error_is_never_dropped_from_the_word() {
    holds_and_kills(
        facts,
        |f, s| {
            let word = word_with(&observed(f), s);
            !f.1.as_ref().is_some_and(PrinterStatus::has_error) || word & printer::FAULTS != 0
        },
        Switches {
            drop_unmapped: true,
            ..Switches::SOUND
        },
    );
}

#[test]
fn pm_p13_reserved_bits_are_ignored_on_input() {
    holds_and_kills(
        |rng| (rng.next_u64() as u32, rng.next_u64() as u32),
        |&(system, word), s| {
            let mut bytes = std::vec![1u8];
            bytes.extend_from_slice(&system.to_le_bytes());
            bytes.extend_from_slice(&[1, 9]);
            bytes.extend_from_slice(&word.to_le_bytes());
            bytes.push(0);
            let f = Frame::decode_with(&bytes, s).unwrap();
            f.system() == system & compact::system::KNOWN
                && f.printers()[0].word == word & printer::KNOWN
        },
        Switches {
            decode_keeps_reserved: true,
            ..Switches::SOUND
        },
    );
}
