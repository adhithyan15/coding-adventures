//! One negative fixture per rule, each one edit away from the good job, and
//! the fault matrix: every fault is followed by a clean job on the same
//! validator.

mod common;

use brother_ql_lang::model::inside_print_area;
use brother_ql_lang::validator::*;
use brother_ql_lang::{Expectations, Job, ModelLimits, QlValidator};
use command_stream::validate::{JobValidator, RuleId, ValidationError};
use command_stream::ErrorKind;
use common::*;

fn good() -> Vec<u8> {
    job(1, 150)
}

fn set(mut bytes: Vec<u8>, at: usize, value: u8) -> Vec<u8> {
    bytes[at] = value;
    bytes
}

fn splice(mut bytes: Vec<u8>, at: usize, extra: &[u8]) -> Vec<u8> {
    bytes.splice(at..at, extra.iter().copied());
    bytes
}

fn cut(mut bytes: Vec<u8>, from: usize, to: usize) -> Vec<u8> {
    bytes.drain(from..to);
    bytes
}

/// Name, job, expectations, the rule that must fire.
type Case = (&'static str, Vec<u8>, Expectations, RuleId);

fn cases() -> Vec<Case> {
    let two = job(2, 150);
    let pages = Expectations {
        pages: 2,
        ..HARDWARE
    };
    // Offset of the first page's final byte in the two-page job.
    let first_end = AT_LINES + 150 * 93;
    let h = HARDWARE;
    vec![
        ("399 zeros", cut(good(), 0, 1), h, V1),
        ("no initialize", cut(good(), AT_INIT, AT_INIT + 2), h, V1),
        ("no preamble", cut(good(), 0, AT_SWITCH), h, V1),
        ("empty", Vec::new(), h, V1),
        ("count one more", set(good(), AT_INFO + 7, 151), h, V2),
        (
            "a line dropped",
            cut(good(), AT_LINES, AT_LINES + 93),
            h,
            V2,
        ),
        ("pin 0 black", set(good(), AT_LINES + 3, 0x80), h, V3),
        ("pin 708 black", set(good(), AT_LINES + 3 + 88, 0x08), h, V3),
        (
            "89-byte line",
            cut(set(good(), AT_LINES + 2, 89), AT_LINES + 3, AT_LINES + 4),
            h,
            V3,
        ),
        ("149 lines", job(1, 149), h, V4),
        (
            "11812 lines",
            set(set(good(), AT_INFO + 7, 0x24), AT_INFO + 8, 0x2E),
            h,
            V4,
        ),
        ("die-cut type", set(good(), AT_INFO + 4, 0x0B), h, V5),
        ("length set", set(good(), AT_INFO + 6, 29), h, V5),
        ("other width", set(good(), AT_INFO + 5, 29), h, V5),
        (
            "unknown width",
            set(good(), AT_INFO + 5, 63),
            Expectations { loaded: None, ..h },
            V5,
        ),
        ("first page says later", set(good(), AT_INFO + 11, 1), h, V6),
        (
            "second page says first",
            set(two.clone(), first_end + 1 + 4 + 11, 0),
            pages,
            V6,
        ),
        (
            "1A between pages",
            set(two.clone(), first_end, 0x1A),
            pages,
            V8,
        ),
        ("0C at the end", set(good(), good().len() - 1, 0x0C), h, V8),
        (
            "bytes after 1A",
            splice(good(), good().len(), &[0x0C]),
            h,
            V7,
        ),
        ("noise after 1A", splice(good(), good().len(), b"q"), h, V7),
        ("ends after 0C", two[..=first_end].to_vec(), pages, V7),
        ("one page expected two", good(), pages, V8),
        ("two pages expected one", two.clone(), h, V8),
        ("margin 34", set(good(), AT_MARGIN + 3, 34), h, V9),
        (
            "margin 1501",
            set(set(good(), AT_MARGIN + 3, 0xDD), AT_MARGIN + 4, 0x05),
            h,
            V9,
        ),
        (
            "cut-every without auto cut",
            set(good(), AT_VARIOUS + 3, 0),
            h,
            V9,
        ),
        (
            "compression",
            splice(good(), AT_LINES, &[0x4D, 0x00]),
            h,
            V10,
        ),
        ("zero line", splice(good(), AT_LINES, b"Z"), h, V10),
        (
            "notify mode",
            splice(good(), AT_SWITCH, &[0x1B, 0x69, 0x21, 0x01]),
            h,
            V10,
        ),
        (
            "status request",
            splice(good(), AT_SWITCH, &[0x1B, 0x69, 0x53]),
            h,
            V10,
        ),
        ("stray byte", splice(good(), AT_LINES, b"q"), h, V11),
        (
            "lines before info",
            cut(good(), AT_INFO, AT_VARIOUS),
            h,
            ORDER_RULE,
        ),
        (
            "settings reordered",
            set(good(), AT_MARGIN + 2, b'M'),
            h,
            RuleId::PARSE,
        ),
        (
            "truncated",
            good()[..good().len() - 40].to_vec(),
            h,
            RuleId::PARSE,
        ),
        (
            "oversized line length",
            set(good(), AT_LINES + 2, 0xFF),
            h,
            V3,
        ),
        ("mode 2", set(good(), AT_SWITCH + 3, 2), h, RuleId::PARSE),
        (
            "reserved not zero",
            set(good(), AT_INFO + 12, 1),
            h,
            RuleId::PARSE,
        ),
    ]
}

#[test]
fn every_rule_fires_and_the_validator_recovers() {
    for (name, bytes, expect, rule) in cases() {
        let mut failures: Vec<ValidationError> = Vec::new();
        for chunk in [1, 93, usize::MAX] {
            match validate(expect, &bytes, chunk) {
                Ok(s) => panic!("{name} accepted: {s:?}"),
                Err(e) => failures.push(e),
            }
        }
        // An "oversized line" reads into the next line; which rule sees it
        // first is fixed, whatever the chunking.
        assert!(
            failures.windows(2).all(|w| w[0] == w[1]),
            "{name}: {failures:?}"
        );
        assert_eq!(failures[0].rule, rule, "{name}: {:?}", failures[0]);

        // Recovery on the same instance.
        let mut v = QlValidator::new(expect);
        let first = v.push(&bytes).and_then(|()| v.finish()).unwrap_err();
        assert_eq!(v.push(b"\0").unwrap_err(), first, "{name}: not sticky");
        assert_eq!(v.finish().unwrap_err(), first);
        v.reset();
        let clean = job(expect.pages, 150);
        v.push(&clean)
            .unwrap_or_else(|e| panic!("{name}: recovery {e:?}"));
        assert_eq!(v.finish().unwrap().pages, expect.pages);
    }
}

#[test]
fn a_finished_validator_needs_a_reset() {
    let mut v = QlValidator::new(HARDWARE);
    v.push(&good()).unwrap();
    v.finish().unwrap();
    assert_eq!(v.push(b"\0").unwrap_err().cause, Some(ErrorKind::Failed));
}

/// A page that declares the most lines and never ends stops one line later.
#[test]
fn a_page_that_never_ends_stops_at_the_line_limit() {
    let mut v = QlValidator::new(HARDWARE);
    let head = job(1, 150)[..AT_LINES].to_vec();
    v.push(&set(set(head, AT_INFO + 7, 0x23), AT_INFO + 8, 0x2E))
        .unwrap();
    let mut sent = 0u64;
    let error = loop {
        sent += 1;
        if let Err(e) = v.push(&line()) {
            break e;
        }
    };
    assert_eq!((error.rule, sent), (V2, u64::from(MODEL.max_lines) + 1));
}

/// The print area is exact for every tape width and every pin. The oracle is
/// PRN04's table, written out here.
#[test]
fn print_area_exhaustively() {
    let spec = [
        (12, 29, 106),
        (29, 6, 306),
        (38, 12, 413),
        (50, 12, 554),
        (54, 0, 590),
        (62, 12, 696),
    ];
    for width in 0..=255u8 {
        let want = spec.iter().find(|&&(w, _, _)| w == width);
        let tape = MODEL.tape(width);
        assert_eq!(tape.is_some(), want.is_some(), "{width}");
        let (Some(tape), Some(&(_, right, print))) = (tape, want) else {
            continue;
        };
        for pin in 0..720u16 {
            let mut line = [0u8; 90];
            line[usize::from(pin / 8)] = 0x80 >> (pin % 8);
            let expected = pin >= right && pin < right + print;
            assert_eq!(inside_print_area(&line, tape), expected, "{width} {pin}");
        }
    }
}

/// QL-V5: the loaded media type is checked, not only its width. Die-cut labels
/// as wide as the declared continuous tape are refused.
#[test]
fn die_cut_media_of_the_right_width_is_refused() {
    let good = job(1, 150);
    for media in 0..=255u8 {
        let expect = Expectations {
            loaded: Some(Loaded {
                media,
                width_mm: 62,
            }),
            ..HARDWARE
        };
        let got = validate(expect, &good, usize::MAX);
        if matches!(media, 0x0A | 0x4A) {
            assert!(got.is_ok(), "{media:#x}");
        } else {
            assert_eq!(got.unwrap_err().rule, V5, "{media:#x}");
        }
    }
    // Straight from a status reply.
    let mut reply = [0u8; 32];
    reply[..3].copy_from_slice(&[0x80, 0x20, 0x42]);
    reply[10] = 62;
    reply[11] = 0x0B;
    let status = brother_ql_lang::parse_status(&reply).unwrap();
    let expect = Expectations {
        loaded: Some(Loaded::from_status(&status)),
        ..HARDWARE
    };
    assert_eq!(validate(expect, &good, usize::MAX).unwrap_err().rule, V5);
}

/// A job for no pages is not satisfied by one page.
#[test]
fn a_page_when_none_is_expected_is_refused() {
    let expect = Expectations {
        pages: 0,
        ..HARDWARE
    };
    let got = validate(expect, &job(1, 150), usize::MAX);
    assert_eq!(got.unwrap_err().rule, V8);
}

#[test]
fn continuous_tape_is_media_type_0a() {
    let width = std::hint::black_box(62);
    let loaded = Loaded::continuous(width);
    assert_eq!((loaded.media, loaded.width_mm), (0x0A, 62));
}

/// With no loaded tape to compare against, the job must at least mark its media
/// type and width as valid (`02` and `04`): otherwise the printer is told to
/// ignore both, and nothing anywhere checks the width.
#[test]
fn unknown_loaded_media_needs_the_declared_media_marked_valid() {
    let unknown = Expectations {
        loaded: None,
        ..HARDWARE
    };
    for valid in 0..=255u8 {
        let bytes = set(good(), AT_INFO + 3, valid);
        // The flags are a closed set; the others never reach the rule.
        if valid & !0xCE != 0 {
            continue;
        }
        match validate(unknown, &bytes, usize::MAX) {
            Ok(_) => assert_eq!(valid & 0x06, 0x06, "{valid:#x}"),
            Err(e) => {
                assert_eq!(e.rule, V5, "{valid:#x}");
                assert_ne!(valid & 0x06, 0x06, "{valid:#x}");
            }
        }
        // A known loaded tape is compared instead.
        assert!(validate(HARDWARE, &bytes, usize::MAX).is_ok());
    }
}

/// QL-V2 at push time: the line after the last declared one is refused as it
/// arrives, not when the page is printed.
#[test]
fn a_line_beyond_the_declared_count_is_refused_at_once() {
    for declared in [150u32, 151] {
        let bytes = job(1, declared);
        let mut v = QlValidator::new(HARDWARE);
        v.push(&bytes[..bytes.len() - 1]).unwrap();
        let error = v.push(&line()).unwrap_err();
        assert_eq!(error.rule, V2);
        assert_eq!(v.finish().unwrap_err(), error);
    }
}

/// A job may not open with more zeros, or hold more pages, than the injected
/// model allows; the reader and the writer agree on both.
#[test]
fn the_models_job_bounds_are_enforced() {
    let model = ModelLimits {
        max_invalidate: 401,
        max_pages: 2,
        ..MODEL
    };
    let expect = |pages| Expectations {
        model,
        pages,
        ..HARDWARE
    };
    let padded = |extra| {
        let mut bytes = vec![0; extra];
        bytes.extend(good());
        bytes
    };
    assert!(validate(expect(1), &padded(1), usize::MAX).is_ok());
    let error = validate(expect(1), &padded(2), usize::MAX).unwrap_err();
    assert_eq!(error.rule, V1);
    assert!(validate(expect(2), &job(2, 150), usize::MAX).is_ok());
    // Refused as the third page opens.
    let three = job(3, 150);
    let error = validate(expect(3), &three[..three.len() - 150 * 93], usize::MAX);
    assert_eq!(error.unwrap_err().rule, V8);

    let mut tree = Job::parse(&job(2, 150), &model).unwrap();
    assert!(tree.write(&model).is_ok());
    tree.invalidate = 402;
    assert_eq!(tree.write(&model).unwrap_err().rule, V1);
    tree.invalidate = 400;
    tree.pages.push(tree.pages[0].clone());
    assert_eq!(tree.write(&model).unwrap_err().rule, V8);
    tree.pages.truncate(1);
    tree.pages[0].lines = vec![vec![0; 90]; 11_812];
    assert_eq!(tree.write(&model).unwrap_err().rule, V4);
}

/// QL-V3: a line is exactly the model's length. All-blank lines, so that no
/// ink rule can be what refuses them.
#[test]
fn a_blank_line_of_the_wrong_length_is_refused() {
    for length in [89u8, 90, 91] {
        let mut bytes = job(1, 150)[..AT_LINES].to_vec();
        for _ in 0..150 {
            bytes.extend([0x67, 0x00, length]);
            bytes.extend(vec![0; usize::from(length)]);
        }
        bytes.push(0x1A);
        let verdict = validate(HARDWARE, &bytes, usize::MAX);
        if length == 90 {
            assert!(verdict.is_ok());
        } else {
            assert_eq!(verdict.unwrap_err().rule, V3, "{length}");
        }
    }
}
