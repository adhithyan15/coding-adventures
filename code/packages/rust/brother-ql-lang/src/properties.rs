//! The numbered properties of PRN26 and PRN04 that this crate owns. Each one is
//! run twice: on the code as built, where it must hold, and with its mutant
//! switched on, where it must fail. A property that cannot fail proves nothing.

use coding_adventures_test_bootstrap::prng::SplitMix64;
use command_stream::validate::{JobValidator, RuleId};

use crate::ast::{Job, Page, PrintInfo};
use crate::decoder::{DecodeError, DecodeErrorKind, DecodedEvent, DecodedPage, QlDecoder};
use crate::flaw::{Flaw, Flaws};
use crate::model::{ModelLimits, Tape};
use crate::test_support::*;
use crate::validator::*;

const CASES: u64 = 60;

fn below(rng: &mut SplitMix64, n: u64) -> u64 {
    rng.next_u64() % n
}

fn pick<T: Copy>(rng: &mut SplitMix64, from: &[T]) -> T {
    from[usize::try_from(below(rng, from.len() as u64)).unwrap()]
}

/// A random job the rules allow for `model`, with up to three short pages.
fn any_job(rng: &mut SplitMix64, model: &ModelLimits) -> Job {
    let pages = 1 + below(rng, 3);
    let pages = (0..pages)
        .map(|_| {
            let tape: Tape = pick(rng, model.tapes);
            let various = pick(rng, &[0x00, 0x40]);
            let lines = u64::from(model.min_lines) + below(rng, 4);
            Page {
                info: PrintInfo {
                    valid: pick(rng, &[0x86, 0xC6, 0x00, 0x02]),
                    media: pick(rng, &[0x0A, 0x4A]),
                    width_mm: tape.width_mm,
                    length_mm: 0,
                },
                various,
                cut_every: (various == 0x40 && below(rng, 2) == 0)
                    .then(|| 1 + below(rng, 255) as u8),
                expanded: pick(rng, &[0x00, 0x08, 0x40, 0x49]),
                margin: model.min_margin
                    + below(rng, u64::from(model.max_margin - model.min_margin) + 1) as u16,
                lines: (0..lines)
                    .map(|_| {
                        let mut line = vec![0u8; usize::from(model.line_bytes)];
                        for _ in 0..3 {
                            let pin = usize::from(tape.right_pins)
                                + below(rng, u64::from(tape.print_pins)) as usize;
                            line[pin / 8] |= 0x80 >> (pin % 8);
                        }
                        line
                    })
                    .collect(),
            }
        })
        .collect();
    Job {
        invalidate: model.min_invalidate + below(rng, 20) as u32,
        pages,
    }
}

/// Runs `check` on seeded cases; true if all held.
fn holds(check: impl Fn(&mut SplitMix64) -> bool) -> bool {
    (0..CASES).all(|seed| check(&mut SplitMix64::new(seed)))
}

/// The property holds as built and fails with `flaw`.
fn property(flaw: Flaw, check: impl Fn(&mut SplitMix64, Flaws) -> bool) {
    assert!(holds(|rng| check(rng, Flaws::default())), "{flaw:?}: built");
    assert!(
        !holds(|rng| check(rng, Flaws::with(flaw))),
        "{flaw:?}: the mutant survived"
    );
}

/// LG-P1: `parse(write(job)) == job`.
#[test]
fn lg_p1_parse_reads_back_what_write_wrote() {
    property(Flaw::WriterDropsFlag, |rng, flaws| {
        let model = if below(rng, 2) == 0 {
            SMALL
        } else {
            ModelLimits::QL_800
        };
        let job = any_job(rng, &model);
        job.write_with(&model, flaws)
            .and_then(|bytes| Job::parse(&bytes, &model))
            .is_ok_and(|back| back == job)
    });
}

/// LG-P2: `write(parse(b)) == b` for every accepted `b`.
#[test]
fn lg_p2_write_reproduces_the_bytes_parsed() {
    property(Flaw::WriterSwapsBytes, |rng, flaws| {
        let mut bytes = job(1 + below(rng, 2) as u32, 150 + below(rng, 3) as u32);
        bytes[AT_INFO + 3] = pick(rng, &[0x86, 0xC6, 0x00]);
        bytes[AT_INFO + 4] = pick(rng, &[0x0A, 0x4A]);
        Job::parse(&bytes, &ModelLimits::QL_800)
            .and_then(|j| j.write_with(&ModelLimits::QL_800, flaws))
            .is_ok_and(|out| out == bytes)
    });
}

fn refused(flaws: Flaws, expect: Expectations, bytes: &[u8]) -> bool {
    let mut v = QlValidator::with_flaws(expect, flaws);
    v.push(bytes).and_then(|()| v.finish()).is_err()
}

/// One job per rule, each one edit from a good one.
fn broken(rule: RuleId) -> (Vec<u8>, Expectations) {
    let mut b = job(1, 150);
    let mut expect = EXPECT;
    if rule == V1 {
        b.remove(0);
    } else if rule == V2 {
        b[AT_INFO + 7] = 151;
    } else if rule == V3 {
        b[AT_LINES + 3] = 0x80;
    } else if rule == V4 {
        b = job(1, 149);
    } else if rule == V5 {
        b[AT_INFO + 4] = 0x0B;
    } else if rule == V6 {
        b[AT_INFO + 11] = 1;
    } else if rule == V7 {
        // Two pages promised, the stream stops after the first.
        b = job(2, 150)[..AT_LINES + 150 * 93 + 1].to_vec();
        expect.pages = 2;
    } else if rule == V8 {
        expect.pages = 2;
    } else if rule == V9 {
        b[AT_MARGIN + 3] = 34;
    } else if rule == V10 {
        b.splice(AT_LINES..AT_LINES, *b"Z");
    } else {
        assert_eq!(rule, ORDER_RULE);
        // A second mode switch after the print information.
        b.splice(AT_VARIOUS..AT_VARIOUS, [0x1B, 0x69, 0x61, 0x01]);
    }
    (b, expect)
}

/// QL-V1 to QL-V10 and QL-ORDER (with LG-P4: an edit to a checked quantity is
/// refused). Each rule's job is refused, and accepted once the validator
/// forgets that rule. QL-V11 is the parser's own strictness and has no switch.
#[test]
fn lg_p4_every_rule_is_the_only_thing_refusing_its_job() {
    for rule in [V1, V2, V3, V4, V5, V6, V7, V8, V9, V10, ORDER_RULE] {
        let (bytes, expect) = broken(rule);
        let mut v = QlValidator::new(expect);
        let error = v.push(&bytes).and_then(|()| v.finish()).unwrap_err();
        assert_eq!(error.rule, rule, "{error:?}");
        assert!(
            !refused(Flaws::with(Flaw::SkipRule(rule)), expect, &bytes),
            "{rule:?}: something else refused it too"
        );
    }
}

/// LG-P5: a failed validator stays failed until reset.
#[test]
fn lg_p5_a_failure_is_sticky_until_reset() {
    property(Flaw::NotSticky, |_, flaws| {
        let mut v = QlValidator::with_flaws(EXPECT, flaws);
        let first = v.push(b"not a job").is_err();
        let still = v.push(&job(1, 150)).is_err();
        v.reset();
        first && still && v.push(&job(1, 150)).is_ok() && v.finish().is_ok()
    });
}

fn decode(
    model: ModelLimits,
    flaws: Flaws,
    bytes: &[u8],
    chunk: usize,
) -> Result<Vec<DecodedEvent>, DecodeErrorKind> {
    let mut d = QlDecoder::with_flaws(model, flaws);
    let mut events = Vec::new();
    for c in bytes.chunks(chunk.max(1)) {
        events.extend(d.push(c).map_err(|e| e.error.kind)?);
    }
    d.finish().map_err(|e| e.kind)?;
    Ok(events)
}

fn pages(events: Vec<DecodedEvent>) -> Vec<DecodedPage> {
    events
        .into_iter()
        .filter_map(|e| match e {
            DecodedEvent::Page(p) => Some(p),
            _ => None,
        })
        .collect()
}

/// QL-P1: what is decoded is what was written, seen the right way round. The
/// expected dot is computed here from PRN04's formula, not by the decoder.
#[test]
fn ql_p1_decoded_pages_match_the_job() {
    property(Flaw::Unmirrored, |rng, flaws| {
        let model = SMALL;
        let job = any_job(rng, &model);
        let Ok(bytes) = job.write(&model) else {
            return false;
        };
        let Ok(events) = decode(model, flaws, &bytes, usize::MAX) else {
            return false;
        };
        let got = pages(events);
        got.len() == job.pages.len()
            && job
                .pages
                .iter()
                .zip(&got)
                .enumerate()
                .all(|(i, (want, page))| {
                    let tape = model.tape(want.info.width_mm).unwrap();
                    let (right, span) =
                        (usize::from(tape.right_pins), usize::from(tape.print_pins));
                    page.lines == want.lines.concat()
                        && page.height() == want.lines.len()
                        && page.cut == (want.various & 0x40 != 0)
                        && page.high_quality == (want.info.valid & 0x40 != 0)
                        && page.first_page == (i == 0)
                        && page.last_page == (i + 1 == got.len())
                        && (0..page.height()).all(|y| {
                            (0..span).all(|x| {
                                let pin = right + (span - 1 - x);
                                page.dot(x, y)
                                    == (want.lines[y][pin / 8] & (0x80 >> (pin % 8)) != 0)
                            })
                        })
                })
    });
}

/// QL-P2: any chunking gives the same events.
#[test]
fn ql_p2_chunking_does_not_matter() {
    property(Flaw::ForgetsPartialCommand, |rng, flaws| {
        let bytes = job(1, 150);
        let chunk = 1 + below(rng, 200) as usize;
        decode(ModelLimits::QL_800, flaws, &bytes, chunk)
            == decode(ModelLimits::QL_800, Flaws::default(), &bytes, usize::MAX)
    });
}

/// QL-P8: a page never holds more lines than it declared.
#[test]
fn ql_p8_a_page_is_bounded_by_its_declaration() {
    property(Flaw::UnboundedPage, |rng, flaws| {
        let head = job(1, 150);
        let mut d = QlDecoder::with_flaws(ModelLimits::QL_800, flaws);
        let ok = d.push(&head[..AT_LINES]).is_ok();
        let extra = 151 + below(rng, 50);
        for _ in 0..extra {
            let result = d.push(&line());
            if d.lines_buffered() > 150 {
                return false;
            }
            if result.is_err() {
                break;
            }
        }
        ok && d.push(b"\0").is_err()
    });
}

/// QL-P9: the injected model decides, not a built-in one. A job made for the
/// small model passes under it and under no other.
#[test]
fn ql_p9_the_injected_model_is_the_one_applied() {
    property(Flaw::BuiltInModel, |rng, flaws| {
        let job = any_job(rng, &SMALL);
        let Ok(bytes) = job.write(&SMALL) else {
            return false;
        };
        Job::parse_with(&bytes, &SMALL, flaws).is_ok()
            && Job::parse(&bytes, &ModelLimits::QL_800).is_err()
    });
}

/// QL-P10: every error bit of a status reply survives parsing, in its place.
#[test]
fn ql_p10_status_error_bits_keep_their_places() {
    property(Flaw::SwapsErrorBytes, |rng, flaws| {
        let mut reply = [0u8; 32];
        reply[..3].copy_from_slice(&[0x80, 0x20, 0x42]);
        for byte in &mut reply[3..] {
            *byte = rng.next_u64() as u8;
        }
        crate::status::parse_with(&reply, flaws)
            .is_ok_and(|s| s.raw == reply && s.errors == u16::from_le_bytes([reply[8], reply[9]]))
    });
}

/// The writer refuses a job bigger than its byte budget before building it.
/// The budget is exact: the job's own length passes and one byte less does not.
#[test]
fn the_writer_refuses_a_job_over_its_byte_budget() {
    for seed in 0..8 {
        let job = any_job(&mut SplitMix64::new(seed), &SMALL);
        let len = job.write(&SMALL).unwrap().len() as u64;
        assert!(job.encode(&SMALL, len, Flaws::default()).is_ok());
        let error = job.encode(&SMALL, len - 1, Flaws::default()).unwrap_err();
        assert_eq!(error.rule, RuleId::PARSE);
    }
}

/// Everything a decoder says of a stream cut at `cuts`: its events, in order,
/// and the fault if there was one.
fn story(
    flaws: Flaws,
    bytes: &[u8],
    rng: &mut SplitMix64,
    most: u64,
) -> (Vec<DecodedEvent>, Option<DecodeError>) {
    let mut d = QlDecoder::with_flaws(SMALL, flaws);
    let mut events = Vec::new();
    let mut rest = bytes;
    while !rest.is_empty() {
        let take = (1 + below(rng, most) as usize).min(rest.len());
        let (chunk, later) = rest.split_at(take);
        rest = later;
        match d.push(chunk) {
            Ok(more) => events.extend(more),
            Err(failed) => {
                events.extend(failed.events);
                return (events, Some(failed.error));
            }
        }
    }
    let end = d.finish().err();
    (events, end)
}

/// QL-P2, with faults: any split of the same bytes gives the same events and
/// the same error. Jobs are followed or edited by junk.
#[test]
fn ql_p2_any_split_tells_the_same_story_even_when_it_fails() {
    property(Flaw::DropsEventsOnError, |rng, flaws| {
        let mut bytes = any_job(rng, &SMALL).write(&SMALL).unwrap();
        match below(rng, 4) {
            0 => bytes.push(0xFF),
            1 => {
                let at = below(rng, bytes.len() as u64) as usize;
                bytes[at] = rng.next_u64() as u8;
            }
            2 => bytes.truncate(below(rng, bytes.len() as u64) as usize),
            _ => {}
        }
        let whole = story(flaws, &bytes, rng, 1);
        let at_once = {
            let mut d = QlDecoder::with_flaws(SMALL, flaws);
            match d.push(&bytes) {
                Ok(events) => (events, d.finish().err()),
                Err(failed) => (failed.events, Some(failed.error)),
            }
        };
        whole == at_once && story(flaws, &bytes, rng, 40) == at_once
    });
}

/// Each of the model's counts is refused by `encode` itself, with its own rule.
/// The budget of 0 shows the refusal comes before the size is even weighed, and
/// so before anything is built; the unlimited one, that nothing else refuses.
#[test]
fn encode_refuses_each_count_over_the_model_before_building() {
    let good = any_job(&mut SplitMix64::new(1), &SMALL);
    type Edit = fn(&mut Job);
    let edits: [(Edit, RuleId); 4] = [
        (|j| j.invalidate = SMALL.max_invalidate + 1, V1),
        (|j| j.pages = vec![j.pages[0].clone(); 4], V8),
        (|j| j.pages[0].lines = vec![vec![0; 4]; 6], V4),
        (|j| j.pages[0].lines[0] = vec![0; 5], V3),
    ];
    assert!(good.encode(&SMALL, u64::MAX, Flaws::default()).is_ok());
    for (edit, rule) in edits {
        let mut bad = good.clone();
        edit(&mut bad);
        for budget in [0, u64::MAX] {
            let refused = bad.encode(&SMALL, budget, Flaws::default());
            assert_eq!(refused.map_err(|e| e.rule), Err(rule), "budget {budget}");
        }
    }
}
