//! Fragments and reassembly (section 5.1).
//!
//! ```text
//!    0      1     2       3       4
//!   0x50 | msg_seq (u16) | index | count | payload...
//! ```
//!
//! A message of up to 2,048 bytes travels as 1 to 255 datagrams. They may
//! arrive in any order and more than once; [`Reassembler`] puts one message
//! together at a time, in a fixed amount of memory, and forgets a partial one
//! after five seconds.
//!
//! The reassembler reads no clock. Each call is given the time, in
//! milliseconds of a monotonic clock, and [`Reassembler::deadline`] says when
//! it next wants to be called.

use core::fmt;

use coding_adventures_zeroize::Zeroize;

use crate::tlv::Writer;
use crate::{CodecError, MAX_MESSAGE_LEN};

/// The first byte of every datagram.
const MAGIC: u8 = 0x50;
/// Bytes before the payload.
pub const HEADER_LEN: usize = 5;
/// A transport that carries less than this per datagram is refused (section 4).
pub const MIN_DATAGRAM_LEN: usize = 20;
/// The most fragments of one message.
pub const MAX_FRAGMENTS: usize = 255;
/// A partial message older than this is discarded.
pub const TIMEOUT_MS: u64 = 5_000;

/// One datagram.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Fragment<'a> {
    /// Which message.
    pub msg_seq: u16,
    /// Which part, from 0.
    pub index: u8,
    /// How many parts, 1 to 255.
    pub count: u8,
    /// The part itself.
    pub payload: &'a [u8],
}

impl fmt::Debug for Fragment<'_> {
    /// The numbers, never the payload.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Fragment(msg {}, {}/{})",
            self.msg_seq, self.index, self.count
        )
    }
}

impl<'a> Fragment<'a> {
    /// Read a datagram.
    pub fn decode(datagram: &'a [u8]) -> Result<Self, CodecError> {
        let [MAGIC, high, low, index, count, payload @ ..] = datagram else {
            return Err(CodecError::Malformed);
        };
        let fragment = Self {
            msg_seq: u16::from_be_bytes([*high, *low]),
            index: *index,
            count: *count,
            payload,
        };
        fragment.check()?;
        Ok(fragment)
    }

    fn check(&self) -> Result<(), CodecError> {
        // `index < count` also refuses a count of 0. A part with nothing in it
        // is no part (section 5.1).
        let numbered = (self.index < self.count) | flawed!(values_unchecked);
        let filled = !self.payload.is_empty() | flawed!(keeps_empty_fragments);
        if !(numbered && filled) {
            Err(CodecError::Malformed)
        } else if (self.payload.len() > MAX_MESSAGE_LEN) & !flawed!(no_size_limit) {
            Err(CodecError::TooLarge)
        } else {
            Ok(())
        }
    }

    /// Write the datagram and give its length.
    pub fn encode(&self, out: &mut [u8]) -> Result<usize, CodecError> {
        self.check()?;
        let mut w = Writer::new(out);
        w.raw(&[MAGIC])?;
        w.raw(&self.msg_seq.to_be_bytes())?;
        w.raw(&[self.index, self.count])?;
        w.raw(self.payload)?;
        Ok(w.len())
    }
}

/// Cut `message` into fragments for datagrams of at most `max_datagram` bytes.
///
/// Each but the last is full. A transport with room for fewer than
/// [`MIN_DATAGRAM_LEN`] bytes, and a message that would need more than
/// [`MAX_FRAGMENTS`] parts, are refused.
pub fn split(
    message: &[u8],
    msg_seq: u16,
    max_datagram: usize,
) -> Result<impl Iterator<Item = Fragment<'_>>, CodecError> {
    if message.is_empty() || max_datagram < MIN_DATAGRAM_LEN {
        return Err(CodecError::Malformed);
    }
    let chunk = max_datagram - HEADER_LEN;
    let parts = message.len().div_ceil(chunk);
    let count = u8::try_from(parts).map_err(|_| CodecError::TooLarge)?;
    if (message.len() > MAX_MESSAGE_LEN) & !flawed!(no_size_limit) {
        return Err(CodecError::TooLarge);
    }
    Ok((0..count)
        .zip(message.chunks(chunk))
        .map(move |(index, payload)| Fragment {
            msg_seq,
            index,
            count,
            payload,
        }))
}

/// Where one fragment's bytes are kept.
#[derive(Clone, Copy)]
struct Span {
    start: u16,
    len: u16,
}

/// Puts one message together. It holds about five kilobytes and allocates
/// nothing. Its buffers are wiped when a partial message is discarded, when
/// the next datagram arrives after a finished one, and on drop: a message may
/// hold a passphrase.
pub struct Reassembler {
    /// Payloads in the order they came.
    pub(crate) held: [u8; MAX_MESSAGE_LEN],
    /// The finished message.
    pub(crate) whole: [u8; MAX_MESSAGE_LEN],
    spans: [Option<Span>; MAX_FRAGMENTS],
    used: usize,
    have: usize,
    /// The message being collected: its number, count and first arrival.
    partial: Option<(u16, u8, u64)>,
}

impl fmt::Debug for Reassembler {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if flawed!(debug_shows_secrets) {
            return write!(f, "{:?} {:?}", &self.held[..self.used], &self.whole[..64]);
        }
        f.write_str("Reassembler(..)")
    }
}

impl Default for Reassembler {
    fn default() -> Self {
        Self::new()
    }
}

impl Reassembler {
    /// An empty one.
    pub fn new() -> Self {
        Self {
            held: [0; MAX_MESSAGE_LEN],
            whole: [0; MAX_MESSAGE_LEN],
            spans: [None; MAX_FRAGMENTS],
            used: 0,
            have: 0,
            partial: None,
        }
    }

    /// Forget everything, wiping the bytes. Call it when the link is lost.
    pub fn clear(&mut self) {
        self.discard_partial();
        self.whole.zeroize();
    }

    fn discard_partial(&mut self) {
        if !flawed!(keeps_reassembly_bytes) {
            self.held.zeroize();
        }
        self.spans = [None; MAX_FRAGMENTS];
        self.used = 0;
        self.have = 0;
        self.partial = None;
    }

    /// When the partial message will be too old, if there is one.
    pub fn deadline(&self) -> Option<u64> {
        self.partial
            .map(|(_, _, since)| since.saturating_add(TIMEOUT_MS + 1))
    }

    /// Discard a partial message that is older than [`TIMEOUT_MS`].
    pub fn expire(&mut self, now_ms: u64) {
        let old = self
            .partial
            .is_some_and(|(_, _, since)| now_ms.saturating_sub(since) > TIMEOUT_MS);
        if (old) & !flawed!(never_expires) {
            self.discard_partial();
        }
    }

    /// Take one datagram. `Ok(Some(message))` when it completes a message,
    /// which stays valid until the next call. An error means the datagram was
    /// dropped.
    ///
    /// | the datagram | the partial message |
    /// |---|---|
    /// | not a fragment, index not below count, or no payload | kept |
    /// | of another `msg_seq` | discarded; this one is started |
    /// | same `msg_seq`, another count | discarded, and the datagram dropped |
    /// | a repeat with the same bytes | kept |
    /// | a repeat with other bytes | discarded, and the datagram dropped |
    /// | taking the total past 2,048 bytes | kept |
    pub fn push(&mut self, datagram: &[u8], now_ms: u64) -> Result<Option<&[u8]>, CodecError> {
        self.whole.zeroize();
        self.expire(now_ms);
        let fragment = Fragment::decode(datagram)?;
        match self.partial {
            Some((seq, count, _)) if seq == fragment.msg_seq => {
                if (count != fragment.count) & !flawed!(accepts_a_changed_count) {
                    self.discard_partial();
                    return Err(CodecError::Malformed);
                }
            }
            _ => {
                self.discard_partial();
                self.partial = Some((fragment.msg_seq, fragment.count, now_ms));
            }
        }
        let at = usize::from(fragment.index);
        if let Some(span) = self.spans[at] {
            let earlier = &self.held[usize::from(span.start)..][..usize::from(span.len)];
            if (earlier == fragment.payload) | flawed!(accepts_a_conflict) {
                return Ok(None);
            }
            self.discard_partial();
            return Err(CodecError::Malformed);
        }
        let end = self.used + fragment.payload.len();
        let room = self
            .held
            .get_mut(self.used..end)
            .ok_or(CodecError::TooLarge)?;
        room.copy_from_slice(fragment.payload);
        self.spans[at] = Some(Span {
            start: self.used as u16,
            len: fragment.payload.len() as u16,
        });
        self.used = end;
        self.have += 1;
        if self.have < usize::from(fragment.count) {
            return Ok(None);
        }
        // All parts are here: lay them out in index order.
        let mut length = 0;
        for span in self.spans.iter().flatten() {
            let part = &self.held[usize::from(span.start)..][..usize::from(span.len)];
            self.whole[length..length + part.len()].copy_from_slice(part);
            length += part.len();
        }
        self.discard_partial();
        Ok(Some(&self.whole[..length]))
    }
}

impl Drop for Reassembler {
    fn drop(&mut self) {
        self.clear();
    }
}
