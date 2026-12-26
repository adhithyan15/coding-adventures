//! The attempt-counts profile (RAD02 6.4.11): a store with a fallback, where
//! losing the newest record must never lower a count.
//!
//! A lost slot leaves a record one write old. So whenever an open says the
//! record came out of a recovery, the caller's counts are charged once more,
//! and that charge is committed **before** the store counts as open. The doubt
//! flag in the record keeps the duty alive across a power cut.

use mono_clock::Wait;

use crate::flash::FlashRegion;
use crate::mutant::mutant;
use crate::store::{Opened, RotatingStore, Written};

/// Writes the charged form of the old payload (first argument) into the
/// second and returns its length, or `None` if it cannot.
pub type Charge<'a> = dyn FnMut(&[u8], &mut [u8]) -> Option<usize> + 'a;

/// How many times an `Unknown` or unsealed open is repeated in all.
const OPENS: u32 = 3;

/// Why the attempts store is not open. Refuse whatever the counts guard.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AttemptsError {
    /// The store keeps no fallback, or `spare` is shorter than twice the
    /// payload bound. Nothing was done.
    Config,
    /// Every slot is blank.
    Unformatted,
    /// No slot is valid.
    Corrupt,
    /// Still `Unknown` or unsealed after three opens.
    Unknown,
    /// The recovered record could not be charged, or the charge did not
    /// commit.
    Charge,
}

/// Opens an attempts store. After `Ok`, `store.current()` is the record to
/// count from.
///
/// `charge(record, out)` must write into `out` the record with one more
/// attempt charged in every budget, and return its length; `None` if it cannot.
/// `spare` holds both copies and is cleared before return.
pub fn open_attempts<F: FlashRegion>(
    store: &mut RotatingStore<'_, F>,
    spare: &mut [u8],
    wait: Wait,
    charge: &mut Charge<'_>,
) -> Result<(), AttemptsError> {
    let max = usize::from(store.config().payload_max);
    if !store.config().keep_fallback || spare.len() < 2 * max {
        return Err(AttemptsError::Config);
    }
    let (old, new) = spare.split_at_mut(max);
    let new = &mut new[..max];
    for _ in 0..OPENS {
        let (len, recovered) = match store.open(wait) {
            Opened::Current { record, report } if report.sealed => {
                old[..record.len()].copy_from_slice(record);
                (record.len(), report.recovered)
            }
            Opened::Current { .. } | Opened::Unknown => continue,
            Opened::Unformatted => return Err(AttemptsError::Unformatted),
            Opened::Corrupt => return Err(AttemptsError::Corrupt),
        };
        if !recovered || mutant!(store.mutants, DeferCharge) {
            coding_adventures_zeroize::zeroize_bytes(old);
            return Ok(());
        }
        let written = charge(&old[..len], new)
            .filter(|&n| n <= max)
            .map(|n| store.write(&new[..n], wait));
        coding_adventures_zeroize::zeroize_bytes(old);
        coding_adventures_zeroize::zeroize_bytes(new);
        return match written {
            Some(Ok(Written::Committed { sealed: true })) => Ok(()),
            _ => Err(AttemptsError::Charge),
        };
    }
    Err(AttemptsError::Unknown)
}
