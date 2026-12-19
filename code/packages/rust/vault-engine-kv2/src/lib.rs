// Builds config/state by mutating a `Default::default()` base for readability
// across several optional fields; identical to a struct literal.
#![allow(clippy::field_reassign_with_default)]
//! # `coding_adventures_vault_engine_kv2` — VLT08 KV-v2 engine
//!
//! ## What this crate is
//!
//! The **KV-v2 secret engine**: a versioned static key/value
//! store that satisfies the
//! [`SecretEngine`](coding_adventures_vault_engine_core::SecretEngine)
//! contract. It is the simplest dynamic-secret engine — "dynamic"
//! in the trait sense (mint/revoke/rotate API), even though the
//! data is static (the bytes you write are exactly the bytes you
//! read back).
//!
//! KV-v2 is the workhorse engine of every Vault deployment that
//! holds long-lived shared credentials, configuration secrets, or
//! anything else that doesn't have a natural mint-on-demand
//! source. It's also the on-ramp for password-manager-class
//! products: a Bitwarden / 1Password vault is structurally a
//! single-tenant KV-v2 mount with a typed-record codec on top
//! (VLT02).
//!
//! ## Semantics — same as HashiCorp Vault's KV-v2
//!
//! * **Versioned**: every write at a path produces a new monotonic
//!   integer version. The previous version is retained (capped by
//!   `max_versions` per role).
//! * **CAS on write**: callers can pass `expected_version` to
//!   `mint`; a mismatch returns
//!   [`EngineError::Conflict`].
//! * **Soft delete** (`revoke`): marks a specific version as
//!   destroyed. Reads of a destroyed version return
//!   [`EngineError::UnknownSecret`]; reads of a still-live
//!   version succeed.
//! * **Hard rotate** (`rotate_root`): bumps the engine-level
//!   "version-key" generation counter. In a sealed-store-backed
//!   build this would re-wrap every row under a new DEK; in this
//!   in-memory reference implementation we just bump the counter
//!   so audit-log consumers see a rotation event.
//!
//! ## Mint payload shape
//!
//! `mint` reads the row body and CAS token directly from
//! [`MintContext`]. The trait carries per-engine input as
//! optional fields on the context so every call is
//! self-contained — there is no shared "staged write" slot that
//! could be clobbered by another concurrent caller (a
//! confused-deputy hazard).
//!
//! ```ignore
//! use coding_adventures_zeroize::Zeroizing;
//! let ctx = MintContext {
//!     principal: "alice".into(),
//!     now_ms: 0,
//!     requested_ttl_ms: 60_000,
//!     path: Some("shared/db-password".into()),
//!     input: Some(Zeroizing::new(b"hunter2".to_vec())),
//!     cas_token: None,
//! };
//! let minted = engine.mint(&Role::new("shared"), &ctx)?;
//! // hand `minted.body` (the same bytes) to a lease manager
//! ```
//!
//! ## What this crate does *not* do
//!
//! * **Encryption at rest**: a real KV-v2 engine in production
//!   stores its rows through VLT01 sealed-store. The reference
//!   implementation here keeps rows in memory in plaintext but
//!   under [`Zeroizing`] so process-lifetime scrubbing is intact.
//!   A storage-backed sibling crate is future work.
//! * **Multi-tenant isolation**: a single `KvV2Engine` answers to
//!   one mount path. Multiple mounts → multiple engine instances.
//! * **Patch operations**: HashiCorp's KV-v2 has a JSON-merge
//!   patch op; we keep the surface to whole-row writes and let
//!   callers compose if they want patch semantics.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

use coding_adventures_vault_engine_core::{
    EngineError, MintContext, MintedSecret, Role, SecretEngine, SecretRef,
};
use coding_adventures_zeroize::Zeroizing;
use std::collections::HashMap;
use std::sync::Mutex;

// === Section 1. Internal data shape =========================================

/// One stored version of one KV path. The entry knows its own
/// version number, the bytes (held under `Zeroizing`), and a
/// destroyed flag — soft-deleted versions stay in the table so
/// the audit log sees both writes and revocations.
struct Version {
    version: u32,
    body: Zeroizing<Vec<u8>>,
    destroyed: bool,
}

/// All versions of one path. The `Vec` is append-only; revocation
/// flips a `destroyed` flag rather than removing.
struct PathHistory {
    versions: Vec<Version>,
}

impl PathHistory {
    fn new() -> Self {
        Self {
            versions: Vec::new(),
        }
    }

    /// Latest live version, or `None` if every version is
    /// destroyed (or the path has none yet).
    fn latest_live(&self) -> Option<&Version> {
        self.versions.iter().rev().find(|v| !v.destroyed)
    }

    /// Highest version number ever issued at this path,
    /// regardless of destroyed-state. Used to compute the next
    /// version number on write.
    fn high_water_mark(&self) -> u32 {
        self.versions.last().map(|v| v.version).unwrap_or(0)
    }

    /// Cap *live* versions at `max_versions`; destroyed
    /// tombstones are kept indefinitely (they cost ~24B each and
    /// are how `revoke` exposes "this version existed and was
    /// destroyed at time T" to the audit log). We evict the
    /// oldest *live* row whenever the live count exceeds the
    /// cap.
    fn enforce_max_versions(&mut self, max_versions: usize) {
        loop {
            let live_count = self.versions.iter().filter(|v| !v.destroyed).count();
            if live_count <= max_versions {
                break;
            }
            // Find the index of the oldest live row.
            let idx = match self.versions.iter().position(|v| !v.destroyed) {
                Some(i) => i,
                None => break, // shouldn't happen given the count check
            };
            self.versions.remove(idx);
        }
    }
}

// === Section 2. The engine ==================================================

/// Engine configuration. Per-role caps live on the role
/// (`Role::default_ttl_ms`, `Role::max_ttl_ms`); engine-wide caps
/// (max-versions-per-path, engine-level max-TTL) live here.
#[derive(Clone, Debug)]
pub struct KvV2Config {
    /// Mount path, including trailing slash. Convention from the
    /// trait: empty string is reserved.
    pub mount_path: String,
    /// Maximum versions retained per path. Older versions are
    /// dropped (and their `Zeroizing` bytes scrubbed) once this
    /// cap is exceeded.
    pub max_versions: usize,
    /// Engine-wide max TTL (ms). Caller-requested TTLs are
    /// clamped to `min(requested, role.max, this)`.
    pub max_ttl_ms: u64,
    /// Engine-wide default TTL when both the caller and the role
    /// leave it unspecified. Applied as a floor in case
    /// `requested_ttl_ms == 0`.
    pub default_ttl_ms: u64,
}

impl Default for KvV2Config {
    fn default() -> Self {
        Self {
            mount_path: "kv/".into(),
            max_versions: 16,
            max_ttl_ms: 24 * 60 * 60 * 1_000, // 24 h
            default_ttl_ms: 60 * 60 * 1_000,  // 1 h
        }
    }
}

/// The KV-v2 engine itself.
struct Inner {
    table: HashMap<String, PathHistory>,
    /// Bumped by `rotate_root`. Visible in the audit-log payload
    /// of the next mint so consumers can correlate before/after.
    root_generation: u32,
}

/// Redacted inventory for one KV-v2 path.
///
/// This intentionally contains only version numbers and counts. It never
/// clones or reports secret bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KvV2PathSummary {
    /// Secret path inside this KV-v2 mount.
    pub path: String,
    /// Highest version number ever issued for this path.
    pub high_water_version: u32,
    /// Latest readable version, if any version is still live.
    pub latest_live_version: Option<u32>,
    /// Number of retained live versions.
    pub live_versions: usize,
    /// Number of retained destroyed tombstones.
    pub destroyed_versions: usize,
    /// Total retained versions and tombstones for this path.
    pub retained_versions: usize,
}

/// Redacted inventory for a KV-v2 engine mount.
///
/// Hosts can use this for health checks, audits, and routing diagnostics
/// without touching the stored secret bodies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KvV2EngineSummary {
    /// Mount path for this engine.
    pub mount_path: String,
    /// Configured live-version cap per path.
    pub max_versions: usize,
    /// Configured engine maximum TTL in milliseconds.
    pub max_ttl_ms: u64,
    /// Configured default TTL in milliseconds.
    pub default_ttl_ms: u64,
    /// Current engine root generation.
    pub root_generation: u32,
    /// Number of paths with retained history.
    pub path_count: usize,
    /// Number of retained live versions across all paths.
    pub live_versions: usize,
    /// Number of retained destroyed tombstones across all paths.
    pub destroyed_versions: usize,
    /// Total retained versions and tombstones across all paths.
    pub retained_versions: usize,
}

/// KV-v2 engine. Instantiate one per mount path.
///
/// Threadsafe via an internal mutex. The intended pattern is
/// `Arc::new(KvV2Engine::new(cfg))` at startup, then hand the
/// `Arc` to the transport layer.
pub struct KvV2Engine {
    cfg: KvV2Config,
    inner: Mutex<Inner>,
}

impl KvV2Engine {
    /// Construct a fresh, empty engine.
    ///
    /// Returns `EngineError::InvalidParameter` if the configured
    /// mount path is empty (the trait reserves `""`). Using a
    /// `Result` here means request-handling code that constructs
    /// engines from untrusted input cannot be made to panic.
    pub fn new(cfg: KvV2Config) -> Result<Self, EngineError> {
        if cfg.mount_path.is_empty() {
            return Err(EngineError::InvalidParameter(
                "mount_path must not be empty (trait reserves '')",
            ));
        }
        Ok(Self {
            cfg,
            inner: Mutex::new(Inner {
                table: HashMap::new(),
                root_generation: 0,
            }),
        })
    }

    /// Read the latest live version at `path`, returning a fresh
    /// `Zeroizing<Vec<u8>>` clone. Read does not bump any
    /// version number.
    pub fn read_latest(&self, path: &str) -> Result<Zeroizing<Vec<u8>>, EngineError> {
        let g = self.inner.lock().expect("kv2 mutex poisoned");
        let history = g.table.get(path).ok_or(EngineError::UnknownSecret)?;
        let v = history.latest_live().ok_or(EngineError::UnknownSecret)?;
        Ok(Zeroizing::new(v.body.to_vec()))
    }

    /// Read a specific version at `path`. Returns
    /// `EngineError::UnknownSecret` if the version was destroyed
    /// or never existed.
    pub fn read_version(
        &self,
        path: &str,
        version: u32,
    ) -> Result<Zeroizing<Vec<u8>>, EngineError> {
        let g = self.inner.lock().expect("kv2 mutex poisoned");
        let history = g.table.get(path).ok_or(EngineError::UnknownSecret)?;
        let v = history
            .versions
            .iter()
            .find(|v| v.version == version)
            .ok_or(EngineError::UnknownSecret)?;
        if v.destroyed {
            return Err(EngineError::UnknownSecret);
        }
        Ok(Zeroizing::new(v.body.to_vec()))
    }

    /// Return a redacted inventory summary for the whole engine.
    pub fn summary(&self) -> KvV2EngineSummary {
        let g = self.inner.lock().expect("kv2 mutex poisoned");
        let mut live_versions = 0usize;
        let mut destroyed_versions = 0usize;
        for history in g.table.values() {
            let counts = count_history_versions(history);
            live_versions += counts.0;
            destroyed_versions += counts.1;
        }

        KvV2EngineSummary {
            mount_path: self.cfg.mount_path.clone(),
            max_versions: self.cfg.max_versions,
            max_ttl_ms: self.cfg.max_ttl_ms,
            default_ttl_ms: self.cfg.default_ttl_ms,
            root_generation: g.root_generation,
            path_count: g.table.len(),
            live_versions,
            destroyed_versions,
            retained_versions: live_versions + destroyed_versions,
        }
    }

    /// Return a redacted inventory summary for one path, if retained.
    pub fn path_summary(&self, path: &str) -> Option<KvV2PathSummary> {
        let g = self.inner.lock().expect("kv2 mutex poisoned");
        let history = g.table.get(path)?;
        Some(build_path_summary(path, history))
    }

    /// Return redacted per-path summaries sorted lexicographically by path.
    pub fn list_path_summaries(&self) -> Vec<KvV2PathSummary> {
        let g = self.inner.lock().expect("kv2 mutex poisoned");
        let mut paths: Vec<&String> = g.table.keys().collect();
        paths.sort();
        paths
            .into_iter()
            .filter_map(|path| {
                g.table
                    .get(path)
                    .map(|history| build_path_summary(path, history))
            })
            .collect()
    }

    /// Effective TTL for this call, clamped:
    ///
    /// `granted = min(requested_or_default, role.max_ttl_ms, engine.max_ttl_ms)`
    fn clamp_ttl(&self, role: &Role, requested: u64) -> Result<u64, EngineError> {
        let mut t = if requested == 0 {
            // 0 → use role default → engine default.
            role.default_ttl_ms.unwrap_or(self.cfg.default_ttl_ms)
        } else {
            requested
        };
        if let Some(rmax) = role.max_ttl_ms {
            t = t.min(rmax);
        }
        t = t.min(self.cfg.max_ttl_ms);
        if t == 0 {
            return Err(EngineError::InvalidParameter("clamped TTL is zero"));
        }
        Ok(t)
    }
}

fn count_history_versions(history: &PathHistory) -> (usize, usize) {
    let live = history.versions.iter().filter(|v| !v.destroyed).count();
    let destroyed = history.versions.len() - live;
    (live, destroyed)
}

fn build_path_summary(path: &str, history: &PathHistory) -> KvV2PathSummary {
    let (live_versions, destroyed_versions) = count_history_versions(history);
    KvV2PathSummary {
        path: path.to_string(),
        high_water_version: history.high_water_mark(),
        latest_live_version: history.latest_live().map(|v| v.version),
        live_versions,
        destroyed_versions,
        retained_versions: history.versions.len(),
    }
}

// === Section 3. SecretEngine implementation =================================

impl SecretEngine for KvV2Engine {
    fn mount_path(&self) -> &str {
        &self.cfg.mount_path
    }

    // Nested match kept for clarity/exhaustiveness (allow 1.97 collapsible_match).
    #[allow(clippy::collapsible_match)]
    fn mint(&self, role: &Role, ctx: &MintContext) -> Result<MintedSecret, EngineError> {
        // === Pull engine-specific input from MintContext ===
        // The trait's signature carries this on `ctx` rather than
        // a separate stage_write call so each `mint` is
        // self-contained — there is no shared per-engine "staged"
        // slot that a concurrent caller could clobber.
        let path = ctx
            .path
            .as_ref()
            .ok_or(EngineError::InvalidParameter("ctx.path is required"))?;
        if path.is_empty() {
            return Err(EngineError::InvalidParameter("ctx.path must not be empty"));
        }
        let input = ctx
            .input
            .as_ref()
            .ok_or(EngineError::InvalidParameter("ctx.input is required"))?;
        if input.is_empty() {
            return Err(EngineError::InvalidParameter("ctx.input must not be empty"));
        }
        // KV-v2's CAS token is the expected version (u32-shaped;
        // we accept u64 from the trait and validate on the way
        // in).
        let expected_version: Option<u32> = match ctx.cas_token {
            None => None,
            Some(n) => Some(
                u32::try_from(n)
                    .map_err(|_| EngineError::InvalidParameter("cas_token does not fit in u32"))?,
            ),
        };
        let granted_ttl_ms = self.clamp_ttl(role, ctx.requested_ttl_ms)?;

        // === Atomic mutation under a single lock ===
        let mut g = self.inner.lock().expect("kv2 mutex poisoned");
        let history = g.table.entry(path.clone()).or_insert_with(PathHistory::new);
        // CAS check.
        let live = history.latest_live().map(|v| v.version);
        match expected_version {
            None => {}
            Some(0) => {
                if live.is_some() {
                    return Err(EngineError::Conflict);
                }
            }
            Some(n) => {
                if live != Some(n) {
                    return Err(EngineError::Conflict);
                }
            }
        }
        // Allocate next version.
        let next = history
            .high_water_mark()
            .checked_add(1)
            .ok_or(EngineError::InvalidParameter("version counter overflow"))?;
        // Build both copies into `Zeroizing` directly. The bytes
        // never sit in a bare `Vec<u8>` longer than the single
        // expression that wraps them, so an unwind cannot leave
        // unscrubbed plaintext on the heap.
        let body_for_store: Zeroizing<Vec<u8>> = Zeroizing::new(input.to_vec());
        let body_for_payload: Zeroizing<Vec<u8>> = Zeroizing::new(input.to_vec());
        history.versions.push(Version {
            version: next,
            body: body_for_store,
            destroyed: false,
        });
        history.enforce_max_versions(self.cfg.max_versions);
        Ok(MintedSecret {
            body: body_for_payload,
            secret_ref: SecretRef::KvV2 {
                path: path.clone(),
                version: next,
            },
            granted_ttl_ms,
        })
    }

    fn revoke(&self, secret_ref: &SecretRef) -> Result<(), EngineError> {
        let (path, version) = match secret_ref {
            SecretRef::KvV2 { path, version } => (path, *version),
            // Hand back UnknownSecret for non-KV refs rather than
            // a confusing variant-mismatch error: the engine
            // simply does not own that ref.
            _ => return Err(EngineError::UnknownSecret),
        };
        let mut g = self.inner.lock().expect("kv2 mutex poisoned");
        let history = g.table.get_mut(path).ok_or(EngineError::UnknownSecret)?;
        let v = history
            .versions
            .iter_mut()
            .find(|v| v.version == version)
            .ok_or(EngineError::UnknownSecret)?;
        // Idempotent: re-revoking a destroyed version is fine.
        if v.destroyed {
            return Ok(());
        }
        v.destroyed = true;
        // Drop the bytes — `Zeroizing` runs its scrub.
        v.body = Zeroizing::new(Vec::new());
        Ok(())
    }

    fn rotate_root(&self) -> Result<(), EngineError> {
        let mut g = self.inner.lock().expect("kv2 mutex poisoned");
        g.root_generation = g
            .root_generation
            .checked_add(1)
            .ok_or(EngineError::InvalidParameter("root_generation overflow"))?;
        Ok(())
    }
}

// === Section 4. Tests =======================================================

#[cfg(test)]
mod tests;
