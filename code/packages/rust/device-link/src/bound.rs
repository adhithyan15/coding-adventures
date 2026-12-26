//! Staying with one physical printer.
//!
//! Two printers of one model look alike: same ids, same place on the bus. A
//! box that swapped them silently could print on the wrong desk, or print a
//! second copy of a job already sitting in the first one's buffer. So a
//! connector can be *bound* to a fingerprint, and then refuses anything else.
//!
//! | bound | the device says | result             |
//! |-------|-----------------|--------------------|
//! | no    | anything        | connected          |
//! | yes   | the same        | connected          |
//! | yes   | another         | `IdentityChanged`  |
//! | yes   | nothing         | `IdentityChanged`  |

use mono_clock::Wait;

use crate::{ByteLink, ConnectError, Connector};

/// A hash of what tells one physical device from another, usually its serial
/// number. Never the number itself, which must not reach a log or a reply.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Fingerprint(pub [u8; 32]);

impl core::fmt::Debug for Fingerprint {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("Fingerprint(***)")
    }
}

/// A link that can say which device is on the other end. The adapter that
/// opens the device does the hashing.
pub trait Identified {
    fn fingerprint(&self) -> Option<Fingerprint>;
}

/// A [`Connector`] that stays with one device.
pub struct BoundConnector<C> {
    inner: C,
    bound: Option<Fingerprint>,
    seen: Option<Fingerprint>,
}

impl<C> BoundConnector<C> {
    pub fn new(inner: C, bound: Option<Fingerprint>) -> Self {
        BoundConnector {
            inner,
            bound,
            seen: None,
        }
    }

    /// From now on connect only to this device; `None`, whichever is there.
    pub fn bind(&mut self, bound: Option<Fingerprint>) {
        self.bound = bound;
    }

    /// The device of the last connection made, to remember and bind to.
    pub fn seen(&self) -> Option<Fingerprint> {
        self.seen
    }
}

impl<C> Connector for BoundConnector<C>
where
    C: Connector,
    C::Link: ByteLink + Identified,
{
    type Link = C::Link;

    fn connect(&mut self, wait: Wait) -> Result<C::Link, ConnectError> {
        let mut link = self.inner.connect(wait)?;
        let found = link.fingerprint();
        if self.bound.is_some() && found != self.bound {
            // Nothing has been written to it, and nothing will be.
            let _ = link.close();
            return Err(ConnectError::IdentityChanged);
        }
        self.seen = found;
        Ok(link)
    }
}
