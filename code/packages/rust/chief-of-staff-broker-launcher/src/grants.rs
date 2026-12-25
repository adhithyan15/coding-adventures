//! The Windows applier's grant ledger, kept in the daemon's storage (issue
//! 22162).
//!
//! The applier records each access entry it adds, so that one left behind by
//! a crash is removed at the next launch. It opens no file of its own for
//! that record; [`StorageGrantLedger`] is the store it is given:
//!
//! ```text
//!   namespace  chief-of-staff/windows-grants
//!   key        the AppContainer's name, chief-of-staff-broker.<32 hex>
//!   body       the applier's record, stored as it is
//! ```
//!
//! The daemon builds it over its state storage and hands the launcher only
//! this: a [`BrokerProgram`](crate::BrokerProgram) can read and write ledger
//! records, and nothing else in that storage.
//!
//! Every write is conditional on the revision last seen, so a record someone
//! else changed is never written over. A storage failure is passed on as
//! one, never as "no record": the applier then refuses the launch.
//!
//! The adapter touches no operating system, so it is built and tested on
//! every host, though only Windows uses it.

use chief_of_staff_windows_sandbox::{GrantLedgerStore, SaveError, StoredRecord};
use std::sync::Arc;
use storage_core::{Revision, StorageBackend, StorageError, StorageMetadata, StoragePutInput};

/// The storage namespace every ledger record lives in.
pub const GRANT_LEDGER_NAMESPACE: &str = "chief-of-staff/windows-grants";

/// [`GrantLedgerStore`] over one namespace of a [`StorageBackend`].
pub struct StorageGrantLedger(Arc<dyn StorageBackend>);

impl StorageGrantLedger {
    /// The ledger in `storage`, which must be durable and the same from one
    /// daemon run to the next.
    pub fn new(storage: Arc<dyn StorageBackend>) -> Self {
        Self(storage)
    }
}

impl std::fmt::Debug for StorageGrantLedger {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("StorageGrantLedger")
    }
}

impl GrantLedgerStore for StorageGrantLedger {
    fn load(&self, container: &str) -> Result<Option<StoredRecord>, String> {
        self.0
            .get(GRANT_LEDGER_NAMESPACE, container)
            .map(|record| {
                record.map(|record| StoredRecord {
                    revision: record.revision.as_str().to_string(),
                    bytes: record.body,
                })
            })
            .map_err(|error| error.to_string())
    }

    fn save(
        &self,
        container: &str,
        record: &[u8],
        replacing: Option<&str>,
    ) -> Result<String, SaveError> {
        let failed = |error: StorageError| SaveError::Failed(error.to_string());
        let input = StoragePutInput::new(
            GRANT_LEDGER_NAMESPACE,
            container,
            "text/plain",
            StorageMetadata::Object(Vec::new()),
            record.to_vec(),
        )
        .map_err(failed)?;
        let input = match replacing {
            None => input.with_if_absent(),
            Some(revision) => {
                input.with_if_revision(Some(Revision::new(revision).map_err(failed)?))
            }
        };
        match self.0.put(input) {
            Ok(written) => Ok(written.revision.as_str().to_string()),
            Err(StorageError::Conflict { .. }) => Err(SaveError::Conflict),
            Err(error) => Err(failed(error)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use storage_core::InMemoryStorageBackend;

    const CONTAINER: &str = "chief-of-staff-broker.00112233445566778899aabbccddeeff";

    fn bytes(ledger: &StorageGrantLedger) -> Option<Vec<u8>> {
        ledger.load(CONTAINER).unwrap().map(|record| record.bytes)
    }

    #[test]
    fn a_record_is_kept_per_container_and_replaced() {
        let ledger = StorageGrantLedger::new(Arc::new(InMemoryStorageBackend::new()));
        assert_eq!(bytes(&ledger), None);
        let first = ledger.save(CONTAINER, b"first", None).unwrap();
        ledger.save(CONTAINER, b"second", Some(&first)).unwrap();
        assert_eq!(bytes(&ledger), Some(b"second".to_vec()));
        assert_eq!(ledger.load("chief-of-staff-broker.other"), Ok(None));
    }

    #[test]
    fn a_stale_write_is_refused() {
        let backend = Arc::new(InMemoryStorageBackend::new());
        let ledger = StorageGrantLedger::new(Arc::clone(&backend) as Arc<dyn StorageBackend>);
        let first = ledger.save(CONTAINER, b"first", None).unwrap();
        ledger.save(CONTAINER, b"second", Some(&first)).unwrap();
        for stale in [None, Some(first.as_str())] {
            assert_eq!(
                ledger.save(CONTAINER, b"mine", stale),
                Err(SaveError::Conflict)
            );
        }
        assert_eq!(bytes(&ledger), Some(b"second".to_vec()));
        // Removed from under the writer: not made again.
        backend
            .delete(GRANT_LEDGER_NAMESPACE, CONTAINER, None)
            .unwrap();
        assert_eq!(
            ledger.save(CONTAINER, b"mine", Some(&first)),
            Err(SaveError::Conflict)
        );
        assert_eq!(bytes(&ledger), None);
    }
}
