//! The numbered properties of PRN04 (with LG-P3 of PRN26 and DI-P2, DI-P5 of
//! PRN03). Each passes on the code as built and is shown to fail when its one
//! defect (`flaws.rs`) is switched on in the real encoder or dialect.

use std::vec;
use std::vec::Vec;

use brother_ql_lang::{DecodedEvent, DecodedPage, QlDecoder};
use coding_adventures_test_bootstrap::pbt::{check_property, PbtOptions};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use coding_adventures_test_bootstrap::verdict::Verdict;
use command_stream::validate::JobValidator;
use print_media::ResolvedMedia;
use print_raster::{Pixel, Raster, RasterLimits, RasterSpec};
use printer_dialect::{
    Emit, EncodeError, JobEncoder, JobHeader, JobPhase, StreamDialect, ValidatorFactory, MIN_CHUNK,
};
use printer_model::testing::ScriptedJob;
use printer_model::{
    CutChoice, DeviceAddress, DeviceIdentity, DeviceJob, JobSourceError, JobTag, JobTicket,
    PageData, Quality,
};

use crate::flaws::{with_flaws, Flaws};
use crate::{
    encode_status, idle_status, parse_status, to_printer_status, ErrorSet, ModelLimits, Ql800,
    QlEncoder, QlGate, QlStatus,
};

const MODEL: ModelLimits = ModelLimits::QL_800;

/// PRN04's table, written out again: width mm, right pins, print pins.
const TAPES: [(u8, u32, u32); 6] = [
    (12, 29, 106),
    (29, 6, 306),
    (38, 12, 413),
    (50, 12, 554),
    (54, 0, 590),
    (62, 12, 696),
];

fn check<T>(cases: usize, gen: fn(&mut SplitMix64) -> T, prop: fn(&T) -> bool) -> Verdict
where
    T: std::fmt::Debug + Clone + 'static + std::panic::RefUnwindSafe,
{
    let options = PbtOptions {
        num_tests: cases,
        max_retries: 100,
        max_shrink_steps: 20,
        is_ci: true,
    };
    check_property(
        0x0D10_0004,
        &options,
        |rng| Ok(gen(rng)),
        prop,
        |v, _| (v, 0),
    )
}

/// The property holds for the code as built, and is falsified once the one
/// named defect is switched on.
fn holds_and_kills<T>(gen: fn(&mut SplitMix64) -> T, prop: fn(&T) -> bool, defect: Flaws)
where
    T: std::fmt::Debug + Clone + 'static + std::panic::RefUnwindSafe,
{
    let sound = check(40, gen, prop);
    assert!(matches!(sound, Verdict::Pass), "{sound:?}");
    let killed = with_flaws(defect, || check(40, gen, prop));
    assert!(!matches!(killed, Verdict::Pass), "{defect:?} survived");
}

fn on(set: fn(&mut Flaws)) -> Flaws {
    let mut flaws = Flaws::default();
    set(&mut flaws);
    flaws
}

// ── building jobs ───────────────────────────────────────────────────────────

#[derive(Clone, Debug)]
struct Case {
    seed: u64,
    /// Index into [`TAPES`].
    tape: usize,
    sizes: Vec<(u32, u32)>,
    copies: u16,
    cut: bool,
    high: bool,
    margin: u16,
    buffers: Vec<usize>,
}

fn case(rng: &mut SplitMix64) -> Case {
    let tape = rng.bounded(6) as usize;
    let pins = TAPES[tape].2;
    // Often the full width: it reaches the last pin.
    let width = |rng: &mut SplitMix64| match rng.bounded(3) {
        0 => pins,
        _ => 1 + rng.bounded(u64::from(pins)) as u32,
    };
    Case {
        seed: rng.next_u64(),
        tape,
        sizes: (0..1 + rng.bounded(3))
            .map(|_| (width(rng), 1 + rng.bounded(200) as u32))
            .collect(),
        copies: 1 + rng.bounded(3) as u16,
        cut: rng.bounded(2) == 0,
        high: rng.bounded(2) == 0,
        margin: match rng.bounded(4) {
            0 => 35,
            1 => 1500,
            _ => 36 + rng.bounded(1464) as u16,
        },
        buffers: (0..1 + rng.bounded(4))
            .map(|_| MIN_CHUNK + rng.bounded(3000) as usize)
            .collect(),
    }
}

fn blank(width: u32, height: u32) -> Raster {
    Raster::new(RasterSpec::mono(width, height, 300), RasterLimits::DEFAULT).unwrap()
}

fn identity() -> DeviceIdentity {
    DeviceIdentity::new(DeviceAddress::Usb {
        bus_path: printer_model::BoundedText::cut("1"),
    })
}

/// The medium of this print width and feed margin, as the dialect publishes it.
fn media(pins: u32, margin: u16) -> ResolvedMedia {
    let mut dialect = Ql800::new(MODEL);
    dialect.feed_margin_dots = margin;
    let all = dialect.capabilities(&identity()).media.resolved;
    all.into_iter()
        .find(|m| m.printable_width_px == pins)
        .unwrap()
}

fn job(pages: Vec<Raster>) -> ScriptedJob {
    ScriptedJob::new(JobTag::new("t").unwrap(), pages)
}

impl Case {
    /// Width mm, right pins, print pins of this job's tape.
    fn tape(&self) -> (u8, u32, u32) {
        TAPES[self.tape]
    }

    /// The job as PRN04 spells it, byte by byte, sharing nothing with the
    /// encoder.
    fn expected(&self) -> Vec<u8> {
        let (width_mm, right, pins) = self.tape();
        let pages = self.pages();
        let total = pages.len() * usize::from(self.copies);
        let mut want = vec![0u8; 400];
        want.extend([0x1B, 0x40]);
        for (i, page) in pages.iter().cycle().take(total).enumerate() {
            let s = page.spec();
            let lines = s.height.max(150);
            let n1 = if self.high { 0xC6 } else { 0x86 };
            want.extend([0x1B, 0x69, 0x61, 0x01]);
            want.extend([0x1B, 0x69, 0x7A, n1, 0x0A, width_mm, 0x00]);
            want.extend(lines.to_le_bytes());
            want.extend([u8::from(i > 0), 0x00]);
            want.extend([0x1B, 0x69, 0x4D, if self.cut { 0x40 } else { 0x00 }]);
            if self.cut {
                want.extend([0x1B, 0x69, 0x41, 0x01]);
            }
            want.extend([0x1B, 0x69, 0x4B, if self.cut { 0x08 } else { 0x00 }]);
            want.extend([0x1B, 0x69, 0x64]);
            want.extend(self.margin.to_le_bytes());
            for y in 0..lines {
                let mut line = [0u8; 90];
                for x in 0..s.width {
                    if page.get(x, y) == Some(Pixel::Mono(true)) {
                        let bit = right + pins - 1 - x;
                        line[(bit / 8) as usize] |= 0x80 >> (bit % 8);
                    }
                }
                want.extend([0x67, 0x00, 0x5A]);
                want.extend(line);
            }
            want.push(if i + 1 == total { 0x1A } else { 0x0C });
        }
        want
    }

    /// Scattered dots, and one in the top left corner of every page.
    fn pages(&self) -> Vec<Raster> {
        let mut rng = SplitMix64::new(self.seed);
        self.sizes
            .iter()
            .map(|&(w, h)| {
                let mut page = blank(w, h);
                page.set(0, 0, Pixel::Mono(true)).unwrap();
                for _ in 0..24 {
                    let x = rng.bounded(u64::from(w)) as i64;
                    let y = rng.bounded(u64::from(h)) as i64;
                    page.set(x, y, Pixel::Mono(true)).unwrap();
                }
                page
            })
            .collect()
    }

    fn ticket(&self) -> JobTicket {
        let mut ticket = JobTicket {
            copies: self.copies,
            quality: match self.high {
                true => Quality::High,
                false => Quality::Standard,
            },
            ..JobTicket::default()
        };
        if !self.cut {
            ticket.finishing.cut = CutChoice::None;
        }
        ticket
    }

    /// The encoder of this job and what the dialect expects of it. The margin
    /// comes from the medium, not from the dialect's own field.
    fn begin(&self) -> (QlEncoder, printer_dialect::Expectations) {
        let pages = self.pages();
        let specs: Vec<RasterSpec> = pages.iter().map(Raster::spec).collect();
        let j = job(pages);
        let header = JobHeader {
            tag: j.tag(),
            page_count: specs.len() as u32,
            page_specs: &specs,
        };
        let mut dialect = Ql800::new(MODEL);
        let (media, ticket) = (media(self.tape().2, self.margin), self.ticket());
        let encoder = dialect.begin_job(&header, &media, &ticket).unwrap();
        (encoder, dialect.expectations(&header, &media, &ticket))
    }

    /// The whole job, or `None` if the encoder stopped.
    fn bytes(&self, sizes: &[usize]) -> Option<Vec<u8>> {
        let (mut encoder, _) = self.begin();
        let mut source = job(self.pages());
        let mut all = Vec::new();
        for call in 0..10_000 {
            let mut out = vec![0; sizes[call % sizes.len()]];
            match encoder.next(&mut source, &mut out).ok()? {
                Emit::Bytes { len, .. } => all.extend_from_slice(&out[..len]),
                Emit::Done => return Some(all),
            }
        }
        None
    }

    /// What a printer makes of the job, by `brother-ql-lang`'s decoder.
    fn printed(&self) -> Option<Vec<DecodedPage>> {
        let mut printer = QlDecoder::new(MODEL);
        let events = printer.push(&self.bytes(&[4096])?).ok()?;
        printer.finish().ok()?;
        Some(
            events
                .into_iter()
                .filter_map(|e| match e {
                    DecodedEvent::Page(page) => Some(page),
                    _ => None,
                })
                .collect(),
        )
    }
}

// ── the job ─────────────────────────────────────────────────────────────────

/// QL-P1: the printer makes of the job each page, padded to the tape and to the
/// fewest lines, once per copy. The defect does not mirror the columns.
#[test]
fn ql_p1_the_decoded_job_is_the_intended_image() {
    fn prop(c: &Case) -> bool {
        let pages = c.pages();
        let pins = c.tape().2;
        let Some(printed) = c.printed() else {
            return false;
        };
        printed.len() == pages.len() * usize::from(c.copies)
            && printed.iter().zip(pages.iter().cycle()).all(|(got, page)| {
                let s = page.spec();
                got.height() == s.height.max(150) as usize
                    && got.width() == pins as usize
                    && (0..got.height() as u32).all(|y| {
                        (0..pins).all(|x| {
                            got.dot(x as usize, y as usize)
                                == (page.get(x, y) == Some(Pixel::Mono(true)))
                        })
                    })
            })
    }
    holds_and_kills(case, prop, on(|f| f.columns_unmirrored = true));
}

/// QL-P2 (DI-P1): the bytes do not depend on the buffer sizes. The defect loses
/// a row where a buffer fills.
#[test]
fn ql_p2_buffer_sizes_do_not_matter() {
    fn prop(c: &Case) -> bool {
        let whole = c.bytes(&[1 << 20]);
        whole.is_some() && c.bytes(&c.buffers) == whole
    }
    holds_and_kills(case, prop, on(|f| f.row_lost_at_boundary = true));
}

/// Each raster line of a job, found by walking the fixed layout.
fn lines(c: &Case) -> Option<Vec<[u8; 90]>> {
    let printed = c.printed()?;
    let all = printed.iter().flat_map(|p| p.lines.chunks(90));
    all.map(|line| <[u8; 90]>::try_from(line).ok()).collect()
}

/// QL-P3: every line is 90 bytes with the pins off each side of the tape
/// white. The defect inks one.
#[test]
fn ql_p3_margin_pins_stay_white() {
    fn prop(c: &Case) -> bool {
        let (_, right, pins) = c.tape();
        lines(c).is_some_and(|lines| {
            lines.iter().all(|line| {
                (0..720u32).all(|pin| {
                    let inked = line[(pin / 8) as usize] & (0x80 >> (pin % 8)) != 0;
                    !inked || (right..right + pins).contains(&pin)
                })
            })
        })
    }
    // The defect inks pin 0, which only the 54 mm tape's 0 right pins and no
    // other leave outside the print area.
    fn inset(rng: &mut SplitMix64) -> Case {
        let mut c = case(rng);
        if TAPES[c.tape].1 == 0 {
            c.tape = 5;
        }
        c
    }
    holds_and_kills(inset, prop, on(|f| f.margin_pin_inked = true));
}

/// QL-P14: on every tape, quality, cut choice and margin the job is exactly the
/// bytes of PRN04. The defect never flags high quality.
#[test]
fn ql_p14_the_job_is_byte_for_byte_the_specified_one() {
    fn prop(c: &Case) -> bool {
        c.bytes(&c.buffers) == Some(c.expected())
    }
    holds_and_kills(case, prop, on(|f| f.quality_unflagged = true));
}

/// QL-P4: the declared line count is the lines sent (a printer refuses any
/// other). The defect declares the page height, not the padded one.
#[test]
fn ql_p4_the_declared_count_is_the_lines_sent() {
    fn prop(c: &Case) -> bool {
        c.printed().is_some()
    }
    holds_and_kills(case, prop, on(|f| f.declared_unpadded = true));
}

/// QL-P7: the first page says so, and only the final output page ends the job.
/// The defect ends every copy.
#[test]
fn ql_p7_one_final_page() {
    fn prop(c: &Case) -> bool {
        let want = c.sizes.len() * usize::from(c.copies);
        c.printed().is_some_and(|p| {
            p.len() == want
                && p.iter().enumerate().all(|(i, page)| {
                    page.first_page == (i == 0) && page.last_page == (i + 1 == want)
                })
        })
    }
    fn several(rng: &mut SplitMix64) -> Case {
        Case {
            copies: 2 + rng.bounded(2) as u16,
            ..case(rng)
        }
    }
    holds_and_kills(several, prop, on(|f| f.every_copy_ends_the_job = true));
}

/// LG-P3 (PRN26): every job the dialect accepts passes strict validation, fed
/// as the encoder chunks it. The defect pads one line short, so encoder and
/// validator disagree.
#[test]
fn lg_p3_every_job_passes_strict_validation() {
    fn prop(c: &Case) -> bool {
        let (mut encoder, expect) = c.begin();
        let gate = QlGate { model: MODEL };
        let Ok(mut validator) = gate.for_job(&expect) else {
            return false;
        };
        let mut source = job(c.pages());
        let mut out = vec![0; c.buffers[0]];
        loop {
            match encoder.next(&mut source, &mut out) {
                Ok(Emit::Bytes { len, .. }) => {
                    if validator.push(&out[..len]).is_err() {
                        return false;
                    }
                }
                Ok(Emit::Done) => return validator.finish().is_ok(),
                Err(_) => return false,
            }
        }
    }
    // Short pages, so that every job is padded.
    fn short(rng: &mut SplitMix64) -> Case {
        let mut c = case(rng);
        let width = 1 + rng.bounded(u64::from(c.tape().2)) as u32;
        c.sizes = vec![(width, 1 + rng.bounded(149) as u32)];
        c
    }
    holds_and_kills(short, prop, on(|f| f.pads_one_short = true));
}

// ── a source that goes wrong ────────────────────────────────────────────────

/// What the source does to one page.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Fault {
    OpenFails,
    /// The row cannot be read; a later read would go on.
    RowFails(u32),
    /// The source ends at this row.
    Short(u32),
    /// One row more than declared.
    Spare,
}

struct Faulty {
    pages: Vec<Raster>,
    page: u32,
    fault: Fault,
    /// Openings of that page still to go well (the earlier copies).
    sound: u32,
    tag: JobTag,
}

impl DeviceJob for Faulty {
    fn tag(&self) -> &JobTag {
        &self.tag
    }
    fn page_count(&self) -> u32 {
        self.pages.len() as u32
    }
    fn open_page(&mut self, index: u32) -> Result<PageData, JobSourceError> {
        let page = self.pages[index as usize].clone();
        let mut fault = None;
        if index == self.page {
            match self.sound.checked_sub(1) {
                Some(left) => self.sound = left,
                None => fault = Some(self.fault),
            }
        }
        if fault == Some(Fault::OpenFails) {
            return Err(JobSourceError::Unavailable);
        }
        Ok(PageData::Rows(std::boxed::Box::new(Rows {
            page,
            fault,
            at: 0,
        })))
    }
}

struct Rows {
    page: Raster,
    fault: Option<Fault>,
    at: u32,
}

impl print_raster::RowSource for Rows {
    fn spec(&self) -> RasterSpec {
        self.page.spec()
    }
    fn next_row(&mut self, out: &mut [u8]) -> Result<bool, print_raster::RasterError> {
        let height = self.page.spec().height;
        if self.fault == Some(Fault::RowFails(self.at)) {
            self.fault = None;
            return Err(print_raster::RasterError::AllocationFailed);
        }
        let ends = match self.fault {
            Some(Fault::Short(at)) => at,
            Some(Fault::Spare) => height + 1,
            _ => height,
        };
        if self.at >= ends {
            return Ok(false);
        }
        if let Some(row) = self.page.row(self.at.min(height - 1)) {
            out[..row.len()].copy_from_slice(row);
        }
        self.at += 1;
        Ok(true)
    }
}

#[derive(Clone, Debug)]
struct Broken {
    case: Case,
    page: u32,
    fault: Fault,
}

fn broken(rng: &mut SplitMix64) -> Broken {
    let mut c = case(rng);
    c.sizes = (0..2)
        .map(|_| (8 + rng.bounded(100) as u32, 8 + rng.bounded(190) as u32))
        .collect();
    let page = rng.bounded(2) as u32;
    let height = c.sizes[page as usize].1;
    let row = rng.bounded(u64::from(height)) as u32;
    let fault = match rng.bounded(3) {
        0 => Fault::OpenFails,
        1 => Fault::RowFails(row),
        _ => Fault::Short(row),
    };
    Broken {
        case: c,
        page,
        fault,
    }
}

impl Broken {
    /// Runs the job to its first error, then asks `again` times. `None` unless
    /// every one of those was that same error and the faulty page was never
    /// ended.
    fn run(&self) -> Option<EncodeError> {
        let (mut encoder, _) = self.case.begin();
        let mut source = Faulty {
            pages: self.case.pages(),
            page: self.page,
            fault: self.fault,
            sound: u32::from(self.case.copies) - 1,
            tag: JobTag::new("t").unwrap(),
        };
        let mut out = vec![0; MIN_CHUNK];
        let mut ended = 0;
        let first = loop {
            match encoder.next(&mut source, &mut out) {
                Ok(Emit::Bytes { boundary, .. }) => {
                    let done = matches!(
                        boundary,
                        printer_dialect::Boundary::PageEnd { page, .. } if page == self.page
                    );
                    ended += u16::from(done);
                }
                Ok(Emit::Done) => return None,
                Err(e) => break e,
            }
        };
        // Sound from here on: an encoder that went on would now succeed.
        source.sound = u32::MAX;
        let held = (0..16).all(|_| encoder.next(&mut source, &mut out) == Err(first));
        (held && ended < self.case.copies).then_some(first)
    }
}

/// QL-P8 (DI-P6): after a page that will not open, loses a row or ends early,
/// the encoder stays failed with that error and never ends the page. The defect
/// forgets the failure.
#[test]
fn ql_p8_a_failed_encoder_stays_failed() {
    fn prop(b: &Broken) -> bool {
        b.run().is_some()
    }
    holds_and_kills(broken, prop, on(|f| f.failure_forgotten = true));
}

/// QL-P9: a source with rows left over is not the accepted page, and is never
/// ended. The defect cuts it short.
#[test]
fn ql_p9_spare_rows_stop_the_job() {
    fn spare(rng: &mut SplitMix64) -> Broken {
        Broken {
            fault: Fault::Spare,
            ..broken(rng)
        }
    }
    fn prop(b: &Broken) -> bool {
        b.run() == Some(EncodeError::SpecChanged)
    }
    holds_and_kills(spare, prop, on(|f| f.leftover_rows_ignored = true));
}

// ── what is refused, and what is claimed ────────────────────────────────────

/// QL-P10: the job's feed margin is the medium's. The defect uses the
/// dialect's own.
#[test]
fn ql_p10_the_margin_is_the_medium_s() {
    fn prop(c: &Case) -> bool {
        // `ESC i d`, the two margin bytes, after the preamble and settings.
        c.bytes(&[4096]).is_some_and(|bytes| {
            let [lo, hi] = c.margin.to_le_bytes();
            bytes.windows(5).any(|w| w == [0x1B, 0x69, 0x64, lo, hi])
        })
    }
    holds_and_kills(case, prop, on(|f| f.media_margin_ignored = true));
}

/// QL-P11: more pages times copies than the model takes are refused before a
/// byte. The defect accepts them.
#[test]
fn ql_p11_the_page_cap_is_checked_up_front() {
    fn prop(input: &(u32, u16)) -> bool {
        let (pages, copies) = *input;
        let specs = vec![RasterSpec::mono(8, 8, 300); pages as usize];
        let tag = JobTag::new("t").unwrap();
        let header = JobHeader {
            tag: &tag,
            page_count: pages,
            page_specs: &specs,
        };
        let ticket = JobTicket {
            copies,
            ..JobTicket::default()
        };
        let got = Ql800::new(MODEL).begin_job(&header, &media(696, 35), &ticket);
        got.is_ok() == (pages * u32::from(copies) <= MODEL.max_pages)
    }
    fn some(rng: &mut SplitMix64) -> (u32, u16) {
        (1 + rng.bounded(8) as u32, 1 + rng.bounded(999) as u16)
    }
    holds_and_kills(some, prop, on(|f| f.page_cap_ignored = true));
}

/// QL-P12: the second opinion holds the job to the expected line count. The
/// defect does not count.
#[test]
fn ql_p12_the_gate_counts_lines() {
    fn prop(c: &Case) -> bool {
        let (_, expect) = c.begin();
        let Some(bytes) = c.bytes(&[4096]) else {
            return false;
        };
        let gate = QlGate { model: MODEL };
        let accepts = |lines| {
            let mut expect = expect;
            expect.raster_lines = lines;
            gate.for_job(&expect)
                .is_ok_and(|mut v| v.push(&bytes).is_ok() && v.finish().is_ok())
        };
        accepts(expect.raster_lines) && !accepts(expect.raster_lines.map(|n| n + 1))
    }
    holds_and_kills(case, prop, on(|f| f.gate_ignores_lines = true));
}

/// QL-P13: the dialect never says what is loaded. The defect reads it off the
/// chosen medium.
#[test]
fn ql_p13_only_the_device_says_what_is_loaded() {
    fn prop(c: &Case) -> bool {
        c.begin().1.loaded_width_mm.is_none()
    }
    holds_and_kills(case, prop, on(|f| f.width_claimed = true));
}

// ── replies ─────────────────────────────────────────────────────────────────

fn status(rng: &mut SplitMix64) -> Vec<u8> {
    let mut raw: Vec<u8> = (0..32).map(|_| rng.bounded(256) as u8).collect();
    raw[..3].copy_from_slice(&[0x80, 0x20, 0x42]);
    raw
}

/// QL-P5: `parse_status(encode_status(s)) == s`. The defect swaps the error
/// bytes.
#[test]
fn ql_p5_status_round_trips() {
    #[allow(clippy::ptr_arg)]
    fn prop(raw: &Vec<u8>) -> bool {
        let status = parse_status(raw).unwrap();
        parse_status(&encode_status(&status)) == Ok(status)
    }
    holds_and_kills(status, prop, on(|f| f.error_bytes_swapped = true));
}

/// QL-P6: every one of the 65,535 non-zero error values survives the codec and
/// leaves the printer not ready. Exhaustive. The defect masks the bits the
/// reference calls unused.
#[test]
fn ql_p6_every_error_value_stops() {
    fn lost() -> Option<u16> {
        (1..=u16::MAX).find(|&bits| {
            let mut s = idle_status(62);
            s.errors = ErrorSet(bits);
            let parsed = parse_status(&encode_status(&s)).unwrap();
            parsed.errors.0 != bits || to_printer_status(&parsed, &MODEL).is_ready()
        })
    }
    assert_eq!(lost(), None);
    assert!(with_flaws(on(|f| f.unused_bits_masked = true), lost).is_some());
}

/// DI-P2: any chunking of a reply stream gives the same frames. The defect
/// throws away a partial one.
#[test]
fn di_p2_chunking_does_not_change_frames() {
    fn stream(rng: &mut SplitMix64) -> (Vec<u8>, usize) {
        let mut all = Vec::new();
        for _ in 0..1 + rng.bounded(4) {
            if rng.bounded(3) == 0 {
                all.push(rng.bounded(128) as u8);
            }
            all.extend(status(rng));
        }
        (all, 1 + rng.bounded(31) as usize)
    }
    fn frames(stream: &[u8], chunk: usize) -> Vec<QlStatus> {
        let mut dialect = Ql800::new(MODEL);
        let (mut held, mut out) = (Vec::new(), Vec::new());
        for piece in stream.chunks(chunk) {
            held.extend_from_slice(piece);
            loop {
                let framed = dialect.frame_status(&held);
                out.extend(framed.frame.and_then(Result::ok));
                if framed.consumed == 0 {
                    break;
                }
                held.drain(..framed.consumed);
            }
        }
        out
    }
    fn prop(input: &(Vec<u8>, usize)) -> bool {
        frames(&input.0, input.1) == frames(&input.0, input.0.len())
    }
    holds_and_kills(stream, prop, on(|f| f.whole_frame_per_read = true));
}

/// DI-P5: one query per round, and none while printing. The defect asks in any
/// phase.
#[test]
fn di_p5_no_query_while_printing() {
    fn prop(n: &u64) -> bool {
        let phase = match n {
            0 => JobPhase::Idle,
            1 => JobPhase::Preflight,
            2 => JobPhase::Sending { page: 0 },
            _ => JobPhase::Awaiting {
                page: 0,
                final_page: true,
            },
        };
        let mut dialect = Ql800::new(MODEL);
        let mut out = [0; 512];
        let asked = dialect.status_request(&identity(), phase, &mut out);
        asked.is_some() == (*n < 2)
            && dialect
                .status_request(&identity(), phase, &mut out)
                .is_none()
    }
    holds_and_kills(
        |rng| rng.bounded(4),
        prop,
        on(|f| f.asks_in_any_phase = true),
    );
}
