//! The simulated board behind `sim://`, for people with no hardware.
//!
//! # The idea
//!
//! [`board_vm_virtual::VirtualBoard`] is the firmware's own dispatcher,
//! interpreter and HAL adapters over fake peripherals. This module puts it
//! behind the same `RawFrameTransport` trait that serial, TCP and Bluetooth
//! use, so nothing above needs a special case:
//!
//! ```text
//! host --frame--> SimTransport --> SimLink --> VirtualBoard --> fake pins
//!                      |                                            |
//!                      +---- prints "[sim] D13 HIGH" <--- events ---+
//! ```
//!
//! # What an endpoint may say
//!
//! | Endpoint | Board |
//! | --- | --- |
//! | `sim://` | [`DEFAULT_SIM_PROFILE`] |
//! | `sim://<profile>` | `uno-r4-wifi`, `esp32`, `pico`, `pico-w` |
//! | `sim://<scenario text>` | what the text describes (`board ...` first) |
//!
//! Nothing else: there is no file form, and this crate reads no file for it.
//! The board is in this process and has one client.
//!
//! # The run goes on
//!
//! A board answers a background `RUN` after its first slice and then advances
//! the program in its main loop. Nothing here runs between requests, so after
//! such an answer [`SimLink`] turns that loop itself until the run has used
//! the request's instruction budget, counted across slices and never more
//! than [`MAX_RUN_ON`]. A real board goes on until it is stopped; the budget
//! here is what keeps a request that never ends from never returning.

use std::io::Write;

use board_vm_client::{RawFrameTransport, TransportError};
use board_vm_protocol::{
    decode_frame, decode_run_report_header, decode_run_request, decode_wire_frame,
    encode_wire_frame, MessageType, RunStatus, RUN_FLAG_BACKGROUND_RUN,
};
use board_vm_runtime::GpioMode;
use board_vm_virtual::{Event, Options, Profile, SharedClock, VirtualBoard, MAX_BUDGET_CEILING};

/// Endpoint scheme that selects the simulated board, e.g. `sim://`.
pub const SIM_ENDPOINT_SCHEME: &str = "sim://";

/// The board a bare `sim://` is. The Uno R4 WiFi profile cannot answer
/// `CAPS_QUERY` yet, as its firmware cannot, so the default is a profile
/// that can; BVM26 section 6 says when it changes.
pub const DEFAULT_SIM_PROFILE: Profile = Profile::Esp32;

/// The most instructions a background run is advanced after one request.
pub const MAX_RUN_ON: u32 = 100_000;

/// The most events kept for one request.
const MAX_EVENTS: usize = 100_000;

/// A runaway program must not flood the terminal: at most this many event
/// lines are shown per request, followed by one summary.
const MAX_LINES_PER_EXCHANGE: usize = 24;

/// True when `endpoint` names the simulator (`sim://...`).
pub fn is_sim_endpoint(endpoint: &str) -> bool {
    endpoint.starts_with(SIM_ENDPOINT_SCHEME)
}

/// What one request did to the pins.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Activity {
    pub events: Vec<Event>,
    /// Events there was no room for.
    pub dropped: u64,
}

impl Activity {
    fn take(&mut self, events: Vec<Event>, dropped: u64) {
        let room = MAX_EVENTS - self.events.len();
        let lost = events.len().saturating_sub(room) as u64;
        self.events.extend(events.into_iter().take(room));
        self.dropped = self.dropped.saturating_add(dropped).saturating_add(lost);
    }
}

/// A virtual board spoken to in raw frames.
pub struct SimLink {
    board: VirtualBoard,
}

impl SimLink {
    /// The board `endpoint` names. The error says why it names none.
    pub fn open(endpoint: &str) -> Result<Self, String> {
        let wanted = endpoint
            .strip_prefix(SIM_ENDPOINT_SCHEME)
            .ok_or("not a sim:// endpoint")?;
        let options = Options {
            // A request over the budget gets no reply. The callers bound
            // their own budgets, so the simulator adds no lower limit.
            max_budget: MAX_BUDGET_CEILING,
            max_events: MAX_EVENTS,
            ..Options::default()
        };
        let clock = SharedClock::default();
        let named = match wanted {
            "" => Some(DEFAULT_SIM_PROFILE),
            name => Profile::from_name(name),
        };
        let board = match named {
            Some(profile) => VirtualBoard::new(profile, clock, options),
            None => VirtualBoard::from_scenario(wanted, clock, options)
                .map_err(|error| format!("sim://: {error}"))?,
        };
        Ok(Self { board })
    }

    /// What the connection is called, with whether the profile can be taken
    /// as evidence about a board.
    pub fn label(&self) -> String {
        let profile = self.board.profile();
        let (name, standing) = match profile {
            Profile::UnoR4Wifi => ("uno-r4-wifi", "mirrors a firmware"),
            Profile::Esp32 => ("esp32", "unqualified profile"),
            Profile::Pico => ("pico", "unqualified profile"),
            Profile::PicoW => ("pico-w", "unqualified profile"),
        };
        format!("sim://{name} ({standing}; simulated board, no hardware)")
    }

    /// The board itself: its fake hardware and reset button.
    pub fn board(&mut self) -> &mut VirtualBoard {
        &mut self.board
    }

    /// Send one raw frame. A board that does not answer is an `Io` error, as
    /// a timeout is on a real link.
    pub fn exchange(
        &mut self,
        request: &[u8],
        response_out: &mut [u8],
    ) -> (Result<usize, TransportError>, Activity) {
        let mut activity = Activity::default();
        let result = self.send(request, response_out, &mut activity);
        (result, activity)
    }

    fn send(
        &mut self,
        request: &[u8],
        response_out: &mut [u8],
        activity: &mut Activity,
    ) -> Result<usize, TransportError> {
        // COBS adds a byte per 254, a code byte and the delimiter.
        let mut wire = vec![0; request.len() + request.len() / 254 + 2];
        let len = encode_wire_frame(request, &mut wire).map_err(|_| TransportError::Io)?;
        let outcome = self
            .board
            .exchange(&wire[..len])
            .map_err(|_| TransportError::Io)?;
        activity.take(outcome.events, outcome.dropped_events);
        let end = outcome
            .reply
            .iter()
            .position(|&byte| byte == 0)
            .ok_or(TransportError::Io)?;
        let len = decode_wire_frame(&outcome.reply[..=end], response_out)
            .map_err(|_| TransportError::ResponseTooLarge)?;
        if let Some((budget, done)) = background_budget(request, &response_out[..len]) {
            self.run_on(budget, done, activity);
        }
        Ok(len)
    }

    /// The firmware's main loop, one instruction a turn.
    fn run_on(&mut self, budget: u32, mut done: u32, activity: &mut Activity) {
        let limit = budget.min(MAX_RUN_ON);
        // Every slice runs at least one instruction, so `limit` turns are
        // enough; the count is a bound that does not rest on that.
        for _ in 0..limit {
            if done >= limit {
                return;
            }
            let Ok(poll) = self.board.poll(1) else {
                return;
            };
            activity.take(poll.events, poll.dropped_events);
            match poll.report {
                Ok(Some(report)) if report.status == RunStatus::Running => {
                    done = report.instructions_executed;
                }
                _ => return,
            }
        }
    }
}

/// The budget of `request` and the instructions used so far, if it started a
/// background run that `reply` says is still going.
fn background_budget(request: &[u8], reply: &[u8]) -> Option<(u32, u32)> {
    let request = decode_frame(request).ok()?;
    let reply = decode_frame(reply).ok()?;
    if request.message_type != MessageType::RUN || reply.message_type != MessageType::RUN_REPORT {
        return None;
    }
    let run = decode_run_request(request.payload).ok()?;
    let (report, _) = decode_run_report_header(reply.payload).ok()?;
    let going = run.flags & RUN_FLAG_BACKGROUND_RUN != 0 && report.status == RunStatus::Running;
    going.then_some((run.instruction_budget, report.instructions_executed))
}

/// One event as the words `board-vm repl` prints.
fn line(event: &Event) -> String {
    match *event {
        Event::GpioOpen { pin, mode } => {
            let mode = match mode {
                GpioMode::Input => "Input",
                GpioMode::Output => "Output",
                GpioMode::InputPullup => "InputPullup",
                GpioMode::InputPulldown => "InputPulldown",
            };
            format!("D{pin} open {mode}")
        }
        Event::GpioWrite { pin, high } => {
            format!("D{pin} {}", if high { "HIGH" } else { "LOW" })
        }
        Event::GpioRead { pin, .. } => format!("D{pin} read"),
        Event::GpioClose { pin } => format!("D{pin} close"),
        Event::SleepMs(ms) => format!("sleep {ms} ms"),
    }
}

/// A simulated board that prints what its pins do.
pub struct SimTransport<W: Write> {
    link: SimLink,
    log: W,
}

impl<W: Write> SimTransport<W> {
    pub fn new(link: SimLink, log: W) -> Self {
        Self { link, log }
    }

    fn report(&mut self, activity: &Activity) {
        for event in activity.events.iter().take(MAX_LINES_PER_EXCHANGE) {
            // A closed terminal must not crash the simulated board.
            let _ = writeln!(self.log, "[sim] {}", line(event));
        }
        let hidden = activity.events.len().saturating_sub(MAX_LINES_PER_EXCHANGE);
        let mut summary = Vec::new();
        if hidden > 0 {
            summary.push(format!("{hidden} events hidden"));
        }
        if activity.dropped > 0 {
            summary.push(format!("{} events dropped", activity.dropped));
        }
        if !summary.is_empty() {
            let _ = writeln!(self.log, "[sim] ... {}", summary.join("; "));
        }
        let _ = self.log.flush();
    }
}

impl<W: Write> RawFrameTransport for SimTransport<W> {
    fn exchange_raw_frame(
        &mut self,
        request: &[u8],
        response_out: &mut [u8],
    ) -> Result<usize, TransportError> {
        let (result, activity) = self.link.exchange(request, response_out);
        self.report(&activity);
        result
    }
}

#[cfg(test)]
#[path = "sim_tests.rs"]
mod tests;
