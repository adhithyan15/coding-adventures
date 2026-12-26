//! A scripted QL-800 on the far end of a `MemoryLink`. It reads the bytes with
//! `brother-ql-lang` (not with the encoder under test) and replies as the
//! printer does: printing (06/01), completed (01), receiving (06/00).
#![allow(dead_code, clippy::result_large_err)]

use brother_ql_lang::table::{LIMITS, PRINT, PRINT_FEED, PRINT_INFO, RASTER_LINE, STATUS_REQUEST};
use brother_ql_lang::TABLE;
use brother_ql_raster::*;
use command_stream::stream::{Event, Mode, StreamParser};
use device_link::fake::{LinkEffect, LinkOp, MemoryLink};
use device_link::*;
use fault_plan::FaultPlan;
use mono_clock::{SimClock, Wait};
use print_raster::{Pixel, Raster, RasterLimits, RasterSpec};
use print_session::{Session, SessionConfig};
use printer_dialect::StreamDialect;
use printer_model::testing::ScriptedJob;
use printer_model::*;

pub type Plan = FaultPlan<LinkOp, LinkEffect>;
pub type PrinterPlan = FaultPlan<PrinterOp, PrinterEffect>;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PrinterOp {
    Query,
    Page,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PrinterEffect {
    /// No reply at all.
    Silent,
    /// Bytes that are no status.
    Garbage,
    /// An error reply with these bits.
    Error(u16),
    Cooling,
    /// The "completed" report is lost.
    DropCompleted,
    DuplicateCompleted,
    /// The "receiving" report after completion is lost.
    DropReady,
    TurnedOff,
    /// The printer goes away without a word.
    PowerOff,
}

pub const COVER_OPEN: u16 = 1 << 12;
pub const NO_MEDIA: u16 = 1;

pub struct ScriptedQl {
    pub link: MemoryLink,
    parser: StreamParser,
    pub faults: PrinterPlan,
    /// Persistent conditions.
    pub errors: u16,
    pub width_mm: u8,
    /// What the replies say the model is.
    pub model_code: u8,
    /// Pages the printer put on paper.
    pub printed: u32,
    pub lines: u64,
    pub completions: u32,
    pub queries: u32,
    pub queried_while_printing: bool,
    pub job_started: bool,
    in_page: bool,
    /// The raster lines of each page put on paper.
    pub paper: Vec<Vec<Vec<u8>>>,
    page_lines: Vec<Vec<u8>>,
}

pub fn properties(direction: Direction) -> LinkProperties {
    LinkProperties {
        direction,
        duplex: Duplex::Half,
        delivery: Delivery::Acked,
        epoch: 1,
    }
}

impl ScriptedQl {
    pub fn over(link: MemoryLink) -> Self {
        ScriptedQl {
            link,
            parser: StreamParser::new(&TABLE, Mode::Lenient, LIMITS),
            faults: PrinterPlan::new(),
            errors: 0,
            width_mm: 62,
            model_code: MODEL_QL800,
            printed: 0,
            lines: 0,
            completions: 0,
            queries: 0,
            queried_while_printing: false,
            job_started: false,
            in_page: false,
            paper: Vec::new(),
            page_lines: Vec::new(),
        }
    }

    pub fn new(clock: &SimClock, plan: Plan) -> Self {
        Self::over(MemoryLink::new(
            clock.clone(),
            properties(Direction::Bidirectional),
            plan,
        ))
    }

    fn reply(&mut self, kind: StatusKind, phase: Phase, errors: u16, note: Notification) {
        let mut s = idle_status(self.width_mm);
        s.model_code = self.model_code;
        s.kind = kind;
        s.phase = phase;
        s.errors = ErrorSet(errors);
        s.notification = note;
        if kind == StatusKind::Completed {
            self.completions += 1;
        }
        self.link.push_incoming(&encode_status(&s));
    }

    fn query(&mut self) {
        self.queries += 1;
        self.queried_while_printing |= self.in_page;
        let effect = self.faults.next(PrinterOp::Query);
        let errors = self.errors;
        match effect {
            Some(PrinterEffect::Silent) => {}
            Some(PrinterEffect::Garbage) => self.link.push_incoming(&[0x55; 7]),
            Some(PrinterEffect::Error(bits)) => self.reply(
                StatusKind::Reply,
                Phase::Receiving,
                bits,
                Notification::None,
            ),
            Some(PrinterEffect::PowerOff) => self.link.disconnect(),
            _ => self.reply(
                StatusKind::Reply,
                Phase::Receiving,
                errors,
                Notification::None,
            ),
        }
    }

    fn page(&mut self) {
        self.in_page = false;
        let lines = std::mem::take(&mut self.page_lines);
        use Notification::{CoolingFinished, CoolingStarted, None as Quiet};
        use Phase::{Printing, Receiving};
        use StatusKind as K;
        let effect = self.faults.next(PrinterOp::Page);
        match effect {
            Some(PrinterEffect::Error(bits)) => {
                return self.reply(K::Error, Receiving, bits, Quiet)
            }
            Some(PrinterEffect::PowerOff) => return self.link.disconnect(),
            Some(PrinterEffect::TurnedOff) => return self.reply(K::TurnedOff, Receiving, 0, Quiet),
            _ => {}
        }
        self.printed += 1;
        self.paper.push(lines);
        if effect == Some(PrinterEffect::Silent) {
            return;
        }
        if effect == Some(PrinterEffect::Garbage) {
            return self.link.push_incoming(&[0x55; 7]);
        }
        self.reply(K::PhaseChange, Printing, 0, Quiet);
        if effect == Some(PrinterEffect::Cooling) {
            self.reply(K::Notification, Printing, 0, CoolingStarted);
            self.reply(K::Notification, Printing, 0, CoolingFinished);
        }
        if effect != Some(PrinterEffect::DropCompleted) {
            self.reply(K::Completed, Printing, 0, Quiet);
        }
        if effect == Some(PrinterEffect::DuplicateCompleted) {
            self.reply(K::Completed, Printing, 0, Quiet);
        }
        if effect != Some(PrinterEffect::DropReady) {
            self.reply(K::PhaseChange, Receiving, 0, Quiet);
        }
    }

    fn consume(&mut self, from: usize) {
        let bytes = self.link.written()[from..].to_vec();
        let mut seen = Vec::new();
        let _: Result<(), command_stream::Error> = self.parser.push(&bytes, &mut |event| {
            if let Event::Command(node) = event {
                seen.push((node.id, node.payload.to_vec()));
            }
            Ok(())
        });
        for (id, payload) in seen {
            match id {
                STATUS_REQUEST => self.query(),
                PRINT_INFO => {
                    self.in_page = true;
                    self.job_started = true;
                }
                RASTER_LINE => {
                    self.lines += 1;
                    self.page_lines.push(payload);
                }
                PRINT | PRINT_FEED => self.page(),
                _ => {}
            }
        }
    }
}

impl ByteLink for ScriptedQl {
    fn write(&mut self, data: &[u8], wait: Wait) -> Result<(), WriteError> {
        let from = self.link.written().len();
        let result = self.link.write(data, wait);
        self.consume(from);
        result
    }
    fn read(&mut self, buf: &mut [u8], wait: Wait) -> Result<usize, LinkError> {
        self.link.read(buf, wait)
    }
    fn properties(&self) -> LinkProperties {
        self.link.properties()
    }
    fn close(&mut self) -> Result<(), LinkError> {
        self.link.close()
    }
}

pub fn identity() -> DeviceIdentity {
    DeviceIdentity::new(DeviceAddress::Usb {
        bus_path: BoundedText::cut("1-1"),
    })
}

/// Small chunks, so that a job takes several writes.
pub fn config() -> SessionConfig {
    SessionConfig {
        chunk_bytes: 4096,
        max_polls: 200,
        ..SessionConfig::default()
    }
}

pub type Ql<L> = Session<Ql800, L, SimClock, SimClock, QlGate>;

pub fn session<L: ByteLink>(link: L, clock: &SimClock) -> Ql<L> {
    Session::new(
        Ql800::new(ModelLimits::QL_800),
        link,
        identity(),
        clock.clone(),
        clock.clone(),
        QlGate {
            model: ModelLimits::QL_800,
        },
        config(),
    )
    .unwrap()
}

pub fn page(seed: u8, width: u32, height: u32) -> Raster {
    let mut p = Raster::new(RasterSpec::mono(width, height, 300), RasterLimits::DEFAULT).unwrap();
    p.fill_rect(
        i64::from(seed % 16),
        i64::from(seed % 7),
        u64::from(seed % 50) + 1,
        u64::from(seed % 90) + 1,
        Pixel::Mono(true),
    )
    .unwrap();
    p
}

pub fn job(pages: u32) -> ScriptedJob {
    ScriptedJob::new(
        JobTag::new("job-1").unwrap(),
        (0..pages).map(|i| page(i as u8 + 3, 696, 200)).collect(),
    )
}

pub fn ticket(copies: u16) -> JobTicket {
    JobTicket {
        copies,
        ..JobTicket::default()
    }
}

/// The job bytes the dialect would send for `pages` pages, one copy.
pub fn canonical(pages: u32) -> Vec<u8> {
    let mut j = job(pages);
    let specs: Vec<RasterSpec> = (0..pages)
        .map(|_| RasterSpec::mono(696, 200, 300))
        .collect();
    let tag = *j.tag();
    let header = printer_dialect::JobHeader {
        tag: &tag,
        page_count: pages,
        page_specs: &specs,
    };
    let dialect = Ql800::new(ModelLimits::QL_800);
    let media = dialect
        .capabilities(&identity())
        .media
        .resolved
        .into_iter()
        .find(|r| Some(&r.media) == media_continuous(62, &ModelLimits::QL_800).as_ref())
        .unwrap();
    let mut encoder = Ql800::new(ModelLimits::QL_800)
        .begin_job(&header, &media, &ticket(1))
        .unwrap();
    printer_dialect::testing::drain_encoder(&mut encoder, &mut j, &[4096]).unwrap()
}

/// The status request the session sends first.
pub const QUERY_BYTES: usize = 405;

/// More steps than any job may take under [`config`].
pub const STEP_BOUND: u32 = 5_000;

/// Starts and steps a job to its end. `Err` is a refused start; a job that
/// does not end in [`STEP_BOUND`] steps gives `Ok(None)`.
pub fn run(
    device: &mut dyn PrintDevice,
    job: &mut ScriptedJob,
    ticket: &JobTicket,
) -> Result<Option<JobOutcome>, StartError> {
    device.start(job, ticket, Wait::NoWait)?;
    for _ in 0..STEP_BOUND {
        if let Step::Finished(outcome) = device.step(job, Wait::NoWait) {
            return Ok(Some(outcome));
        }
    }
    Ok(None)
}
