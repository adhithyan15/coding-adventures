//! Port 3: secrets. The pairing token and the box key seed.
//!
//! A [`Slot`] is a fixed name, never a path, so no input from outside can
//! choose where a secret is read or written.

use alloc::string::String;
use core::fmt;

/// A password, token or seed. It cannot be printed by accident: `Debug`
/// hides it. (Moved here from `edge-agent`.)
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(text: impl Into<String>) -> Secret {
        Secret(text.into())
    }
    /// The one way to read it; every call is a place to look at in review.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(***)")
    }
}

/// The secrets there are. Adding one is a change to this list.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Slot {
    PairedServer,
    DeviceKey,
    /// The narrow credential of a box paired in the cleartext LAN mode. Never
    /// the paired server's token (PRN32 section 5).
    LanClient,
}

/// Why the store could not do it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SecretError {
    /// Not readable yet (a phone not unlocked since it started). Try later;
    /// this is not the same as "there is no secret".
    Locked,
    Denied,
    /// Something is there and cannot be read back.
    Corrupt,
    Full,
    Os(i64),
}

/// The secret store port.
pub trait SecretStore {
    /// `Ok(None)`: nothing was ever saved, or it was deleted.
    fn load(&mut self, slot: Slot) -> Result<Option<Secret>, SecretError>;
    /// Replaces the slot's value, all or nothing.
    fn save(&mut self, slot: Slot, value: &Secret) -> Result<(), SecretError>;
    /// Deleting an empty slot succeeds.
    fn delete(&mut self, slot: Slot) -> Result<(), SecretError>;
}
