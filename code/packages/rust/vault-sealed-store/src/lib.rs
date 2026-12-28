//! # vault-sealed-store — at-rest envelope encryption
//!
//! This crate implements **VLT01**: the Vault's at-rest encryption layer.
//! It wraps any `storage_core::StorageBackend` and exposes a
//! *sealed secrets store*.
//!
//! See `code/specs/VLT01-vault-sealed-store.md` for the full spec. A
//! short summary:
//!
//! ```text
//!        put(plaintext) ─┐                      ┌─> wrapped_dek (meta)
//!                        │                      │
//!                        ▼                      │
//!                   DEK ← CSPRNG(32)            │
//!                        │                      │
//!          ┌─ AEAD_xchacha20poly1305(DEK, nonce,│ aad) ─┐
//!          │                                    │      │
//!     plaintext                             wrap DEK   ▼
//!          │                                    │   ciphertext
//!          ▼                                    ▼
//!     StorageRecord.body   metadata = { nonces, tags, kek_id, wrapped_dek }
//! ```
//!
//! The **master KEK** lives in RAM only while the store is *unsealed*.
//! It is either derived from an operator password via Argon2id or injected
//! after a caller-owned custody ceremony, verified against a known-plaintext
//! verifier stored in the manifest, and wiped on `seal()` or drop.

#![forbid(unsafe_code)]

mod anchor;
mod freshness;

pub use anchor::{AnchorError, FileFreshnessAnchor, FreshnessAnchor, VAULT_ID_BYTES};

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use freshness::{accepts, Entry, EntryState, FreshnessIndex, MAX_ENTRIES, NO_TAG, TAG_BYTES};

use coding_adventures_argon2id::{argon2id, Options as Argon2Options, VERSION as ARGON2_VERSION};
use coding_adventures_bounded_json::{JsonNumber, JsonValue};
use coding_adventures_chacha20_poly1305::{
    xchacha20_poly1305_aead_decrypt, xchacha20_poly1305_aead_encrypt,
};
use coding_adventures_csprng::{random_array, random_bytes};
use coding_adventures_ct_compare::ct_eq;
use coding_adventures_zeroize::Zeroizing;
use storage_core::{Revision, StorageBackend, StorageError, StorageListOptions, StoragePutInput};

// ---------------------------------------------------------------------------
// Constants — on-disk format markers.
// ---------------------------------------------------------------------------

/// Reserved namespace for manifest and other vault-internal records. Writes
/// from external callers into this namespace are rejected.
pub const RESERVED_NAMESPACE: &str = "__vault__";

/// Fixed key for the singleton manifest record.
pub const MANIFEST_KEY: &str = "manifest";

/// Fixed key for the namespace-registry side record.
const NAMESPACES_KEY: &str = "namespaces";

/// Content-type tag on the manifest record.
pub const MANIFEST_CONTENT_TYPE: &str = "application/vault-manifest+json-v1";

/// Content-type tag on every sealed record.
pub const SEALED_CONTENT_TYPE: &str = "application/vault-sealed+json-v1";

/// Content-type tag on the namespace-registry record.
const NAMESPACES_CONTENT_TYPE: &str = "application/vault-namespaces+json-v1";

/// Manifest schema version. Increments on any breaking on-disk change.
const MANIFEST_VERSION: u64 = 1;

/// Sealed record schema version written today. Version 2 carries a
/// `generation` bound into the body AAD (VLT01 F2).
const SEALED_RECORD_VERSION: u64 = 2;

/// The original record format: no generation. Still read (F3), never written
/// for a record, and still used for the freshness index's own envelope, which
/// is versioned by its content type instead.
const SEALED_RECORD_VERSION_1: u64 = 1;

/// Key prefix, under the reserved namespace, of each namespace's freshness
/// index (F1).
const FRESHNESS_KEY_PREFIX: &str = "freshness/";

/// Content-type tag on a freshness index record (F1).
const FRESHNESS_CONTENT_TYPE: &str = "application/vault-freshness-v1";

/// Domain separator for the freshness index's body AAD (F1).
const FRESHNESS_AAD_DOMAIN: &[u8] = b"vault-freshness-v1";

/// How many times an index compare-and-swap is retried before giving up (F8).
const INDEX_CAS_ATTEMPTS: usize = 8;

/// How many times a manifest write (F12 rebind) re-reads and retries after
/// a CAS conflict.
const MANIFEST_CAS_ATTEMPTS: usize = 8;

/// The 16 zero bytes that the verifier AEADs under the KEK. Chosen over
/// hashing the KEK because a known-plaintext verifier cannot leak the KEK.
const VERIFIER_PLAINTEXT: [u8; 16] = [0u8; 16];

/// Default KDF tuning — matches the RFC 9106 §4 "uniformly safe" profile.
pub const DEFAULT_ARGON2_TIME_COST: u32 = 3;
pub const DEFAULT_ARGON2_MEMORY_KIB: u32 = 65_536;
pub const DEFAULT_ARGON2_PARALLELISM: u32 = 4;
pub const DEFAULT_ARGON2_SALT_LEN: usize = 16;

/// Hard upper bounds for Argon2id parameters as read from the persisted
/// manifest. These are defence against a tampered manifest: an attacker
/// who can rewrite the at-rest bytes can otherwise force unseal into an
/// O(hours) / O(TiB) KDF run and DoS the vault.
///
/// The ceilings chosen here are far above any legitimate operator
/// tuning (5 GiB, 10 passes, 64 lanes) but still cap the blast radius.
const ARGON2_TIME_COST_MAX: u32 = 10;
const ARGON2_MEMORY_KIB_MAX: u32 = 5 * 1024 * 1024;
const ARGON2_PARALLELISM_MAX: u32 = 64;
const ARGON2_SALT_MIN_LEN: usize = 8;
const ARGON2_SALT_MAX_LEN: usize = 1024;

/// XChaCha20-Poly1305 nonce + tag lengths. Hard-coded because we commit to
/// a single AEAD suite in v1 of the format.
const NONCE_LEN: usize = 24;
const TAG_LEN: usize = 16;
const KEY_LEN: usize = 32;

// ---------------------------------------------------------------------------
// Public surface.
// ---------------------------------------------------------------------------

/// Tunable parameters for `init()`.
///
/// All fields except the salt map 1-to-1 onto Argon2id parameters. Callers
/// who want interactive-login latency can lower `time_cost` / `memory_kib`;
/// callers who want maximum resistance can raise them. The chosen values are
/// persisted in the manifest so future unseals use the same profile.
#[derive(Debug, Clone)]
pub struct InitOptions {
    pub argon2id_time_cost: u32,
    pub argon2id_memory_kib: u32,
    pub argon2id_parallelism: u32,
    /// If `None`, a `DEFAULT_ARGON2_SALT_LEN`-byte salt is drawn from CSPRNG.
    /// Callers who pass their own salt must make it ≥ 8 bytes (Argon2 spec).
    pub salt_override: Option<Vec<u8>>,
}

impl Default for InitOptions {
    fn default() -> Self {
        Self {
            argon2id_time_cost: DEFAULT_ARGON2_TIME_COST,
            argon2id_memory_kib: DEFAULT_ARGON2_MEMORY_KIB,
            argon2id_parallelism: DEFAULT_ARGON2_PARALLELISM,
            salt_override: None,
        }
    }
}

/// A decrypted record. The plaintext lives inside a `Zeroizing` wrapper so
/// dropping the struct wipes it.
pub struct SealedRecord {
    pub namespace: String,
    pub key: String,
    pub revision: Revision,
    pub created_at_ms: u64,
    pub updated_at_ms: u64,
    pub plaintext: Zeroizing<Vec<u8>>,
}

/// One page of [`SealedStore::list_page`]: the records, and where to resume.
#[derive(Debug, Clone)]
pub struct SealedPage {
    /// The records on this page.
    pub records: Vec<SealedStat>,
    /// Pass back as `StorageListOptions::cursor` to fetch the next page.
    /// `None` means the listing is complete.
    pub next_cursor: Option<String>,
}

/// A lightweight view that avoids touching the AEAD / KEK at all. Useful for
/// listings, auditing, and selective fetching.
#[derive(Debug, Clone)]
pub struct SealedStat {
    pub namespace: String,
    pub key: String,
    pub revision: Revision,
    pub created_at_ms: u64,
    pub updated_at_ms: u64,
    pub ciphertext_len: usize,
    pub kek_id: String,
}

/// Redacted envelope metadata for one sealed record.
///
/// This carries only stable identifiers, timestamps, algorithms, and byte
/// counts. It deliberately omits ciphertext, wrapped DEKs, nonces, tags, and
/// AAD bytes so audit and host-read paths can inspect shape without copying
/// sealed material into logs.
#[derive(Debug, Clone)]
pub struct SealedEnvelopeSummary {
    pub namespace: String,
    pub key: String,
    pub revision: Revision,
    pub created_at_ms: u64,
    pub updated_at_ms: u64,
    pub schema_version: u64,
    pub aead: String,
    pub ciphertext_len: usize,
    pub body_nonce_len: usize,
    pub body_tag_len: usize,
    pub body_aad_len: usize,
    pub wrapped_dek_len: usize,
    pub wrap_nonce_len: usize,
    pub wrap_tag_len: usize,
    pub kek_id: String,
}

/// Result of a completed `rotate_kek` call. Useful for tests and telemetry.
#[derive(Debug, Clone)]
pub struct KekRotationReport {
    pub new_kek_id: String,
    pub records_rewrapped: usize,
    pub records_already_new: usize,
}

/// Read-side vault status that does not require decrypting any record body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SealedStoreStatus {
    pub initialized: bool,
    pub sealed: bool,
    pub active_kek_id: Option<String>,
    pub kek_entries: usize,
    pub retired_keks: usize,
    pub registered_namespaces: usize,
}

/// Error variants surfaced by the sealed store. We deliberately collapse
/// low-level crypto failures into a single `Crypto` variant so the error
/// string can stay attacker-invisible.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SealedStoreError {
    /// `init()` called when a manifest already exists at the reserved address.
    AlreadyInitialized,
    /// Any data-plane operation called before `init()` / before a manifest exists.
    NotInitialized,
    /// Data-plane operation called while sealed.
    Sealed,
    /// Unseal failed because the derived KEK could not decrypt the verifier.
    BadPassword,
    /// An injected KEK could not decrypt any injected entry's verifier.
    InvalidKek,
    /// A persisted AEAD tag or AAD check failed — record was tampered with.
    Tamper { namespace: String, key: String },
    /// Backend returned an error.
    Storage(StorageError),
    /// A crypto primitive rejected its inputs. Message is intentionally vague.
    Crypto(String),
    /// Caller input violated a surface-level contract. Message strings here
    /// are always produced from static literals in this crate — never from
    /// untrusted on-disk bytes — so they cannot carry attacker payloads.
    Validation { field: String, message: String },
}

impl std::fmt::Display for SealedStoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::AlreadyInitialized => write!(f, "vault-sealed-store already initialized"),
            Self::NotInitialized => write!(f, "vault-sealed-store not initialized"),
            Self::Sealed => write!(f, "vault-sealed-store is sealed"),
            Self::BadPassword => write!(f, "vault-sealed-store unseal: bad password"),
            Self::InvalidKek => write!(f, "vault-sealed-store unseal: invalid injected KEK"),
            Self::Tamper { namespace, key } => {
                write!(
                    f,
                    "vault-sealed-store tamper detected for {namespace}/{key}"
                )
            }
            Self::Storage(e) => write!(f, "vault-sealed-store storage error: {e}"),
            Self::Crypto(m) => write!(f, "vault-sealed-store crypto error: {m}"),
            Self::Validation { field, message } => {
                write!(
                    f,
                    "vault-sealed-store validation failed for {field}: {message}"
                )
            }
        }
    }
}

impl std::error::Error for SealedStoreError {}

impl From<StorageError> for SealedStoreError {
    fn from(e: StorageError) -> Self {
        SealedStoreError::Storage(e)
    }
}

// ---------------------------------------------------------------------------
// Implementation.
// ---------------------------------------------------------------------------

/// The top-level facade. Cheaply cloneable via `Arc` — wraps a shared
/// backend plus a mutex-guarded in-memory KEK slot.
pub struct SealedStore {
    backend: Arc<dyn StorageBackend>,
    state: Mutex<State>,
    /// Decoded freshness indexes, by namespace, with the storage revision
    /// they were read at.
    ///
    /// Only an index that passed its AEAD is ever cached, so a cache hit can
    /// only ever return an index this process authenticated. If someone puts
    /// back an old index file but keeps the cached revision string, the hit
    /// returns the newer, authentic index, which is the safe direction. A
    /// legitimate write always changes the revision, so it always misses.
    indexes: Mutex<HashMap<String, (Revision, FreshnessIndex)>>,
    /// The external epoch floor (F11), if this store was given one.
    anchor: Option<Arc<dyn FreshnessAnchor>>,
    /// Tests only: behave as the release before F12 did (unbound KEK ids,
    /// no rebind, no anchor vault check), to build pre-F12 vaults.
    #[cfg(test)]
    pre_f12: bool,
}

/// In-memory unseal state. Held under a mutex so `seal()` from one thread
/// wipes out reads-in-flight on another deterministically.
struct State {
    /// The current active KEK, if unsealed.
    unsealed: Option<UnsealedKey>,
}

/// Zeroizing wrapper around the 32-byte KEK plus its stable id.
struct UnsealedKey {
    id: String,
    key: Zeroizing<[u8; KEY_LEN]>,
}

impl Drop for State {
    fn drop(&mut self) {
        // Zeroizing handles the actual wipe.
        self.unsealed = None;
    }
}

impl SealedStore {
    /// Wrap a backend. Does no I/O; caller is expected to have already
    /// called `StorageBackend::initialize` if required.
    pub fn new(backend: Arc<dyn StorageBackend>) -> Self {
        Self {
            backend,
            state: Mutex::new(State { unsealed: None }),
            indexes: Mutex::new(HashMap::new()),
            anchor: None,
            #[cfg(test)]
            pre_f12: false,
        }
    }

    /// Whether this store writes and checks vault ids (F12). Always true
    /// outside tests.
    fn binds_vaults(&self) -> bool {
        // One expression per cfg arm (rather than an early `return false`
        // followed by `true`) so clippy's `needless_bool` stays quiet in the
        // test build, where the `pre_f12` arm is compiled in.
        #[cfg(test)]
        {
            !self.pre_f12
        }
        #[cfg(not(test))]
        {
            true
        }
    }

    /// Wrap a backend, with a freshness anchor kept outside it (VLT01 F11).
    ///
    /// The anchor remembers, per namespace, the highest index epoch this
    /// vault wrote. An index older than that, or a missing index the anchor
    /// remembers, is `Tamper`. That closes the restored-pair cases the
    /// index alone cannot see (F10), across restarts, provided the anchor's
    /// location is outside the attacker's reach.
    pub fn with_anchor(backend: Arc<dyn StorageBackend>, anchor: Arc<dyn FreshnessAnchor>) -> Self {
        Self {
            anchor: Some(anchor),
            ..Self::new(backend)
        }
    }

    /// The anchored epoch for `namespace`, or `None` without an anchor.
    fn anchored_epoch(&self, namespace: &str) -> Result<Option<u64>, SealedStoreError> {
        match &self.anchor {
            None => Ok(None),
            Some(anchor) => anchor.load(namespace).map_err(anchor_error),
        }
    }

    /// Is the store currently sealed (no KEK in RAM)?
    pub fn is_sealed(&self) -> bool {
        self.state
            .lock()
            .expect("vault state mutex poisoned")
            .unsealed
            .is_none()
    }

    /// Return a sealed-safe status summary for host health checks.
    ///
    /// The summary reads only the manifest and namespace registry metadata:
    /// it never unwraps a DEK, derives a KEK, or decrypts a record body.
    pub fn status(&self) -> Result<SealedStoreStatus, SealedStoreError> {
        let sealed = self.is_sealed();
        let Some(manifest_record) = self.backend.get(RESERVED_NAMESPACE, MANIFEST_KEY)? else {
            return Ok(SealedStoreStatus {
                initialized: false,
                sealed,
                active_kek_id: None,
                kek_entries: 0,
                retired_keks: 0,
                registered_namespaces: 0,
            });
        };

        let manifest = Manifest::parse(&manifest_record.metadata)?;
        let active_kek_id = manifest
            .keks
            .iter()
            .find(|entry| entry.status == "active")
            .map(|entry| entry.id.clone());
        let retired_keks = manifest
            .keks
            .iter()
            .filter(|entry| entry.status == "retired")
            .count();

        Ok(SealedStoreStatus {
            initialized: true,
            sealed,
            active_kek_id,
            kek_entries: manifest.keks.len(),
            retired_keks,
            registered_namespaces: self.list_registered_namespaces()?.len(),
        })
    }

    /// Wipe the KEK from memory. Idempotent — calling on an already-sealed
    /// store is a no-op.
    pub fn seal(&self) {
        self.state
            .lock()
            .expect("vault state mutex poisoned")
            .unsealed = None;
    }

    // ---- initialize / unseal ----------------------------------------------

    /// Create a fresh vault. Writes a new manifest containing the KDF
    /// parameters, a random salt, and a verifier AEAD'd under the derived
    /// KEK. Fails if a manifest already exists.
    ///
    /// Note on TOCTOU: the absence check + write is not atomic at the
    /// backend level. Two concurrent `init()` calls racing on the same
    /// backend may both succeed at the absence check; the second write
    /// will overwrite the first. In practice `init()` runs once per
    /// machine setup; the documented invariant is that callers must not
    /// race it.
    pub fn init(&self, password: &[u8], opts: &InitOptions) -> Result<(), SealedStoreError> {
        // 1. Fail fast if a manifest already exists.
        if self
            .backend
            .get(RESERVED_NAMESPACE, MANIFEST_KEY)?
            .is_some()
        {
            return Err(SealedStoreError::AlreadyInitialized);
        }

        // 2. Validate caller-supplied KDF parameters. Nothing here involves
        //    untrusted on-disk bytes yet — we just clamp to the same ceiling
        //    we use when parsing a persisted manifest, so init() and unseal()
        //    have the same concept of "legal".
        validate_argon2_params(
            opts.argon2id_time_cost,
            opts.argon2id_memory_kib,
            opts.argon2id_parallelism,
        )?;

        // 3. Collect salt (caller-supplied or CSPRNG).
        let salt = match &opts.salt_override {
            Some(s) => {
                if s.len() < ARGON2_SALT_MIN_LEN || s.len() > ARGON2_SALT_MAX_LEN {
                    return Err(SealedStoreError::Validation {
                        field: "salt_override".to_string(),
                        message: "salt length out of range".to_string(),
                    });
                }
                s.clone()
            }
            None => random_bytes(DEFAULT_ARGON2_SALT_LEN)
                .map_err(|_| SealedStoreError::Crypto("csprng failure".into()))?,
        };

        // 4. Derive the initial KEK. `derive_kek` returns the key already
        //    wrapped in Zeroizing, so any `?` below wipes on the way out.
        let kek = derive_kek(
            password,
            &salt,
            opts.argon2id_time_cost,
            opts.argon2id_memory_kib,
            opts.argon2id_parallelism,
        )?;

        self.commit_initial_kek(
            kek,
            KekSource::PasswordDerived,
            Some(salt),
            opts.argon2id_time_cost,
            opts.argon2id_memory_kib,
            opts.argon2id_parallelism,
        )
    }

    /// Create a fresh vault around a caller-supplied random 32-byte KEK.
    ///
    /// The raw KEK is never persisted. Callers should generate it with a
    /// CSPRNG, persist only a custodian-wrapped copy, and drop their copy
    /// immediately after this call returns.
    pub fn init_with_kek(&self, kek: &[u8; KEY_LEN]) -> Result<(), SealedStoreError> {
        if self
            .backend
            .get(RESERVED_NAMESPACE, MANIFEST_KEY)?
            .is_some()
        {
            return Err(SealedStoreError::AlreadyInitialized);
        }

        let mut owned = Zeroizing::new([0u8; KEY_LEN]);
        owned.copy_from_slice(kek);
        self.commit_initial_kek(
            owned,
            KekSource::Injected,
            None,
            DEFAULT_ARGON2_TIME_COST,
            DEFAULT_ARGON2_MEMORY_KIB,
            DEFAULT_ARGON2_PARALLELISM,
        )
    }

    fn commit_initial_kek(
        &self,
        kek: Zeroizing<[u8; KEY_LEN]>,
        source: KekSource,
        salt: Option<Vec<u8>>,
        time_cost: u32,
        memory_kib: u32,
        parallelism: u32,
    ) -> Result<(), SealedStoreError> {
        // F12: a manifest that is missing while the rest of the vault's own
        // records remain was deleted, not never written. Initializing over it
        // would start a new vault, reset the anchor, and silently make every
        // existing secret unreadable. Refuse, so the loss is visible and the
        // manifest can be put back. A real reset wipes the whole directory.
        let leftovers = self.backend.list(
            RESERVED_NAMESPACE,
            StorageListOptions {
                prefix: None,
                recursive: true,
                page_size: Some(1),
                cursor: None,
            },
        )?;
        if !leftovers.records.is_empty() {
            return Err(tamper(RESERVED_NAMESPACE, MANIFEST_KEY));
        }

        // F12: a new vault gets a new id, and its first KEK id names it.
        let vault_id: [u8; VAULT_ID_BYTES] =
            random_array().map_err(|_| SealedStoreError::Crypto("csprng failure".into()))?;
        let kek_id = if self.binds_vaults() {
            kek_id_for(1, Some(&vault_id))
        } else {
            kek_id_for(1, None)
        };

        // The verifier (known-plaintext AEAD under the KEK), bound to the id.
        let (verifier_nonce, verifier_ct, verifier_tag) = make_verifier(&kek, &kek_id)?;
        // F12: reset the anchor *before* the manifest exists. Its epochs
        // belonged to whatever vault was here before, and this vault's
        // history starts from nothing. A crash after this and before the
        // manifest write leaves no manifest, so the next start runs `init`
        // again and resets again.
        if let (Some(anchor), true) = (&self.anchor, self.binds_vaults()) {
            anchor.bind_vault(&vault_id, true).map_err(anchor_error)?;
            self.indexes
                .lock()
                .expect("vault index cache poisoned")
                .clear();
        }

        // Assemble and persist the manifest.
        let manifest = build_manifest_json(
            MANIFEST_VERSION,
            time_cost,
            memory_kib,
            parallelism,
            &[KekEntry {
                id: kek_id.clone(),
                status: "active",
                source,
                salt,
                verifier_nonce,
                verifier_tag,
                verifier_ct,
            }],
            now_ms_from_wallclock(),
            None,
        );

        let put = StoragePutInput::new(
            RESERVED_NAMESPACE.to_string(),
            MANIFEST_KEY.to_string(),
            MANIFEST_CONTENT_TYPE.to_string(),
            manifest,
            Vec::new(),
        )
        .map_err(SealedStoreError::Storage)?
        // Create-only: a concurrent `init` that wrote first keeps its
        // manifest. This one then reports `AlreadyInitialized` instead of
        // overwriting it.
        .with_if_absent();

        match self.backend.put(put) {
            Ok(_) => {}
            Err(StorageError::Conflict { .. }) => return Err(SealedStoreError::AlreadyInitialized),
            Err(error) => return Err(SealedStoreError::Storage(error)),
        }

        // Install the KEK in memory. We move the `Zeroizing<[u8;32]>`
        //    directly into the state so no extra stack copy is ever created.
        self.state
            .lock()
            .expect("vault state mutex poisoned")
            .unsealed = Some(UnsealedKey {
            id: kek_id,
            key: kek,
        });

        Ok(())
    }

    /// Load the manifest, derive a candidate KEK against each KEK entry's
    /// own salt, and verify against the manifest's verifier. On success
    /// holds the KEK in RAM.
    pub fn unseal(&self, password: &[u8]) -> Result<(), SealedStoreError> {
        let manifest_record = self
            .backend
            .get(RESERVED_NAMESPACE, MANIFEST_KEY)?
            .ok_or(SealedStoreError::NotInitialized)?;

        let manifest = Manifest::parse(&manifest_record.metadata)?;

        // Walk active → retired KEKs; stop at the first that verifies. This
        // supports mid-rotation states where the active entry has not yet
        // been switched to the new password, and also supports recovery
        // under an old password if a rotation crashed mid-flight.
        //
        // NB: each entry has its own salt, so we re-derive per entry. That's
        // O(len(keks)) Argon2 runs per bad unseal attempt — acceptable for
        // any realistic key history (≤ a handful of entries).
        for entry in manifest.unseal_candidates() {
            if entry.source != KekSource::PasswordDerived {
                continue;
            }
            let salt = entry
                .salt
                .as_ref()
                .ok_or_else(|| SealedStoreError::Validation {
                    field: "salt".to_string(),
                    message: "missing for password-derived KEK".to_string(),
                })?;
            // Derive under *this* entry's salt.
            let candidate = derive_kek(
                password,
                salt,
                manifest.time_cost,
                manifest.memory_kib,
                manifest.parallelism,
            )?;
            if verifier_opens(entry, &candidate) {
                return self.complete_unseal(entry.id.clone(), candidate);
            }
            // `candidate` falls out of scope here and Zeroizing wipes it.
        }
        Err(SealedStoreError::BadPassword)
    }

    /// Verify and load a caller-supplied injected KEK.
    ///
    /// Password-derived entries are deliberately ignored so callers cannot
    /// accidentally bypass the custody path on a password-backed manifest.
    pub fn unseal_with_kek(&self, kek: &[u8; KEY_LEN]) -> Result<(), SealedStoreError> {
        let manifest_record = self
            .backend
            .get(RESERVED_NAMESPACE, MANIFEST_KEY)?
            .ok_or(SealedStoreError::NotInitialized)?;
        let manifest = Manifest::parse(&manifest_record.metadata)?;

        let mut candidate = Zeroizing::new([0u8; KEY_LEN]);
        candidate.copy_from_slice(kek);
        for entry in manifest.unseal_candidates() {
            if entry.source != KekSource::Injected {
                continue;
            }
            if verifier_opens(entry, &candidate) {
                return self.complete_unseal(entry.id.clone(), candidate);
            }
        }
        Err(SealedStoreError::InvalidKek)
    }

    // ---- vault identity (VLT01 F12) ----------------------------------------

    /// The last step of every unseal: check the vault against the anchor,
    /// rebind a vault made before F12, and only then hold the key.
    ///
    /// The key is installed last, so a refused or failed check leaves the
    /// store sealed.
    fn complete_unseal(
        &self,
        entry_id: String,
        key: Zeroizing<[u8; KEY_LEN]>,
    ) -> Result<(), SealedStoreError> {
        let id = if self.binds_vaults() {
            self.bind_vault(entry_id, &key)?
        } else {
            entry_id
        };
        self.state
            .lock()
            .expect("vault state mutex poisoned")
            .unsealed = Some(UnsealedKey { id, key });
        Ok(())
    }

    /// F12 at unseal: returns the KEK id the store should run under.
    ///
    /// The manifest is plain data in the storage directory, so nothing in it
    /// is taken on trust. Every id the store may run under carries a
    /// verifier bound to that id, and `rebind_from` carries a tag only the
    /// key could have made.
    ///
    /// ```text
    ///   manifest                   key opens        what happens
    ///   ------------------------   --------------   -------------------------------
    ///   bound, no marker           the active one   anchor check; run as active
    ///   bound, no marker           a retired one    anchor check; run as it (an old
    ///                                               password resuming a rotation)
    ///   bound, rebind marker       the active one   marker tag check; refused if
    ///                                               the anchor already records the
    ///                                               vault; resume, then adopt
    ///   pre-F12 (no vault id)      the active one   anchor check; rebind
    ///   pre-F12 (no vault id)      a retired one    anchor check; no rebind
    /// ```
    fn bind_vault(
        &self,
        entry_id: String,
        key: &Zeroizing<[u8; KEY_LEN]>,
    ) -> Result<String, SealedStoreError> {
        let mut entry_id = entry_id;
        let mut rechecked_marker = false;
        for _ in 0..MANIFEST_CAS_ATTEMPTS {
            let record = self
                .backend
                .get(RESERVED_NAMESPACE, MANIFEST_KEY)?
                .ok_or(SealedStoreError::NotInitialized)?;
            let manifest = Manifest::parse(&record.metadata)?;
            let active = manifest
                .active()
                .ok_or_else(|| SealedStoreError::Validation {
                    field: "keks".to_string(),
                    message: "no active entry".to_string(),
                })?
                .clone();
            // Whatever entry the key was matched against, if it opens the
            // active entry the store runs as the active entry. After a
            // concurrent rebind, that is how the loser moves to the new id.
            if verifier_opens(&active, key) {
                entry_id = active.id.clone();
            }
            if let Some(vault) = manifest.vault_id() {
                if !manifest.keks.iter().any(|entry| entry.id == entry_id) {
                    // The id this key matched is gone, and the key does not
                    // open the active entry: nothing safe to run as.
                    return Err(SealedStoreError::InvalidKek);
                }
                match &manifest.rebind {
                    Some(marker) if entry_id == active.id => {
                        if !marker.authentic(key, &active.id) {
                            return Err(tamper(RESERVED_NAMESPACE, MANIFEST_KEY));
                        }
                        // The anchor adopts the vault only once a rebind is
                        // complete. An anchor that already records it means
                        // this marker is an old copy put back, to re-open
                        // the window in which pre-F12 files are adopted.
                        if let Some(anchor) = &self.anchor {
                            if anchor.vault_id().map_err(anchor_error)?.is_some() {
                                // A concurrent rebinder may have finished
                                // between our read and the anchor check. Read
                                // the manifest once more before calling it a
                                // replay.
                                if !rechecked_marker {
                                    rechecked_marker = true;
                                    continue;
                                }
                                return Err(tamper(RESERVED_NAMESPACE, MANIFEST_KEY));
                            }
                        }
                        self.rewrap_vault(&marker.from, &active.id, key)?;
                        self.finish_rebind(&marker.from)?;
                    }
                    _ => {}
                }
                self.check_anchor_vault(Some(vault))?;
                return Ok(entry_id);
            }
            // A vault made before F12. Under an anchor that already records
            // a vault, this is an older directory put back: refuse.
            self.check_anchor_vault(None)?;
            if entry_id != active.id {
                return Ok(entry_id);
            }
            let vault: [u8; VAULT_ID_BYTES] =
                random_array().map_err(|_| SealedStoreError::Crypto("csprng failure".into()))?;
            let new_id = next_kek_id(&manifest.keks, Some(&vault))?;
            let mut rebound = manifest.clone();
            // The active entry is renamed, not copied, and gets a verifier
            // bound to its new id. Its salt and source stay. Once the
            // manifest no longer lists the old id, nothing but the re-wrap
            // below ever opens an envelope under it, and a planted file
            // naming it is junk like any unknown id.
            let (verifier_nonce, verifier_ct, verifier_tag) = make_verifier(key, &new_id)?;
            for entry in rebound.keks.iter_mut() {
                if entry.id == active.id {
                    entry.id = new_id.clone();
                    entry.verifier_nonce = verifier_nonce;
                    entry.verifier_ct = verifier_ct.clone();
                    entry.verifier_tag = verifier_tag;
                }
            }
            rebound.rebind = Some(RebindMarker::new(key, &active.id, &new_id)?);
            let put = StoragePutInput::new(
                RESERVED_NAMESPACE.to_string(),
                MANIFEST_KEY.to_string(),
                MANIFEST_CONTENT_TYPE.to_string(),
                rebound.to_json(),
                Vec::new(),
            )
            .map_err(SealedStoreError::Storage)?
            .with_if_revision(Some(record.revision));
            match self.backend.put(put) {
                Ok(_) => {}
                // Another process rebound first. Re-read, and resume theirs.
                Err(StorageError::Conflict { .. }) => continue,
                Err(error) => return Err(SealedStoreError::Storage(error)),
            }
            self.rewrap_vault(&active.id, &new_id, key)?;
            self.finish_rebind(&active.id)?;
            // Only now does the anchor learn the vault (see the marker case).
            self.check_anchor_vault(Some(vault))?;
            return Ok(new_id);
        }
        Err(SealedStoreError::Storage(StorageError::Backend {
            message: "vault manifest: too many CAS conflicts".to_string(),
        }))
    }

    /// Hold the vault id against the anchor (F12). `None` is a vault made
    /// before F12. Without an anchor there is nothing to check.
    fn check_anchor_vault(
        &self,
        vault: Option<[u8; VAULT_ID_BYTES]>,
    ) -> Result<(), SealedStoreError> {
        let Some(anchor) = &self.anchor else {
            return Ok(());
        };
        match (anchor.vault_id().map_err(anchor_error)?, vault) {
            (None, None) => Ok(()),
            // Trust on first use: adopt the vault this anchor first meets.
            (None, Some(vault)) => anchor.bind_vault(&vault, false).map_err(anchor_error),
            (Some(anchored), Some(vault)) if anchored == vault => Ok(()),
            // Another vault, or one that went back to unbound: an older
            // storage directory put back in this one's place.
            _ => Err(tamper(RESERVED_NAMESPACE, MANIFEST_KEY)),
        }
    }

    /// Step 4 of the rebind: re-wrap every record and index still under
    /// `old_id` to `new_id`, with the same key. Each write is a CAS on the
    /// envelope's revision; one that loses re-reads the envelope and tries
    /// again, so a concurrent write under the old id is not stranded. An
    /// envelope that does not unwrap is left as it is, and `get` refuses it.
    fn rewrap_vault(
        &self,
        old_id: &str,
        new_id: &str,
        key: &Zeroizing<[u8; KEY_LEN]>,
    ) -> Result<(), SealedStoreError> {
        let rewrap = |namespace: &str, record_key: &str, content_type: &str| {
            for _ in 0..INDEX_CAS_ATTEMPTS {
                let Some(record) = self.backend.get(namespace, record_key)? else {
                    return Ok(());
                };
                let Ok(meta) = SealedRecordMeta::parse(&record.metadata) else {
                    return Ok(());
                };
                if meta.kek_id != old_id {
                    return Ok(());
                }
                let Ok(metadata) = rewrapped_metadata(
                    meta,
                    &record.namespace,
                    &record.key,
                    key,
                    old_id,
                    key,
                    new_id,
                ) else {
                    return Ok(());
                };
                let put = StoragePutInput::new(
                    record.namespace,
                    record.key,
                    content_type.to_string(),
                    metadata,
                    record.body,
                )
                .map_err(SealedStoreError::Storage)?
                .with_if_revision(Some(record.revision));
                match self.backend.put(put) {
                    Ok(_) => return Ok(()),
                    Err(StorageError::Conflict { .. }) => continue,
                    Err(error) => return Err(SealedStoreError::Storage(error)),
                }
            }
            Err(SealedStoreError::Storage(StorageError::Backend {
                message: "vault rebind: too many CAS conflicts".to_string(),
            }))
        };
        for namespace in self.list_registered_namespaces()? {
            let mut cursor: Option<String> = None;
            loop {
                let page = self.backend.list(
                    &namespace,
                    StorageListOptions {
                        prefix: None,
                        recursive: true,
                        page_size: Some(128),
                        cursor: cursor.clone(),
                    },
                )?;
                for record in page.records {
                    rewrap(&namespace, &record.key, SEALED_CONTENT_TYPE)?;
                }
                match page.next_cursor {
                    Some(next) => cursor = Some(next),
                    None => break,
                }
            }
            rewrap(
                RESERVED_NAMESPACE,
                &freshness_key(&namespace),
                FRESHNESS_CONTENT_TYPE,
            )?;
        }
        Ok(())
    }

    /// Step 5 of the rebind: remove the marker, if it still names `old_id`.
    fn finish_rebind(&self, old_id: &str) -> Result<(), SealedStoreError> {
        for _ in 0..MANIFEST_CAS_ATTEMPTS {
            let record = self
                .backend
                .get(RESERVED_NAMESPACE, MANIFEST_KEY)?
                .ok_or(SealedStoreError::NotInitialized)?;
            let mut manifest = Manifest::parse(&record.metadata)?;
            if manifest.rebind.as_ref().map(|marker| marker.from.as_str()) != Some(old_id) {
                return Ok(());
            }
            manifest.rebind = None;
            let put = StoragePutInput::new(
                RESERVED_NAMESPACE.to_string(),
                MANIFEST_KEY.to_string(),
                MANIFEST_CONTENT_TYPE.to_string(),
                manifest.to_json(),
                Vec::new(),
            )
            .map_err(SealedStoreError::Storage)?
            .with_if_revision(Some(record.revision));
            match self.backend.put(put) {
                Ok(_) => return Ok(()),
                Err(StorageError::Conflict { .. }) => continue,
                Err(error) => return Err(SealedStoreError::Storage(error)),
            }
        }
        Err(SealedStoreError::Storage(StorageError::Backend {
            message: "vault manifest: too many CAS conflicts".to_string(),
        }))
    }

    // ---- data plane -------------------------------------------------------

    /// Encrypt and write one record. The reserved namespace is rejected.
    pub fn put(
        &self,
        namespace: &str,
        key: &str,
        plaintext: &[u8],
        if_revision: Option<Revision>,
    ) -> Result<Revision, SealedStoreError> {
        self.put_with_condition(namespace, key, plaintext, if_revision, false)
    }

    /// Encrypt and create one record only when the key is absent.
    pub fn put_if_absent(
        &self,
        namespace: &str,
        key: &str,
        plaintext: &[u8],
    ) -> Result<Revision, SealedStoreError> {
        self.put_with_condition(namespace, key, plaintext, None, true)
    }

    fn put_with_condition(
        &self,
        namespace: &str,
        key: &str,
        plaintext: &[u8],
        if_revision: Option<Revision>,
        if_absent: bool,
    ) -> Result<Revision, SealedStoreError> {
        check_external_namespace(namespace)?;

        // Must be unsealed before we do *any* side-effect — otherwise an
        // unauthenticated caller holding a handle to a sealed store could
        // bloat the namespace registry indefinitely by retrying puts
        // against fresh namespaces.
        {
            let guard = self.state.lock().expect("vault state mutex poisoned");
            if guard.unsealed.is_none() {
                return Err(SealedStoreError::Sealed);
            }
        }

        // Register the namespace (outside the state lock, so this does not
        // starve other ops). `register_namespace` is idempotent; if the
        // namespace is already known it returns immediately with no write.
        self.register_namespace(namespace)?;

        // The state lock is held for the whole put, index update included.
        // That is what serializes this process's index writes (F8).
        let guard = self.state.lock().expect("vault state mutex poisoned");
        let unsealed = guard.unsealed.as_ref().ok_or(SealedStoreError::Sealed)?;

        // F4: the next generation is one past whatever the index remembers,
        // live, tombstoned or legacy. An absent entry counts as zero.
        let current = self.ready_index(unsealed, namespace)?;
        let remembered = current.0.entries.get(key).map(|entry| entry.generation);
        if remembered.is_none() && current.0.entries.len() >= MAX_ENTRIES {
            // Refused before the record is written: a record the index can
            // never hold would be accepted forever as "ahead of the index".
            return Err(SealedStoreError::Validation {
                field: "freshness".to_string(),
                message: "namespace index is full".to_string(),
            });
        }
        // Bounded to i64::MAX because metadata stores it as a JSON integer.
        // A generation that cannot be written exactly must not be written
        // at all, or the metadata and the AAD would disagree.
        let generation = remembered
            .unwrap_or(0)
            .checked_add(1)
            .filter(|generation| i64::try_from(*generation).is_ok())
            .ok_or_else(|| SealedStoreError::Validation {
                field: "generation".to_string(),
                message: "exhausted".to_string(),
            })?;

        let aad = record_aad_v2(namespace, key, generation);
        let (metadata, ciphertext, tag) =
            seal_envelope(unsealed, namespace, key, &aad, Some(generation), plaintext)?;
        let mut put_in = StoragePutInput::new(
            namespace.to_string(),
            key.to_string(),
            SEALED_CONTENT_TYPE.to_string(),
            metadata,
            ciphertext,
        )
        .map_err(SealedStoreError::Storage)?;
        put_in = if if_absent {
            put_in.with_if_absent()
        } else {
            put_in.with_if_revision(if_revision)
        };

        // Record first, then index. A crash in between leaves the record
        // ahead of the index, which F3 accepts.
        let rec = self.backend.put(put_in)?;
        let key_owned = key.to_string();
        self.update_index(unsealed, namespace, current, |index| {
            let entry = index.entries.entry(key_owned.clone()).or_insert(Entry {
                generation: 0,
                state: EntryState::Live,
                tag: NO_TAG,
            });
            if entry.generation == generation && entry.tag != tag {
                // Another writer recorded a different record at this same
                // generation while we wrote ours. Pinning either one would
                // leave the other's file ambiguous, so this put reports a
                // conflict and the caller retries.
                return Err(SealedStoreError::Storage(StorageError::Conflict {
                    namespace: namespace.to_string(),
                    key: key_owned.clone(),
                    expected_revision: None,
                    actual_revision: None,
                }));
            }
            // Never lower a generation. If a racing delete already
            // tombstoned past us, the delete happened later and stands.
            if entry.generation <= generation {
                *entry = Entry {
                    generation,
                    state: EntryState::Live,
                    tag,
                };
            }
            Ok(())
        })?;
        Ok(rec.revision)
    }

    /// Read, decrypt, and return one record (or `None`).
    pub fn get(
        &self,
        namespace: &str,
        key: &str,
    ) -> Result<Option<SealedRecord>, SealedStoreError> {
        check_external_namespace(namespace)?;

        let guard = self.state.lock().expect("vault state mutex poisoned");
        let unsealed = guard.unsealed.as_ref().ok_or(SealedStoreError::Sealed)?;

        let record = match self.backend.get(namespace, key)? {
            Some(r) => r,
            None => return Ok(None),
        };

        let sealed = SealedRecordMeta::parse(&record.metadata)?;

        // F3: refuse a record the freshness index says is stale, before
        // spending any crypto on it.
        let index = self.load_index(unsealed, namespace)?;
        let entry = index
            .as_ref()
            .and_then(|(index, _)| index.entries.get(key).copied());
        let shape = sealed
            .generation
            .map(|generation| (generation, sealed.body_tag));
        if !accepts(index.is_some(), entry, shape) {
            return Err(tamper(namespace, key));
        }

        // The generation is read from plaintext metadata, so it is trusted
        // only because it is part of the AAD the AEAD checks below.
        let expected_aad = match sealed.generation {
            None => record_aad(namespace, key),
            Some(generation) => record_aad_v2(namespace, key, generation),
        };
        let plaintext = open_envelope(
            unsealed,
            namespace,
            key,
            &sealed,
            &expected_aad,
            &record.body,
        )?;

        // `dek` drops here, wiping the cleartext DEK bytes.
        Ok(Some(SealedRecord {
            namespace: record.namespace,
            key: record.key,
            revision: record.revision,
            created_at_ms: record.created_at,
            updated_at_ms: record.updated_at,
            plaintext,
        }))
    }

    /// Delete a record. Reserved namespace is rejected. Backend is free to
    /// succeed silently on missing records.
    pub fn delete(
        &self,
        namespace: &str,
        key: &str,
        if_revision: Option<Revision>,
    ) -> Result<(), SealedStoreError> {
        check_external_namespace(namespace)?;
        // Deletion does not decrypt the record, but it does require unseal.
        // Otherwise a sealed vault could be used as a "destroy records"
        // oracle without proving knowledge of the password. Now it also
        // writes the sealed index, which needs the KEK anyway.
        let guard = self.state.lock().expect("vault state mutex poisoned");
        let unsealed = guard.unsealed.as_ref().ok_or(SealedStoreError::Sealed)?;

        let current = self.ready_index(unsealed, namespace)?;
        let entry = current.0.entries.get(key).copied();
        let record = self.backend.get(namespace, key)?;
        // Check the caller's revision before touching the index. A delete
        // that is going to fail must not leave a tombstone that hides the
        // record it failed to delete.
        if let (Some(expected), Some(record)) = (&if_revision, &record) {
            if record.revision != *expected {
                return Err(SealedStoreError::Storage(StorageError::Conflict {
                    namespace: namespace.to_string(),
                    key: key.to_string(),
                    expected_revision: Some(expected.to_string()),
                    actual_revision: Some(record.revision.to_string()),
                }));
            }
        }
        // F5: the tombstone is one past the reconciled generation `n`, and it
        // is written even when nothing is on disk or the key is unknown.
        //
        // One past, because a put whose index update was lost leaves an
        // authentic record at `n + 1` that reconcile can only absorb if it
        // can see it. Someone who hides that file during this delete and puts
        // it back afterwards would otherwise resurrect it. Every put writes
        // the reconciled `n + 1` and entries never go down, so no authentic
        // record is ever above `n + 1`, and a tombstone there covers them all.
        // It is never taken from the record's own plaintext metadata: a forged
        // generation there could otherwise push it to `i64::MAX` and destroy
        // the key.
        let tombstone = entry
            .map_or(0, |entry| entry.generation)
            .checked_add(1)
            .filter(|generation| i64::try_from(*generation).is_ok())
            .ok_or_else(|| SealedStoreError::Validation {
                field: "generation".to_string(),
                message: "exhausted".to_string(),
            })?;
        let key_owned = key.to_string();
        // Tombstone first, then delete. A crash in between leaves a record
        // at or below the tombstone, which F3 refuses.
        self.update_index(unsealed, namespace, current, |index| {
            let existing = index.entries.get(&key_owned).map_or(0, |e| e.generation);
            index.entries.insert(
                key_owned.clone(),
                Entry {
                    generation: existing.max(tombstone),
                    state: EntryState::Tombstone,
                    tag: NO_TAG,
                },
            );
            Ok(())
        })?;
        self.backend.delete(namespace, key, if_revision.as_ref())?;
        Ok(())
    }

    /// List sealed records by prefix within a namespace. Returns
    /// ciphertext-side metadata only; the AEAD is not run.
    pub fn list(
        &self,
        namespace: &str,
        options: StorageListOptions,
    ) -> Result<Vec<SealedStat>, SealedStoreError> {
        self.list_page(namespace, options).map(|page| page.records)
    }

    /// Like [`list`](Self::list), but keeps the backend's continuation cursor.
    ///
    /// A caller that pages through a namespace must use this rather than
    /// infer "done" from a short page. Backends are allowed to return fewer
    /// records than `page_size` *and still have more*: `storage-fs`, for one,
    /// drops a key deleted between its directory scan and its read, so a page
    /// can come back one short while `next_cursor` says to keep going. A
    /// caller that stopped on the short page would silently miss every record
    /// after it.
    pub fn list_page(
        &self,
        namespace: &str,
        options: StorageListOptions,
    ) -> Result<SealedPage, SealedStoreError> {
        check_external_namespace(namespace)?;
        {
            let guard = self.state.lock().expect("vault state mutex poisoned");
            if guard.unsealed.is_none() {
                return Err(SealedStoreError::Sealed);
            }
        }
        let page = self.backend.list(namespace, options)?;
        let mut out = Vec::with_capacity(page.records.len());
        for rec in page.records {
            let meta = SealedRecordMeta::parse(&rec.metadata)?;
            out.push(SealedStat {
                namespace: rec.namespace,
                key: rec.key,
                revision: rec.revision,
                created_at_ms: rec.created_at,
                updated_at_ms: rec.updated_at,
                ciphertext_len: rec.body.len(),
                kek_id: meta.kek_id,
            });
        }
        Ok(SealedPage {
            records: out,
            next_cursor: page.next_cursor,
        })
    }

    /// Return a redacted envelope summary for one sealed record.
    ///
    /// Like `list()`, this is a read-only metadata path that does not unwrap
    /// a DEK or decrypt the body. It still requires the store to be unsealed
    /// so a sealed vault cannot be used as an unauthenticated existence oracle.
    pub fn summarize(
        &self,
        namespace: &str,
        key: &str,
    ) -> Result<Option<SealedEnvelopeSummary>, SealedStoreError> {
        check_external_namespace(namespace)?;
        {
            let guard = self.state.lock().expect("vault state mutex poisoned");
            if guard.unsealed.is_none() {
                return Err(SealedStoreError::Sealed);
            }
        }

        let record = match self.backend.get(namespace, key)? {
            Some(r) => r,
            None => return Ok(None),
        };
        let meta = SealedRecordMeta::parse(&record.metadata)?;
        Ok(Some(SealedEnvelopeSummary {
            namespace: record.namespace,
            key: record.key,
            revision: record.revision,
            created_at_ms: record.created_at,
            updated_at_ms: record.updated_at,
            schema_version: meta.version,
            aead: meta.aead,
            ciphertext_len: record.body.len(),
            body_nonce_len: meta.body_nonce.len(),
            body_tag_len: meta.body_tag.len(),
            body_aad_len: meta.body_aad.len(),
            wrapped_dek_len: meta.wrapped_dek.len(),
            wrap_nonce_len: meta.wrap_nonce.len(),
            wrap_tag_len: meta.wrap_tag.len(),
            kek_id: meta.kek_id,
        }))
    }

    // ---- rotation ----------------------------------------------------------

    /// Rotate the master KEK: unseal under `old_password`, derive a new KEK
    /// from `new_password` + fresh salt, and rewrap every record's DEK
    /// under the new KEK. Bodies are not re-encrypted.
    ///
    /// ### Crash safety
    ///
    /// This call writes the manifest **before** rewrapping any record. The
    /// persisted manifest at that point contains both the old and the new
    /// KEK entries (old marked `retired`, new marked `active`), each with
    /// its own salt and verifier. Consequences:
    ///
    /// - A crash before all records are rewrapped leaves some records with
    ///   `kek_id = old`. These are still readable — a caller can unseal
    ///   with the **old** password (the retired entry verifies), or call
    ///   `rotate_kek` again with the new password to resume the rewrap.
    /// - A crash after rewrap completes leaves all records under the new
    ///   KEK. The old retired entry remains in the manifest until a future
    ///   admin prunes it; it costs ~128 bytes and does not weaken the
    ///   security of new records.
    pub fn rotate_kek(
        &self,
        old_password: &[u8],
        new_password: &[u8],
    ) -> Result<KekRotationReport, SealedStoreError> {
        // Step 1: confirm caller knows the old password.
        self.unseal(old_password)?;

        // Step 2: pull the unsealed KEK into an owned Zeroizing<[u8;32]>.
        // We hold the state lock only long enough to copy; we do NOT hold
        // it across the (minutes-long) Argon2 derivation below.
        let old_kek: Zeroizing<[u8; KEY_LEN]>;
        let old_kek_id: String;
        {
            let guard = self.state.lock().expect("vault state mutex poisoned");
            let cur = guard.unsealed.as_ref().ok_or(SealedStoreError::Sealed)?;
            let mut copy = Zeroizing::new([0u8; KEY_LEN]);
            copy.copy_from_slice(&*cur.key);
            old_kek = copy;
            old_kek_id = cur.id.clone();
        }

        // Step 3: load and parse the manifest for its KDF parameters.
        let manifest_record = self
            .backend
            .get(RESERVED_NAMESPACE, MANIFEST_KEY)?
            .ok_or(SealedStoreError::NotInitialized)?;
        let mut manifest = Manifest::parse(&manifest_record.metadata)?;
        let manifest_revision = manifest_record.revision.clone();

        // Step 4: draw a fresh salt and derive the new KEK. Every KEK has
        // its own salt so retired entries remain independently verifiable
        // and no single salt ever needs to be overwritten.
        let new_salt = random_bytes(DEFAULT_ARGON2_SALT_LEN)
            .map_err(|_| SealedStoreError::Crypto("csprng failure".into()))?;
        let new_kek = derive_kek(
            new_password,
            &new_salt,
            manifest.time_cost,
            manifest.memory_kib,
            manifest.parallelism,
        )?;

        // Step 5: build the new verifier and manifest entry. The new id keeps
        // the vault id (F12).
        let new_kek_id = next_kek_id(&manifest.keks, manifest.vault_id().as_ref())?;
        let (verifier_nonce, verifier_ct, verifier_tag) = make_verifier(&new_kek, &new_kek_id)?;
        for e in manifest.keks.iter_mut() {
            if e.id == old_kek_id {
                e.status = "retired";
            }
        }
        manifest.keks.push(KekEntry {
            id: new_kek_id.clone(),
            status: "active",
            source: KekSource::PasswordDerived,
            salt: Some(new_salt),
            verifier_nonce,
            verifier_tag,
            verifier_ct,
        });

        // Step 6: persist manifest first (CAS on its revision) — the
        // moment this returns, both old and new KEKs are valid for unseal.
        let put_in = StoragePutInput::new(
            RESERVED_NAMESPACE.to_string(),
            MANIFEST_KEY.to_string(),
            MANIFEST_CONTENT_TYPE.to_string(),
            manifest.to_json(),
            Vec::new(),
        )
        .map_err(SealedStoreError::Storage)?
        .with_if_revision(Some(manifest_revision));
        self.backend.put(put_in)?;

        // Step 7: iterate every registered external namespace and rewrap
        // each record's DEK under the new KEK. This is restartable:
        // records already wrapped under `new_kek_id` are left alone.
        let mut rewrapped = 0usize;
        let mut already_new = 0usize;
        for ns in self.list_registered_namespaces()? {
            let mut cursor: Option<String> = None;
            loop {
                let page = self.backend.list(
                    &ns,
                    StorageListOptions {
                        prefix: None,
                        recursive: true,
                        page_size: Some(128),
                        cursor: cursor.clone(),
                    },
                )?;
                for rec in page.records {
                    let meta = SealedRecordMeta::parse(&rec.metadata)?;
                    if meta.kek_id == new_kek_id {
                        already_new += 1;
                        continue;
                    }
                    if meta.kek_id != old_kek_id {
                        // Some other retired KEK — we don't own that key, skip.
                        continue;
                    }

                    // Unwrap under the old KEK, re-wrap under the new one.
                    let new_meta = rewrapped_metadata(
                        meta,
                        &rec.namespace,
                        &rec.key,
                        &old_kek,
                        &old_kek_id,
                        &new_kek,
                        &new_kek_id,
                    )?;
                    let rewrite = StoragePutInput::new(
                        rec.namespace.clone(),
                        rec.key.clone(),
                        SEALED_CONTENT_TYPE.to_string(),
                        new_meta,
                        rec.body.clone(),
                    )
                    .map_err(SealedStoreError::Storage)?
                    .with_if_revision(Some(rec.revision.clone()));
                    self.backend.put(rewrite)?;
                    rewrapped += 1;
                }
                match page.next_cursor {
                    Some(next) => cursor = Some(next),
                    None => break,
                }
            }
            // F7: the namespace's freshness index is a sealed envelope too.
            // Left under the old KEK, every later read of the namespace
            // would fail as tamper.
            let index_key = freshness_key(&ns);
            if let Some(rec) = self.backend.get(RESERVED_NAMESPACE, &index_key)? {
                let meta = SealedRecordMeta::parse(&rec.metadata)?;
                if meta.kek_id == old_kek_id {
                    let new_meta = rewrapped_metadata(
                        meta,
                        RESERVED_NAMESPACE,
                        &index_key,
                        &old_kek,
                        &old_kek_id,
                        &new_kek,
                        &new_kek_id,
                    )?;
                    let rewrite = StoragePutInput::new(
                        RESERVED_NAMESPACE.to_string(),
                        index_key.clone(),
                        FRESHNESS_CONTENT_TYPE.to_string(),
                        new_meta,
                        rec.body.clone(),
                    )
                    .map_err(SealedStoreError::Storage)?
                    .with_if_revision(Some(rec.revision.clone()));
                    self.backend.put(rewrite)?;
                }
            }
        }

        // Step 8: swap the in-memory KEK. Moving `new_kek` into the state
        // transfers ownership of the Zeroizing wrapper — no extra copy.
        self.state
            .lock()
            .expect("vault state mutex poisoned")
            .unsealed = Some(UnsealedKey {
            id: new_kek_id.clone(),
            key: new_kek,
        });

        // `old_kek` drops here, wiping the old KEK bytes.
        Ok(KekRotationReport {
            new_kek_id,
            records_rewrapped: rewrapped,
            records_already_new: already_new,
        })
    }

    // ---- freshness (VLT01 F1-F8) -------------------------------------------

    /// Read and authenticate a namespace's freshness index, if it has one.
    ///
    /// Any failure to open or decode an index that exists is `Tamper`. An
    /// index we cannot read is never treated as "no index", because "no
    /// index" accepts every v1 record (F3).
    fn load_index(
        &self,
        unsealed: &UnsealedKey,
        namespace: &str,
    ) -> Result<Option<(FreshnessIndex, Revision)>, SealedStoreError> {
        let index_key = freshness_key(namespace);
        let Some(record) = self.backend.get(RESERVED_NAMESPACE, &index_key)? else {
            // F11: an index the anchor remembers was deleted, not never made.
            if self.anchored_epoch(namespace)?.is_some() {
                return Err(tamper(RESERVED_NAMESPACE, &index_key));
            }
            return Ok(None);
        };
        let cached = {
            let cache = self.indexes.lock().expect("vault index cache poisoned");
            cache
                .get(namespace)
                .filter(|(revision, _)| *revision == record.revision)
                .map(|(_, index)| index.clone())
        };
        if let Some(index) = cached {
            // The revision string is the backend's to report, and a restored
            // file can carry the old one. A cache hit is still held to the
            // anchor, which another process may have moved past it.
            if self
                .anchored_epoch(namespace)?
                .is_some_and(|anchored| index.epoch < anchored)
            {
                return Err(tamper(RESERVED_NAMESPACE, &index_key));
            }
            return Ok(Some((index, record.revision)));
        }
        let invalid = || tamper(RESERVED_NAMESPACE, &index_key);
        let meta = SealedRecordMeta::parse(&record.metadata).map_err(|_| invalid())?;
        if meta.generation.is_some() {
            return Err(invalid());
        }
        let plaintext = open_envelope(
            unsealed,
            RESERVED_NAMESPACE,
            &index_key,
            &meta,
            &freshness_aad(namespace),
            &record.body,
        )?;
        let index = FreshnessIndex::decode(&plaintext).ok_or_else(invalid)?;
        // F11: an authentic index older than the anchor is an old copy put
        // back, across restarts as well as within this process.
        let anchored = self.anchored_epoch(namespace)?;
        if anchored.is_some_and(|anchored| index.epoch < anchored) {
            return Err(invalid());
        }
        // F11, raise on read: an authentic index carries an epoch this vault
        // wrote, so the anchor may safely move up to it. That gives a vault
        // written before anchoring existed its protection from the first
        // anchored *read* (trust on first use), not only from its next
        // write, and it repairs an advance a crash or a failed anchor write
        // skipped.
        if let Some(anchor) = &self.anchor {
            if anchored.is_none_or(|anchored| anchored < index.epoch) {
                anchor
                    .advance(namespace, index.epoch)
                    .map_err(anchor_error)?;
            }
        }
        let mut cache = self.indexes.lock().expect("vault index cache poisoned");
        // The epoch floor. Every index write advances the epoch, so an
        // authentic index older than one this process has already seen is
        // an old copy put back. Refusing it here stops it being read and,
        // more importantly, stops the next write building on it and sealing
        // it as the newest. This holds only for the life of the process;
        // across a restart it needs the external anchor (F10, P1.20b).
        if let Some((_, seen)) = cache.get(namespace) {
            if index.epoch < seen.epoch {
                return Err(invalid());
            }
        }
        cache.insert(
            namespace.to_string(),
            (record.revision.clone(), index.clone()),
        );
        Ok(Some((index, record.revision)))
    }

    /// Seal and write an index: CAS on `revision`, or create-only when
    /// `None`.
    fn store_index(
        &self,
        unsealed: &UnsealedKey,
        namespace: &str,
        index: &FreshnessIndex,
        revision: Option<&Revision>,
    ) -> Result<Revision, SealedStoreError> {
        let encoded =
            Zeroizing::new(index.encode().ok_or_else(|| SealedStoreError::Validation {
                field: "freshness".to_string(),
                message: "namespace index is full".to_string(),
            })?);
        let index_key = freshness_key(namespace);
        let (metadata, body, _) = seal_envelope(
            unsealed,
            RESERVED_NAMESPACE,
            &index_key,
            &freshness_aad(namespace),
            None,
            &encoded,
        )?;
        let input = StoragePutInput::new(
            RESERVED_NAMESPACE.to_string(),
            index_key,
            FRESHNESS_CONTENT_TYPE.to_string(),
            metadata,
            body,
        )
        .map_err(SealedStoreError::Storage)?;
        let input = match revision {
            Some(revision) => input.with_if_revision(Some(revision.clone())),
            None => input.with_if_absent(),
        };
        let record = self.backend.put(input)?;
        self.indexes
            .lock()
            .expect("vault index cache poisoned")
            .insert(
                namespace.to_string(),
                (record.revision.clone(), index.clone()),
            );
        // F11: index first, then anchor. A crash between them leaves the
        // anchor behind, which is weaker for one write but never refuses an
        // index this vault wrote.
        if let Some(anchor) = &self.anchor {
            anchor
                .advance(namespace, index.epoch)
                .map_err(anchor_error)?;
        }
        Ok(record.revision)
    }

    /// Apply `change` and write the index, re-reading and retrying on a CAS
    /// conflict (F8). Every write advances the epoch.
    fn update_index(
        &self,
        unsealed: &UnsealedKey,
        namespace: &str,
        current: (FreshnessIndex, Revision),
        change: impl Fn(&mut FreshnessIndex) -> Result<(), SealedStoreError>,
    ) -> Result<(), SealedStoreError> {
        let mut current = current;
        for _ in 0..INDEX_CAS_ATTEMPTS {
            let (mut index, revision) = current;
            change(&mut index)?;
            index.epoch = index.epoch.saturating_add(1);
            match self.store_index(unsealed, namespace, &index, Some(&revision)) {
                Ok(_) => return Ok(()),
                Err(SealedStoreError::Storage(StorageError::Conflict { .. })) => {
                    current = self
                        .load_index(unsealed, namespace)?
                        .ok_or_else(|| tamper(RESERVED_NAMESPACE, &freshness_key(namespace)))?;
                }
                Err(error) => return Err(error),
            }
        }
        Err(SealedStoreError::Storage(StorageError::Backend {
            message: "freshness index: too many CAS conflicts".to_string(),
        }))
    }

    /// The index a write may build on: migrated (F6), with no entry still
    /// `Legacy`, and caught up with every authentic record on disk (F4).
    fn ready_index(
        &self,
        unsealed: &UnsealedKey,
        namespace: &str,
    ) -> Result<(FreshnessIndex, Revision), SealedStoreError> {
        let mut current = match self.load_index(unsealed, namespace)? {
            Some(current) => current,
            None => self.begin_migration(unsealed, namespace)?,
        };
        if current.0.has_legacy() {
            current = self.finish_migration(unsealed, namespace, current)?;
        }
        self.reconcile(unsealed, namespace, current)
    }

    /// F4's catch-up step: absorb every authentic record that is ahead of
    /// the index before a write builds on it.
    ///
    /// Without this, a write would extend whatever index it found. If that
    /// index were stale (a `put` that crashed before its index update, or an
    /// old copy of the index put back by someone), the write would seal the
    /// stale floor as the newest index. Generations would then be reused, and
    /// a later single-file restore of an old record would pass. Absorbing
    /// first means the floor a write seals is never below a record a KEK
    /// holder actually wrote.
    ///
    /// Only records whose metadata claims to be ahead are opened, and only
    /// one that passes its AEAD is absorbed. An attacker can make this read
    /// more, but cannot make it accept anything they wrote. Junk files are
    /// skipped rather than failing the write; `get` refuses them anyway.
    fn reconcile(
        &self,
        unsealed: &UnsealedKey,
        namespace: &str,
        current: (FreshnessIndex, Revision),
    ) -> Result<(FreshnessIndex, Revision), SealedStoreError> {
        let mut absorbed: Vec<(String, Entry)> = Vec::new();
        let mut cursor: Option<String> = None;
        loop {
            let page = self.backend.list(
                namespace,
                StorageListOptions {
                    prefix: None,
                    recursive: true,
                    page_size: Some(128),
                    cursor: cursor.clone(),
                },
            )?;
            for record in page.records {
                let Ok(meta) = SealedRecordMeta::parse(&record.metadata) else {
                    continue;
                };
                let Some(generation) = meta.generation else {
                    continue;
                };
                let ahead = match current.0.entries.get(&record.key) {
                    None => true,
                    Some(entry) => match entry.state {
                        EntryState::Live | EntryState::Tombstone => generation > entry.generation,
                        EntryState::Legacy => false,
                    },
                };
                if !ahead {
                    continue;
                }
                let authentic = open_envelope(
                    unsealed,
                    namespace,
                    &record.key,
                    &meta,
                    &record_aad_v2(namespace, &record.key, generation),
                    &record.body,
                )
                .is_ok();
                if authentic {
                    absorbed.push((
                        record.key,
                        Entry {
                            generation,
                            state: EntryState::Live,
                            tag: meta.body_tag,
                        },
                    ));
                }
            }
            match page.next_cursor {
                Some(next) => cursor = Some(next),
                None => break,
            }
        }
        if absorbed.is_empty() {
            return Ok(current);
        }
        self.update_index(unsealed, namespace, current, |index| {
            for (key, entry) in &absorbed {
                let behind = index
                    .entries
                    .get(key)
                    .is_none_or(|existing| existing.generation < entry.generation);
                if behind {
                    index.entries.insert(key.clone(), *entry);
                }
            }
            Ok(())
        })?;
        self.load_index(unsealed, namespace)?
            .ok_or_else(|| tamper(RESERVED_NAMESPACE, &freshness_key(namespace)))
    }

    /// F6 steps 1-2: list the namespace and write an index with every key
    /// `legacy`.
    ///
    /// A v2 record here means the namespace was migrated once and its index
    /// has since disappeared. Adopting the records found now would accept
    /// whatever older files were put back alongside the deletion, so this
    /// refuses instead.
    fn begin_migration(
        &self,
        unsealed: &UnsealedKey,
        namespace: &str,
    ) -> Result<(FreshnessIndex, Revision), SealedStoreError> {
        let mut index = FreshnessIndex::default();
        let mut cursor: Option<String> = None;
        loop {
            let page = self.backend.list(
                namespace,
                StorageListOptions {
                    prefix: None,
                    recursive: true,
                    page_size: Some(128),
                    cursor: cursor.clone(),
                },
            )?;
            for record in page.records {
                if SealedRecordMeta::parse(&record.metadata)?
                    .generation
                    .is_some()
                {
                    return Err(tamper(namespace, &record.key));
                }
                index.entries.insert(
                    record.key,
                    Entry {
                        generation: 1,
                        state: EntryState::Legacy,
                        tag: NO_TAG,
                    },
                );
                if index.entries.len() > MAX_ENTRIES {
                    return Err(SealedStoreError::Validation {
                        field: "freshness".to_string(),
                        message: "namespace index is full".to_string(),
                    });
                }
            }
            match page.next_cursor {
                Some(next) => cursor = Some(next),
                None => break,
            }
        }
        match self.store_index(unsealed, namespace, &index, None) {
            Ok(revision) => Ok((index, revision)),
            // Another process created the index first. Build on theirs.
            Err(SealedStoreError::Storage(StorageError::Conflict { .. })) => self
                .load_index(unsealed, namespace)?
                .ok_or_else(|| tamper(RESERVED_NAMESPACE, &freshness_key(namespace))),
            Err(error) => Err(error),
        }
    }

    /// F6 steps 3-4: re-seal each legacy key's v1 record as v2 generation 1,
    /// then mark those entries live, pinned to the re-sealed record's tag.
    ///
    /// Each step leaves a state F3 accepts, so a crash anywhere here is
    /// resumed by the next write. A v1 record is decrypted under the v1 AAD
    /// before it is re-sealed, and a v2 one left by an earlier crash is
    /// authenticated before its tag is pinned, so nothing an attacker wrote
    /// is laundered into an authentic-looking v2 record.
    ///
    /// A record that does not parse or decrypt is skipped. Its entry becomes
    /// live with no tag, which no generation-1 record matches, so `get` keeps
    /// refusing it exactly as before, and one bad file cannot block every
    /// write to the namespace. A v1 record wrapped under a *retired* KEK is
    /// different: it is recoverable by resuming `rotate_kek`, so migration
    /// stops with an error instead of stranding it.
    fn finish_migration(
        &self,
        unsealed: &UnsealedKey,
        namespace: &str,
        current: (FreshnessIndex, Revision),
    ) -> Result<(FreshnessIndex, Revision), SealedStoreError> {
        let legacy: Vec<String> = current
            .0
            .entries
            .iter()
            .filter(|(_, entry)| entry.state == EntryState::Legacy)
            .map(|(key, _)| key.clone())
            .collect();
        let mut pinned: HashMap<String, [u8; TAG_BYTES]> = HashMap::new();
        for key in &legacy {
            if let Some(tag) = self.migrate_one(unsealed, namespace, key)? {
                pinned.insert(key.clone(), tag);
            }
        }
        self.update_index(unsealed, namespace, current, |index| {
            for (key, entry) in index.entries.iter_mut() {
                if entry.state == EntryState::Legacy {
                    *entry = Entry {
                        generation: 1,
                        state: EntryState::Live,
                        tag: pinned.get(key).copied().unwrap_or(NO_TAG),
                    };
                }
            }
            Ok(())
        })?;
        self.load_index(unsealed, namespace)?
            .ok_or_else(|| tamper(RESERVED_NAMESPACE, &freshness_key(namespace)))
    }

    /// Whether `kek_id` names a retired entry in the manifest.
    fn is_retired_kek(&self, kek_id: &str) -> Result<bool, SealedStoreError> {
        let manifest = self
            .backend
            .get(RESERVED_NAMESPACE, MANIFEST_KEY)?
            .ok_or(SealedStoreError::NotInitialized)?;
        let manifest = Manifest::parse(&manifest.metadata)?;
        // In a bound vault, only this vault's entries count (F12). A pre-F12
        // retired id there can never be unsealed again, so a record under it
        // can never be recovered by resuming a rotation; stopping migration
        // for it would block the namespace for good. It is skipped as junk.
        let vault = manifest.vault_id();
        Ok(manifest.keks.iter().any(|entry| {
            entry.id == kek_id
                && entry.status == "retired"
                && (vault.is_none() || parse_kek_id(&entry.id).and_then(|(_, v)| v) == vault)
        }))
    }

    /// Bring one legacy key to v2 generation 1, and return the tag of its
    /// authentic generation-1 record. `None` means no such record now
    /// exists: the key is gone, its file does not open, or a concurrent
    /// writer replaced it first.
    fn migrate_one(
        &self,
        unsealed: &UnsealedKey,
        namespace: &str,
        key: &str,
    ) -> Result<Option<[u8; TAG_BYTES]>, SealedStoreError> {
        let Some(record) = self.backend.get(namespace, key)? else {
            return Ok(None);
        };
        let Ok(meta) = SealedRecordMeta::parse(&record.metadata) else {
            return Ok(None);
        };
        match meta.generation {
            // Re-sealed before an earlier crash: pin it only if it is
            // genuine.
            Some(1) => {
                let authentic = open_envelope(
                    unsealed,
                    namespace,
                    key,
                    &meta,
                    &record_aad_v2(namespace, key, 1),
                    &record.body,
                )
                .is_ok();
                Ok(authentic.then_some(meta.body_tag))
            }
            Some(_) => Ok(None),
            None => {
                if meta.kek_id != unsealed.id {
                    // `kek_id` is plaintext, so only a KEK the manifest
                    // actually lists as retired counts. That is a real
                    // interrupted rotation: resuming it recovers the record,
                    // and skipping would strand it, so migration stops. Any
                    // other id is junk and is skipped, or a planted file
                    // naming "kek-999" could block every write here.
                    if !self.is_retired_kek(&meta.kek_id)? {
                        return Ok(None);
                    }
                    return Err(SealedStoreError::Validation {
                        field: "kek_id".to_string(),
                        message: "record is under a retired KEK; resume rotate_kek first"
                            .to_string(),
                    });
                }
                let Ok(plaintext) = open_envelope(
                    unsealed,
                    namespace,
                    key,
                    &meta,
                    &record_aad(namespace, key),
                    &record.body,
                ) else {
                    return Ok(None);
                };
                let (metadata, body, tag) = seal_envelope(
                    unsealed,
                    namespace,
                    key,
                    &record_aad_v2(namespace, key, 1),
                    Some(1),
                    &plaintext,
                )?;
                let put = StoragePutInput::new(
                    namespace.to_string(),
                    key.to_string(),
                    SEALED_CONTENT_TYPE.to_string(),
                    metadata,
                    body,
                )
                .map_err(SealedStoreError::Storage)?
                .with_if_revision(Some(record.revision));
                match self.backend.put(put) {
                    Ok(_) => Ok(Some(tag)),
                    // A concurrent writer changed it; that writer owns it,
                    // and the next write's reconcile absorbs its record.
                    Err(StorageError::Conflict { .. }) => Ok(None),
                    Err(error) => Err(SealedStoreError::Storage(error)),
                }
            }
        }
    }

    // ---- internal namespace registry --------------------------------------
    //
    // storage-core does not enumerate namespaces, so `rotate_kek` needs an
    // out-of-band index of "namespaces the vault has ever written to".
    // We maintain it under (`__vault__`, `namespaces`) as a JSON array.
    // Every `put()` reads-modifies-writes this record via CAS if (and
    // only if) its namespace isn't already in the list.

    /// Append `namespace` to the registry if it isn't already present.
    /// Idempotent. Uses CAS to survive concurrent `put` on different
    /// namespaces; retries a bounded number of times on conflict.
    fn register_namespace(&self, namespace: &str) -> Result<(), SealedStoreError> {
        // Must only be called for external namespaces. `check_external_namespace`
        // has already run in the caller, so debug-assert here.
        debug_assert_ne!(namespace, RESERVED_NAMESPACE);

        const MAX_ATTEMPTS: usize = 8;
        for _ in 0..MAX_ATTEMPTS {
            let existing = self.backend.get(RESERVED_NAMESPACE, NAMESPACES_KEY)?;
            let (mut names, rev) = match existing {
                Some(rec) => (parse_namespaces(&rec.metadata), Some(rec.revision)),
                None => (Vec::new(), None),
            };
            if names.iter().any(|n| n == namespace) {
                return Ok(());
            }
            names.push(namespace.to_string());

            let meta = build_namespaces_json(&names);
            let put = StoragePutInput::new(
                RESERVED_NAMESPACE.to_string(),
                NAMESPACES_KEY.to_string(),
                NAMESPACES_CONTENT_TYPE.to_string(),
                meta,
                Vec::new(),
            )
            .map_err(SealedStoreError::Storage)?
            .with_if_revision(rev);

            match self.backend.put(put) {
                Ok(_) => return Ok(()),
                Err(StorageError::Conflict { .. }) => continue,
                Err(e) => return Err(SealedStoreError::Storage(e)),
            }
        }
        Err(SealedStoreError::Storage(StorageError::Backend {
            message: "namespace registry: too many CAS conflicts".to_string(),
        }))
    }

    /// Read the registered namespaces. Always filters out the reserved
    /// namespace even if an attacker managed to inject it into the list —
    /// rotation must never attempt to rewrap records inside `__vault__`.
    fn list_registered_namespaces(&self) -> Result<Vec<String>, SealedStoreError> {
        let rec = self.backend.get(RESERVED_NAMESPACE, NAMESPACES_KEY)?;
        let mut names = match rec {
            Some(r) => parse_namespaces(&r.metadata),
            None => Vec::new(),
        };
        names.retain(|n| n != RESERVED_NAMESPACE);
        Ok(names)
    }
}

// ---------------------------------------------------------------------------
// Internal helpers.
// ---------------------------------------------------------------------------

fn check_external_namespace(namespace: &str) -> Result<(), SealedStoreError> {
    if namespace == RESERVED_NAMESPACE {
        return Err(SealedStoreError::Validation {
            field: "namespace".to_string(),
            message: "reserved namespace".to_string(),
        });
    }
    Ok(())
}

fn record_aad(namespace: &str, key: &str) -> Vec<u8> {
    // namespace || 0x00 || key — chosen over concat because 0x00 is not a
    // legal character in either string and therefore gives an unambiguous
    // delimiter.
    let mut v = Vec::with_capacity(namespace.len() + 1 + key.len());
    v.extend_from_slice(namespace.as_bytes());
    v.push(0);
    v.extend_from_slice(key.as_bytes());
    v
}

/// The format-2 body AAD (F2): the v1 address, then the generation.
///
/// Binding the generation here is what makes it tamper-evident. It is stored
/// in plaintext metadata, and editing it changes the AAD the AEAD checks.
fn record_aad_v2(namespace: &str, key: &str, generation: u64) -> Vec<u8> {
    let mut v = record_aad(namespace, key);
    v.push(0);
    v.extend_from_slice(&generation.to_be_bytes());
    v
}

/// Where a namespace's freshness index lives, under the reserved namespace.
fn freshness_key(namespace: &str) -> String {
    format!("{FRESHNESS_KEY_PREFIX}{namespace}")
}

/// The index's body AAD (F1), domain-separated from every record AAD.
fn freshness_aad(namespace: &str) -> Vec<u8> {
    let mut v = Vec::with_capacity(FRESHNESS_AAD_DOMAIN.len() + 1 + namespace.len());
    v.extend_from_slice(FRESHNESS_AAD_DOMAIN);
    v.push(0);
    v.extend_from_slice(namespace.as_bytes());
    v
}

/// An anchor failure, as a storage error with a fixed message. It is never
/// treated as "no anchor": an unreadable anchor must not quietly disable
/// the check it exists for.
fn anchor_error(error: AnchorError) -> SealedStoreError {
    SealedStoreError::Storage(StorageError::Backend {
        message: error.to_string(),
    })
}

fn tamper(namespace: &str, key: &str) -> SealedStoreError {
    SealedStoreError::Tamper {
        namespace: namespace.to_string(),
        key: key.to_string(),
    }
}

/// Encrypt `plaintext` for the address `(namespace, key)`: a fresh DEK
/// under `aad`, wrapped by the active KEK. Returns the metadata and the
/// ciphertext.
fn seal_envelope(
    unsealed: &UnsealedKey,
    namespace: &str,
    key: &str,
    aad: &[u8],
    generation: Option<u64>,
    plaintext: &[u8],
) -> Result<(JsonValue, Vec<u8>, [u8; TAG_BYTES]), SealedStoreError> {
    // Wrapped in Zeroizing at creation, so any `?` below wipes it.
    let dek: Zeroizing<[u8; KEY_LEN]> = Zeroizing::new(
        random_array().map_err(|_| SealedStoreError::Crypto("csprng failure".into()))?,
    );
    let body_nonce: [u8; NONCE_LEN] =
        random_array().map_err(|_| SealedStoreError::Crypto("csprng failure".into()))?;
    let (ciphertext, body_tag) = xchacha20_poly1305_aead_encrypt(plaintext, &dek, &body_nonce, aad);
    let wrap_nonce: [u8; NONCE_LEN] =
        random_array().map_err(|_| SealedStoreError::Crypto("csprng failure".into()))?;
    let (wrapped_dek, wrap_tag) = xchacha20_poly1305_aead_encrypt(
        &*dek,
        &unsealed.key,
        &wrap_nonce,
        &wrap_aad(namespace, key, &unsealed.id),
    );
    let metadata = build_sealed_metadata(&SealedRecordMeta {
        version: SEALED_RECORD_VERSION_1,
        aead: "xchacha20poly1305".to_string(),
        body_nonce,
        body_tag,
        body_aad: aad.to_vec(),
        wrapped_dek,
        wrap_nonce,
        wrap_tag,
        kek_id: unsealed.id.clone(),
        generation,
    });
    Ok((metadata, ciphertext, body_tag))
}

/// Decrypt an envelope found at `(namespace, key)`, after checking that its
/// AAD is the one expected there and that it is wrapped by the active KEK.
fn open_envelope(
    unsealed: &UnsealedKey,
    namespace: &str,
    key: &str,
    meta: &SealedRecordMeta,
    expected_aad: &[u8],
    body: &[u8],
) -> Result<Zeroizing<Vec<u8>>, SealedStoreError> {
    // The AAD must be the one for where we found it.
    if meta.body_aad != expected_aad {
        return Err(tamper(namespace, key));
    }
    // We only unwrap envelopes wrapped under the in-memory KEK. One wrapped
    // under an earlier KEK (e.g. during an in-progress rotation) is surfaced
    // as Tamper, so the caller knows to resume rotation or unseal under the
    // older password.
    if meta.kek_id != unsealed.id {
        return Err(tamper(namespace, key));
    }
    let dek = unwrap_dek(
        &meta.wrapped_dek,
        &unsealed.key,
        &meta.wrap_nonce,
        &wrap_aad(namespace, key, &unsealed.id),
        &meta.wrap_tag,
        namespace,
        key,
    )?;
    let plaintext = xchacha20_poly1305_aead_decrypt(
        body,
        &dek,
        &meta.body_nonce,
        &meta.body_aad,
        &meta.body_tag,
    )
    .ok_or_else(|| tamper(namespace, key))?;
    // `dek` drops here, wiping the cleartext DEK bytes.
    Ok(Zeroizing::new(plaintext))
}

fn wrap_aad(namespace: &str, key: &str, kek_id: &str) -> Vec<u8> {
    // Binding the wrapped-DEK ciphertext to both the storage address AND the
    // KEK id means that a rotation-swap (old wrapped_dek copied on top of a
    // record that now lives under a new kek_id) fails the AEAD.
    let mut v = Vec::with_capacity(namespace.len() + 1 + key.len() + 1 + kek_id.len());
    v.extend_from_slice(namespace.as_bytes());
    v.push(0);
    v.extend_from_slice(key.as_bytes());
    v.push(0);
    v.extend_from_slice(kek_id.as_bytes());
    v
}

/// Run Argon2id and return a zeroizing 32-byte KEK. All intermediate
/// allocations holding key material are wiped on drop, including the
/// error paths.
fn derive_kek(
    password: &[u8],
    salt: &[u8],
    time_cost: u32,
    memory_kib: u32,
    parallelism: u32,
) -> Result<Zeroizing<[u8; KEY_LEN]>, SealedStoreError> {
    let tag = argon2id(
        password,
        salt,
        time_cost,
        memory_kib,
        parallelism,
        KEY_LEN as u32,
        &Argon2Options {
            key: None,
            associated_data: None,
            version: Some(ARGON2_VERSION),
        },
    )
    .map_err(|_| SealedStoreError::Crypto("argon2id derivation failed".into()))?;

    // Wrap the raw Vec<u8> from argon2id in Zeroizing *before* we touch
    // it any further, so early returns wipe it.
    let tag_z: Zeroizing<Vec<u8>> = Zeroizing::new(tag);
    if tag_z.len() != KEY_LEN {
        return Err(SealedStoreError::Crypto(
            "argon2id produced wrong tag length".into(),
        ));
    }
    let mut out = Zeroizing::new([0u8; KEY_LEN]);
    out.copy_from_slice(&tag_z);
    Ok(out)
}

/// Unwrap a wrapped DEK under the given KEK and return it as a fixed-size
/// zeroizing array. Collapses the length check + AEAD failure path into a
/// single `Tamper` outcome (no oracle leaked).
fn unwrap_dek(
    wrapped_dek: &[u8],
    kek: &[u8; KEY_LEN],
    wrap_nonce: &[u8; NONCE_LEN],
    wrap_aad: &[u8],
    wrap_tag: &[u8; TAG_LEN],
    namespace: &str,
    key: &str,
) -> Result<Zeroizing<[u8; KEY_LEN]>, SealedStoreError> {
    let dek_vec = xchacha20_poly1305_aead_decrypt(wrapped_dek, kek, wrap_nonce, wrap_aad, wrap_tag)
        .ok_or_else(|| SealedStoreError::Tamper {
            namespace: namespace.to_string(),
            key: key.to_string(),
        })?;

    // Wrap the Vec in Zeroizing *before* inspecting it so any error path
    // below wipes the bytes.
    let dek_vec_z: Zeroizing<Vec<u8>> = Zeroizing::new(dek_vec);
    if dek_vec_z.len() != KEY_LEN {
        return Err(SealedStoreError::Tamper {
            namespace: namespace.to_string(),
            key: key.to_string(),
        });
    }
    let mut out = Zeroizing::new([0u8; KEY_LEN]);
    out.copy_from_slice(&dek_vec_z);
    Ok(out)
}

fn now_ms_from_wallclock() -> u64 {
    // We do not have a clock abstraction here; the backend stamps its own
    // created_at/updated_at. The manifest stores "created_at_ms" purely for
    // operator visibility, so use the wall clock if available and fall back
    // to zero if not. (Zero is still a valid u64.)
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Pick the next stable KEK id. Rejects the (extraordinarily unlikely)
/// case of u64 overflow and also guards against an already-used id
/// (which would indicate a corrupted manifest).
/// The next KEK id: one past the highest number in use, naming `vault`
/// (F12) when the vault has one. Both id formats count towards the number,
/// so a rebind or a rotation never reuses one.
fn next_kek_id(
    existing: &[KekEntry],
    vault: Option<&[u8; VAULT_ID_BYTES]>,
) -> Result<String, SealedStoreError> {
    let max_n = existing
        .iter()
        .filter_map(|entry| parse_kek_id(&entry.id))
        .map(|(number, _)| number)
        .max()
        .unwrap_or(0);
    let next = max_n.checked_add(1).ok_or(SealedStoreError::Validation {
        field: "keks".to_string(),
        message: "kek id counter overflow".to_string(),
    })?;
    let candidate = kek_id_for(next, vault);
    if existing.iter().any(|e| e.id == candidate) {
        return Err(SealedStoreError::Validation {
            field: "keks".to_string(),
            message: "kek id collision".to_string(),
        });
    }
    Ok(candidate)
}

/// The metadata of `meta` with its DEK re-wrapped from `(old_key, old_id)`
/// to `(new_key, new_id)`. The body, its AAD and its generation are
/// untouched. Used by rotation (new key) and the F12 rebind (same key, new
/// id).
#[allow(clippy::too_many_arguments)]
fn rewrapped_metadata(
    meta: SealedRecordMeta,
    namespace: &str,
    key: &str,
    old_key: &[u8; KEY_LEN],
    old_id: &str,
    new_key: &[u8; KEY_LEN],
    new_id: &str,
) -> Result<JsonValue, SealedStoreError> {
    let dek = unwrap_dek(
        &meta.wrapped_dek,
        old_key,
        &meta.wrap_nonce,
        &wrap_aad(namespace, key, old_id),
        &meta.wrap_tag,
        namespace,
        key,
    )?;
    let wrap_nonce: [u8; NONCE_LEN] =
        random_array().map_err(|_| SealedStoreError::Crypto("csprng failure".into()))?;
    let (wrapped_dek, wrap_tag) = xchacha20_poly1305_aead_encrypt(
        &*dek,
        new_key,
        &wrap_nonce,
        &wrap_aad(namespace, key, new_id),
    );
    // `dek` drops here, wiping the cleartext DEK bytes.
    Ok(build_sealed_metadata(&SealedRecordMeta {
        wrapped_dek,
        wrap_nonce,
        wrap_tag,
        kek_id: new_id.to_string(),
        ..meta
    }))
}

fn validate_argon2_params(
    time_cost: u32,
    memory_kib: u32,
    parallelism: u32,
) -> Result<(), SealedStoreError> {
    if !(1..=ARGON2_PARALLELISM_MAX).contains(&parallelism) {
        return Err(SealedStoreError::Validation {
            field: "argon2id_parallelism".to_string(),
            message: "out of range".to_string(),
        });
    }
    if !(1..=ARGON2_TIME_COST_MAX).contains(&time_cost) {
        return Err(SealedStoreError::Validation {
            field: "argon2id_time_cost".to_string(),
            message: "out of range".to_string(),
        });
    }
    // RFC 9106 §3.1: memory must be ≥ 8 × parallelism KiB.
    let min_memory = parallelism.saturating_mul(8);
    if memory_kib < min_memory || memory_kib > ARGON2_MEMORY_KIB_MAX {
        return Err(SealedStoreError::Validation {
            field: "argon2id_memory_kib".to_string(),
            message: "out of range".to_string(),
        });
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// JSON metadata layout helpers.
//
// We use the bounded `JsonValue` directly instead of serde; storage-core's
// metadata field shares this exact repository-owned type.
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct KekEntry {
    id: String,
    status: &'static str, // "active" | "retired"
    source: KekSource,
    /// Per-KEK Argon2id salt. Each entry is independently verifiable so an
    /// operator can always unseal under the password that minted *this*
    /// KEK, even after many rotations.
    salt: Option<Vec<u8>>,
    verifier_nonce: [u8; NONCE_LEN],
    verifier_tag: [u8; TAG_LEN],
    verifier_ct: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum KekSource {
    PasswordDerived,
    Injected,
}

impl KekSource {
    fn as_str(self) -> &'static str {
        match self {
            Self::PasswordDerived => "password-derived",
            Self::Injected => "injected",
        }
    }
}

#[derive(Debug, Clone)]
struct Manifest {
    time_cost: u32,
    memory_kib: u32,
    parallelism: u32,
    keks: Vec<KekEntry>,
    /// Set while an F12 rebind runs: the pre-F12 id it is moving envelopes
    /// away from. A crash leaves it set, and the next unseal resumes.
    rebind: Option<RebindMarker>,
}

/// The F12 rebind marker: `from`, plus a tag only the key could have made,
/// over `from` and the id it is moving to.
///
/// The manifest is plain data in the storage directory. Without the tag,
/// anyone who can write there could name any id as `from` and have the next
/// unseal re-wrap every envelope under it, another vault's included, into
/// this vault.
#[derive(Debug, Clone)]
struct RebindMarker {
    from: String,
    nonce: [u8; NONCE_LEN],
    ct: Vec<u8>,
    tag: [u8; TAG_LEN],
}

impl RebindMarker {
    fn aad(from: &str, to: &str) -> Vec<u8> {
        let mut aad = b"vault-rebind".to_vec();
        aad.push(0);
        aad.extend_from_slice(from.as_bytes());
        aad.push(0);
        aad.extend_from_slice(to.as_bytes());
        aad
    }

    fn new(key: &[u8; KEY_LEN], from: &str, to: &str) -> Result<Self, SealedStoreError> {
        let nonce: [u8; NONCE_LEN] =
            random_array().map_err(|_| SealedStoreError::Crypto("csprng failure".into()))?;
        let (ct, tag) =
            xchacha20_poly1305_aead_encrypt(&VERIFIER_PLAINTEXT, key, &nonce, &Self::aad(from, to));
        Ok(Self {
            from: from.to_string(),
            nonce,
            ct,
            tag,
        })
    }

    /// Whether `key` made this marker for a move to `to`.
    fn authentic(&self, key: &[u8; KEY_LEN], to: &str) -> bool {
        let opened = xchacha20_poly1305_aead_decrypt(
            &self.ct,
            key,
            &self.nonce,
            &Self::aad(&self.from, to),
            &self.tag,
        );
        ct_eq(opened.as_deref().unwrap_or(&[]), &VERIFIER_PLAINTEXT)
    }
}

/// The verifier's AAD. A vault-bound entry (F12) binds its own id, so its
/// verifier opens under no other id: an entry cannot be renamed, and a copy
/// of another vault's entry keeps naming that vault. A pre-F12 entry keeps
/// the original AAD.
fn verifier_aad(kek_id: &str) -> Vec<u8> {
    let mut aad = b"vault-verifier".to_vec();
    if parse_kek_id(kek_id).is_some_and(|(_, vault)| vault.is_some()) {
        aad.push(0);
        aad.extend_from_slice(kek_id.as_bytes());
    }
    aad
}

/// A verifier's nonce, ciphertext and tag, as a KEK entry stores them.
type VerifierParts = ([u8; NONCE_LEN], Vec<u8>, [u8; TAG_LEN]);

/// A fresh verifier for `kek_id`: 16 zero bytes AEAD'd under `key`.
fn make_verifier(key: &[u8; KEY_LEN], kek_id: &str) -> Result<VerifierParts, SealedStoreError> {
    let nonce: [u8; NONCE_LEN] =
        random_array().map_err(|_| SealedStoreError::Crypto("csprng failure".into()))?;
    let (ct, tag) =
        xchacha20_poly1305_aead_encrypt(&VERIFIER_PLAINTEXT, key, &nonce, &verifier_aad(kek_id));
    Ok((nonce, ct, tag))
}

/// Whether `key` opens `entry`'s verifier, under the AAD for its id.
fn verifier_opens(entry: &KekEntry, key: &[u8; KEY_LEN]) -> bool {
    let opened = xchacha20_poly1305_aead_decrypt(
        &entry.verifier_ct,
        key,
        &entry.verifier_nonce,
        &verifier_aad(&entry.id),
        &entry.verifier_tag,
    );
    // Constant-time compare defensively. If the AEAD produced a cleartext,
    // its tag check already authenticates it, but routing it through
    // `ct_eq` keeps the review trail consistent with the spec's
    // "constant-time compares" guarantee.
    ct_eq(opened.as_deref().unwrap_or(&[]), &VERIFIER_PLAINTEXT)
}

impl Manifest {
    /// The one entry new envelopes are wrapped under.
    fn active(&self) -> Option<&KekEntry> {
        self.keks.iter().find(|entry| entry.status == "active")
    }

    /// The vault id (F12): the suffix of the active entry's id. `None` for a
    /// vault made before F12, which the first unseal rebinds.
    fn vault_id(&self) -> Option<[u8; VAULT_ID_BYTES]> {
        self.active()
            .and_then(|entry| parse_kek_id(&entry.id))
            .and_then(|(_, vault)| vault)
    }

    /// The entries unseal may run under, active first (F12).
    ///
    /// If the key opens the active entry, the store runs as the active
    /// entry, whatever else is listed. In a bound vault, only entries of
    /// this vault are candidates: a pre-F12 id left over from an earlier
    /// rotation is never run as, because its verifier does not bind its id
    /// and so proves nothing about which vault it belongs to.
    fn unseal_candidates(&self) -> impl Iterator<Item = &KekEntry> {
        let vault = self.vault_id();
        let eligible = move |entry: &&KekEntry| {
            vault.is_none() || parse_kek_id(&entry.id).and_then(|(_, v)| v) == vault
        };
        self.keks
            .iter()
            .filter(|entry| entry.status == "active")
            .chain(self.keks.iter().filter(|entry| entry.status != "active"))
            .filter(eligible)
    }

    fn to_json(&self) -> JsonValue {
        build_manifest_json(
            MANIFEST_VERSION,
            self.time_cost,
            self.memory_kib,
            self.parallelism,
            &self.keks,
            now_ms_from_wallclock(),
            self.rebind.as_ref(),
        )
    }
}

/// A KEK id (F12): `kek-<n>` before F12, `kek-<n>.<vault id as 32 lowercase
/// hex digits>` after. Returns the number and, if present, the vault id.
///
/// ```text
///   kek-3                                     (3, None)
///   kek-4.00112233445566778899aabbccddeeff    (4, Some(00 11 .. ff))
///   kek-4.0011  /  kek-x  /  key-1            not a KEK id this store wrote
/// ```
fn parse_kek_id(id: &str) -> Option<(u64, Option<[u8; VAULT_ID_BYTES]>)> {
    let rest = id.strip_prefix("kek-")?;
    let (number, vault) = match rest.split_once('.') {
        None => (rest, None),
        Some((number, vault)) => (number, Some(vault)),
    };
    if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let number = number.parse().ok()?;
    let vault = match vault {
        None => None,
        Some(hex) => {
            let lower = hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
            if hex.len() != 2 * VAULT_ID_BYTES || !lower {
                return None;
            }
            Some(hex_decode_fixed::<VAULT_ID_BYTES>(hex, "kek_id").ok()?)
        }
    };
    Some((number, vault))
}

/// The id for KEK number `n`, naming `vault` when the vault has one.
fn kek_id_for(number: u64, vault: Option<&[u8; VAULT_ID_BYTES]>) -> String {
    match vault {
        None => format!("kek-{number}"),
        Some(vault) => format!("kek-{number}.{}", hex_encode(vault)),
    }
}

struct SealedRecordMeta {
    version: u64,
    aead: String,
    body_nonce: [u8; NONCE_LEN],
    body_tag: [u8; TAG_LEN],
    body_aad: Vec<u8>,
    wrapped_dek: Vec<u8>,
    wrap_nonce: [u8; NONCE_LEN],
    wrap_tag: [u8; TAG_LEN],
    kek_id: String,
    /// `Some` exactly for a format-2 record (F2), and always `>= 1`.
    generation: Option<u64>,
}

fn build_manifest_json(
    version: u64,
    time_cost: u32,
    memory_kib: u32,
    parallelism: u32,
    keks: &[KekEntry],
    created_at_ms: u64,
    rebind: Option<&RebindMarker>,
) -> JsonValue {
    let keks_json: Vec<JsonValue> = keks
        .iter()
        .map(|e| {
            let mut fields = vec![
                ("id".to_string(), JsonValue::String(e.id.clone())),
                (
                    "status".to_string(),
                    JsonValue::String(e.status.to_string()),
                ),
                (
                    "source".to_string(),
                    JsonValue::String(e.source.as_str().to_string()),
                ),
                (
                    "verifier_nonce".to_string(),
                    JsonValue::String(hex_encode(&e.verifier_nonce)),
                ),
                (
                    "verifier_tag".to_string(),
                    JsonValue::String(hex_encode(&e.verifier_tag)),
                ),
                (
                    "verifier_ct".to_string(),
                    JsonValue::String(hex_encode(&e.verifier_ct)),
                ),
            ];
            if let Some(salt) = &e.salt {
                fields.push(("salt".to_string(), JsonValue::String(hex_encode(salt))));
            }
            JsonValue::Object(fields)
        })
        .collect();
    let mut fields = vec![
        (
            "vault_manifest_version".to_string(),
            JsonValue::Number(JsonNumber::Integer(version as i64)),
        ),
        ("kdf".to_string(), JsonValue::String("argon2id".to_string())),
        (
            "kdf_version".to_string(),
            JsonValue::Number(JsonNumber::Integer(ARGON2_VERSION as i64)),
        ),
        (
            "kdf_time_cost".to_string(),
            JsonValue::Number(JsonNumber::Integer(time_cost as i64)),
        ),
        (
            "kdf_memory_cost_kib".to_string(),
            JsonValue::Number(JsonNumber::Integer(memory_kib as i64)),
        ),
        (
            "kdf_parallelism".to_string(),
            JsonValue::Number(JsonNumber::Integer(parallelism as i64)),
        ),
        (
            "kdf_tag_length".to_string(),
            JsonValue::Number(JsonNumber::Integer(KEY_LEN as i64)),
        ),
        ("keks".to_string(), JsonValue::Array(keks_json)),
        (
            "created_at_ms".to_string(),
            JsonValue::Number(JsonNumber::Integer(created_at_ms as i64)),
        ),
    ];
    if let Some(marker) = rebind {
        for (name, value) in [
            ("rebind_from", marker.from.clone()),
            ("rebind_nonce", hex_encode(&marker.nonce)),
            ("rebind_ct", hex_encode(&marker.ct)),
            ("rebind_tag", hex_encode(&marker.tag)),
        ] {
            fields.push((name.to_string(), JsonValue::String(value)));
        }
    }
    JsonValue::Object(fields)
}

/// Serialize a record's envelope metadata.
///
/// `version` and `aead` on the input are ignored: the version is derived from
/// whether there is a generation (F2), and the AEAD is the one suite this
/// format commits to. Taking the struct the parser produces keeps the writer
/// and the reader describing the same fields.
fn build_sealed_metadata(meta: &SealedRecordMeta) -> JsonValue {
    let SealedRecordMeta {
        body_nonce,
        body_tag,
        body_aad,
        wrapped_dek,
        wrap_nonce,
        wrap_tag,
        kek_id,
        generation,
        ..
    } = meta;
    let generation = *generation;
    // The version follows the shape: a generation means format 2 (F2).
    let version = if generation.is_some() {
        SEALED_RECORD_VERSION
    } else {
        SEALED_RECORD_VERSION_1
    };
    let mut fields = vec![
        (
            "vault_sealed_version".to_string(),
            JsonValue::Number(JsonNumber::Integer(version as i64)),
        ),
        (
            "aead".to_string(),
            JsonValue::String("xchacha20poly1305".to_string()),
        ),
        (
            "body_nonce".to_string(),
            JsonValue::String(hex_encode(body_nonce)),
        ),
        (
            "body_tag".to_string(),
            JsonValue::String(hex_encode(body_tag)),
        ),
        (
            "body_aad".to_string(),
            JsonValue::String(hex_encode(body_aad)),
        ),
        (
            "wrapped_dek".to_string(),
            JsonValue::String(hex_encode(wrapped_dek)),
        ),
        (
            "wrapped_dek_nonce".to_string(),
            JsonValue::String(hex_encode(wrap_nonce)),
        ),
        (
            "wrapped_dek_tag".to_string(),
            JsonValue::String(hex_encode(wrap_tag)),
        ),
        ("kek_id".to_string(), JsonValue::String(kek_id.to_string())),
    ];
    if let Some(generation) = generation {
        // A JSON integer is an i64. A generation past i64::MAX would take
        // 9.2e18 writes to one key; saturate rather than wrap negative.
        fields.push((
            "generation".to_string(),
            JsonValue::Number(JsonNumber::Integer(
                i64::try_from(generation).unwrap_or(i64::MAX),
            )),
        ));
    }
    JsonValue::Object(fields)
}

fn build_namespaces_json(names: &[String]) -> JsonValue {
    JsonValue::Object(vec![
        (
            "vault_namespaces_version".to_string(),
            JsonValue::Number(JsonNumber::Integer(1)),
        ),
        (
            "names".to_string(),
            JsonValue::Array(names.iter().map(|s| JsonValue::String(s.clone())).collect()),
        ),
    ])
}

fn parse_namespaces(meta: &JsonValue) -> Vec<String> {
    let mut names = Vec::new();
    if let JsonValue::Object(obj) = meta {
        if let Some((_, JsonValue::Array(arr))) = obj.iter().find(|(k, _)| k == "names") {
            for v in arr {
                if let JsonValue::String(s) = v {
                    names.push(s.clone());
                }
            }
        }
    }
    names
}

impl Manifest {
    fn parse(meta: &JsonValue) -> Result<Self, SealedStoreError> {
        let obj = expect_object(meta, "manifest")?;
        let time_cost = get_u32(obj, "kdf_time_cost")?;
        let memory_kib = get_u32(obj, "kdf_memory_cost_kib")?;
        let parallelism = get_u32(obj, "kdf_parallelism")?;
        // Attacker-tampered bounds: the first defence against a swapped
        // manifest that tries to stall unseal forever.
        validate_argon2_params(time_cost, memory_kib, parallelism)?;

        let keks_raw = get_field(obj, "keks").map_err(|_| SealedStoreError::Validation {
            field: "keks".to_string(),
            message: "missing".to_string(),
        })?;
        let keks_arr = match keks_raw {
            JsonValue::Array(a) => a,
            _ => {
                return Err(SealedStoreError::Validation {
                    field: "keks".to_string(),
                    message: "not an array".to_string(),
                })
            }
        };
        if keks_arr.is_empty() {
            return Err(SealedStoreError::Validation {
                field: "keks".to_string(),
                message: "empty".to_string(),
            });
        }
        let mut keks = Vec::with_capacity(keks_arr.len());
        for entry in keks_arr {
            let eo = expect_object(entry, "keks_entry")?;
            let id = get_string(eo, "id")?.to_string();
            let status_raw = get_string(eo, "status")?;
            let status: &'static str = match status_raw {
                "active" => "active",
                "retired" => "retired",
                _ => {
                    return Err(SealedStoreError::Validation {
                        field: "status".to_string(),
                        message: "unsupported".to_string(),
                    })
                }
            };
            let source = match eo.iter().find(|(key, _)| key == "source") {
                None => KekSource::PasswordDerived,
                Some((_, JsonValue::String(value))) if value == "password-derived" => {
                    KekSource::PasswordDerived
                }
                Some((_, JsonValue::String(value))) if value == "injected" => KekSource::Injected,
                Some(_) => {
                    return Err(SealedStoreError::Validation {
                        field: "source".to_string(),
                        message: "unsupported".to_string(),
                    })
                }
            };
            let salt = if source == KekSource::PasswordDerived {
                let salt = hex_decode(get_string(eo, "salt")?).map_err(|_| {
                    SealedStoreError::Validation {
                        field: "salt".to_string(),
                        message: "invalid hex".to_string(),
                    }
                })?;
                if salt.len() < ARGON2_SALT_MIN_LEN || salt.len() > ARGON2_SALT_MAX_LEN {
                    return Err(SealedStoreError::Validation {
                        field: "salt".to_string(),
                        message: "length out of range".to_string(),
                    });
                }
                Some(salt)
            } else {
                None
            };
            let verifier_nonce =
                hex_decode_fixed::<NONCE_LEN>(get_string(eo, "verifier_nonce")?, "verifier_nonce")?;
            let verifier_tag =
                hex_decode_fixed::<TAG_LEN>(get_string(eo, "verifier_tag")?, "verifier_tag")?;
            let verifier_ct = hex_decode(get_string(eo, "verifier_ct")?).map_err(|_| {
                SealedStoreError::Validation {
                    field: "verifier_ct".to_string(),
                    message: "invalid hex".to_string(),
                }
            })?;
            // Known-plaintext verifier: verifier_ct is exactly VERIFIER_PLAINTEXT's
            // length (16 bytes). Reject anything else up front — avoids feeding
            // an attacker-sized blob into the AEAD.
            if verifier_ct.len() != VERIFIER_PLAINTEXT.len() {
                return Err(SealedStoreError::Validation {
                    field: "verifier_ct".to_string(),
                    message: "length mismatch".to_string(),
                });
            }
            keks.push(KekEntry {
                id,
                status,
                source,
                salt,
                verifier_nonce,
                verifier_tag,
                verifier_ct,
            });
        }
        // F12: every id is one this store writes, at most one entry is
        // active, and in a bound vault every vault-bound id names the same
        // vault. A copy of another vault's entry is refused here.
        let invalid_keks = |message: &str| SealedStoreError::Validation {
            field: "keks".to_string(),
            message: message.to_string(),
        };
        let mut parsed_ids = Vec::with_capacity(keks.len());
        for entry in &keks {
            parsed_ids.push(parse_kek_id(&entry.id).ok_or_else(|| invalid_keks("invalid id"))?);
        }
        let mut active = keks
            .iter()
            .zip(&parsed_ids)
            .filter(|(e, _)| e.status == "active");
        let active_vault = active.next().and_then(|(_, (_, vault))| *vault);
        if active.next().is_some() {
            return Err(invalid_keks("more than one active entry"));
        }
        match active_vault {
            Some(vault) => {
                if parsed_ids
                    .iter()
                    .any(|(_, other)| other.is_some_and(|other| other != vault))
                {
                    return Err(invalid_keks("entries name more than one vault"));
                }
            }
            // A pre-F12 manifest never holds a vault-bound entry: only a
            // rebind makes one, and it renames the active entry. A bound
            // entry here is another vault's, planted to be run as.
            None => {
                if parsed_ids.iter().any(|(_, vault)| vault.is_some()) {
                    return Err(invalid_keks("a pre-F12 manifest holds a vault-bound entry"));
                }
            }
        }
        let rebind = match obj.iter().find(|(key, _)| key == "rebind_from") {
            None => None,
            Some((_, JsonValue::String(from))) => {
                // Only a pre-F12 id is ever moved away from.
                if !parse_kek_id(from).is_some_and(|(_, vault)| vault.is_none()) {
                    return Err(SealedStoreError::Validation {
                        field: "rebind_from".to_string(),
                        message: "not a pre-F12 id".to_string(),
                    });
                }
                let ct = hex_decode(get_string(obj, "rebind_ct")?).map_err(|_| {
                    SealedStoreError::Validation {
                        field: "rebind_ct".to_string(),
                        message: "invalid hex".to_string(),
                    }
                })?;
                if ct.len() != VERIFIER_PLAINTEXT.len() {
                    return Err(SealedStoreError::Validation {
                        field: "rebind_ct".to_string(),
                        message: "length mismatch".to_string(),
                    });
                }
                Some(RebindMarker {
                    from: from.clone(),
                    nonce: hex_decode_fixed::<NONCE_LEN>(
                        get_string(obj, "rebind_nonce")?,
                        "rebind_nonce",
                    )?,
                    ct,
                    tag: hex_decode_fixed::<TAG_LEN>(get_string(obj, "rebind_tag")?, "rebind_tag")?,
                })
            }
            Some(_) => {
                return Err(SealedStoreError::Validation {
                    field: "rebind_from".to_string(),
                    message: "not a string".to_string(),
                })
            }
        };
        // Disallow duplicate ids — a tampered manifest could otherwise put
        // two entries with the same id and confuse rotation.
        for i in 0..keks.len() {
            for j in (i + 1)..keks.len() {
                if keks[i].id == keks[j].id {
                    return Err(SealedStoreError::Validation {
                        field: "keks".to_string(),
                        message: "duplicate id".to_string(),
                    });
                }
            }
        }
        Ok(Self {
            time_cost,
            memory_kib,
            parallelism,
            keks,
            rebind,
        })
    }
}

impl SealedRecordMeta {
    fn parse(meta: &JsonValue) -> Result<Self, SealedStoreError> {
        let obj = expect_object(meta, "sealed_record")?;
        let version = get_u64(obj, "vault_sealed_version")?;
        // Version 1 has no generation and version 2 requires one. A field
        // that does not match its version is refused rather than ignored,
        // so a v1 record cannot be passed off as v2 or the other way round.
        let generation = match version {
            SEALED_RECORD_VERSION_1 => {
                if get_field(obj, "generation").is_ok() {
                    return Err(SealedStoreError::Validation {
                        field: "generation".to_string(),
                        message: "not allowed in version 1".to_string(),
                    });
                }
                None
            }
            SEALED_RECORD_VERSION => {
                let generation = get_u64(obj, "generation")?;
                if generation == 0 {
                    return Err(SealedStoreError::Validation {
                        field: "generation".to_string(),
                        message: "must be at least 1".to_string(),
                    });
                }
                Some(generation)
            }
            _ => {
                return Err(SealedStoreError::Validation {
                    field: "vault_sealed_version".to_string(),
                    message: "unsupported".to_string(),
                })
            }
        };
        let aead = get_string(obj, "aead")?.to_string();
        if aead != "xchacha20poly1305" {
            return Err(SealedStoreError::Validation {
                field: "aead".to_string(),
                message: "unsupported".to_string(),
            });
        }
        let body_nonce =
            hex_decode_fixed::<NONCE_LEN>(get_string(obj, "body_nonce")?, "body_nonce")?;
        let body_tag = hex_decode_fixed::<TAG_LEN>(get_string(obj, "body_tag")?, "body_tag")?;
        let body_aad =
            hex_decode(get_string(obj, "body_aad")?).map_err(|_| SealedStoreError::Validation {
                field: "body_aad".to_string(),
                message: "invalid hex".to_string(),
            })?;
        let wrapped_dek = hex_decode(get_string(obj, "wrapped_dek")?).map_err(|_| {
            SealedStoreError::Validation {
                field: "wrapped_dek".to_string(),
                message: "invalid hex".to_string(),
            }
        })?;
        let wrap_nonce = hex_decode_fixed::<NONCE_LEN>(
            get_string(obj, "wrapped_dek_nonce")?,
            "wrapped_dek_nonce",
        )?;
        let wrap_tag =
            hex_decode_fixed::<TAG_LEN>(get_string(obj, "wrapped_dek_tag")?, "wrapped_dek_tag")?;
        let kek_id = get_string(obj, "kek_id")?.to_string();
        Ok(Self {
            version,
            aead,
            body_nonce,
            body_tag,
            body_aad,
            wrapped_dek,
            wrap_nonce,
            wrap_tag,
            kek_id,
            generation,
        })
    }
}

fn expect_object<'a>(
    v: &'a JsonValue,
    field: &str,
) -> Result<&'a Vec<(String, JsonValue)>, SealedStoreError> {
    match v {
        JsonValue::Object(o) => Ok(o),
        _ => Err(SealedStoreError::Validation {
            field: field.to_string(),
            message: "not a JSON object".to_string(),
        }),
    }
}

fn get_field<'a>(
    obj: &'a [(String, JsonValue)],
    name: &str,
) -> Result<&'a JsonValue, SealedStoreError> {
    obj.iter()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v)
        .ok_or_else(|| SealedStoreError::Validation {
            field: name.to_string(),
            message: "missing".to_string(),
        })
}

fn get_string<'a>(obj: &'a [(String, JsonValue)], name: &str) -> Result<&'a str, SealedStoreError> {
    let v = get_field(obj, name)?;
    match v {
        JsonValue::String(s) => Ok(s),
        _ => Err(SealedStoreError::Validation {
            field: name.to_string(),
            message: "not a string".to_string(),
        }),
    }
}

fn get_u32(obj: &[(String, JsonValue)], name: &str) -> Result<u32, SealedStoreError> {
    let v = get_field(obj, name)?;
    match v {
        JsonValue::Number(JsonNumber::Integer(n)) if *n >= 0 && *n <= u32::MAX as i64 => {
            Ok(*n as u32)
        }
        _ => Err(SealedStoreError::Validation {
            field: name.to_string(),
            message: "not a non-negative 32-bit integer".to_string(),
        }),
    }
}

fn get_u64(obj: &[(String, JsonValue)], name: &str) -> Result<u64, SealedStoreError> {
    let v = get_field(obj, name)?;
    match v {
        JsonValue::Number(JsonNumber::Integer(n)) if *n >= 0 => Ok(*n as u64),
        JsonValue::Number(JsonNumber::UInteger(n)) => Ok(*n),
        _ => Err(SealedStoreError::Validation {
            field: name.to_string(),
            message: "not a non-negative integer".to_string(),
        }),
    }
}

// ---------------------------------------------------------------------------
// Hex codec — tiny, constant-output-rate, dependency-free. We do NOT use
// ct-compare here because hex encoding is applied to *public* material
// (ciphertexts / nonces / tags).
// ---------------------------------------------------------------------------

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn hex_decode(s: &str) -> Result<Vec<u8>, String> {
    if !s.len().is_multiple_of(2) {
        return Err(format!("odd hex length: {}", s.len()));
    }
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for chunk in bytes.as_chunks::<2>().0 {
        let hi = hex_nibble(chunk[0])?;
        let lo = hex_nibble(chunk[1])?;
        out.push((hi << 4) | lo);
    }
    Ok(out)
}

fn hex_nibble(c: u8) -> Result<u8, String> {
    match c {
        b'0'..=b'9' => Ok(c - b'0'),
        b'a'..=b'f' => Ok(c - b'a' + 10),
        b'A'..=b'F' => Ok(c - b'A' + 10),
        _ => Err(format!("invalid hex byte: 0x{c:02x}")),
    }
}

fn hex_decode_fixed<const N: usize>(s: &str, field: &str) -> Result<[u8; N], SealedStoreError> {
    let v = hex_decode(s).map_err(|_| SealedStoreError::Validation {
        field: field.to_string(),
        message: "invalid hex".to_string(),
    })?;
    if v.len() != N {
        return Err(SealedStoreError::Validation {
            field: field.to_string(),
            message: "length mismatch".to_string(),
        });
    }
    let mut out = [0u8; N];
    out.copy_from_slice(&v);
    Ok(out)
}

// ===========================================================================
// Tests
// ===========================================================================

#[cfg(test)]
mod tests;
