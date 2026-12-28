//! The app core trait, and the two steps a host takes through it.
//!
//! A core is a value holding the application's state. It is given events and
//! returns slots; it is given nothing else, so it can reach no file, clock or
//! network through this seam (CLAUDE.md rules 17 and 18).
//!
//! # Atomic steps
//!
//! A refused step must leave the app as it was. Rather than ask every core to
//! validate before it mutates, the seam runs the step on a **copy** and keeps
//! the copy only when everything succeeded, including the caps on the slots
//! that come out:
//!
//! ```text
//!   core ──clone──> draft ──dispatch(event)──> slots ──within caps?──┐
//!    ^                                                              │ yes
//!    └──────────────────────────── draft ───────────────────────────┘
//!              (any "no" on the way drops the draft)
//! ```
//!
//! So a core is `Clone`, and `clone` must copy its state: a core that shares
//! state between clones through `Rc` or `Arc` cells would defeat this.

use crate::{Caps, Event, SeamError, Slots};

/// Application behaviour, with no Serde and no host.
pub trait AppCore: Clone {
    /// The slots of a newly created app.
    fn start(&mut self) -> Result<Slots, SeamError>;

    /// Apply one event and return the whole new set of slots.
    ///
    /// Answer [`SeamError::UnknownEvent`] for a name the core does not know.
    fn dispatch(&mut self, event: &Event) -> Result<Slots, SeamError>;
}

/// Run `step` on a copy of `core`, keeping the copy only if `step` and
/// `accept` both succeed.
fn commit<C: AppCore, T>(
    core: &mut C,
    step: impl FnOnce(&mut C) -> Result<Slots, SeamError>,
    accept: impl FnOnce(Slots) -> Result<T, SeamError>,
) -> Result<T, SeamError> {
    let mut draft = core.clone();
    let accepted = step(&mut draft).and_then(accept)?;
    *core = draft;
    Ok(accepted)
}

/// Start the core and return slots that are within the caps.
pub fn start<C: AppCore>(core: &mut C, caps: &Caps) -> Result<Slots, SeamError> {
    commit(core, C::start, |slots| {
        slots.check(&caps.slots)?;
        Ok(slots)
    })
}

/// Give the core one event and return slots that are within the caps.
pub fn dispatch<C: AppCore>(core: &mut C, event: &Event, caps: &Caps) -> Result<Slots, SeamError> {
    event.check(&caps.event)?;
    commit(
        core,
        |draft| draft.dispatch(event),
        |slots| {
            slots.check(&caps.slots)?;
            Ok(slots)
        },
    )
}

/// Start the core and return its first slots as bytes, so that a byte host
/// never holds a started core whose slots it could not receive.
pub fn start_bytes<C: AppCore>(core: &mut C, caps: &Caps) -> Result<Vec<u8>, SeamError> {
    commit(core, C::start, |slots| {
        crate::encode_slots(&slots, &caps.slots)
    })
}

/// The whole seam in bytes: hostile event bytes in, slot bytes out. The wire
/// byte cap on the slots is part of accepting the step, so a refusal never
/// leaves the core ahead of its host.
pub fn dispatch_bytes<C: AppCore>(
    core: &mut C,
    event: &[u8],
    caps: &Caps,
) -> Result<Vec<u8>, SeamError> {
    let event = crate::decode_event(event, &caps.event)?;
    commit(
        core,
        |draft| draft.dispatch(&event),
        |slots| crate::encode_slots(&slots, &caps.slots),
    )
}
