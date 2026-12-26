//! Inputs chosen to break the toy language's parsers, encoder and gate, and
//! the shared contract's edges.

use command_stream::validate::JobValidator;
use print_raster::{RasterError, RasterSpec, RowSource};
use printer_dialect::testing::toy::*;
use printer_dialect::testing::{drain_encoder, frame_all};
use printer_dialect::*;
use printer_model::{
    BoundedText, ByteSource, DeviceAddress, DeviceIdentity, DeviceJob, DeviceState, DocumentFormat,
    JobSourceError, JobTag, JobTicket, PageData, PrinterCapabilities, ReasonKind, Severity,
    StatusModel,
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
    let tag = job.tag;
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

/// A source that is wider when the page is opened again (the dry run saw one
/// shape, the send sees another) stops the encoder before that page.
#[test]
fn a_source_that_changes_width_between_openings_is_refused() {
    let mut d = ToyDialect::default();
    let mut job = Lying {
        tag: JobTag::new("t").unwrap(),
        lines: 3,
        given: 3,
    };
    let tag = job.tag;
    // Accepted as 16 wide; the source now gives 8.
    let specs = [RasterSpec::mono(16, 3, TOY_DPI)];
    let header = JobHeader {
        tag: &tag,
        page_count: 1,
        page_specs: &specs,
    };
    let media = d.capabilities(&identity()).media.resolved.remove(0);
    let mut e = d.begin_job(&header, &media, &JobTicket::default()).unwrap();
    assert_eq!(
        e.next(&mut job, &mut [0; 512]),
        Err(EncodeError::SpecChanged)
    );
}

/// Bytes left over after a whole job make it a truncated next command.
#[test]
fn the_gate_refuses_a_job_with_a_stray_byte_after_it() {
    let mut v = ToyGate
        .for_job(&Expectations {
            pages: 1,
            raster_lines: None,
            loaded_width_mm: None,
        })
        .unwrap();
    v.push(&[0xA5, b'J', 4, 0, 1, 0, 0, 0]).unwrap();
    v.push(&[0xA5, b'P', 4, 0, 8, 0, 1, 0]).unwrap();
    v.push(&[0xA5, b'R', 1, 0, 0xFF, 0xA5, b'E', 1, 0, 1, 0xA5])
        .unwrap();
    assert_eq!(v.finish().unwrap_err().rule.0, "TOY-TRUNCATED");
}

/// A page that comes back as encoded bytes is not the raster page accepted.
#[test]
fn a_page_that_turns_into_encoded_bytes_is_refused() {
    let mut d = ToyDialect::default();
    let tag = JobTag::new("t").unwrap();
    struct Encoded(JobTag);
    struct Empty;
    impl ByteSource for Empty {
        fn read(&mut self, _: &mut [u8]) -> Result<usize, JobSourceError> {
            Ok(0)
        }
    }
    impl DeviceJob for Encoded {
        fn tag(&self) -> &JobTag {
            &self.0
        }
        fn page_count(&self) -> u32 {
            1
        }
        fn open_page(&mut self, _: u32) -> Result<PageData, JobSourceError> {
            Ok(PageData::Encoded {
                format: DocumentFormat::Pdf,
                bytes: Box::new(Empty),
            })
        }
    }
    let mut job = Encoded(tag);
    let specs = [RasterSpec::mono(8, 1, TOY_DPI)];
    let header = JobHeader {
        tag: &tag,
        page_count: 1,
        page_specs: &specs,
    };
    let media = d.capabilities(&identity()).media.resolved.remove(0);
    let mut e = d.begin_job(&header, &media, &JobTicket::default()).unwrap();
    assert_eq!(
        e.next(&mut job, &mut [0; 512]),
        Err(EncodeError::SpecChanged)
    );
}

/// A dialect that says nothing about busy reports does not require one.
#[test]
fn completion_needs_no_busy_report_unless_the_dialect_says_so() {
    struct Plain;
    struct Never;
    impl JobEncoder for Never {
        fn next(&mut self, _: &mut dyn DeviceJob, _: &mut [u8]) -> Result<Emit, EncodeError> {
            Ok(Emit::Done)
        }
    }
    impl StreamDialect for Plain {
        type Frame = ();
        type Encoder = Never;
        fn name(&self) -> &'static str {
            "plain"
        }
        fn capabilities(&self, _: &DeviceIdentity) -> PrinterCapabilities {
            unimplemented!()
        }
        fn status_model(&self, _: &DeviceIdentity) -> StatusModel {
            unimplemented!()
        }
        fn connect_bytes(&self, _: &DeviceIdentity) -> &[u8] {
            &[]
        }
        fn status_request(
            &mut self,
            _: &DeviceIdentity,
            _: JobPhase,
            _: &mut [u8],
        ) -> Option<usize> {
            None
        }
        fn reset_framing(&mut self) {}
        fn frame_status(&mut self, _: &[u8]) -> Framed<()> {
            unimplemented!()
        }
        fn interpret(&mut self, _: &(), _: JobPhase) -> Report {
            unimplemented!()
        }
        fn begin_job(
            &mut self,
            _: &JobHeader<'_>,
            _: &ResolvedMedia,
            _: &JobTicket,
        ) -> Result<Never, DialectError> {
            unimplemented!()
        }
        fn expectations(
            &self,
            _: &JobHeader<'_>,
            _: &ResolvedMedia,
            _: &JobTicket,
        ) -> Expectations {
            unimplemented!()
        }
    }
    assert!(!Plain.completion_needs_busy());
}
