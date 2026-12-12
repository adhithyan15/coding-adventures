//! A simulated Board VM board for people with no hardware.
//!
//! # The idea
//!
//! The `board-vm-loopback` crate already contains a complete in-memory board:
//! it speaks the real wire protocol (HELLO, CAPS, program upload, RUN, PING,
//! STOP) and executes uploaded bytecode on the real `board-vm-runtime`, with
//! a fake HAL that merely *records* what the program did to the pins.
//!
//! Tests have always used it.  This module is the thin piece that turns it
//! into something a human can watch.  [`SimTransport`] plugs the loopback
//! board in behind the same `RawFrameTransport` trait that serial, TCP and
//! Bluetooth use, so `repl`, `smoke` and `bootloader-reboot` need no special
//! cases beyond choosing the transport.  After every request/response
//! exchange it drains the HAL's event log and prints each pin change:
//!
//! ```text
//! host --frame--> SimTransport --> LoopbackBoard --> runtime --> FakeHal
//!                      |                                            |
//!                      +---- prints "[sim] D13 HIGH" <--- events ---+
//! ```
//!
//! The FakeHal identifies pins by an opaque *token* handed out by
//! `gpio_open`, so we remember which pin each token belongs to.

use std::collections::HashMap;
use std::io::Write;

use board_vm_client::{RawFrameTransport, TransportError};
use board_vm_loopback::{FakeEvent, LoopbackBoard};
use board_vm_runtime::Level;

/// Endpoint scheme that selects the simulated board, e.g. `sim://`.
pub const SIM_ENDPOINT_SCHEME: &str = "sim://";

/// A runaway program must not flood the terminal: at most this many
/// event lines are shown per request, then a one-line summary.
const MAX_LINES_PER_EXCHANGE: usize = 24;

/// True when `endpoint` names the simulator (`sim://` or `sim://<anything>`).
pub fn is_sim_endpoint(endpoint: &str) -> bool {
    endpoint.starts_with(SIM_ENDPOINT_SCHEME)
}

/// The loopback board plus a printer for what its fake pins do.
pub struct SimTransport<W: Write> {
    board: LoopbackBoard<512, 8, 8>,
    payload: [u8; 512],
    /// Pin number for each open GPIO token.
    pins: HashMap<u32, u16>,
    /// How many HAL events we have already reported.
    reported: usize,
    log: W,
}

impl<W: Write> SimTransport<W> {
    pub fn new(log: W) -> Self {
        Self {
            board: LoopbackBoard::new(),
            payload: [0; 512],
            pins: HashMap::new(),
            reported: 0,
            log,
        }
    }

    /// Print every HAL event produced since the last call.
    fn report_new_events(&mut self) {
        let events = self.board.fake_hal().events();
        let fresh = &events[self.reported.min(events.len())..];
        let mut lines = Vec::new();
        for event in fresh {
            match *event {
                FakeEvent::GpioOpen { pin, mode, token } => {
                    self.pins.insert(token, pin);
                    lines.push(format!("D{pin} open {mode:?}"));
                }
                FakeEvent::GpioWrite { token, level } => {
                    let level = if level == Level::High { "HIGH" } else { "LOW" };
                    lines.push(format!("{} {level}", self.pin_name(token)));
                }
                FakeEvent::GpioRead { token } => {
                    lines.push(format!("{} read", self.pin_name(token)))
                }
                FakeEvent::GpioClose { token } => {
                    lines.push(format!("{} close", self.pin_name(token)));
                    self.pins.remove(&token);
                }
                FakeEvent::SleepMs(ms) => lines.push(format!("sleep {ms} ms")),
            }
        }
        self.reported = events.len();
        for line in lines.iter().take(MAX_LINES_PER_EXCHANGE) {
            // A closed terminal must not crash the simulated board.
            let _ = writeln!(self.log, "[sim] {line}");
        }
        if lines.len() > MAX_LINES_PER_EXCHANGE {
            let hidden = lines.len() - MAX_LINES_PER_EXCHANGE;
            let _ = writeln!(self.log, "[sim] ... {hidden} more events");
        }
        let _ = self.log.flush();
    }

    fn pin_name(&self, token: u32) -> String {
        match self.pins.get(&token) {
            Some(pin) => format!("D{pin}"),
            None => format!("token#{token}"),
        }
    }
}

impl<W: Write> RawFrameTransport for SimTransport<W> {
    fn exchange_raw_frame(
        &mut self,
        request: &[u8],
        response_out: &mut [u8],
    ) -> Result<usize, TransportError> {
        let len = self
            .board
            .handle_raw_frame(request, &mut self.payload, response_out)
            .map_err(|_| TransportError::Io)?;
        self.report_new_events();
        Ok(len)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_only_the_sim_scheme() {
        assert!(is_sim_endpoint("sim://"));
        assert!(is_sim_endpoint("sim://uno-r4"));
        assert!(!is_sim_endpoint("tcp://127.0.0.1:1"));
        assert!(!is_sim_endpoint("sim:"));
    }

    #[test]
    fn garbage_frames_are_errors_not_panics() {
        let mut sim = SimTransport::new(Vec::new());
        let mut out = [0u8; 768];
        assert!(sim.exchange_raw_frame(&[], &mut out).is_err());
        assert!(sim.exchange_raw_frame(&[0xFF; 9], &mut out).is_err());
    }
}
