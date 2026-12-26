//! One faulty in-memory implementation of every port.
//!
//! Each fake asks a `fault-plan` script before each operation, so a test can
//! say "fail the third append" and get the same run every time. Waiting
//! happens on a [`mono_clock::SimClock`].
//!
//! A fake can do nothing its plan does not say: with an empty plan it passes
//! the conformance suite of its port.

mod clocks;
mod facts;
mod http;
mod journal;
mod link;
mod secret;

pub use clocks::{EntropyEffect, FakeClock, FakeEntropy, FakeWallClock, WallEffect};
pub use facts::{FactsEffect, FactsOp, FakeFacts};
pub use http::{FakeHttp, HttpEffect, HttpOp, Server};
pub use journal::{FakeJournal, JournalEffect, JournalOp};
pub use link::{FakeConnector, FakeLink, IdentityEffect, ReplyEffect, ENDLESS_CHUNK};
pub use secret::{FakeSecrets, SecretEffect, SecretOp};

// Port 1's lower half (timeouts, partial writes, disconnects) is
// `device-link`'s own fake, reused rather than copied.
pub use device_link::fake::{LinkEffect, LinkOp, MemoryConnector, MemoryLink, CAPACITY};
