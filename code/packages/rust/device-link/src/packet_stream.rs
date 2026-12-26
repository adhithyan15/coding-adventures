//! A byte stream carried over packets.
//!
//! Writing cuts the data into packets no longer than the link allows. Reading
//! takes one packet at a time and hands it out in whatever pieces the caller
//! asks for, keeping the rest:
//!
//! ```text
//!   write("abcdefg"), max_payload 3   ──► "abc" "def" "g"
//!   packet "hello", read with 2       ──► "he"  "ll"  "o"   (then next packet)
//! ```

use alloc::vec::Vec;

use mono_clock::Wait;

use crate::{ByteLink, LinkError, LinkProperties, PacketLink, Progress, WriteError};

/// The largest packet the adapter will buffer for reading. No real transport
/// comes near it; a link that claims more can still be written to.
pub const MAX_BUFFERED_PACKET: usize = 64 * 1024;

/// A [`ByteLink`] made from a [`PacketLink`].
pub struct PacketStream<P: PacketLink> {
    inner: P,
    /// The last packet received; `rx[at..len]` is not yet handed out.
    rx: Vec<u8>,
    at: usize,
    len: usize,
    /// Set for ever by a disconnect or a close.
    dead: Option<LinkError>,
}

impl<P: PacketLink> PacketStream<P> {
    pub fn new(inner: P) -> Self {
        PacketStream {
            inner,
            rx: Vec::new(),
            at: 0,
            len: 0,
            dead: None,
        }
    }

    /// The packet link underneath.
    pub fn inner(&self) -> &P {
        &self.inner
    }

    /// Remembers a fatal answer and drops buffered bytes.
    fn note(&mut self, error: LinkError) -> LinkError {
        if matches!(error, LinkError::Disconnected | LinkError::Closed) {
            self.dead = Some(error);
            self.at = 0;
            self.len = 0;
        }
        error
    }
}

impl<P: PacketLink> ByteLink for PacketStream<P> {
    fn write(&mut self, data: &[u8], wait: Wait) -> Result<(), WriteError> {
        if let Some(error) = self.dead {
            return Err(WriteError::nothing_sent(error));
        }
        let size = self.inner.max_payload().max(1);
        let mut sent = 0;
        for packet in data.chunks(size) {
            if let Err(error) = self.inner.send(packet, wait) {
                // A failed send may or may not have delivered its packet, so
                // only the earlier, successful ones are certain.
                return Err(WriteError {
                    error: self.note(error),
                    progress: Progress::AtLeast(sent),
                });
            }
            sent += packet.len();
        }
        Ok(())
    }

    fn read(&mut self, buf: &mut [u8], wait: Wait) -> Result<usize, LinkError> {
        if let Some(error) = self.dead {
            return Err(error);
        }
        if buf.is_empty() {
            return Ok(0);
        }
        if self.at == self.len {
            let max = self.inner.max_payload().max(1);
            if max > MAX_BUFFERED_PACKET {
                return Err(LinkError::TooLarge);
            }
            self.rx.resize(max, 0);
            let got = match self.inner.recv(&mut self.rx, wait) {
                Ok(n) if n <= self.rx.len() => n,
                // A link that claims more than the buffer holds is broken.
                Ok(_) => return Err(LinkError::Protocol),
                Err(error) => return Err(self.note(error)),
            };
            self.at = 0;
            self.len = got;
        }
        let n = buf.len().min(self.len - self.at);
        buf[..n].copy_from_slice(&self.rx[self.at..self.at + n]);
        self.at += n;
        Ok(n)
    }

    fn properties(&self) -> LinkProperties {
        self.inner.properties()
    }

    fn close(&mut self) -> Result<(), LinkError> {
        self.dead = Some(LinkError::Closed);
        self.at = 0;
        self.len = 0;
        self.inner.close()
    }
}
