//! The two things a session needs from a transport beyond exchanging frames:
//! what the board did to its pins (the simulator only), and a way to replace a
//! connection that may be out of step.

use std::cell::RefCell;
use std::rc::Rc;

use board_vm_client::{RawFrameTransport, TransportError};
use board_vm_runtime::GpioMode;
use board_vm_virtual::Event;

use crate::sim_link::{Activity, SimLink, SIM_ENDPOINT_SCHEME};
use crate::MAX_EVENTS_PER_RESPONSE;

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

/// A serial, TCP or Bluetooth transport somebody else opened.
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

/// `sim://`: a virtual board ([`SimLink`]), with its pin
/// activity turned into short words for the response line.
///
/// Clones are the **same board**: a real board keeps its state when the host
/// reopens the link, and a hung one stays hung, so the session's reconnects
/// must not be a way of resetting it.
#[derive(Clone)]
pub struct SimBoard {
    link: Rc<RefCell<SimLink>>,
    pending: Events,
}

impl Default for SimBoard {
    fn default() -> Self {
        let link = SimLink::open(SIM_ENDPOINT_SCHEME).expect("sim:// names a board");
        Self::new(link)
    }
}

impl SimBoard {
    pub fn new(link: SimLink) -> Self {
        Self {
            link: Rc::new(RefCell::new(link)),
            pending: Events::default(),
        }
    }
}

fn word(event: Event) -> String {
    let level = |high| if high { "high" } else { "low" };
    match event {
        Event::GpioOpen { pin, mode } => {
            let mode = match mode {
                GpioMode::Input => "input",
                GpioMode::Output => "output",
                GpioMode::InputPullup => "input_pullup",
                GpioMode::InputPulldown => "input_pulldown",
            };
            format!("gpio_open:{pin}:{mode}")
        }
        Event::GpioWrite { pin, high } => format!("gpio_write:{pin}:{}", level(high)),
        Event::GpioRead { pin, .. } => format!("gpio_read:{pin}"),
        Event::GpioClose { pin } => format!("gpio_close:{pin}"),
        Event::GpioCloseFailed { pin } => format!("gpio_close_failed:{pin}"),
        Event::SleepMs(ms) => format!("sleep:{ms}"),
    }
}

impl RawFrameTransport for SimBoard {
    fn exchange_raw_frame(
        &mut self,
        request: &[u8],
        response_out: &mut [u8],
    ) -> Result<usize, TransportError> {
        let (result, activity) = self.link.borrow_mut().exchange(request, response_out);
        gather(&mut self.pending, activity);
        result
    }
}

/// Add one exchange's pin activity to what has not been collected yet, never
/// holding more than [`MAX_EVENTS_PER_RESPONSE`] words; the rest is counted.
pub(crate) fn gather(pending: &mut Events, activity: Activity) {
    let room = MAX_EVENTS_PER_RESPONSE - pending.listed.len();
    let left_out = activity.events.len().saturating_sub(room) as u64;
    pending
        .listed
        .extend(activity.events.into_iter().take(room).map(word));
    pending.dropped = pending
        .dropped
        .saturating_add(left_out)
        .saturating_add(activity.dropped);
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
