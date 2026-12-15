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
//! exchange it drains the HAL's bounded event log and prints a retained
//! prefix of pin changes plus at most one combined summary:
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

/// A runaway program must not flood the terminal: at most this many retained
/// event lines are shown per request, followed by one combined summary.
const MAX_LINES_PER_EXCHANGE: usize = 24;
const MAX_PIN_TOKENS: usize = 8;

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
    /// Cumulative dropped-event count at the last observer snapshot.
    prior_dropped: Option<u64>,
    /// Whether `prior_dropped` is a trusted baseline for exact deltas.
    drop_baseline_trusted: bool,
    log: W,
}

impl<W: Write> SimTransport<W> {
    pub fn new(log: W) -> Self {
        Self {
            board: LoopbackBoard::new(),
            payload: [0; 512],
            pins: HashMap::new(),
            prior_dropped: None,
            drop_baseline_trusted: true,
            log,
        }
    }

    /// Print the observer snapshot and then drain its retained events.
    fn report_new_events(&mut self) {
        let (events, overflowed, dropped) = {
            let hal = self.board.fake_hal();
            (
                hal.events().to_vec(),
                hal.observer_overflowed(),
                hal.dropped_event_count(),
            )
        };
        let (newly_dropped, uncertain) = self.dropped_since_last(overflowed, dropped);
        if uncertain {
            self.pins.clear();
        }
        let mut lines = Vec::new();
        for event in &events {
            match *event {
                FakeEvent::GpioOpen { pin, mode, token } => {
                    if self.pins.contains_key(&token) || self.pins.len() < MAX_PIN_TOKENS {
                        self.pins.insert(token, pin);
                    }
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
        // Process the retained prefix with the map that was valid when it
        // was observed, then forget it: a dropped tail may contain opens or
        // closes that make every resulting token association uncertain.
        if uncertain || newly_dropped.is_some_and(|count| count > 0) {
            self.pins.clear();
        }
        for line in lines.iter().take(MAX_LINES_PER_EXCHANGE) {
            // A closed terminal must not crash the simulated board.
            let _ = writeln!(self.log, "[sim] {line}");
        }
        let mut summary = Vec::new();
        if lines.len() > MAX_LINES_PER_EXCHANGE {
            let hidden = lines.len() - MAX_LINES_PER_EXCHANGE;
            summary.push(format!("{hidden} retained events hidden"));
        }
        if let Some(count) = newly_dropped {
            if count > 0 {
                summary.push(format!("{count} HAL events dropped"));
            }
        } else if uncertain {
            summary.push("HAL event loss unknown (counter saturated or inconsistent)".into());
        }
        if !summary.is_empty() {
            let _ = writeln!(self.log, "[sim] ... {}", summary.join("; "));
        }
        let _ = self.log.flush();
        self.board.fake_hal_mut().clear_events();
    }

    /// Compute newly dropped events, refusing false precision for saturation
    /// and contradictory observer snapshots.
    fn dropped_since_last(&mut self, overflowed: bool, dropped: u64) -> (Option<u64>, bool) {
        let previous = self.prior_dropped;
        let inconsistent =
            (overflowed != (dropped != 0)) || previous.is_some_and(|old| dropped < old);
        self.prior_dropped = Some(dropped);
        if inconsistent || dropped == u64::MAX || previous == Some(u64::MAX) {
            self.drop_baseline_trusted = false;
            return (None, true);
        }
        if !self.drop_baseline_trusted {
            self.drop_baseline_trusted = true;
            return (None, true);
        }
        let count = previous.map_or(dropped, |old| dropped - old);
        (Some(count), false)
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
        let result = self
            .board
            .handle_raw_frame(request, &mut self.payload, response_out)
            .map_err(|_| TransportError::Io);
        self.report_new_events();
        result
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
#[cfg(test)]
mod sim_regression_tests {
    use super::super::*;
    use board_vm_client::{BoardVmClient, RawFrameTransport, TransportError};
    use board_vm_host::HostSession;
    use board_vm_protocol::{
        decode_frame, MessageType, RunStatus, FLAG_RESPONSE_REQUIRED, RUN_FLAG_BACKGROUND_RUN,
    };

    type Client = BoardVmClient<SimTransport<Vec<u8>>, 512, 768, 768>;

    fn connected_uploaded_client() -> Client {
        let mut client = BoardVmClient::new(SimTransport::new(Vec::new()));
        client.hello(DEFAULT_HOST_NONCE).unwrap();
        client.query_caps().unwrap();
        crate::upload_blink(&mut client, DEFAULT_PROGRAM_ID).unwrap();
        client
    }

    fn six_event_cycle(pin: &str) -> String {
        format!(
            "{pin} open Output\n{pin} HIGH\n[sim] sleep 250 ms\n{pin} LOW\n[sim] sleep 250 ms\n{pin} close\n"
        )
    }

    fn first_24_details() -> String {
        let mut expected = String::from("[sim] D13 open Output\n");
        for _ in 0..5 {
            expected.push_str(
                "[sim] D13 HIGH\n[sim] sleep 250 ms\n[sim] D13 LOW\n[sim] sleep 250 ms\n",
            );
        }
        expected.push_str("[sim] D13 HIGH\n[sim] sleep 250 ms\n[sim] D13 LOW\n");
        expected
    }

    fn log_text(client: &Client) -> &str {
        std::str::from_utf8(&client.transport().log).unwrap()
    }

    #[test]
    fn sim_client_connect_upload_and_repeated_run_stop_reports_all_events() {
        let mut client = connected_uploaded_client();

        for _ in 0..40 {
            let run = client
                .run(DEFAULT_PROGRAM_ID, RUN_FLAG_BACKGROUND_RUN, 14, 0)
                .unwrap();
            assert_eq!(run.status, RunStatus::Running);
            assert_eq!(run.program_id, DEFAULT_PROGRAM_ID);
            assert_eq!(run.open_handles, 1);

            let stop = client.stop().unwrap();
            assert_eq!(stop.status, RunStatus::Stopped);
            assert_eq!(stop.program_id, DEFAULT_PROGRAM_ID);
            assert_eq!(stop.open_handles, 0);
        }

        let transport = client.into_transport();
        let expected = six_event_cycle("[sim] D13").repeat(40);
        assert_eq!(std::str::from_utf8(&transport.log).unwrap(), expected);
        assert_eq!(
            expected.lines().count(),
            240,
            "40 five-event runs plus 40 closes"
        );
        assert_eq!(transport.board.fake_hal().dropped_event_count(), 0);
        assert!(!transport.board.fake_hal().observer_overflowed());
        assert!(!std::str::from_utf8(&transport.log)
            .unwrap()
            .contains("HAL events dropped"));
    }

    #[test]
    fn sim_client_run_overflow_reports_retained_hidden_and_drop_then_recovers_token() {
        let mut client = connected_uploaded_client();

        let run = client
            .run(DEFAULT_PROGRAM_ID, RUN_FLAG_BACKGROUND_RUN, 355, 0)
            .unwrap();
        assert_eq!(run.status, RunStatus::Running);
        assert_eq!(run.program_id, DEFAULT_PROGRAM_ID);
        assert_eq!(run.open_handles, 1);
        let expected_prefix = first_24_details();
        let expected_run = format!(
            "{expected_prefix}[sim] ... 104 retained events hidden; 1 HAL events dropped\n"
        );
        assert_eq!(log_text(&client), expected_run);
        assert_eq!(client.transport().board.fake_hal().dropped_event_count(), 1);

        client.stop().unwrap();
        let expected_after_loss = format!("{expected_run}[sim] token#1 close\n");
        assert_eq!(log_text(&client), expected_after_loss);

        let before = log_text(&client).len();
        let run = client
            .run(DEFAULT_PROGRAM_ID, RUN_FLAG_BACKGROUND_RUN, 14, 0)
            .unwrap();
        assert_eq!(run.status, RunStatus::Running);
        assert_eq!(run.program_id, DEFAULT_PROGRAM_ID);
        assert_eq!(run.open_handles, 1);
        client.stop().unwrap();
        let suffix = &log_text(&client)[before..];
        assert_eq!(suffix, six_event_cycle("[sim] D13"));
        assert_eq!(client.transport().board.fake_hal().dropped_event_count(), 1);
    }

    #[test]
    fn sim_client_run_90_reports_hidden_tail_without_drop() {
        let mut client = connected_uploaded_client();

        let run = client
            .run(DEFAULT_PROGRAM_ID, RUN_FLAG_BACKGROUND_RUN, 90, 0)
            .unwrap();
        assert_eq!(run.status, RunStatus::Running);
        assert_eq!(run.open_handles, 1);
        let expected_run = format!("{}[sim] ... 9 retained events hidden\n", first_24_details());
        assert_eq!(log_text(&client), expected_run);
        assert_eq!(client.transport().board.fake_hal().dropped_event_count(), 0);

        client.stop().unwrap();
        assert_eq!(
            log_text(&client),
            format!("{expected_run}[sim] D13 close\n")
        );
    }

    #[test]
    fn sim_direct_stop_zero_response_reports_close_once_and_does_not_replay() {
        let mut client = connected_uploaded_client();
        let before = client
            .run(DEFAULT_PROGRAM_ID, RUN_FLAG_BACKGROUND_RUN, 14, 0)
            .unwrap();
        assert_eq!(before.status, RunStatus::Running);
        assert_eq!(before.program_id, DEFAULT_PROGRAM_ID);
        assert_eq!(before.open_handles, 1);

        let mut session = HostSession::with_next_request_id(0x7e31);
        let mut request = [0u8; 768];
        let written = session.stop_frame(&mut request).unwrap();
        let frame = decode_frame(&request[..written.len]).unwrap();
        assert_eq!(frame.request_id, 0x7e31);
        assert_eq!(frame.flags, FLAG_RESPONSE_REQUIRED);
        assert_eq!(frame.message_type, MessageType::STOP);
        assert!(frame.payload.is_empty());
        assert_eq!(written.request_id, 0x7e31);
        let result = client
            .transport_mut()
            .exchange_raw_frame(&request[..written.len], &mut []);
        assert_eq!(result, Err(TransportError::Io));
        assert_eq!(log_text(&client), six_event_cycle("[sim] D13"));

        let stop = client.stop().unwrap();
        assert_eq!(stop.status, RunStatus::Stopped);
        assert_eq!(stop.program_id, DEFAULT_PROGRAM_ID);
        assert_eq!(stop.open_handles, 0);
        assert_eq!(log_text(&client), six_event_cycle("[sim] D13"));
        assert_eq!(client.transport().board.fake_hal().dropped_event_count(), 0);
    }

    #[test]
    fn dropped_counter_saturation_never_claims_a_precise_delta() {
        let mut sim = SimTransport::new(Vec::new());
        assert_eq!(sim.dropped_since_last(true, u64::MAX), (None, true));
        assert_eq!(sim.dropped_since_last(true, u64::MAX), (None, true));
    }

    #[test]
    fn dropped_counter_rebaselines_after_inconsistent_snapshot() {
        let mut sim = SimTransport::new(Vec::new());
        assert_eq!(sim.dropped_since_last(false, 0), (Some(0), false));
        assert_eq!(sim.dropped_since_last(true, 1), (Some(1), false));
        assert_eq!(sim.dropped_since_last(false, 1), (None, true));
        assert_eq!(sim.dropped_since_last(false, 0), (None, true));
        assert_eq!(sim.dropped_since_last(false, 0), (None, true));
        assert_eq!(sim.dropped_since_last(false, 0), (Some(0), false));
    }

    #[test]
    fn dropped_counter_rebaselines_after_decrease_and_contradiction() {
        let mut sim = SimTransport::new(Vec::new());
        assert_eq!(sim.dropped_since_last(true, 7), (Some(7), false));
        assert_eq!(sim.dropped_since_last(true, 3), (None, true));
        assert_eq!(sim.dropped_since_last(true, 3), (None, true));
        assert_eq!(sim.dropped_since_last(true, 3), (Some(0), false));
        assert_eq!(sim.dropped_since_last(true, 4), (Some(1), false));
    }
}

#[cfg(test)]
mod sim_gap_controls {
    use super::super::*;
    use board_vm_client::RawFrameTransport;
    use board_vm_protocol::{decode_frame, encode_frame, Frame, MessageType};
    use board_vm_runtime::{BoardHal, GpioMode, Level};
    use std::cell::Cell;
    use std::io::{self, Write};
    use std::rc::Rc;

    #[test]
    fn sim_public_hal_events_render_once_and_do_not_replay() {
        let mut sim = SimTransport::new(Vec::new());
        let token = sim
            .board
            .fake_hal_mut()
            .gpio_open(13, GpioMode::Output)
            .unwrap();
        assert_eq!(token, 1);
        sim.board
            .fake_hal_mut()
            .gpio_write(token, Level::High)
            .unwrap();
        assert_eq!(sim.board.fake_hal_mut().gpio_read(token), Ok(Level::Low));
        sim.board.fake_hal_mut().gpio_close(token).unwrap();

        sim.report_new_events();
        assert_eq!(
            sim.log.as_slice(),
            b"[sim] D13 open Output\n[sim] D13 HIGH\n[sim] D13 read\n[sim] D13 close\n"
        );
        sim.report_new_events();
        assert_eq!(
            sim.log.as_slice(),
            b"[sim] D13 open Output\n[sim] D13 HIGH\n[sim] D13 read\n[sim] D13 close\n"
        );
    }

    #[test]
    fn sim_adversarial_inconsistent_snapshot_clears_stale_pin_map() {
        let mut sim = SimTransport::new(Vec::new());
        for _ in 0..7 {
            sim.board
                .fake_hal_mut()
                .gpio_open(13, GpioMode::Output)
                .unwrap();
        }
        sim.board.fake_hal_mut().clear_events();
        sim.pins.insert(7, 13);
        sim.prior_dropped = Some(1);
        sim.drop_baseline_trusted = true;
        sim.board.fake_hal_mut().gpio_read(7).unwrap();

        sim.report_new_events();

        assert_eq!(
            sim.log.as_slice(),
            b"[sim] token#7 read\n[sim] ... HAL event loss unknown (counter saturated or inconsistent)\n"
        );
        assert!(sim.pins.is_empty());
        assert_eq!(sim.dropped_since_last(false, 0), (None, true));
    }

    #[test]
    fn sim_real_hal_mapper_preserves_eight_token_cap_and_unknown_fallback() {
        const CONTRACT_TOKEN_CAP: usize = 8;
        let mut sim = SimTransport::new(Vec::new());
        for token in 100..100 + CONTRACT_TOKEN_CAP as u32 {
            sim.pins.insert(token, token as u16);
        }
        let token = sim
            .board
            .fake_hal_mut()
            .gpio_open(13, GpioMode::Output)
            .unwrap();
        assert_eq!(token, 1);
        sim.board
            .fake_hal_mut()
            .gpio_write(token, Level::High)
            .unwrap();

        sim.report_new_events();

        assert_eq!(
            sim.log.as_slice(),
            b"[sim] D13 open Output\n[sim] token#1 HIGH\n"
        );
        assert_eq!(sim.pins.len(), CONTRACT_TOKEN_CAP);
    }

    struct FailingWriter {
        writes: Rc<Cell<usize>>,
        flushes: Rc<Cell<usize>>,
    }

    impl Write for FailingWriter {
        fn write(&mut self, _buf: &[u8]) -> io::Result<usize> {
            self.writes.set(self.writes.get() + 1);
            Err(io::Error::other("intentional test log failure"))
        }

        fn flush(&mut self) -> io::Result<()> {
            self.flushes.set(self.flushes.get() + 1);
            Err(io::Error::other("intentional test log failure"))
        }
    }

    #[test]
    fn sim_logging_write_errors_do_not_change_ping_or_drain() {
        let writes = Rc::new(Cell::new(0));
        let flushes = Rc::new(Cell::new(0));
        let mut sim = SimTransport::new(FailingWriter {
            writes: Rc::clone(&writes),
            flushes: Rc::clone(&flushes),
        });
        let token = sim
            .board
            .fake_hal_mut()
            .gpio_open(13, GpioMode::Output)
            .unwrap();
        sim.board
            .fake_hal_mut()
            .gpio_write(token, Level::High)
            .unwrap();

        let mut request = [0u8; 768];
        let request_len = encode_frame(
            &Frame {
                flags: 0,
                message_type: MessageType::PING,
                request_id: 9,
                payload: &[],
            },
            &mut request,
        )
        .unwrap();
        let mut response = [0u8; 768];
        let response_len = sim
            .exchange_raw_frame(&request[..request_len], &mut response)
            .unwrap();
        let pong = decode_frame(&response[..response_len]).unwrap();
        assert_eq!(pong.flags, 0x02);
        assert_eq!(pong.message_type, MessageType::PONG);
        assert_eq!(pong.request_id, 9);
        assert!(pong.payload.is_empty());
        assert!(sim.board.fake_hal().events().is_empty());
        let response_len = sim
            .exchange_raw_frame(&request[..request_len], &mut response)
            .unwrap();
        let pong = decode_frame(&response[..response_len]).unwrap();
        assert_eq!(pong.flags, 0x02);
        assert_eq!(pong.message_type, MessageType::PONG);
        assert_eq!(pong.request_id, 9);
        assert!(pong.payload.is_empty());
        assert!(sim.board.fake_hal().events().is_empty());
        assert!(writes.get() >= 1);
        assert!(flushes.get() >= 1);
    }
}
