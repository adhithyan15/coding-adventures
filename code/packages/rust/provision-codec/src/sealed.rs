//! The sealed envelope of section 5.5.
//!
//! ```text
//!   0x10 | session id (8) | counter (u64) | ciphertext and tag
//!   <------------- header, 17 ----------->
//! ```
//!
//! The header is also the additional authenticated data of the AEAD (section
//! 6.3). This crate only frames; it opens nothing and checks no counter.

use core::fmt;

use crate::tlv::Writer;
use crate::{CodecError, MAX_MESSAGE_LEN};

const SEALED: u8 = 0x10;
/// Bytes before the ciphertext.
pub const HEADER_LEN: usize = 17;
/// Bytes of the authentication tag (ChaCha20-Poly1305).
pub const TAG_LEN: usize = 16;
/// The shortest ciphertext: a tag, and one byte of plaintext for the type.
const MIN_CIPHERTEXT_LEN: usize = TAG_LEN + 1;

/// A sealed record.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Sealed<'a> {
    /// Which session.
    pub session_id: &'a [u8; 8],
    /// The record number.
    pub counter: u64,
    /// Ciphertext followed by the tag.
    pub ciphertext: &'a [u8],
}

impl fmt::Debug for Sealed<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Sealed(..)")
    }
}

fn length_ok(ciphertext: &[u8]) -> Result<(), CodecError> {
    if (ciphertext.len() > MAX_MESSAGE_LEN - HEADER_LEN) & !flawed!(no_size_limit) {
        Err(CodecError::TooLarge)
    } else if (ciphertext.len() < MIN_CIPHERTEXT_LEN) & !flawed!(values_unchecked) {
        Err(CodecError::Malformed)
    } else {
        Ok(())
    }
}

impl<'a> Sealed<'a> {
    /// The header: `0x10 || session id || counter`.
    pub fn header(&self) -> [u8; HEADER_LEN] {
        let mut header = [SEALED; HEADER_LEN];
        header[1..9].copy_from_slice(self.session_id);
        header[9..].copy_from_slice(&self.counter.to_be_bytes());
        header
    }

    /// Read a whole message.
    pub fn decode(message: &'a [u8]) -> Result<Self, CodecError> {
        let [SEALED, rest @ ..] = message else {
            return Err(CodecError::Malformed);
        };
        let (session_id, rest) = rest.split_first_chunk().ok_or(CodecError::Malformed)?;
        let (counter, ciphertext) = rest.split_first_chunk().ok_or(CodecError::Malformed)?;
        length_ok(ciphertext)?;
        Ok(Self {
            session_id,
            counter: u64::from_be_bytes(*counter),
            ciphertext,
        })
    }

    /// Write the message and give its length.
    pub fn encode(&self, out: &mut [u8]) -> Result<usize, CodecError> {
        length_ok(self.ciphertext)?;
        let mut w = Writer::new(out);
        w.raw(&self.header())?;
        w.raw(self.ciphertext)?;
        Ok(w.len())
    }
}
