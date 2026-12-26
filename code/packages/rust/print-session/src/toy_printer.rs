//! A simulated toy printer on the far end of a `MemoryLink`, and a session on
//! it. It reads the job with the command reader of the toy language and can be
//! told how to treat each query and each page.
#![allow(dead_code, clippy::result_large_err)]

use std::collections::VecDeque;
use std::vec::Vec;

use device_link::fake::MemoryLink;
use device_link::*;
use mono_clock::{SimClock, Wait};
use print_raster::{Pixel, Raster, RasterLimits, RasterSpec};
use print_session::{Session, SessionConfig};
use printer_dialect::testing::toy::*;
use printer_model::testing::ScriptedJob;
use printer_model::*;

/// What the printer does with one status query.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Query {
    Ok,
    Silent,
    Garbage,
    Errors(u8),
    OtherModel,
    OtherWidth,
    PowerOff,
}

/// What the printer does with one page it was sent.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Ok,
    /// Prints, says nothing.
    Silent,
    /// Prints, answers with bytes that are no reply.
    Garbage,
    Cooling,
    Duplicate,
    DropReady,
    /// Refuses the page with these error bits.
    Errors(u8),
    Hold,
    Lost,
    /// The cable comes out.
    Unplug,
}

pub struct ToyPrinter {
    pub link: MemoryLink,
    pub completion: Completion,
    pub queries: VecDeque<Query>,
    pub pages: VecDeque<Page>,
    /// A standing condition, reported to every query and page.
    pub errors: u8,
    /// Pull the cable after this many rows, counting all pages.
    pub unplug_after_rows: Option<u32>,
    /// Pages put on paper, as their rows.
    pub paper: Vec<Vec<Vec<u8>>>,
    pub job_started: bool,
    rows: Vec<Vec<u8>>,
    row_count: u32,
    held: Vec<u8>,
}

impl ToyPrinter {
    pub fn new(clock: &SimClock, direction: Direction, completion: Completion) -> Self {
        let properties = LinkProperties {
            direction,
            duplex: Duplex::Half,
            delivery: Delivery::Acked,
            epoch: 1,
        };
        ToyPrinter {
            link: MemoryLink::new(clock.clone(), properties, Default::default()),
            completion,
            queries: VecDeque::new(),
            pages: VecDeque::new(),
            errors: 0,
            unplug_after_rows: None,
            paper: Vec::new(),
            job_started: false,
            rows: Vec::new(),
            row_count: 0,
            held: Vec::new(),
        }
    }

    pub fn printed(&self) -> u32 {
        self.paper.len() as u32
    }

    fn reply(&mut self, event: u8, errors: u8) {
        self.link
            .push_incoming(&toy_reply(TOY_MODEL, event, errors, TOY_WIDTH_MM));
    }

    fn query(&mut self) {
        let errors = self.errors;
        match self.queries.pop_front().unwrap_or(Query::Ok) {
            Query::Ok => self.reply(event::CONTINUE, errors),
            Query::Silent => {}
            Query::Garbage => self.link.push_incoming(&[0x55; 9]),
            Query::Errors(bits) => self.reply(event::CONTINUE, bits),
            Query::OtherModel => self.link.push_incoming(&toy_reply(
                TOY_MODEL + 1,
                event::CONTINUE,
                errors,
                TOY_WIDTH_MM,
            )),
            Query::OtherWidth => {
                self.link
                    .push_incoming(&toy_reply(TOY_MODEL, event::CONTINUE, errors, 25))
            }
            Query::PowerOff => self.link.disconnect(),
        }
    }

    fn put_on_paper(&mut self) {
        let rows = std::mem::take(&mut self.rows);
        let next = self.pages.pop_front().unwrap_or(Page::Ok);
        let next = match self.errors {
            0 => next,
            bits => Page::Errors(bits),
        };
        match next {
            Page::Errors(bits) => return self.reply(event::ERROR, bits),
            Page::Hold => return self.reply(event::HOLD, 0),
            Page::Lost => return self.reply(event::LOST, 0),
            Page::Unplug => return self.link.disconnect(),
            _ => {}
        }
        self.paper.push(rows);
        // A printer that does not report completion says nothing at all.
        if self.completion != Completion::Reported {
            return;
        }
        match next {
            Page::Silent => return,
            Page::Garbage => return self.link.push_incoming(&[0x55; 9]),
            _ => {}
        }
        self.reply(event::BUSY, 0);
        if next == Page::Cooling {
            self.reply(event::EXTEND, COOLING);
        }
        self.reply(event::PAGE_DONE, 0);
        if next == Page::Duplicate {
            self.reply(event::PAGE_DONE, 0);
        }
        if next != Page::DropReady {
            self.reply(event::READY, 0);
        }
    }

    fn consume(&mut self, from: usize) {
        self.held.extend_from_slice(&self.link.written()[from..]);
        loop {
            let Ok(Some(ToyCommand { op, payload, len })) = toy_command(&self.held) else {
                return;
            };
            let payload = payload.to_vec();
            self.held.drain(..len);
            match op {
                b'Q' => self.query(),
                b'J' => self.job_started = true,
                b'R' => {
                    self.rows.push(payload);
                    self.row_count += 1;
                    if self.unplug_after_rows == Some(self.row_count) {
                        self.link.disconnect();
                        return;
                    }
                }
                b'E' => self.put_on_paper(),
                _ => {}
            }
        }
    }
}

impl ByteLink for ToyPrinter {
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

pub type Toy = Session<ToyDialect, ToyPrinter, SimClock, SimClock, ToyGate>;

pub fn identity() -> DeviceIdentity {
    DeviceIdentity::new(DeviceAddress::Usb {
        bus_path: BoundedText::cut("2-1"),
    })
}

pub fn status_model(completion: Completion) -> StatusModel {
    StatusModel {
        completion,
        ..ToyDialect::REPORTED
    }
}

pub fn session(printer: ToyPrinter, clock: &SimClock) -> Toy {
    let model = status_model(printer.completion);
    let config = SessionConfig {
        chunk_bytes: 512,
        max_polls: 100,
        ..SessionConfig::default()
    };
    Session::new(
        ToyDialect::new(model),
        printer,
        identity(),
        clock.clone(),
        clock.clone(),
        ToyGate,
        config,
    )
    .unwrap()
}

pub fn fresh(clock: &SimClock, completion: Completion) -> Toy {
    session(
        ToyPrinter::new(clock, Direction::Bidirectional, completion),
        clock,
    )
}

pub const HEIGHT: u32 = 40;

pub fn page(seed: u32) -> Raster {
    let mut p = Raster::new(
        RasterSpec::mono(TOY_WIDTH_PX, HEIGHT, TOY_DPI),
        RasterLimits::DEFAULT,
    )
    .unwrap();
    p.fill_rect(
        i64::from(seed * 9 % 300),
        i64::from(seed % 30),
        11,
        7,
        Pixel::Mono(true),
    )
    .unwrap();
    p
}

pub fn job(pages: u32) -> ScriptedJob {
    ScriptedJob::new(
        JobTag::new("toy-job").unwrap(),
        (0..pages).map(page).collect(),
    )
}

/// Starts and steps a job to its end; `Ok(None)` if it does not end.
pub fn run(
    device: &mut dyn PrintDevice,
    pages: u32,
    copies: u16,
) -> Result<Option<JobOutcome>, StartError> {
    let mut job = job(pages);
    let ticket = JobTicket {
        copies,
        ..JobTicket::default()
    };
    device.start(&mut job, &ticket, Wait::NoWait)?;
    for _ in 0..2_000 {
        if let Step::Finished(outcome) = device.step(&mut job, Wait::NoWait) {
            return Ok(Some(outcome));
        }
    }
    Ok(None)
}
