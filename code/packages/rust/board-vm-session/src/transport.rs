//! The two things a session needs from a transport beyond exchanging frames:
//! what the board did to its pins (the simulator only), and a way to replace a
//! connection that may be out of step.

use std::collections::BTreeMap;

use board_vm_client::{RawFrameTransport, TransportError};
use board_vm_loopback::{FakeEvent, LoopbackBoard};
use board_vm_runtime::{GpioMode, Level};

use crate::MAX_EVENTS_PER_RESPONSE;

/// The loopback board's handle table is this large.
const MAX_PIN_TOKENS: usize = 8;

/// Pin activity recorded since the last call.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Events {
    pub listed: Vec<String>,
    pub dropped: u64,
}

pub trait EventSource {
    /// Real boards cannot report their pins, so the default is "nothing".
    fn take_events(&mut self) -> Events {
        Events::default()
    }
}

/// A serial, TCP or Bluetooth transport opened by `board-vm-cli`.
pub struct Hardware<T>(pub T);

impl<T: RawFrameTransport> RawFrameTransport for Hardware<T> {
    fn exchange_raw_frame(
        &mut self,
        request: &[u8],
        response_out: &mut [u8],
    ) -> Result<usize, TransportError> {
        self.0.exchange_raw_frame(request, response_out)
    }
}

impl<T> EventSource for Hardware<T> {}

/// `sim://`: the loopback board running the real runtime, with its fake HAL's
/// event log turned into short words for the response line.
pub struct SimBoard {
    board: LoopbackBoard<512, 8, 8>,
    payload: [u8; 512],
    /// Pin number for each open GPIO token.
    pins: BTreeMap<u32, u16>,
    pending: Events,
    /// The HAL's cumulative drop counter at the last drain.
    seen_dropped: u64,
}

impl Default for SimBoard {
    fn default() -> Self {
        Self {
            board: LoopbackBoard::new(),
            payload: [0; 512],
            pins: BTreeMap::new(),
            pending: Events::default(),
            seen_dropped: 0,
        }
    }
}

impl SimBoard {
    fn pin(&self, token: u32) -> String {
        self.pins
            .get(&token)
            .map_or_else(|| "?".to_owned(), u16::to_string)
    }

    fn drain(&mut self) {
        let events = self.board.fake_hal().events().to_vec();
        let total_dropped = self.board.fake_hal().dropped_event_count();
        for event in events {
            let word = match event {
                FakeEvent::GpioOpen { pin, mode, token } => {
                    if self.pins.len() < MAX_PIN_TOKENS {
                        self.pins.insert(token, pin);
                    }
                    let mode = match mode {
                        GpioMode::Input => "input",
                        GpioMode::Output => "output",
                        GpioMode::InputPullup => "input_pullup",
                        GpioMode::InputPulldown => "input_pulldown",
                    };
                    format!("gpio_open:{pin}:{mode}")
                }
                FakeEvent::GpioWrite { token, level } => {
                    let level = match level {
                        Level::High => "high",
                        Level::Low => "low",
                    };
                    format!("gpio_write:{}:{level}", self.pin(token))
                }
                FakeEvent::GpioRead { token } => format!("gpio_read:{}", self.pin(token)),
                FakeEvent::GpioClose { token } => {
                    let word = format!("gpio_close:{}", self.pin(token));
                    self.pins.remove(&token);
                    word
                }
                FakeEvent::SleepMs(ms) => format!("sleep:{ms}"),
            };
            if self.pending.listed.len() < MAX_EVENTS_PER_RESPONSE {
                self.pending.listed.push(word);
            } else {
                self.pending.dropped = self.pending.dropped.saturating_add(1);
            }
        }
        let lost = total_dropped.saturating_sub(self.seen_dropped);
        if lost > 0 {
            // The lost tail may have opened or closed pins, so no token can
            // still be trusted to mean the pin it meant.
            self.pins.clear();
            self.pending.dropped = self.pending.dropped.saturating_add(lost);
            self.seen_dropped = total_dropped;
        }
        self.board.fake_hal_mut().clear_events();
    }
}

impl RawFrameTransport for SimBoard {
    fn exchange_raw_frame(
        &mut self,
        request: &[u8],
        response_out: &mut [u8],
    ) -> Result<usize, TransportError> {
        let result = self
            .board
            .handle_raw_frame(request, &mut self.payload, response_out)
            .map_err(|_| TransportError::Io);
        self.drain();
        result
    }
}

impl EventSource for SimBoard {
    fn take_events(&mut self) -> Events {
        std::mem::take(&mut self.pending)
    }
}

/// Opens a transport and describes it, or says why it could not.
pub type Connector<T> = Box<dyn FnMut() -> Result<(String, T), String>>;

/// A connection that can be thrown away and opened again.
///
/// Board VM frames are matched by request id. After a timeout the late answer
/// may still arrive, and every later exchange would then read the answer
/// before its own. Dropping the connection discards whatever is in flight.
pub struct Link<T> {
    current: Option<T>,
    connect: Connector<T>,
}

impl<T> Link<T> {
    pub fn new(connect: Connector<T>) -> Self {
        Self {
            current: None,
            connect,
        }
    }

    /// Open if closed. `Ok(Some(label))` means a new connection was made.
    pub fn ensure_connected(&mut self) -> Result<Option<String>, String> {
        if self.current.is_some() {
            return Ok(None);
        }
        let (label, transport) = (self.connect)()?;
        self.current = Some(transport);
        Ok(Some(label))
    }

    /// Whether a connection is open now.
    pub fn is_connected(&self) -> bool {
        self.current.is_some()
    }

    /// The open connection, if there is one.
    pub fn current_mut(&mut self) -> Option<&mut T> {
        self.current.as_mut()
    }

    /// Close the connection; the next `ensure_connected` opens another.
    pub fn drop_connection(&mut self) {
        self.current = None;
    }
}

impl<T: RawFrameTransport> RawFrameTransport for Link<T> {
    fn exchange_raw_frame(
        &mut self,
        request: &[u8],
        response_out: &mut [u8],
    ) -> Result<usize, TransportError> {
        self.current
            .as_mut()
            .ok_or(TransportError::Io)?
            .exchange_raw_frame(request, response_out)
    }
}

impl<T: EventSource> EventSource for Link<T> {
    fn take_events(&mut self) -> Events {
        self.current
            .as_mut()
            .map(EventSource::take_events)
            .unwrap_or_default()
    }
}
