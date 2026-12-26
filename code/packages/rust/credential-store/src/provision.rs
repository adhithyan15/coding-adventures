//! Re-provisioning (RAD02 6.4.11): **for the provisioning tool only**. This
//! module exists under the `provisioning` feature, which field firmware must
//! not enable; nothing else in the crate formats a counter region or a replay
//! store.
//!
//! The tool erases the whole region, verifies it blank, formats, and writes
//! the first record. A cut at any point is handled by running it again from
//! the erase. The attestation arguments are the operator's word: the crate
//! cannot check them, it only makes the claim impossible to leave out.

use mono_clock::Wait;

use crate::counter::CounterConfig;
use crate::flash::{FlashError, FlashRegion};
use crate::layout::{ConfigError, PAIRS_MIN};
use crate::replay::{empty_record, ReplayConfig};
use crate::store::{RotatingStore, Written};

/// What the operator attests before a counter region starts again.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CounterAttestation {
    /// The device has a new extended address.
    NewExtendedAddress,
    /// Every key this address ever sent under is replaced.
    AllKeysReplaced,
}

/// What the operator attests before a replay store starts again. A new
/// extended address alone is not enough.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ReplayAttestation {
    /// Every key under which this device accepted a secured frame, link keys
    /// that protect key transport included, is replaced, **and the tool has
    /// already removed the old keys from the device**.
    AllKeysReplacedAndRemoved,
}

/// Why provisioning did not finish. Run it again from the start.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ProvisionError {
    /// The parameters or buffer are unusable.
    Config(ConfigError),
    /// The region would not erase to blank.
    Erase(FlashError),
    /// The format or the first write did not commit and seal.
    Commit,
}

/// Erases every block of the region and verifies all of it blank.
fn erase_region<F: FlashRegion>(flash: &mut F, wait: Wait) -> Result<(), ProvisionError> {
    let geometry = flash.geometry();
    let len = geometry
        .block_bytes
        .checked_mul(u32::from(geometry.blocks))
        .ok_or(ProvisionError::Config(ConfigError::Geometry))?;
    let mut cause = FlashError::VerifyFailed;
    for _ in 0..3 {
        let mut result = Ok(());
        for block in 0..geometry.blocks {
            result = result.and_then(|()| flash.erase(block, wait));
        }
        let blank = result
            .and_then(|()| flash.sync(wait))
            .and_then(|()| flash.blank_check(0, len, wait));
        match blank {
            Ok(true) => return Ok(()),
            Ok(false) => cause = FlashError::VerifyFailed,
            Err(e) => cause = e,
        }
    }
    Err(ProvisionError::Erase(cause))
}

/// Format and then the first write, both committed and sealed.
fn start<F: FlashRegion>(
    store: &mut RotatingStore<'_, F>,
    first: &[u8],
    wait: Wait,
) -> Result<(), ProvisionError> {
    let sealed = Ok(Written::Committed { sealed: true });
    if store.format(wait).ok() != sealed.ok() || store.write(first, wait) != sealed {
        return Err(ProvisionError::Commit);
    }
    Ok(())
}

/// Starts a counter region at `first_ceiling`.
pub fn provision_counter<F: FlashRegion>(
    flash: &mut F,
    config: CounterConfig,
    first_ceiling: u64,
    _attestation: CounterAttestation,
    work: &mut [u8],
    wait: Wait,
) -> Result<(), ProvisionError> {
    counter_with(flash, config, first_ceiling, work, wait, PAIRS_MIN)
}

/// `provision_counter` with the pair minimum chosen by the explorer.
pub(crate) fn counter_with<F: FlashRegion>(
    flash: &mut F,
    config: CounterConfig,
    first_ceiling: u64,
    work: &mut [u8],
    wait: Wait,
    pairs: u32,
) -> Result<(), ProvisionError> {
    let store_config = config.store().map_err(ProvisionError::Config)?;
    if first_ceiling > config.limit {
        return Err(ProvisionError::Config(ConfigError::Profile));
    }
    // Check the parameters before anything is erased.
    RotatingStore::with_pairs(&mut *flash, store_config, work, pairs)
        .map_err(ProvisionError::Config)?;
    erase_region(flash, wait)?;
    let mut store = RotatingStore::with_pairs(flash, store_config, work, pairs)
        .map_err(ProvisionError::Config)?;
    start(&mut store, &config.record(first_ceiling), wait)
}

/// Starts a replay store with an empty table.
pub fn provision_replay<F: FlashRegion, const E: usize, const K: usize>(
    flash: &mut F,
    config: ReplayConfig,
    _attestation: ReplayAttestation,
    work: &mut [u8],
    wait: Wait,
) -> Result<(), ProvisionError> {
    let store_config = config.store(E, K).map_err(ProvisionError::Config)?;
    RotatingStore::new(&mut *flash, store_config, work).map_err(ProvisionError::Config)?;
    erase_region(flash, wait)?;
    let mut store =
        RotatingStore::new(flash, store_config, work).map_err(ProvisionError::Config)?;
    start(&mut store, &empty_record(), wait)
}
