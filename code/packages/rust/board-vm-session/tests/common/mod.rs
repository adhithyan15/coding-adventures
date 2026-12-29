//! Shared helpers. Each test file that uses this declares `mod common;`.

// Each test binary uses its own subset.
#![allow(dead_code)]

use std::io::{BufReader, Cursor};

use board_vm_client::{RawFrameTransport, TransportError};
use board_vm_protocol::{decode_frame, MessageType};
use board_vm_session::transport::{Connector, EventSource, Events, SimBoard};

/// Run a whole session over `connect` and return (exit status, output lines).
pub fn converse<T>(connect: Connector<T>, input: &[u8]) -> (u8, Vec<String>)
where
    T: RawFrameTransport + EventSource,
{
    let mut reader = BufReader::new(Cursor::new(input.to_vec()));
    let mut output = Vec::new();
    let status = board_vm_session::session::start(connect, &mut reader, &mut output, &mut Vec::new());
    let text = String::from_utf8(output).expect("responses are ASCII");
    assert!(text.is_empty() || text.ends_with('\n'));
    (status, text.lines().map(str::to_owned).collect())
}

pub fn sim() -> Connector<SimBoard> {
    Box::new(|| Ok(("sim://".to_owned(), SimBoard::default())))
}

/// What to do to one exchange.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    None,
    /// The link fails (also how a timeout looks to the client).
    Io,
    TooLarge,
    /// The board answers, but one byte arrives flipped.
    Corrupt,
    Truncated,
    /// The previous answer arrives again, as after a timeout.
    Stale,
    /// The transport claims more bytes than the buffer holds.
    Overlong,
}

pub struct Faulty {
    inner: SimBoard,
    script: std::rc::Rc<std::cell::RefCell<std::collections::VecDeque<Fault>>>,
    previous: Vec<u8>,
    sent: Sent,
}

/// The message type of every request any of the connector's transports saw.
pub type Sent = std::rc::Rc<std::cell::RefCell<Vec<MessageType>>>;

impl RawFrameTransport for Faulty {
    fn exchange_raw_frame(
        &mut self,
        request: &[u8],
        out: &mut [u8],
    ) -> Result<usize, TransportError> {
        let kind = decode_frame(request).map_err(|_| TransportError::Io)?;
        self.sent.borrow_mut().push(kind.message_type);
        let fault = self.script.borrow_mut().pop_front().unwrap_or(Fault::None);
        match fault {
            Fault::Io => return Err(TransportError::Io),
            Fault::TooLarge => return Err(TransportError::ResponseTooLarge),
            Fault::Overlong => return Ok(out.len() + 1),
            Fault::Stale => {
                out[..self.previous.len()].copy_from_slice(&self.previous);
                return Ok(self.previous.len());
            }
            _ => {}
        }
        let mut len = self.inner.exchange_raw_frame(request, out)?;
        self.previous = out[..len].to_vec();
        match fault {
            Fault::Corrupt => out[len / 2] ^= 0x5A,
            Fault::Truncated => len /= 2,
            _ => {}
        }
        Ok(len)
    }
}

impl EventSource for Faulty {
    fn take_events(&mut self) -> Events {
        self.inner.take_events()
    }
}

/// A connector whose successive exchanges follow `script`. `connects` counts
/// how often the session opened it; the first `refusals` opens after the first
/// one fail.
pub fn faulty(
    script: Vec<Fault>,
    refusals: usize,
) -> (Connector<Faulty>, std::rc::Rc<std::cell::Cell<usize>>) {
    faulty_recording(script, refusals, Sent::default())
}

pub fn faulty_recording(
    script: Vec<Fault>,
    refusals: usize,
    sent: Sent,
) -> (Connector<Faulty>, std::rc::Rc<std::cell::Cell<usize>>) {
    let script = std::rc::Rc::new(std::cell::RefCell::new(
        script
            .into_iter()
            .collect::<std::collections::VecDeque<_>>(),
    ));
    let connects = std::rc::Rc::new(std::cell::Cell::new(0));
    let counter = std::rc::Rc::clone(&connects);
    let connect: Connector<Faulty> = Box::new(move || {
        counter.set(counter.get() + 1);
        if counter.get() > 1 && counter.get() <= 1 + refusals {
            return Err("cable unplugged".to_owned());
        }
        Ok((
            "faulty".to_owned(),
            Faulty {
                inner: SimBoard::default(),
                script: std::rc::Rc::clone(&script),
                previous: Vec::new(),
                sent: std::rc::Rc::clone(&sent),
            },
        ))
    });
    (connect, connects)
}
