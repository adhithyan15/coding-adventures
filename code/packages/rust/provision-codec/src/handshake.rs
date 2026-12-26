//! The handshake messages of section 5.4. They are **not** sealed: anyone can
//! read them and anyone can forge one.
//!
//! | type | message | fields |
//! |---|---|---|
//! | `0x01` | `Hello` | versions, suites, installer nonce |
//! | `0x02` | `HelloReply` | version, suite, session id, device nonce, salt, iterations, device versions, device suites, code class |
//! | `0x03` | `ShareP` | the installer's share |
//! | `0x04` | `ShareV` | the device's share and confirmation |
//! | `0x05` | `ConfirmP` | the installer's confirmation |
//! | `0x0F` | `Refuse` | error code, and seconds to wait when rate limited |
//!
//! This layer checks sizes. Whether a share is a point of the curve, and
//! whether an iteration count is acceptable, are the key exchange's to check.

use core::fmt;

use crate::tlv::{byte, fixed, parse, required, short, word, Writer};
use crate::{CodecError, Decoded, MAX_MESSAGE_LEN};

const HELLO: u8 = 0x01;
const HELLO_REPLY: u8 = 0x02;
const SHARE_P: u8 = 0x03;
const SHARE_V: u8 = 0x04;
const CONFIRM_P: u8 = 0x05;
const REFUSE: u8 = 0x0F;

/// A list of 16-bit numbers as it is on the wire: 2 to 16 bytes, so one to
/// eight entries, each big-endian. The order is kept as given.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct U16List<'a>(&'a [u8]);

impl<'a> U16List<'a> {
    /// Check the bytes of a list.
    pub fn from_be_bytes(bytes: &'a [u8]) -> Result<Self, CodecError> {
        let sized = (2..=16).contains(&bytes.len()) && bytes.len().is_multiple_of(2);
        if (!sized) & !flawed!(values_unchecked) {
            return Err(CodecError::Malformed);
        }
        Ok(Self(bytes))
    }

    /// The bytes on the wire.
    pub fn as_be_bytes(self) -> &'a [u8] {
        self.0
    }

    /// The numbers.
    pub fn iter(self) -> impl Iterator<Item = u16> + 'a {
        let (pairs, _) = self.0.as_chunks::<2>();
        pairs.iter().map(|pair| u16::from_be_bytes(*pair))
    }
}

/// The installer's first message.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Hello<'a> {
    /// Protocol versions the installer speaks.
    pub versions: U16List<'a>,
    /// Cipher suites it speaks.
    pub suites: U16List<'a>,
    /// Fresh random bytes of the installer.
    pub nonce: &'a [u8; 16],
}

/// The device's answer to `Hello`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct HelloReply<'a> {
    /// The chosen version.
    pub version: u16,
    /// The chosen suite.
    pub suite: u16,
    /// Names this session in sealed records.
    pub session_id: &'a [u8; 8],
    /// Fresh random bytes of the device.
    pub nonce: &'a [u8; 16],
    /// The password salt, 16 to 32 bytes.
    pub salt: &'a [u8],
    /// The password stretching count.
    pub iterations: u32,
    /// All versions the device speaks, so the choice can be checked.
    pub device_versions: U16List<'a>,
    /// All suites the device speaks.
    pub device_suites: U16List<'a>,
    /// 1 for a static code, 2 for a per-arming code. No other value.
    pub code_class: u8,
}

/// The device says no. **Unauthenticated.**
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Refuse {
    /// The error's number. PRV00 assigns none yet.
    pub code: u16,
    /// Seconds to wait. The specification allows it only with `RateLimited`;
    /// without error numbers that cannot be checked here.
    pub retry_after_seconds: Option<u32>,
}

// `Debug` of each of these names the type and shows none of its bytes: they are
// unauthenticated input.
impl fmt::Debug for U16List<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("U16List(..)")
    }
}

impl fmt::Debug for Hello<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Hello(..)")
    }
}

impl fmt::Debug for HelloReply<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("HelloReply(..)")
    }
}

impl fmt::Debug for Refuse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Refuse(..)")
    }
}

/// One handshake message.
///
/// `Debug` names the message and shows none of its bytes: they are
/// unauthenticated input.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Handshake<'a> {
    /// `0x01`.
    Hello(Hello<'a>),
    /// `0x02`.
    HelloReply(HelloReply<'a>),
    /// `0x03`.
    ShareP {
        /// An uncompressed curve point.
        share_p: &'a [u8; 65],
    },
    /// `0x04`.
    ShareV {
        /// An uncompressed curve point.
        share_v: &'a [u8; 65],
        /// The device's confirmation tag.
        confirm_v: &'a [u8; 32],
    },
    /// `0x05`.
    ConfirmP {
        /// The installer's confirmation tag.
        confirm_p: &'a [u8; 32],
    },
    /// `0x0F`.
    Refuse(Refuse),
}

impl fmt::Debug for Handshake<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Hello(_) => "Hello(..)",
            Self::HelloReply(_) => "HelloReply(..)",
            Self::ShareP { .. } => "ShareP(..)",
            Self::ShareV { .. } => "ShareV(..)",
            Self::ConfirmP { .. } => "ConfirmP(..)",
            Self::Refuse(_) => "Refuse(..)",
        })
    }
}

fn salt_ok(salt: &[u8]) -> bool {
    (16..=32).contains(&salt.len()) | flawed!(values_unchecked)
}

fn class_ok(class: u8) -> bool {
    matches!(class, 1 | 2) | flawed!(values_unchecked)
}

impl<'a> Handshake<'a> {
    /// Read a whole message.
    pub fn decode(message: &'a [u8]) -> Result<Decoded<Self>, CodecError> {
        if (message.len() > MAX_MESSAGE_LEN) & !flawed!(no_size_limit) {
            return Err(CodecError::TooLarge);
        }
        let (&kind, body) = message.split_first().ok_or(CodecError::Malformed)?;
        let (value, skipped) = match kind {
            HELLO => {
                let f = parse(body, [1, 2, 3])?;
                let [versions, suites, nonce] = f.value;
                let hello = Hello {
                    versions: U16List::from_be_bytes(required(versions)?)?,
                    suites: U16List::from_be_bytes(required(suites)?)?,
                    nonce: fixed(nonce)?,
                };
                (Self::Hello(hello), f.skipped)
            }
            HELLO_REPLY => {
                let f = parse(body, [1, 2, 3, 4, 5, 6, 7, 8, 9])?;
                let [version, suite, session, nonce, salt, iterations, versions, suites, class] =
                    f.value;
                let reply = HelloReply {
                    version: short(version)?,
                    suite: short(suite)?,
                    session_id: fixed(session)?,
                    nonce: fixed(nonce)?,
                    salt: required(salt)?,
                    iterations: word(iterations)?,
                    device_versions: U16List::from_be_bytes(required(versions)?)?,
                    device_suites: U16List::from_be_bytes(required(suites)?)?,
                    code_class: byte(class)?,
                };
                if !salt_ok(reply.salt) || !class_ok(reply.code_class) {
                    return Err(CodecError::Malformed);
                }
                (Self::HelloReply(reply), f.skipped)
            }
            SHARE_P => {
                let f = parse(body, [1])?;
                let share_p = fixed(f.value[0])?;
                (Self::ShareP { share_p }, f.skipped)
            }
            SHARE_V => {
                let f = parse(body, [1, 2])?;
                let [share, confirm] = f.value;
                let message = Self::ShareV {
                    share_v: fixed(share)?,
                    confirm_v: fixed(confirm)?,
                };
                (message, f.skipped)
            }
            CONFIRM_P => {
                let f = parse(body, [1])?;
                let confirm_p = fixed(f.value[0])?;
                (Self::ConfirmP { confirm_p }, f.skipped)
            }
            REFUSE => {
                let f = parse(body, [1, 2])?;
                let [code, retry] = f.value;
                let refuse = Refuse {
                    code: short(code)?,
                    retry_after_seconds: match retry {
                        Some(_) => Some(word(retry)?),
                        None => None,
                    },
                };
                (Self::Refuse(refuse), f.skipped)
            }
            _ => return Err(CodecError::Malformed),
        };
        Ok(Decoded { value, skipped })
    }

    /// Write the message into `out` and give its length. A value that a
    /// decoder would refuse is refused here too.
    pub fn encode(&self, out: &mut [u8]) -> Result<usize, CodecError> {
        let mut w = Writer::new(out);
        match *self {
            Self::Hello(h) => {
                w.raw(&[HELLO])?;
                w.field(1, h.versions.0)?;
                w.field(2, h.suites.0)?;
                w.field(3, h.nonce)?;
            }
            Self::HelloReply(r) => {
                if !salt_ok(r.salt) || !class_ok(r.code_class) {
                    return Err(CodecError::Malformed);
                }
                w.raw(&[HELLO_REPLY])?;
                w.field(1, &r.version.to_be_bytes())?;
                w.field(2, &r.suite.to_be_bytes())?;
                w.field(3, r.session_id)?;
                w.field(4, r.nonce)?;
                w.field(5, r.salt)?;
                w.field(6, &r.iterations.to_be_bytes())?;
                w.field(7, r.device_versions.0)?;
                w.field(8, r.device_suites.0)?;
                w.field(9, &[r.code_class])?;
            }
            Self::ShareP { share_p } => {
                w.raw(&[SHARE_P])?;
                w.field(1, share_p)?;
            }
            Self::ShareV { share_v, confirm_v } => {
                w.raw(&[SHARE_V])?;
                w.field(1, share_v)?;
                w.field(2, confirm_v)?;
            }
            Self::ConfirmP { confirm_p } => {
                w.raw(&[CONFIRM_P])?;
                w.field(1, confirm_p)?;
            }
            Self::Refuse(r) => {
                w.raw(&[REFUSE])?;
                w.field(1, &r.code.to_be_bytes())?;
                if let Some(seconds) = r.retry_after_seconds {
                    w.field(2, &seconds.to_be_bytes())?;
                }
            }
        }
        Ok(w.len())
    }
}
