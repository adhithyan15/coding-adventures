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
//!
//! **An unbound connector accepts device changes**: each connect may reach a
//! different device and succeed. A caller that means to stay with one must
//! bind right after the first connect, having checked that
//! [`seen`](BoundConnector::seen) is `Some`, or use
//! [`pin_first`](BoundConnector::pin_first), which does both and refuses a
//! device that has no fingerprint.

use alloc::boxed::Box;

use mono_clock::Wait;

use crate::{ByteLink, ConnectError, Connector};

/// A hash of what tells one physical device from another, usually its serial
/// number. Never the number itself, which must not reach a log or a reply.
///
/// Serial numbers are short and guessable, so an adapter must use a keyed or
/// salted hash: a plain one can be reversed by trying every number. The bytes
/// must never be logged, nor persisted in plain form.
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

/// A boxed link names the same device.
impl<L: Identified + ?Sized> Identified for Box<L> {
    fn fingerprint(&self) -> Option<Fingerprint> {
        (**self).fingerprint()
    }
}

/// A [`Connector`] that stays with one device.
pub struct BoundConnector<C> {
    inner: C,
    bound: Option<Fingerprint>,
    seen: Option<Fingerprint>,
    /// While unbound, bind to the next device connected.
    pin: bool,
}

impl<C> BoundConnector<C> {
    pub fn new(inner: C, bound: Option<Fingerprint>) -> Self {
        BoundConnector {
            inner,
            bound,
            seen: None,
            pin: false,
        }
    }

    /// Binds to the first device that connects, and refuses one that has no
    /// fingerprint since it could not be told from another. After
    /// `bind(None)` the next device is pinned in the same way.
    pub fn pin_first(inner: C) -> Self {
        BoundConnector {
            pin: true,
            ..Self::new(inner, None)
        }
    }

    /// From now on connect only to this device; `None`, whichever is there
    /// (with [`pin_first`](Self::pin_first): whichever comes next).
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
        let refused = match self.bound {
            Some(_) => found != self.bound,
            None => self.pin && found.is_none(),
        };
        if refused {
            // Nothing has been written to it, and nothing will be.
            let _ = link.close();
            return Err(ConnectError::IdentityChanged);
        }
        if self.pin {
            self.bound = found;
        }
        self.seen = found;
        Ok(link)
    }
}
