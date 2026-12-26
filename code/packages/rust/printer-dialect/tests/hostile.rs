//! Inputs chosen to break the toy language's parsers, encoder and gate, and
//! the shared contract's edges.

use command_stream::validate::JobValidator;
use print_raster::{RasterError, RasterSpec, RowSource};
use printer_dialect::testing::toy::*;
use printer_dialect::testing::{drain_encoder, frame_all};
use printer_dialect::*;
use printer_model::{
    BoundedText, DeviceAddress, DeviceIdentity, DeviceJob, DeviceState, JobSourceError, JobTag,
    JobTicket, PageData, ReasonKind, Severity,
};

fn identity() -> DeviceIdentity {
    DeviceIdentity::new(DeviceAddress::Usb {
        bus_path: BoundedText::cut("2-1"),
    })
}

/// One page that declares `lines` rows and then gives `given`.
struct Lying {
    tag: JobTag,
    lines: u32,
    given: u32,
}

struct Rows {
    spec: RasterSpec,
    left: u32,
}

impl RowSource for Rows {
    fn spec(&self) -> RasterSpec {
        self.spec
    }
    fn next_row(&mut self, out: &mut [u8]) -> Result<bool, RasterError> {
        if self.left == 0 {
            return Ok(false);
        }
        self.left -= 1;
        out.fill(0xA5);
        Ok(true)
    }
}

impl DeviceJob for Lying {
    fn tag(&self) -> &JobTag {
        &self.tag
    }
    fn page_count(&self) -> u32 {
        1
    }
    fn open_page(&mut self, _: u32) -> Result<PageData, JobSourceError> {
        Ok(PageData::Rows(Box::new(Rows {
            spec: RasterSpec::mono(8, self.lines, TOY_DPI),
            left: self.given,
        })))
    }
}

fn encode(lines: u32, given: u32) -> (Result<Emit, EncodeError>, Option<Vec<u8>>) {
    let mut d = ToyDialect::default();
    let mut job = Lying {
        tag: JobTag::new("t").unwrap(),
        lines,
        given,
    };
    let specs = [RasterSpec::mono(8, lines, TOY_DPI)];
    let tag = job.tag.clone();
    let header = JobHeader {
        tag: &tag,
        page_count: 1,
        page_specs: &specs,
    };
    let media = d.capabilities(&identity()).media.resolved.remove(0);
    let mut e = d.begin_job(&header, &media, &JobTicket::default()).unwrap();
    let first = e.next(&mut job, &mut [0; 512]);
    let mut d = ToyDialect::default();
    let mut e = d.begin_job(&header, &media, &JobTicket::default()).unwrap();
    (first, drain_encoder(&mut e, &mut job, &[512]))
}

/// A source that gives more or fewer rows than it declared is never turned
/// into a job.
#[test]
fn a_source_with_the_wrong_number_of_rows_stops_the_encoder() {
    assert_eq!(encode(3, 4).0, Err(EncodeError::SpecChanged));
    assert_eq!(
        encode(3, 2).0,
        Err(EncodeError::Source(JobSourceError::Unavailable))
    );
    assert!(encode(3, 4).1.is_none() && encode(3, 2).1.is_none());
    assert!(encode(3, 3).1.is_some());
}

/// An error bit this dialect does not know stops the job.
#[test]
fn an_unknown_error_bit_is_an_error() {
    for bit in [0x10u8, 0x20, 0x40, 0x80] {
        for code in [event::CONTINUE, event::JOB_DONE, event::PAGE_DONE] {
            let mut d = ToyDialect::default();
            let report = d.interpret(
                &toy_reply(TOY_MODEL, code, bit, TOY_WIDTH_MM),
                JobPhase::Idle,
            );
            assert_eq!(report.verdict, Verdict::Error, "{bit:#x} {code}");
            assert_eq!(report.status.state, DeviceState::Stopped);
            assert_eq!(
                report.status.reasons.severity(ReasonKind::Other),
                Some(Severity::Error)
            );
        }
    }
}

/// The gate counts the lines it was told to expect.
#[test]
fn the_gate_refuses_a_job_with_other_than_the_expected_lines() {
    let job = [
        &[0xA5, b'J', 4, 0, 1, 0, 0, 0][..],
        &[0xA5, b'P', 4, 0, 8, 0, 1, 0],
        &[0xA5, b'R', 1, 0, 0xFF],
        &[0xA5, b'E', 1, 0, 1],
    ]
    .concat();
    for (lines, ok) in [
        (Some(1), true),
        (None, true),
        (Some(2), false),
        (Some(0), false),
    ] {
        let mut v = ToyGate
            .for_job(&Expectations {
                pages: 1,
                raster_lines: lines,
                loaded_width_mm: None,
            })
            .unwrap();
        v.push(&job).unwrap();
        match v.finish() {
            Ok(summary) => assert!(ok && !summary.media_checked),
            Err(e) => {
                assert!(!ok);
                assert_eq!(e.rule.0, "TOY-LINES");
                assert_eq!(v.finish(), Err(e), "stays refused");
            }
        }
    }
}

#[test]
fn replies_empty_one_byte_at_a_time_and_endless() {
    let mut d = ToyDialect::default();
    assert_eq!(frame_all(&mut d, &[], 1).0.len(), 0);
    let reply = toy_reply(TOY_MODEL, event::IDLE, 0, TOY_WIDTH_MM);
    assert_eq!(frame_all(&mut d, &reply, 1).0, [reply]);
    // 64 KiB that never ends a frame: every byte is consumed or held, and at
    // most a frame's worth is held.
    let marks = vec![0x00; 64 * 1024];
    let (frames, errors) = frame_all(&mut d, &marks, 4096);
    assert_eq!(frames.len(), 0);
    assert_eq!(errors, marks.len(), "one error a byte, nothing held");
    // Start bytes with a wrong check byte: at most a frame's worth is held.
    let mut near = vec![0x00; 64 * 1024];
    near.iter_mut().step_by(8).for_each(|b| *b = 0x5A);
    let (frames, errors) = frame_all(&mut d, &near, 4096);
    assert_eq!((frames.len(), errors), (0, near.len()));
}

#[test]
fn a_command_that_claims_the_largest_payload_is_waited_for_then_refused() {
    let mut v = ToyGate
        .for_job(&Expectations {
            pages: 1,
            raster_lines: None,
            loaded_width_mm: None,
        })
        .unwrap();
    v.push(&[0xA5, b'J', 0xFF, 0xFF]).unwrap();
    v.push(&vec![0; 65_534]).unwrap();
    assert_eq!(v.push(&[0]).unwrap_err().rule.0, "TOY-ORDER");
}
