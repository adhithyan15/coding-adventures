//! The QL-800 dialect under the conformance kit every dialect must pass
//! (PRN03), and the model check.

mod common;

use brother_ql_lang::table::LIMITS;
use brother_ql_lang::TABLE;
use brother_ql_raster::*;
use command_stream::stream::{Event, Mode, StreamParser};
use common::*;
use print_raster::{Pixel, RasterSpec};
use printer_dialect::testing::conformance::{check_dialect, Check, CompletionReplies, Fixture};
use printer_dialect::{JobPhase, ModelMatch, StreamDialect, Verdict};

/// Command ends, read by the strict table, not by the encoder.
const GATE: QlGate = QlGate {
    model: ModelLimits::QL_800,
};

fn command_ends(bytes: &[u8]) -> Option<Vec<usize>> {
    let mut parser = StreamParser::new(&TABLE, Mode::Strict, LIMITS);
    let mut ends = Vec::new();
    let mut sink = |event: Event<'_>| -> Result<(), command_stream::Error> {
        if let Event::Command(node) = event {
            ends.push((node.offset + node.len) as usize);
        }
        Ok(())
    };
    parser.push(bytes, &mut sink).ok()?;
    parser.finish(&mut sink).ok()?;
    Some(ends)
}

fn reply(kind: StatusKind, phase: Phase, errors: u16, note: Notification) -> Vec<u8> {
    let mut s = idle_status(62);
    s.kind = kind;
    s.phase = phase;
    s.errors = ErrorSet(errors);
    s.notification = note;
    encode_status(&s).to_vec()
}

fn fixture() -> Fixture<Ql800, QlGate> {
    use Notification::{CoolingStarted, None as Quiet};
    use Phase::{Printing, Receiving};
    use StatusKind as K;
    let mut other = idle_status(62);
    other.model_code = 0x39;
    let mut a = page(696, 160);
    a.set(0, 0, Pixel::Mono(true)).unwrap();
    Fixture {
        make: || Ql800::new(ModelLimits::QL_800),
        gate: GATE,
        identity: identity(),
        media: media(62),
        pages: vec![a, page(100, 30)],
        refused_page: RasterSpec::mono(697, 200, 300),
        replies: vec![
            (reply(K::Reply, Receiving, 0, Quiet), Verdict::Continue),
            (reply(K::PhaseChange, Printing, 0, Quiet), Verdict::Busy),
            (reply(K::Completed, Printing, 0, Quiet), Verdict::PageDone),
            (
                reply(K::PhaseChange, Receiving, 0, Quiet),
                Verdict::ReadyForNext,
            ),
            (
                reply(K::Notification, Printing, 0, CoolingStarted),
                Verdict::Extend,
            ),
            (reply(K::Error, Receiving, 1 << 12, Quiet), Verdict::Error),
            (reply(K::Error, Receiving, 1, Quiet), Verdict::Error),
            (reply(K::TurnedOff, Receiving, 0, Quiet), Verdict::Lost),
        ],
        other_model: encode_status(&other).to_vec(),
        completion_replies: CompletionReplies::Sends(vec![reply(K::Completed, Printing, 0, Quiet)]),
        command_ends,
    }
}

#[test]
fn ql800_passes_the_kit() {
    let passed = check_dialect(&fixture()).unwrap();
    assert!(passed.job_bytes > 16_000, "{passed:?}");
    assert!(passed.boundaries >= 4 && passed.samples == 8 && passed.refusals == 3);
}

/// The fixture itself is checked: claiming a sibling's reply is the expected
/// model, or the reverse, fails.
#[test]
fn the_kit_notices_a_swapped_model() {
    let mut f = fixture();
    f.other_model = encode_status(&idle_status(62)).to_vec();
    assert_eq!(check_dialect(&f).unwrap_err().check, Check::Model);
}

#[test]
fn only_the_ql800_model_code_is_expected() {
    for code in 0..=255u8 {
        let mut s = idle_status(62);
        s.model_code = code;
        let mut d = Ql800::new(ModelLimits::QL_800);
        let got = d.interpret(
            &parse_status(&encode_status(&s)).unwrap(),
            JobPhase::Preflight,
        );
        let want = if code == MODEL_QL800 {
            ModelMatch::Expected
        } else {
            ModelMatch::Other
        };
        assert_eq!(got.model, want, "{code:#x}");
    }
}

#[test]
fn the_resolved_media_say_the_configured_margin() {
    let mut d = Ql800::new(ModelLimits::QL_800);
    d.feed_margin_dots = 100;
    let media = d.capabilities(&identity()).media.resolved;
    assert!(!media.is_empty() && media.iter().all(|m| m.offset_y_px == 100));
}

/// All six tapes of PRN04 are published, each with its print width.
#[test]
fn all_six_media_are_published() {
    let resolved = Ql800::new(ModelLimits::QL_800)
        .capabilities(&identity())
        .media
        .resolved;
    let got: Vec<(u32, u32)> = resolved
        .iter()
        .map(|m| (m.media.width.0 / 100, m.printable_width_px))
        .collect();
    let want = [
        (12, 106),
        (29, 306),
        (38, 413),
        (50, 554),
        (54, 590),
        (62, 696),
    ];
    assert_eq!(got, want);
}

/// The loaded roll is described in the given model's lengths, by the free
/// functions and by the dialect alike, so that the two can be compared.
#[test]
fn a_non_default_model_describes_the_roll_its_way() {
    let model = ModelLimits {
        min_lines: 200,
        max_lines: 2_000,
        ..ModelLimits::QL_800
    };
    let published = Ql800::new(model).capabilities(&identity()).media.resolved;
    let mine = media_continuous(62, &model).unwrap();
    assert!(published.iter().any(|r| r.media == mine));
    assert_ne!(
        Some(&mine),
        media_continuous(62, &ModelLimits::QL_800).as_ref()
    );
    let loaded = to_printer_status(&idle_status(62), &model).loaded_media;
    assert_eq!(loaded, Some(mine));
    let report = Ql800::new(model).interpret(&idle_status(62), JobPhase::Preflight);
    assert_eq!(report.status.loaded_media, loaded);
}
