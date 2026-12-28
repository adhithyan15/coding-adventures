use std::io::{Read, Write};

use board_vm_client::{RawFrameTransport, TransportError};
use board_vm_protocol::{decode_wire_frame, encode_wire_frame, ProtocolError};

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
}

impl<S, const WIRE_BYTES: usize> StreamTransport<S, WIRE_BYTES> {
    pub fn new(stream: S) -> Self {
        Self {
            stream,
            wire: [0; WIRE_BYTES],
        }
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
        self.stream
            .write_all(&self.wire[..wire_len])
            .map_err(|_| StreamTransportError::Io)?;
        self.stream.flush().map_err(|_| StreamTransportError::Io)?;
        Ok(wire_len)
    }

    pub fn receive_raw_frame(&mut self, raw_out: &mut [u8]) -> Result<usize, StreamTransportError>
    where
        S: Read,
    {
        let wire_len = self.read_wire_frame()?;
        decode_wire_frame(&self.wire[..wire_len], raw_out).map_err(map_protocol_error)
    }

    pub fn exchange_raw_frame_checked(
        &mut self,
        raw_request: &[u8],
        raw_response_out: &mut [u8],
    ) -> Result<usize, StreamTransportError>
    where
        S: Read + Write,
    {
        self.send_raw_frame(raw_request)?;
        self.receive_raw_frame(raw_response_out)
    }

    fn read_wire_frame(&mut self) -> Result<usize, StreamTransportError>
    where
        S: Read,
    {
        let mut len = 0;
        loop {
            if len >= self.wire.len() {
                return Err(StreamTransportError::FrameTooLarge);
            }

            let mut byte = [0u8; 1];
            self.stream
                .read_exact(&mut byte)
                .map_err(|_| StreamTransportError::Io)?;
            self.wire[len] = byte[0];
            len += 1;

            if byte[0] == 0 {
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
