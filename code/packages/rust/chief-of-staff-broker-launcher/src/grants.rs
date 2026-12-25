//! The Windows applier's grant ledger, kept in the daemon's storage (issue
//! 22162).
//!
//! The applier records each access entry it adds, so that one left behind by
//! a crash is removed at the next launch. It opens no file of its own for
//! that record; this adapter gives it the storage the launcher already
//! receives:
//!
//! ```text
//!   namespace  chief-of-staff/windows-grants
//!   key        the AppContainer's name, chief-of-staff-broker.<32 hex>
//!   body       the applier's record, stored as it is
//! ```
//!
//! A storage failure is passed on as one, never as "no record": the applier
//! then refuses the launch.

use chief_of_staff_windows_sandbox::GrantLedgerStore;
use std::sync::Arc;
use storage_core::{StorageBackend, StorageMetadata, StoragePutInput};

/// Where every ledger record lives.
const NAMESPACE: &str = "chief-of-staff/windows-grants";

/// [`GrantLedgerStore`] over a [`StorageBackend`].
pub(crate) struct StorageGrantLedger(Arc<dyn StorageBackend>);

impl StorageGrantLedger {
    pub(crate) fn new(storage: Arc<dyn StorageBackend>) -> Self {
        Self(storage)
    }
}

impl std::fmt::Debug for StorageGrantLedger {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("StorageGrantLedger")
    }
}

impl GrantLedgerStore for StorageGrantLedger {
    fn load(&self, container: &str) -> Result<Option<Vec<u8>>, String> {
        self.0
            .get(NAMESPACE, container)
            .map(|record| record.map(|record| record.body))
            .map_err(|error| error.to_string())
    }

    fn save(&self, container: &str, record: &[u8]) -> Result<(), String> {
        let input = StoragePutInput::new(
            NAMESPACE,
            container,
            "text/plain",
            StorageMetadata::Object(Vec::new()),
            record.to_vec(),
        )
        .map_err(|error| error.to_string())?;
        self.0
            .put(input)
            .map(drop)
            .map_err(|error| error.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use storage_core::InMemoryStorageBackend;

    #[test]
    fn a_record_is_kept_per_container_and_replaced() {
        let ledger = StorageGrantLedger::new(Arc::new(InMemoryStorageBackend::new()));
        let container = "chief-of-staff-broker.00112233445566778899aabbccddeeff";
        assert_eq!(ledger.load(container), Ok(None));
        ledger.save(container, b"first").unwrap();
        ledger.save(container, b"second").unwrap();
        assert_eq!(ledger.load(container), Ok(Some(b"second".to_vec())));
        assert_eq!(ledger.load("chief-of-staff-broker.other"), Ok(None));
    }
}
