//! # Board VM frames over any byte stream
//!
//! A frame on the wire is COBS-encoded and ends in one zero byte, so a reader
//! can always find the next frame boundary. TCP, serial and Bluetooth RFCOMM
//! all go through this adapter.
//!
//! ## When the link misbehaves
//!
//! Every failure is a [`StreamTransportError`]; nothing needs to be called to
//! recover. What can go wrong *afterwards* is that the two ends are out of
//! step, and these rules bring them back:
//!
//! | left behind by            | what the next call does                     |
//! |---------------------------|---------------------------------------------|
//! | a frame too big           | discards bytes up to its delimiter          |
//! | a half-written request    | sends a delimiter first, ending the fragment|
//! | a late or duplicated reply| skips replies to requests already answered  |
//! | the tail of a lost frame  | skips it (only after a failure)             |
//! | a lone delimiter          | ignores it                                  |
//!
//! Every one of those loops has a fixed bound, so a line that never recovers
//! produces errors, not a hang. One thing is *not* bounded here: how long a
//! single `read` may block. That is the stream's own timeout.

use std::io::{ErrorKind, Read, Write};

use board_vm_client::{RawFrameTransport, TransportError};
use board_vm_protocol::{
    decode_frame, decode_wire_frame, encode_wire_frame, ProtocolError, FLAG_IS_RESPONSE,
};

/// `EINTR` is retried, but not for ever.
const MAX_CONSECUTIVE_INTERRUPTS: usize = 1024;
/// Lone delimiters skipped while waiting for a frame to start.
const MAX_EMPTY_FRAMES: usize = 16;
/// Leftover frames skipped during one exchange.
const MAX_STALE_FRAMES: usize = 8;
/// An oversized frame is discarded in steps of this many buffers per call.
const DISCARD_BUDGET_BUFFERS: usize = 4;
/// How many sent request ids are remembered, to recognise their replies.
const REMEMBERED_REQUESTS: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamTransportError {
    Io,
    FrameTooLarge,
    Protocol(ProtocolError),
}

impl StreamTransportError {
    pub const fn as_transport_error(self) -> TransportError {
        match self {
            Self::Io => TransportError::Io,
            Self::FrameTooLarge => TransportError::ResponseTooLarge,
            Self::Protocol(_) => TransportError::Io,
        }
    }
}

pub struct StreamTransport<S, const WIRE_BYTES: usize = 1024> {
    stream: S,
    wire: [u8; WIRE_BYTES],
    /// The rest of an oversized frame is still on its way.
    discarding_oversize: bool,
    /// A request was only partly written.
    torn_write: bool,
    /// Something failed, so leftovers may be in the stream.
    out_of_step: bool,
    /// Ids of recent requests; `0` is never a request id.
    sent_ids: [u16; REMEMBERED_REQUESTS],
    next_sent: usize,
    /// Replies to other requests that the last exchange skipped: how many,
    /// and the id the last of them answered.
    skipped: Option<(usize, u16)>,
}

impl<S, const WIRE_BYTES: usize> StreamTransport<S, WIRE_BYTES> {
    pub fn new(stream: S) -> Self {
        Self {
            stream,
            wire: [0; WIRE_BYTES],
            discarding_oversize: false,
            torn_write: false,
            out_of_step: false,
            sent_ids: [0; REMEMBERED_REQUESTS],
            next_sent: 0,
            skipped: None,
        }
    }

    /// What the last checked exchange skipped as stale: `(how many replies,
    /// the request id the last one answered)`. Skipping is how the link
    /// recovers; a caller whose exchange then fails can say that it happened.
    pub fn skipped_stale(&self) -> Option<(usize, u16)> {
        self.skipped
    }

    pub fn into_inner(self) -> S {
        self.stream
    }

    pub fn inner(&self) -> &S {
        &self.stream
    }

    pub fn inner_mut(&mut self) -> &mut S {
        &mut self.stream
    }

    /// Encode `raw_frame` and write it to the stream.
    ///
    /// `Err(Io)` does **not** mean the frame was not delivered: a partial
    /// write leaves a truncated frame on the wire, and a flush that failed may
    /// leave the whole frame queued. Resynchronise before retrying.
    pub fn send_raw_frame(&mut self, raw_frame: &[u8]) -> Result<usize, StreamTransportError>
    where
        S: Write,
    {
        let wire_len = encode_wire_frame(raw_frame, &mut self.wire).map_err(map_protocol_error)?;
        // A delimiter first turns any fragment the peer is holding into one
        // bad frame of its own, so this request is not glued to it.
        let preamble: &[u8] = if self.torn_write { &[0] } else { &[] };
        let written = self
            .stream
            .write_all(preamble)
            .and_then(|()| self.stream.write_all(&self.wire[..wire_len]))
            .and_then(|()| self.stream.flush());
        if written.is_err() {
            self.torn_write = true;
            self.out_of_step = true;
            return Err(StreamTransportError::Io);
        }
        self.torn_write = false;
        Ok(wire_len)
    }

    pub fn receive_raw_frame(&mut self, raw_out: &mut [u8]) -> Result<usize, StreamTransportError>
    where
        S: Read,
    {
        let result = self.read_wire_frame().and_then(|wire_len| {
            decode_wire_frame(&self.wire[..wire_len], raw_out).map_err(map_protocol_error)
        });
        if result.is_err() {
            self.out_of_step = true;
        }
        result
    }

    pub fn exchange_raw_frame_checked(
        &mut self,
        raw_request: &[u8],
        raw_response_out: &mut [u8],
    ) -> Result<usize, StreamTransportError>
    where
        S: Read + Write,
    {
        self.skipped = None;
        self.send_raw_frame(raw_request)?;
        // A request this transport cannot parse gets no matching at all.
        let Ok(expected) = decode_frame(raw_request).map(|frame| frame.request_id) else {
            return self.receive_raw_frame(raw_response_out);
        };
        self.sent_ids[self.next_sent] = expected;
        self.next_sent = (self.next_sent + 1) % REMEMBERED_REQUESTS;

        // Sampled once: a failure *during* this exchange must not turn a
        // healthy link's bad reply into something to be skipped over.
        let recovering = self.out_of_step;
        let mut skipped = 0;
        loop {
            let result = self.receive_raw_frame(raw_response_out);
            let reply = result
                .ok()
                .and_then(|len| decode_frame(&raw_response_out[..len]).ok());
            let stale = match (&reply, result) {
                // A reply to something else: ours if the id is one we sent,
                // or (after a failure) the peer's complaint about junk.
                (Some(frame), _) => {
                    frame.flags & FLAG_IS_RESPONSE != 0
                        && frame.request_id != expected
                        && (self.was_sent(frame.request_id)
                            || (recovering && frame.request_id == 0))
                }
                // Garbage: leftovers if something already went wrong.
                (None, Ok(_) | Err(StreamTransportError::Protocol(_))) => recovering,
                (None, Err(_)) => false,
            };
            if stale && skipped < MAX_STALE_FRAMES {
                skipped += 1;
                if let Some(frame) = &reply {
                    let count = self.skipped.map_or(0, |(count, _)| count);
                    self.skipped = Some((count + 1, frame.request_id));
                }
                continue;
            }
            if reply.is_some_and(|frame| frame.request_id == expected) {
                self.out_of_step = false;
            }
            return result;
        }
    }

    fn was_sent(&self, request_id: u16) -> bool {
        request_id != 0 && self.sent_ids.contains(&request_id)
    }

    /// One byte, retrying `Interrupted` a bounded number of times. `Ok(0)` is
    /// the end of the stream, which in the middle of a frame is a failure.
    fn read_byte(&mut self) -> Result<u8, StreamTransportError>
    where
        S: Read,
    {
        let mut byte = [0u8; 1];
        for _ in 0..MAX_CONSECUTIVE_INTERRUPTS {
            match self.stream.read(&mut byte) {
                Ok(1) => return Ok(byte[0]),
                Ok(_) => break,
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(_) => break,
            }
        }
        Err(StreamTransportError::Io)
    }

    /// Throw away the rest of an oversized frame, a bounded step at a time.
    fn discard_oversize(&mut self) -> Result<(), StreamTransportError>
    where
        S: Read,
    {
        for _ in 0..DISCARD_BUDGET_BUFFERS * self.wire.len() {
            if self.read_byte()? == 0 {
                self.discarding_oversize = false;
                return Ok(());
            }
        }
        Err(StreamTransportError::FrameTooLarge)
    }

    fn read_wire_frame(&mut self) -> Result<usize, StreamTransportError>
    where
        S: Read,
    {
        if self.discarding_oversize {
            self.discard_oversize()?;
        }
        let mut len = 0;
        let mut empty_frames = 0;
        loop {
            if len >= self.wire.len() {
                self.discarding_oversize = true;
                return Err(StreamTransportError::FrameTooLarge);
            }

            let byte = self.read_byte()?;
            if byte == 0 && len == 0 {
                empty_frames += 1;
                if empty_frames > MAX_EMPTY_FRAMES {
                    return Err(StreamTransportError::Protocol(ProtocolError::InputTooShort));
                }
                continue;
            }
            self.wire[len] = byte;
            len += 1;

            if byte == 0 {
                return Ok(len);
            }
        }
    }
}

impl<S, const WIRE_BYTES: usize> RawFrameTransport for StreamTransport<S, WIRE_BYTES>
where
    S: Read + Write,
{
    fn exchange_raw_frame(
        &mut self,
        request: &[u8],
        response_out: &mut [u8],
    ) -> Result<usize, TransportError> {
        self.exchange_raw_frame_checked(request, response_out)
            .map_err(StreamTransportError::as_transport_error)
    }
}

fn map_protocol_error(error: ProtocolError) -> StreamTransportError {
    match error {
        ProtocolError::OutputTooSmall | ProtocolError::PayloadTooLarge => {
            StreamTransportError::FrameTooLarge
        }
        other => StreamTransportError::Protocol(other),
    }
}

#[cfg(test)]
mod tests;
