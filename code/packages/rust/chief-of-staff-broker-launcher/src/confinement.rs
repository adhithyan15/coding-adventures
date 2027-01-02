//! What a broker's confinement refuses, on the way in and on the way out
//! (issue 22162).
//!
//! ```text
//!   launch    prepare the sandbox ──✗──▶ LaunchError::Confinement(failure)
//!   teardown  end, take back entries ─✗─▶ BrokerReleaseError
//! ```
//!
//! Both say which container, and which file or ledger namespace, because an
//! operator has to find them. Neither ever holds a file's contents.

use crate::{LaunchError, GRANT_LEDGER_NAMESPACE};
#[cfg(any(windows, test))]
use chief_of_staff_windows_sandbox::ConfinementError;
use std::fmt;

/// What kind of thing refused a broker's confinement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfinementKind {
    /// The grant ledger could not be read or saved, or is corrupt.
    Ledger,
    /// An access entry from this or an earlier run could not be removed.
    Revoke,
    /// Anything else.
    Other,
}

/// Why a broker's sandbox could not be set up.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfinementFailure {
    /// What refused.
    pub kind: ConfinementKind,
    /// The broker's AppContainer, on Windows: the ledger record's key.
    pub container: Option<String>,
    /// The applier's own account, naming the failing path where there is
    /// one.
    pub detail: String,
}

impl fmt::Display for ConfinementFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(container) = &self.container {
            write!(f, "container {container}: ")?;
        }
        if self.kind == ConfinementKind::Ledger {
            write!(f, "ledger namespace {GRANT_LEDGER_NAMESPACE}: ")?;
        }
        f.write_str(&self.detail)
    }
}

/// A broker was ended, but an access entry it held could not be taken back.
/// The ledger still names the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrokerReleaseError {
    detail: String,
}

impl fmt::Display for BrokerReleaseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "the broker's access entries were not all removed (ledger namespace \
             {GRANT_LEDGER_NAMESPACE}): {}",
            self.detail
        )
    }
}

impl std::error::Error for BrokerReleaseError {}

/// A refusal by any platform's applier, with nothing to add to its words.
/// Only platforms with a verified launch have one.
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
pub(crate) fn refused(why: impl fmt::Display) -> LaunchError {
    LaunchError::Confinement(ConfinementFailure {
        kind: ConfinementKind::Other,
        container: None,
        detail: why.to_string(),
    })
}

/// A refusal by the Windows applier, for `container`.
#[cfg(any(windows, test))]
pub(crate) fn windows_refused(container: String, error: &ConfinementError) -> LaunchError {
    LaunchError::Confinement(ConfinementFailure {
        kind: match error {
            ConfinementError::Ledger(_) => ConfinementKind::Ledger,
            ConfinementError::Revoke(_) => ConfinementKind::Revoke,
            _ => ConfinementKind::Other,
        },
        container: Some(container),
        detail: error.to_string(),
    })
}

/// What ending a confined broker asks of its confinement: end it, take back
/// its access entries, and say if any stayed.
#[cfg(any(windows, test))]
pub(crate) trait Confined {
    fn release(self) -> Result<(), ConfinementError>;
}

#[cfg(windows)]
impl Confined for chief_of_staff_windows_sandbox::ConfinedChild {
    fn release(self) -> Result<(), ConfinementError> {
        chief_of_staff_windows_sandbox::ConfinedChild::release(self)
    }
}

/// End `broker`, reporting an entry that could not be taken back. Dropping
/// it would end it just the same, and say nothing.
#[cfg(any(windows, test))]
pub(crate) fn release(broker: impl Confined) -> Result<(), BrokerReleaseError> {
    broker.release().map_err(|error| BrokerReleaseError {
        detail: error.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::StorageGrantLedger;
    use chief_of_staff_windows_sandbox::{
        Access, AccessEntry, AccessError, AccessList, GrantLedgerStore, GrantSession,
    };
    use std::cell::Cell;
    use std::rc::Rc;
    use std::sync::Arc;
    use storage_core::{InMemoryStorageBackend, StorageBackend, StorageMetadata, StoragePutInput};

    const IMAGE: &str = r"C:\agents\broker.exe";
    const CONTAINER: &str = "chief-of-staff-broker.00112233445566778899aabbccddeeff";

    /// One file's access list, holding at most the SID's one entry.
    #[derive(Clone, Default)]
    struct FakeAcl {
        entry: Rc<Cell<bool>>,
        stuck: Rc<Cell<bool>>,
    }

    impl AccessList for FakeAcl {
        fn is_remote(&self, _path: &str) -> bool {
            false
        }
        fn entries(&self, _path: &str) -> Result<Vec<AccessEntry>, AccessError> {
            Ok(self
                .entry
                .get()
                .then_some(AccessEntry { rights: 1 })
                .into_iter()
                .collect())
        }
        fn grant(&self, _path: &str, _access: Access) -> Result<(), AccessError> {
            self.entry.set(true);
            Ok(())
        }
        fn revoke(&self, _path: &str) -> Result<(), AccessError> {
            if self.stuck.get() {
                return Err(AccessError::Failed("access denied".to_string()));
            }
            self.entry.set(false);
            Ok(())
        }
    }

    /// A broker that holds one grant and no process.
    struct FakeBroker(GrantSession<FakeAcl>);

    impl Confined for FakeBroker {
        fn release(mut self) -> Result<(), ConfinementError> {
            Ok(self.0.release()?)
        }
    }

    fn ledger(backend: &Arc<InMemoryStorageBackend>) -> Arc<dyn GrantLedgerStore> {
        let backend = Arc::clone(backend) as Arc<dyn StorageBackend>;
        Arc::new(StorageGrantLedger::new(backend))
    }

    fn prepare(
        backend: &Arc<InMemoryStorageBackend>,
        acl: &FakeAcl,
    ) -> Result<GrantSession<FakeAcl>, ConfinementError> {
        Ok(GrantSession::reconcile(
            ledger(backend),
            CONTAINER.to_string(),
            acl.clone(),
            &[IMAGE],
        )?)
    }

    fn launch_error(refused: Result<GrantSession<FakeAcl>, ConfinementError>) -> LaunchError {
        windows_refused(CONTAINER.to_string(), &refused.expect_err("refused"))
    }

    #[test]
    fn teardown_reports_an_entry_it_could_not_remove_and_the_next_launch_names_it() {
        let backend = Arc::new(InMemoryStorageBackend::new());
        let acl = FakeAcl::default();
        let mut session = prepare(&backend, &acl).unwrap();
        session.grant(IMAGE, Access::Image).unwrap();
        acl.stuck.set(true);

        let reported = release(FakeBroker(session)).unwrap_err().to_string();
        for part in [IMAGE, "access denied", GRANT_LEDGER_NAMESPACE] {
            assert!(reported.contains(part), "{reported}");
        }

        let error = launch_error(prepare(&backend, &acl));
        let LaunchError::Confinement(failure) = &error else {
            panic!("{error:?}");
        };
        assert_eq!(failure.kind, ConfinementKind::Revoke);
        assert_eq!(failure.container.as_deref(), Some(CONTAINER));
        for part in [CONTAINER, IMAGE, "access denied"] {
            assert!(error.to_string().contains(part), "{error}");
        }

        acl.stuck.set(false);
        let mut session = prepare(&backend, &acl).unwrap();
        session.grant(IMAGE, Access::Image).unwrap();
        assert_eq!(release(FakeBroker(session)), Ok(()));
        assert!(!acl.entry.get());
    }

    #[test]
    fn a_corrupt_ledger_s_launch_error_names_the_record_but_not_its_contents() {
        let backend = Arc::new(InMemoryStorageBackend::new());
        backend
            .put(
                StoragePutInput::new(
                    GRANT_LEDGER_NAMESPACE,
                    CONTAINER,
                    "text/plain",
                    StorageMetadata::Object(Vec::new()),
                    b"not-a-ledger".to_vec(),
                )
                .unwrap(),
            )
            .unwrap();
        let error = launch_error(prepare(&backend, &FakeAcl::default()));
        let LaunchError::Confinement(failure) = &error else {
            panic!("{error:?}");
        };
        assert_eq!(failure.kind, ConfinementKind::Ledger);
        let text = error.to_string();
        for part in [
            CONTAINER,
            GRANT_LEDGER_NAMESPACE,
            "corrupt",
            "remove the record",
        ] {
            assert!(text.contains(part), "{text}");
        }
        assert!(!text.contains("not-a-ledger"), "{text}");
    }
}
