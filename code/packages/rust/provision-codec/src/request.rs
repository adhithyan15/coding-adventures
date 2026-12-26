//! The requests of section 5.5: the plaintext inside a sealed record, from
//! installer to device.
//!
//! # Padding
//!
//! `SetCredentials` is the one message whose length would tell an onlooker
//! something: the lengths of the network name and the passphrase. So it is
//! always [`SET_CREDENTIALS_LEN`] bytes, filled out by one more field of zeros:
//!
//! ```text
//!   type | txn | ssid | security | passphrase | hidden | checks | 0x80 padding
//!   <------------------------------ 192 bytes ------------------------------->
//! ```

use core::fmt;

use crate::tlv::{byte, fixed, parse, required, Writer};
use crate::values::{assigned, RequiredChecks};
use crate::{CodecError, Decoded, MAX_MESSAGE_LEN};

/// The whole plaintext length of `SetCredentials`.
pub const SET_CREDENTIALS_LEN: usize = 192;
/// The longest a device may be asked to identify itself, in seconds.
pub const MAX_IDENTIFY_SECONDS: u8 = 30;

const GET_INFO: u8 = 0x20;
const IDENTIFY: u8 = 0x21;
const SCAN: u8 = 0x22;
const GET_SCAN: u8 = 0x23;
const SET_CREDENTIALS: u8 = 0x24;
const APPLY: u8 = 0x25;
const GET_STATUS: u8 = 0x26;
const COMMIT: u8 = 0x27;
const ABORT: u8 = 0x28;
const CLOSE: u8 = 0x29;

const PADDING_TAG: u8 = 0x80;
const ZEROS: [u8; SET_CREDENTIALS_LEN] = [0; SET_CREDENTIALS_LEN];

/// The least security the device may join with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Security {
    /// No passphrase.
    Open = 0,
    /// WPA2 with a passphrase or a 64-digit key.
    Wpa2Personal = 1,
    /// WPA3 with a passphrase.
    Wpa3Personal = 2,
}

impl Security {
    fn from_wire(value: u8) -> Result<Self, CodecError> {
        let all = [Self::Open, Self::Wpa2Personal, Self::Wpa3Personal];
        assigned(&all, |v| v as u8, value)
    }

    /// Whether a passphrase suits this security: none for `Open`; else 8 to 63
    /// printable ASCII bytes, or for WPA2 exactly 64 hexadecimal digits.
    fn accepts(self, passphrase: &[u8]) -> bool {
        let printable = (8..=63).contains(&passphrase.len())
            && passphrase.iter().all(|b| (0x20..=0x7e).contains(b));
        let key = passphrase.len() == 64 && passphrase.iter().all(u8::is_ascii_hexdigit);
        match self {
            Self::Open => passphrase.is_empty(),
            Self::Wpa2Personal => printable || key,
            Self::Wpa3Personal => printable,
        }
    }
}

/// The network to join. It borrows the plaintext it was read from, which the
/// owner of that buffer must wipe; `Debug` shows nothing of the name or the
/// passphrase.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct SetCredentials<'a> {
    /// Names this attempt.
    pub txn: &'a [u8; 16],
    /// The network name, 1 to 32 bytes of anything.
    pub ssid: &'a [u8],
    /// The minimum security.
    pub security: Security,
    /// The secret; see [`Security`].
    pub passphrase: &'a [u8],
    /// Whether the network hides its name.
    pub hidden: bool,
    /// The checks that must pass before the network is kept.
    pub required_checks: RequiredChecks,
}

impl fmt::Debug for SetCredentials<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if flawed!(debug_shows_secrets) {
            return write!(f, "{:?} {:?}", self.ssid, self.passphrase);
        }
        f.write_str("SetCredentials(..)")
    }
}

impl SetCredentials<'_> {
    /// A broken rule of section 5.5 is `Malformed`, whatever the rule;
    /// `TooLarge` is only for a message over 2,048 bytes (section 20.6).
    fn check(&self) -> Result<(), CodecError> {
        if (self.passphrase.len() > 64) & flawed!(long_passphrase_is_too_large) {
            return Err(CodecError::TooLarge);
        }
        let ssid = (1..=32).contains(&self.ssid.len());
        let sound = ssid && self.security.accepts(self.passphrase);
        match (sound) | flawed!(values_unchecked) {
            true => Ok(()),
            false => Err(CodecError::Malformed),
        }
    }
}

/// One request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request<'a> {
    /// `0x20`: what are you.
    GetInfo,
    /// `0x21`: make yourself noticed.
    Identify {
        /// At most [`MAX_IDENTIFY_SECONDS`].
        seconds: u8,
    },
    /// `0x22`: look for networks.
    Scan,
    /// `0x23`: one page of what was found.
    GetScan {
        /// Which page.
        page: u8,
    },
    /// `0x24`.
    SetCredentials(SetCredentials<'a>),
    /// `0x25`: try the staged network.
    Apply {
        /// The attempt.
        txn: &'a [u8; 16],
    },
    /// `0x26`.
    GetStatus {
        /// The attempt.
        txn: &'a [u8; 16],
    },
    /// `0x27`: keep it.
    Commit {
        /// The attempt.
        txn: &'a [u8; 16],
    },
    /// `0x28`: drop it.
    Abort {
        /// The attempt.
        txn: &'a [u8; 16],
    },
    /// `0x29`: end the session.
    Close,
}

/// A body with no field of its own.
fn empty(body: &[u8]) -> Result<u8, CodecError> {
    parse(body, []).map(|f| f.skipped)
}

impl<'a> Request<'a> {
    /// Read the plaintext of a request.
    pub fn decode(message: &'a [u8]) -> Result<Decoded<Self>, CodecError> {
        if (message.len() > MAX_MESSAGE_LEN) & !flawed!(no_size_limit) {
            return Err(CodecError::TooLarge);
        }
        let (&kind, body) = message.split_first().ok_or(CodecError::Malformed)?;
        let txn = |body: &'a [u8]| {
            let f = parse(body, [1])?;
            Ok::<_, CodecError>((fixed::<16>(f.value[0])?, f.skipped))
        };
        let (value, skipped) = match kind {
            GET_INFO => (Self::GetInfo, empty(body)?),
            IDENTIFY => {
                let f = parse(body, [1])?;
                let seconds = byte(f.value[0])?;
                if (seconds > MAX_IDENTIFY_SECONDS) & !flawed!(values_unchecked) {
                    return Err(CodecError::Malformed);
                }
                (Self::Identify { seconds }, f.skipped)
            }
            SCAN => (Self::Scan, empty(body)?),
            GET_SCAN => {
                let f = parse(body, [1])?;
                let page = byte(f.value[0])?;
                (Self::GetScan { page }, f.skipped)
            }
            SET_CREDENTIALS => {
                if (message.len() != SET_CREDENTIALS_LEN) & !flawed!(padding_from_passphrase) {
                    return Err(CodecError::Malformed);
                }
                let f = parse(body, [1, 2, 3, 4, 5, 6, PADDING_TAG])?;
                let [txn, ssid, security, passphrase, hidden, checks, padding] = f.value;
                let hidden = match byte(hidden)? {
                    0 => false,
                    1 => true,
                    _ => return Err(CodecError::Malformed),
                };
                let padding = required(padding)?;
                if padding.iter().any(|&b| b != 0) {
                    return Err(CodecError::Malformed);
                }
                let credentials = SetCredentials {
                    txn: fixed(txn)?,
                    ssid: required(ssid)?,
                    security: Security::from_wire(byte(security)?)?,
                    passphrase: required(passphrase)?,
                    hidden,
                    required_checks: RequiredChecks::from_bits(byte(checks)?)?,
                };
                credentials.check()?;
                (Self::SetCredentials(credentials), f.skipped)
            }
            APPLY => {
                let (txn, skipped) = txn(body)?;
                (Self::Apply { txn }, skipped)
            }
            GET_STATUS => {
                let (txn, skipped) = txn(body)?;
                (Self::GetStatus { txn }, skipped)
            }
            COMMIT => {
                let (txn, skipped) = txn(body)?;
                (Self::Commit { txn }, skipped)
            }
            ABORT => {
                let (txn, skipped) = txn(body)?;
                (Self::Abort { txn }, skipped)
            }
            CLOSE => (Self::Close, empty(body)?),
            _ => return Err(CodecError::Malformed),
        };
        Ok(Decoded { value, skipped })
    }

    /// Write the plaintext into `out` and give its length. For
    /// `SetCredentials` the buffer then holds the passphrase: wipe it after
    /// sealing.
    pub fn encode(&self, out: &mut [u8]) -> Result<usize, CodecError> {
        // All or nothing for the one message with a secret in it: a short
        // buffer is refused before the passphrase is copied into it.
        if matches!(self, Self::SetCredentials(_)) && out.len() < SET_CREDENTIALS_LEN {
            return Err(CodecError::BufferTooSmall);
        }
        let mut w = Writer::new(out);
        match *self {
            Self::GetInfo => w.raw(&[GET_INFO])?,
            Self::Identify { seconds } => {
                if (seconds > MAX_IDENTIFY_SECONDS) & !flawed!(values_unchecked) {
                    return Err(CodecError::Malformed);
                }
                w.raw(&[IDENTIFY])?;
                w.field(1, &[seconds])?;
            }
            Self::Scan => w.raw(&[SCAN])?,
            Self::GetScan { page } => {
                w.raw(&[GET_SCAN])?;
                w.field(1, &[page])?;
            }
            Self::SetCredentials(c) => {
                c.check()?;
                w.raw(&[SET_CREDENTIALS])?;
                w.field(1, c.txn)?;
                w.field(2, c.ssid)?;
                w.field(3, &[c.security as u8])?;
                w.field(4, c.passphrase)?;
                w.field(5, &[u8::from(c.hidden)])?;
                w.field(6, &[c.required_checks.bits()])?;
                // The padding field has three bytes of header of its own.
                let mut padding = SET_CREDENTIALS_LEN.saturating_sub(w.len() + 3);
                if flawed!(padding_from_passphrase) {
                    padding = 64usize.saturating_sub(c.passphrase.len());
                }
                w.field(
                    PADDING_TAG,
                    ZEROS.get(..padding).ok_or(CodecError::TooLarge)?,
                )?;
            }
            Self::Apply { txn } => {
                w.raw(&[APPLY])?;
                w.field(1, txn)?;
            }
            Self::GetStatus { txn } => {
                w.raw(&[GET_STATUS])?;
                w.field(1, txn)?;
            }
            Self::Commit { txn } => {
                w.raw(&[COMMIT])?;
                w.field(1, txn)?;
            }
            Self::Abort { txn } => {
                w.raw(&[ABORT])?;
                w.field(1, txn)?;
            }
            Self::Close => w.raw(&[CLOSE])?,
        }
        Ok(w.len())
    }
}
