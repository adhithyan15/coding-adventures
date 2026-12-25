//! # The grant ledger: no access entry outlives its agent (issue 22162)
//!
//! Each agent's AppContainer SID is derived from its id, so it is the same on
//! every launch. An access control entry (ACE) naming that SID, left behind
//! by a crashed supervisor or a failed removal, would let a later run read a
//! file its plan no longer grants. Windows cannot be asked "which files name
//! this SID?" short of walking every disk, so the supervisor keeps its own
//! list: the **ledger**, one record per container.
//!
//! ```text
//!   prepare      load the ledger (corrupt: refuse the launch)
//!                revoke the SID's entry on every recorded and planned path
//!   each grant   record the path, save, THEN add the entry
//!   release      revoke; a path leaves the ledger only once its entry is gone
//! ```
//!
//! So at every instant the ledger names a superset of the files that carry an
//! entry. A supervisor may die anywhere, and the next preparation still knows
//! where to look.
//!
//! This module decides; it touches no operating system. The access lists are
//! behind [`AccessList`], the durable record behind [`GrantLedgerStore`], and
//! both are passed in, so every rule here is tested on any host.
//!
//! ## The record
//!
//! ```text
//!   chief-of-staff-grants 1        format name and version
//!   C:\agents\broker.exe           one path per line, sorted, no repeats
//!   C:\data\in.txt
//!   end 2                          the number of paths: a cut record fails
//! ```
//!
//! A record that is not exactly this is refused, never read as empty: an
//! empty ledger would mean "nothing to take back", which nobody knows.

use std::collections::BTreeSet;
use std::fmt;
use std::sync::Arc;

/// The first line of every ledger record.
const HEADER: &str = "chief-of-staff-grants 1";

/// The most bytes one record may hold. A container has one image and a few
/// granted files, so a larger record is not one this module wrote.
const MAX_LEDGER_BYTES: usize = 64 * 1024;

/// Where ledger records are kept: one per container name. The supervisor
/// supplies it over its own durable storage; this crate opens no file for it.
pub trait GrantLedgerStore: Send + Sync {
    /// The container's record, or `None` if none was ever saved. Any failure
    /// to tell is an error, never `None`.
    fn load(&self, container: &str) -> Result<Option<Vec<u8>>, String>;

    /// Replace the container's record. It must be durable when this returns:
    /// an access entry is added on the strength of it.
    fn save(&self, container: &str, record: &[u8]) -> Result<(), String>;
}

/// What a grant lets the SID do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    /// Read and execute: the agent's own image.
    Image,
    /// Read only: a `Direct` `fs:read` grant.
    Read,
}

/// One explicit allow entry naming the SID.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AccessEntry {
    /// Its access mask.
    pub rights: u32,
}

/// Why an access list could not be read or changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AccessError {
    /// Nothing is at the path.
    Missing,
    /// Anything else.
    Failed(String),
}

impl fmt::Display for AccessError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing => f.write_str("no file at the path"),
            Self::Failed(why) => f.write_str(why),
        }
    }
}

/// The access lists of files, as seen by **one** SID: an implementation is
/// bound to its SID when built, so this interface cannot touch another's
/// entries.
pub trait AccessList {
    /// The explicit allow entries naming the SID on `path`.
    fn entries(&self, path: &str) -> Result<Vec<AccessEntry>, AccessError>;
    /// Add the SID's entry on `path`.
    fn grant(&self, path: &str, access: Access) -> Result<(), AccessError>;
    /// Remove every explicit allow entry naming the SID on `path`.
    fn revoke(&self, path: &str) -> Result<(), AccessError>;
}

/// Why the grants could not be made to match the plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GrantError {
    /// The ledger could not be read or saved, or is not a ledger.
    Ledger(String),
    /// Entries that could not be removed, as `path: why`. Their paths stay
    /// in the ledger, so the next preparation tries again.
    Revoke(Vec<String>),
    /// An entry could not be added.
    Grant(String),
}

impl fmt::Display for GrantError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ledger(why) => write!(f, "grant ledger refused: {why}"),
            Self::Revoke(failures) => {
                write!(f, "access entries not removed: {}", failures.join("; "))
            }
            Self::Grant(why) => write!(f, "access entry refused: {why}"),
        }
    }
}

impl std::error::Error for GrantError {}

/// A path the ledger may hold: a drive path with no control character (a
/// Windows file name has none, so a line break can only separate records).
/// A UNC or relative path is refused: opening it could reach a network share
/// or whatever the working directory happens to be.
fn recordable(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() > 3
        && bytes[0].is_ascii_alphabetic()
        && &bytes[1..3] == b":\\"
        && !path.chars().any(char::is_control)
}

fn encode(paths: &BTreeSet<String>) -> Result<Vec<u8>, GrantError> {
    let mut text = format!("{HEADER}\n");
    for path in paths {
        if !recordable(path) {
            return Err(GrantError::Ledger(format!("{path:?}: not a drive path")));
        }
        text.push_str(path);
        text.push('\n');
    }
    text.push_str(&format!("end {}\n", paths.len()));
    if text.len() > MAX_LEDGER_BYTES {
        return Err(GrantError::Ledger("too many paths".to_string()));
    }
    Ok(text.into_bytes())
}

fn decode(record: &[u8]) -> Result<BTreeSet<String>, GrantError> {
    let refuse = |why: &str| GrantError::Ledger(format!("corrupt record: {why}"));
    if record.len() > MAX_LEDGER_BYTES {
        return Err(refuse("too long"));
    }
    let text = std::str::from_utf8(record).map_err(|_| refuse("not UTF-8"))?;
    let body = text.strip_suffix('\n').ok_or_else(|| refuse("cut short"))?;
    let mut lines: Vec<&str> = body.split('\n').collect();
    let footer = lines.pop().ok_or_else(|| refuse("empty"))?;
    if lines.first() != Some(&HEADER) {
        return Err(refuse("unknown format or version"));
    }
    let mut paths = BTreeSet::new();
    for line in &lines[1..] {
        if !recordable(line) || !paths.insert(line.to_string()) {
            return Err(refuse("a line is not a new drive path"));
        }
    }
    if footer != format!("end {}", paths.len()) {
        return Err(refuse("the path count does not match"));
    }
    Ok(paths)
}

/// What became of one path's entry.
enum Cleared {
    /// No entry names the SID there now.
    Gone,
    /// Nothing is at the path. The file may have been renamed with its entry,
    /// so the path is remembered and looked at again next time.
    Missing,
}

/// One container's grants, from preparation until release. Dropping it
/// releases them, on a best-effort basis.
pub struct GrantSession<A: AccessList> {
    store: Arc<dyn GrantLedgerStore>,
    container: String,
    access: A,
    /// The ledger's paths, as last saved or about to be.
    paths: BTreeSet<String>,
}

impl<A: AccessList> fmt::Debug for GrantSession<A> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GrantSession")
            .field("container", &self.container)
            .field("paths", &self.paths)
            .finish_non_exhaustive()
    }
}

impl<A: AccessList> GrantSession<A> {
    /// Load `container`'s ledger and remove the SID's entries from every path
    /// it records and every path of `planned`, so that what is granted next
    /// is all the SID holds, with exactly the rights asked for.
    ///
    /// The caller must ensure no instance of this container is running: its
    /// entries are about to be removed.
    ///
    /// A corrupt ledger, or an entry that cannot be removed, is an error: the
    /// agent must not start with more than its plan.
    pub fn reconcile(
        store: Arc<dyn GrantLedgerStore>,
        container: String,
        access: A,
        planned: &[&str],
    ) -> Result<Self, GrantError> {
        let recorded = match store.load(&container).map_err(GrantError::Ledger)? {
            Some(record) => decode(&record)?,
            None => BTreeSet::new(),
        };
        let mut every = recorded.clone();
        every.extend(planned.iter().map(|path| path.to_string()));
        let mut session = Self {
            store,
            container,
            access,
            paths: recorded,
        };
        let failures = session.clear(every);
        session.save()?;
        if failures.is_empty() {
            Ok(session)
        } else {
            Err(GrantError::Revoke(failures))
        }
    }

    /// The access lists, for the applier to hand its held files to.
    pub fn access_mut(&mut self) -> &mut A {
        &mut self.access
    }

    /// Record `path`, then add the SID's entry there.
    pub fn grant(&mut self, path: &str, access: Access) -> Result<(), GrantError> {
        let added = self.paths.insert(path.to_string());
        if let Err(error) = self.save() {
            // Nothing was granted, so there is nothing to remember.
            if added {
                self.paths.remove(path);
            }
            return Err(error);
        }
        self.access
            .grant(path, access)
            .map_err(|why| GrantError::Grant(format!("{path}: {why}")))
    }

    /// Remove every entry this container holds. A path whose entry cannot be
    /// removed stays in the ledger and is reported.
    pub fn release(&mut self) -> Result<(), GrantError> {
        let failures = self.clear(self.paths.clone());
        let saved = self.save();
        if failures.is_empty() {
            saved
        } else {
            Err(GrantError::Revoke(failures))
        }
    }

    /// Remove the SID's entry from each of `paths`, updating `self.paths`.
    /// Returns the failures.
    fn clear(&mut self, paths: BTreeSet<String>) -> Vec<String> {
        let mut failures = Vec::new();
        for path in paths {
            match self.clear_one(&path) {
                Ok(Cleared::Gone) => {
                    self.paths.remove(&path);
                }
                Ok(Cleared::Missing) => {}
                Err(why) => {
                    failures.push(format!("{path}: {why}"));
                    self.paths.insert(path);
                }
            }
        }
        failures
    }

    fn clear_one(&self, path: &str) -> Result<Cleared, AccessError> {
        let entries = match self.access.entries(path) {
            Err(AccessError::Missing) => return Ok(Cleared::Missing),
            other => other?,
        };
        if entries.is_empty() {
            return Ok(Cleared::Gone);
        }
        self.access.revoke(path)?;
        // Read it back: a change that reports success and changes nothing
        // must not take the path off the ledger.
        if self.access.entries(path)?.is_empty() {
            Ok(Cleared::Gone)
        } else {
            Err(AccessError::Failed("the entry is still there".to_string()))
        }
    }

    fn save(&self) -> Result<(), GrantError> {
        let record = encode(&self.paths)?;
        self.store
            .save(&self.container, &record)
            .map_err(GrantError::Ledger)
    }
}

impl<A: AccessList> Drop for GrantSession<A> {
    /// Best effort. A failure is not lost: its path is still in the ledger,
    /// where the next preparation finds it and either removes the entry or
    /// refuses the launch. Callers that want the error call
    /// [`GrantSession::release`] first.
    fn drop(&mut self) {
        let _ = self.release();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::sync::Mutex;

    const IMAGE: &str = r"C:\agents\broker.exe";
    const DATA: &str = r"C:\data\in.txt";
    const CONTAINER: &str = "chief-of-staff.test";

    /// Files and the SID's entries on them, shared by every clone, as the
    /// disk is by every process.
    #[derive(Clone, Default)]
    struct FakeDisk(Arc<Mutex<Files>>);

    #[derive(Default)]
    struct Files {
        entries: BTreeMap<String, Vec<AccessEntry>>,
        stuck: BTreeSet<String>,
        missing: BTreeSet<String>,
    }

    impl FakeDisk {
        fn rights(&self, path: &str) -> Vec<u32> {
            let files = self.0.lock().unwrap();
            files
                .entries
                .get(path)
                .map(|entries| entries.iter().map(|entry| entry.rights).collect())
                .unwrap_or_default()
        }
        fn set_stuck(&self, path: &str, stuck: bool) {
            let mut files = self.0.lock().unwrap();
            if stuck {
                files.stuck.insert(path.to_string());
            } else {
                files.stuck.remove(path);
            }
        }
        fn set_missing(&self, path: &str, missing: bool) {
            let mut files = self.0.lock().unwrap();
            if missing {
                files.missing.insert(path.to_string());
            } else {
                files.missing.remove(path);
            }
        }
    }

    impl AccessList for FakeDisk {
        fn entries(&self, path: &str) -> Result<Vec<AccessEntry>, AccessError> {
            let files = self.0.lock().unwrap();
            if files.missing.contains(path) {
                return Err(AccessError::Missing);
            }
            Ok(files.entries.get(path).cloned().unwrap_or_default())
        }
        fn grant(&self, path: &str, access: Access) -> Result<(), AccessError> {
            let rights = match access {
                Access::Image => 0b11,
                Access::Read => 0b01,
            };
            let mut files = self.0.lock().unwrap();
            let entries = files.entries.entry(path.to_string()).or_default();
            // As `GRANT_ACCESS` does: merged into the entry already there.
            let merged = entries.iter().fold(rights, |all, e| all | e.rights);
            *entries = vec![AccessEntry { rights: merged }];
            Ok(())
        }
        fn revoke(&self, path: &str) -> Result<(), AccessError> {
            let mut files = self.0.lock().unwrap();
            if files.stuck.contains(path) {
                return Err(AccessError::Failed("access denied".to_string()));
            }
            files.entries.remove(path);
            Ok(())
        }
    }

    #[derive(Default)]
    struct FakeStore {
        records: Mutex<BTreeMap<String, Vec<u8>>>,
        full: Mutex<bool>,
    }

    impl FakeStore {
        fn text(&self) -> String {
            String::from_utf8(self.records.lock().unwrap()[CONTAINER].clone()).unwrap()
        }
        fn put(&self, record: &[u8]) {
            self.records
                .lock()
                .unwrap()
                .insert(CONTAINER.to_string(), record.to_vec());
        }
    }

    impl GrantLedgerStore for FakeStore {
        fn load(&self, container: &str) -> Result<Option<Vec<u8>>, String> {
            Ok(self.records.lock().unwrap().get(container).cloned())
        }
        fn save(&self, container: &str, record: &[u8]) -> Result<(), String> {
            if *self.full.lock().unwrap() {
                return Err("disk full".to_string());
            }
            self.records
                .lock()
                .unwrap()
                .insert(container.to_string(), record.to_vec());
            Ok(())
        }
    }

    fn prepare(
        store: &Arc<FakeStore>,
        disk: &FakeDisk,
        planned: &[&str],
    ) -> Result<GrantSession<FakeDisk>, GrantError> {
        GrantSession::reconcile(
            Arc::clone(store) as Arc<dyn GrantLedgerStore>,
            CONTAINER.to_string(),
            disk.clone(),
            planned,
        )
    }

    /// Grant the image and the data file, then die without releasing.
    fn killed_holding_both(store: &Arc<FakeStore>, disk: &FakeDisk) {
        let mut session = prepare(store, disk, &[IMAGE, DATA]).unwrap();
        session.grant(IMAGE, Access::Image).unwrap();
        session.grant(DATA, Access::Read).unwrap();
        std::mem::forget(session);
    }

    #[test]
    fn a_stale_grant_from_a_killed_process_is_revoked_by_a_narrower_plan() {
        let (store, disk) = (Arc::new(FakeStore::default()), FakeDisk::default());
        killed_holding_both(&store, &disk);
        assert_eq!(disk.rights(DATA), [0b01], "the entry survived the kill");

        let session = prepare(&store, &disk, &[IMAGE]).unwrap();
        assert_eq!(disk.rights(DATA), [0u32; 0]);
        assert_eq!(disk.rights(IMAGE), [0u32; 0], "granted anew, not kept");
        assert!(!store.text().contains(DATA), "{}", store.text());
        drop(session);
    }

    #[test]
    fn a_planned_path_gets_exactly_the_rights_asked_for() {
        let (store, disk) = (Arc::new(FakeStore::default()), FakeDisk::default());
        // An entry no ledger knows, as the code before the ledger left.
        disk.grant(DATA, Access::Image).unwrap();
        let mut session = prepare(&store, &disk, &[DATA]).unwrap();
        session.grant(DATA, Access::Read).unwrap();
        assert_eq!(disk.rights(DATA), [0b01]);
    }

    #[test]
    fn the_image_entry_is_removed_on_release() {
        let (store, disk) = (Arc::new(FakeStore::default()), FakeDisk::default());
        let mut session = prepare(&store, &disk, &[IMAGE]).unwrap();
        session.grant(IMAGE, Access::Image).unwrap();
        assert_eq!(disk.rights(IMAGE), [0b11]);
        assert_eq!(session.release(), Ok(()));
        assert_eq!(disk.rights(IMAGE), [0u32; 0]);
        assert_eq!(store.text(), "chief-of-staff-grants 1\nend 0\n");
    }

    #[test]
    fn the_image_entry_left_by_a_crash_is_removed_at_the_next_prepare() {
        let (store, disk) = (Arc::new(FakeStore::default()), FakeDisk::default());
        killed_holding_both(&store, &disk);
        // A new image path: the old one is only in the ledger.
        let _session = prepare(&store, &disk, &[r"C:\agents\broker-2.exe"]).unwrap();
        assert_eq!(disk.rights(IMAGE), [0u32; 0]);
    }

    #[test]
    fn a_revoke_failure_is_reported_kept_and_retried() {
        let (store, disk) = (Arc::new(FakeStore::default()), FakeDisk::default());
        let mut session = prepare(&store, &disk, &[DATA]).unwrap();
        session.grant(DATA, Access::Read).unwrap();
        disk.set_stuck(DATA, true);
        let expected = GrantError::Revoke(vec![format!("{DATA}: access denied")]);
        assert_eq!(session.release(), Err(expected.clone()));
        drop(session);
        assert!(store.text().contains(DATA), "{}", store.text());

        // While it stays stuck, a plan without it does not launch.
        assert_eq!(prepare(&store, &disk, &[IMAGE]).err(), Some(expected));
        assert!(store.text().contains(DATA), "{}", store.text());

        disk.set_stuck(DATA, false);
        let _session = prepare(&store, &disk, &[IMAGE]).unwrap();
        assert_eq!(disk.rights(DATA), [0u32; 0]);
        assert!(!store.text().contains(DATA), "{}", store.text());
    }

    #[test]
    fn a_path_with_nothing_at_it_stays_recorded() {
        let (store, disk) = (Arc::new(FakeStore::default()), FakeDisk::default());
        killed_holding_both(&store, &disk);
        disk.set_missing(DATA, true);
        drop(prepare(&store, &disk, &[IMAGE]).unwrap());
        assert!(store.text().contains(DATA), "{}", store.text());
        // The file comes back, entry and all, and is swept.
        disk.set_missing(DATA, false);
        drop(prepare(&store, &disk, &[IMAGE]).unwrap());
        assert_eq!(disk.rights(DATA), [0u32; 0]);
        assert!(!store.text().contains(DATA), "{}", store.text());
    }

    #[test]
    fn nothing_is_granted_that_cannot_be_recorded_first() {
        let (store, disk) = (Arc::new(FakeStore::default()), FakeDisk::default());
        let mut session = prepare(&store, &disk, &[DATA]).unwrap();
        *store.full.lock().unwrap() = true;
        assert_eq!(
            session.grant(DATA, Access::Read),
            Err(GrantError::Ledger("disk full".to_string()))
        );
        assert_eq!(disk.rights(DATA), [0u32; 0]);
    }

    #[test]
    fn a_corrupt_ledger_is_refused_and_left_as_it_was() {
        let disk = FakeDisk::default();
        disk.grant(DATA, Access::Read).unwrap();
        for record in [
            &b""[..],
            b"\n",
            b"chief-of-staff-grants 2\nend 0\n",
            b"chief-of-staff-grants 1\n",
            b"chief-of-staff-grants 1\nend 0",
            b"chief-of-staff-grants 1\nC:\\data\\in.txt\n",
            b"chief-of-staff-grants 1\nC:\\data\\in.txt\nend 2\n",
            b"chief-of-staff-grants 1\n\\\\server\\share\\x\nend 1\n",
            b"chief-of-staff-grants 1\nin.txt\nend 1\n",
            b"chief-of-staff-grants 1\nC:\\a.txt\nC:\\a.txt\nend 2\n",
            b"chief-of-staff-grants 1\nC:\\a.txt\r\nend 1\n",
            b"\xff\n",
        ] {
            let store = Arc::new(FakeStore::default());
            store.put(record);
            let refused = prepare(&store, &disk, &[IMAGE]);
            assert!(
                matches!(refused, Err(GrantError::Ledger(_))),
                "{}",
                String::from_utf8_lossy(record)
            );
            assert_eq!(store.records.lock().unwrap()[CONTAINER], record);
            assert_eq!(disk.rights(DATA), [0b01], "nothing was touched");
        }
    }

    #[test]
    fn a_record_reads_back_as_written() {
        let paths: BTreeSet<String> = [IMAGE, DATA].iter().map(|p| p.to_string()).collect();
        let record = encode(&paths).unwrap();
        assert_eq!(
            record,
            b"chief-of-staff-grants 1\nC:\\agents\\broker.exe\nC:\\data\\in.txt\nend 2\n"
        );
        assert_eq!(decode(&record), Ok(paths));
        assert!(encode(&BTreeSet::from(["C:\\a\nb".to_string()])).is_err());
    }
}
