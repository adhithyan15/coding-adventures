//! The owner of a wipe request (RAD02 6.4.6).
//!
//! A forced reset whose BUSY pairs are all spent leaves no mark that survives
//! a cut. So until the wipe is finished, an open may say `sealed: true` while
//! the remains of a record are still at rest. Only one kind of answer ends a
//! wipe: a write that returns `Committed { sealed: true }`, because every other
//! slot has then been erased and verified.
//!
//! ```text
//! open says            the owner does
//! Current (any flags)  reset (a write of the empty record, no fallback)
//! Unformatted/Corrupt  format
//! Unknown              forced reset
//! then: Committed { sealed: true } is done; anything else is repeated
//! ```
//!
//! **What the caller still has to do.** Record the request where a power cut
//! cannot lose it, not in this store, *before* calling [`wipe`]; clear it only
//! after `Ok`; call [`wipe`] again for a request still on record at boot. A
//! caller with no such place must not report the wipe done before `Ok`, and
//! must tell whoever asked that after a power cut to ask again.

use mono_clock::Wait;

use crate::flash::FlashRegion;
use crate::mutant::mutant;
use crate::store::{Opened, RotatingStore, Written};

/// No write of the wipe was sealed within the attempts allowed. Report "not
/// wiped", never "done", and keep the request.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct NotWiped;

/// Wipes a store: after `Ok` it holds the empty record and nothing else.
///
/// `attempts` bounds the tries made for this request; each is one open and one
/// reset, format or forced reset. With 0 nothing is done.
pub fn wipe<F: FlashRegion>(
    store: &mut RotatingStore<'_, F>,
    attempts: u8,
    wait: Wait,
) -> Result<(), NotWiped> {
    for _ in 0..attempts {
        let written = match store.open(wait) {
            Opened::Current { report, .. } => {
                if report.sealed && mutant!(store.mutants, WipeTrustsSealed) {
                    return Ok(());
                }
                store.reset(wait).ok()
            }
            Opened::Unformatted | Opened::Corrupt => store.format(wait).ok(),
            Opened::Unknown => store.forced_reset(wait).ok(),
        };
        let unsealed_will_do = mutant!(store.mutants, WipeAcceptsUnsealed);
        if let Some(Written::Committed { sealed }) = written {
            if sealed || unsealed_will_do {
                return Ok(());
            }
        }
    }
    Err(NotWiped)
}
