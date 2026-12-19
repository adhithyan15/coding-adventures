//! # Warrant-evidence projections for import resolution (S2 slice 1)
//!
//! Small public shims over [`resolve_imports`](crate::resolve_imports) that
//! exist so the `adj-lang` warrant can pin the import-graph policy through
//! the evidence harness. A Warrant operation cannot take a `&dyn
//! ImportProvider` (bindings map Warrant parameters to Rust parameters 1:1),
//! so each shim here builds one scripted graph family with marker `let`
//! declarations, resolves it through a fixed in-memory provider, and projects
//! the merged program to marker-order bytes: every `let m{i}` contributes `i`
//! as little-endian u16, in merged order. Anything that is not a marker `let`
//! projects to the sentinel `0xFFFF`, so unexpected statements fail visibly
//! instead of vanishing.
//!
//! The families have closed-form oracles (a chain merges in reverse, a
//! diamond merges the shared file once, ...), which is what makes them
//! warrantable: Warrant models cannot walk graphs, so slice 1 covers graph
//! *families*, not arbitrary scripts. Stated gaps (see the warrant
//! document): provider genericity (one scripted provider), arbitrary-graph
//! laws (families only; the hostile unit tests in `resolve.rs` cover the
//! rest), and full `Program` fidelity (projections only).
//!
//! Construction is always bounded: family builders saturate huge inputs to a
//! small graph with a *provably identical* outcome (documented per shim), so
//! no caller can make a shim allocate an unbounded file map.
//!
//! Every family resolve goes through a small memoization cache keyed by the
//! saturated family input. The resolver rebuilds its lexer automaton per
//! source file, so one saturated star costs seconds; the warrant harness
//! calls each shim thousands of times (fuzz + property + exhaustive), and
//! without the cache the gate would take the better part of an hour. The
//! cache is semantics-preserving: resolution is a pure function of the
//! scripted file set, and saturation already collapses every out-of-range
//! input onto one canonical graph, so a cache hit returns exactly what a
//! fresh resolve would compute.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use crate::ast::Statement;
use crate::resolve::{resolve_imports, ImportError, ImportLimits, ImportProvider};

/// Sentinel for a merged statement that is not a marker `let`.
const NON_MARKER: u16 = 0xFFFF;

/// Construction cap for the error-case families. Any input that would build
/// more files saturates to a graph with a provably identical outcome (see
/// each shim).
const MAX_FAMILY_FILES: usize = 300;

/// Unit-like projection of [`ImportError`] for warrant binding: Warrant error
/// types are payload-free and the `errors=` map only accepts unit-like host
/// variants, so the family shims below report through this enum. The dropped
/// payloads (limits, cycle paths) are pinned instead by boundary claims in
/// the warrant document and by the payload assertions in this module's tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolveEvidenceError {
    Cycle,
    DepthExceeded,
    TooManyFiles,
    ResolveFailed,
    LoadFailed,
    ParseFailed,
}

impl From<ImportError> for ResolveEvidenceError {
    fn from(error: ImportError) -> Self {
        match error {
            ImportError::Cycle { .. } => ResolveEvidenceError::Cycle,
            ImportError::DepthExceeded { .. } => ResolveEvidenceError::DepthExceeded,
            ImportError::TooManyFiles { .. } => ResolveEvidenceError::TooManyFiles,
            ImportError::Resolve { .. } => ResolveEvidenceError::ResolveFailed,
            ImportError::Load { .. } => ResolveEvidenceError::LoadFailed,
            ImportError::Parse { .. } => ResolveEvidenceError::ParseFailed,
        }
    }
}

/// In-memory provider with flat ids: the import literal *is* the canonical
/// id. The graph policy is what's under test, not path arithmetic.
pub struct ScriptProvider {
    files: HashMap<String, String>,
}

impl ScriptProvider {
    /// Build a provider from `(canonical id, source)` pairs.
    pub fn new(files: &[(&str, &str)]) -> Self {
        ScriptProvider {
            files: files
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
        }
    }
}

impl ImportProvider for ScriptProvider {
    fn resolve(&self, _importer: &str, literal: &str) -> Result<String, String> {
        if self.files.contains_key(literal) {
            Ok(literal.to_string())
        } else {
            Err(format!("no such file: {literal}"))
        }
    }

    fn load(&self, canonical: &str) -> Result<String, String> {
        self.files
            .get(canonical)
            .cloned()
            .ok_or_else(|| format!("no such file: {canonical}"))
    }
}

/// One marker file: `let m{index} = {index}` plus `imports` first (imports
/// splice before the importing file's own declarations, so each file lists
/// its imports, then its marker).
fn marker_file(index: usize, imports: &[&str]) -> String {
    let mut src = String::new();
    for literal in imports {
        src.push_str(&format!("import \"{literal}\"\n"));
    }
    src.push_str(&format!("let m{index} = {index}\n"));
    src
}

/// Project merged statements to marker-order bytes (`u16` LE per marker).
fn project(program: &crate::ast::Program) -> Vec<u8> {
    let mut out = Vec::with_capacity(program.statements.len() * 2);
    for statement in &program.statements {
        let marker = match statement {
            Statement::Let { name, .. } => name
                .strip_prefix('m')
                .and_then(|suffix| suffix.parse::<u16>().ok())
                .unwrap_or(NON_MARKER),
            _ => NON_MARKER,
        };
        out.extend_from_slice(&marker.to_le_bytes());
    }
    out
}

/// Resolve a scripted family and project the merged program.
///
/// `files` is `(canonical id, source)` pairs; `root` is the entry id.
pub fn resolve_scripted(
    files: &[(&str, &str)],
    root: &str,
    limits: ImportLimits,
) -> Result<Vec<u8>, ImportError> {
    let provider = ScriptProvider::new(files);
    let program = resolve_imports(root, &provider, limits)?;
    Ok(project(&program))
}

/// Memoized family resolves, keyed by `(family_tag, saturated_size)`.
///
/// Family tags: 0 = chain, 1 = star, 2 = cycle. The lock is never held
/// across a resolve (compute-then-insert), and neither lookup nor insert can
/// panic, so the mutex is unpoisonable; the `into_inner` fallback exists only
/// so no panic path appears in a warrant shim.
type FamilyCache = HashMap<(u8, usize), Result<Vec<u8>, ImportError>>;

static FAMILY_CACHE: LazyLock<Mutex<FamilyCache>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn lock_cache() -> std::sync::MutexGuard<'static, FamilyCache> {
    FAMILY_CACHE
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
}

/// Resolve through the family cache, computing on a miss.
///
/// `build` must be a pure function of `(family, size)`: same key, same file
/// set, same outcome. Every family shim saturates before calling here, so
/// the key space stays tiny (chain: 0..=40, star/cycle: 0..=300).
fn memoized_family(
    family: u8,
    size: usize,
    build: impl FnOnce() -> Result<Vec<u8>, ImportError>,
) -> Result<Vec<u8>, ImportError> {
    if let Some(hit) = lock_cache().get(&(family, size)) {
        return hit.clone();
    }
    let outcome = build();
    lock_cache().insert((family, size), outcome.clone());
    outcome
}

/// Chain family: `f0` imports `f1` ... imports `f{depth}`, marker `m{i}` in
/// each. Merges in reverse (`m{depth}` first). Exact for every `depth`:
/// inputs above 32 saturate to a 40-chain, whose `DepthExceeded { limit: 32 }`
/// is provably what the full chain yields (depth trips at 33 while only 33
/// files are visited, far below the 256-file bound).
pub fn chain_markers(depth: u64) -> Result<Vec<u8>, ResolveEvidenceError> {
    let saturated = depth.min(40) as usize;
    memoized_family(0, saturated, || {
        let mut owned: Vec<(String, String)> = Vec::with_capacity(saturated + 1);
        for i in 0..=saturated {
            let id = format!("f{i}.adj");
            let src = if i == saturated {
                marker_file(i, &[])
            } else {
                let next = format!("f{}.adj", i + 1);
                // `marker_file` borrows `next` only for the call.
                marker_file(i, &[&next])
            };
            owned.push((id, src));
        }
        let refs: Vec<(&str, &str)> = owned
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        resolve_scripted(&refs, "f0.adj", ImportLimits::default())
    })
    .map_err(ResolveEvidenceError::from)
}

/// Bare-Bytes twin of [`chain_markers`] for value claims: Warrant cannot
/// destructure a `Result`, so this unwraps in-domain (`depth <= 32`) and
/// panics out-of-domain (declared via `rejects` + `error=` in the bindings).
pub fn chain_bytes(depth: u64) -> Vec<u8> {
    chain_markers(depth).expect("chain_bytes domain is depth <= 32")
}

/// Bare-Bytes twin of [`star_markers`]: unwraps in-domain (`fan <= 255`),
/// panics out-of-domain.
pub fn star_bytes(fan: u64) -> Vec<u8> {
    star_markers(fan).expect("star_bytes domain is fan <= 255")
}

/// Bare-Bytes twin of [`diamond_markers`], which never fails.
pub fn diamond_bytes() -> Vec<u8> {
    diamond_markers().expect("diamond_markers never fails")
}

/// Diamond family: root imports `a` and `b`, both import `shared`. The shared
/// marker appears exactly once.
pub fn diamond_markers() -> Result<Vec<u8>, ResolveEvidenceError> {
    let shared = marker_file(0, &[]);
    let a = marker_file(1, &["shared.adj"]);
    let b = marker_file(2, &["shared.adj"]);
    let root = marker_file(3, &["a.adj", "b.adj"]);
    let files = [
        ("shared.adj", shared.as_str()),
        ("a.adj", a.as_str()),
        ("b.adj", b.as_str()),
        ("root.adj", root.as_str()),
    ];
    resolve_scripted(&files, "root.adj", ImportLimits::default())
        .map_err(ResolveEvidenceError::from)
}

/// Ring family: `len` files where each imports the next and the last imports
/// the first. Yields `Cycle` for `1 <= len <= 256` (`len == 0` is a single
/// marker file, no imports). Inputs above [`MAX_FAMILY_FILES`] saturate to a
/// ring of that size (warrant domain: `len <= 300`).
pub fn cycle_markers(len: u64) -> Result<Vec<u8>, ResolveEvidenceError> {
    if len == 0 {
        let only = marker_file(0, &[]);
        return resolve_scripted(
            &[("only.adj", only.as_str())],
            "only.adj",
            ImportLimits::default(),
        )
        .map_err(ResolveEvidenceError::from);
    }
    let saturated = (len as usize).min(MAX_FAMILY_FILES);
    memoized_family(2, saturated, || {
        let mut owned: Vec<(String, String)> = Vec::with_capacity(saturated);
        for i in 0..saturated {
            let id = format!("r{i}.adj");
            let next = format!("r{}.adj", (i + 1) % saturated);
            let src = marker_file(i, &[&next]);
            owned.push((id, src));
        }
        let refs: Vec<(&str, &str)> = owned
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        resolve_scripted(&refs, "r0.adj", ImportLimits::default())
    })
    .map_err(ResolveEvidenceError::from)
}

/// Star family: root imports `fan` leaves. `fan <= 255` merges (`fan + 1`
/// files); beyond that the 256-file bound trips. Inputs above
/// [`MAX_FAMILY_FILES`] saturate (same `TooManyFiles`, provably: the bound
/// trips at the 257th visit whatever the leaves hold).
pub fn star_markers(fan: u64) -> Result<Vec<u8>, ResolveEvidenceError> {
    let saturated = (fan as usize).min(MAX_FAMILY_FILES);
    memoized_family(1, saturated, || {
        let mut owned: Vec<(String, String)> = Vec::with_capacity(saturated + 1);
        for i in 0..saturated {
            owned.push((format!("leaf{i}.adj"), marker_file(i + 1, &[])));
        }
        let mut root_src = String::new();
        for i in 0..saturated {
            root_src.push_str(&format!("import \"leaf{i}.adj\"\n"));
        }
        root_src.push_str("let m0 = 0\n");
        owned.push(("root.adj".to_string(), root_src));
        let refs: Vec<(&str, &str)> = owned
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        resolve_scripted(&refs, "root.adj", ImportLimits::default())
    })
    .map_err(ResolveEvidenceError::from)
}

/// Missing-target family: root imports a file the provider lacks. Always
/// yields `ImportError::Resolve`.
pub fn missing_markers() -> Result<Vec<u8>, ResolveEvidenceError> {
    resolve_scripted(
        &[("root.adj", "import \"missing.adj\"\nlet m0 = 0\n")],
        "root.adj",
        ImportLimits::default(),
    )
    .map_err(ResolveEvidenceError::from)
}

/// Unparsable-root family: the entry file is not Adj-Lang. Always yields
/// `ImportError::Parse`.
pub fn parse_markers() -> Result<Vec<u8>, ResolveEvidenceError> {
    resolve_scripted(
        &[("root.adj", "this is not adj-lang (((")],
        "root.adj",
        ImportLimits::default(),
    )
    .map_err(ResolveEvidenceError::from)
}

/// Decode a projection to marker indices (test helper).
#[cfg(test)]
fn decode(bytes: &[u8]) -> Vec<u16> {
    // `as_chunks` (not `chunks_exact`): same trailing-remainder
    // semantics, and clippy's chunks_exact_to_as_chunks lint (deny
    // warnings on CI) requires it.
    let (chunks, _remainder) = bytes.as_chunks::<2>();
    chunks
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chain_merges_in_reverse_post_order() {
        assert_eq!(decode(&chain_markers(3).unwrap()), vec![3, 2, 1, 0]);
        assert_eq!(decode(&chain_markers(0).unwrap()), vec![0]);
    }

    #[test]
    fn a_chain_trips_depth_exactly_at_the_bound() {
        let ok = decode(&chain_markers(32).unwrap());
        assert_eq!(ok.len(), 33);
        assert_eq!(ok[0], 32);
        assert_eq!(ok[32], 0);
        assert_eq!(
            chain_markers(33).unwrap_err(),
            ResolveEvidenceError::DepthExceeded
        );
    }

    #[test]
    fn a_huge_chain_saturates_to_the_same_depth_error() {
        assert_eq!(
            chain_markers(1_000_000).unwrap_err(),
            ResolveEvidenceError::DepthExceeded
        );
    }

    #[test]
    fn a_huge_star_saturates_to_the_same_files_error() {
        assert_eq!(
            star_markers(1_000_000).unwrap_err(),
            ResolveEvidenceError::TooManyFiles
        );
    }

    #[test]
    fn a_huge_ring_saturates_to_the_same_depth_error() {
        // Rings recurse, so depth trips first no matter the length: even a
        // saturated 300-ring reports DepthExceeded, never TooManyFiles.
        assert_eq!(
            cycle_markers(1_000_000).unwrap_err(),
            ResolveEvidenceError::DepthExceeded
        );
    }

    #[test]
    fn a_ring_cycles_through_32_then_trips_depth() {
        assert_eq!(cycle_markers(32).unwrap_err(), ResolveEvidenceError::Cycle);
        assert_eq!(
            cycle_markers(33).unwrap_err(),
            ResolveEvidenceError::DepthExceeded
        );
    }

    #[test]
    fn a_diamond_merges_the_shared_file_exactly_once() {
        assert_eq!(decode(&diamond_markers().unwrap()), vec![0, 1, 2, 3]);
    }

    #[test]
    fn a_ring_reports_a_cycle() {
        assert_eq!(cycle_markers(3).unwrap_err(), ResolveEvidenceError::Cycle);
        assert_eq!(cycle_markers(1).unwrap_err(), ResolveEvidenceError::Cycle);
        assert_eq!(decode(&cycle_markers(0).unwrap()), vec![0]);
    }

    #[test]
    fn a_cycle_path_carries_the_full_ring() {
        let r0 = marker_file(0, &["r1.adj"]);
        let r1 = marker_file(1, &["r2.adj"]);
        let r2 = marker_file(2, &["r0.adj"]);
        let files = [
            ("r0.adj", r0.as_str()),
            ("r1.adj", r1.as_str()),
            ("r2.adj", r2.as_str()),
        ];
        match resolve_scripted(&files, "r0.adj", ImportLimits::default()).unwrap_err() {
            ImportError::Cycle { path } => {
                assert_eq!(path, vec!["r0.adj", "r1.adj", "r2.adj", "r0.adj"]);
            }
            other => panic!("expected Cycle, got {other:?}"),
        }
    }

    #[test]
    fn a_star_merges_leaves_before_the_root() {
        assert_eq!(decode(&star_markers(3).unwrap()), vec![1, 2, 3, 0]);
        assert_eq!(decode(&star_markers(0).unwrap()), vec![0]);
    }

    #[test]
    fn a_star_trips_files_exactly_at_the_bound() {
        assert_eq!(decode(&star_markers(255).unwrap()).len(), 256);
        assert_eq!(
            star_markers(256).unwrap_err(),
            ResolveEvidenceError::TooManyFiles
        );
        assert_eq!(
            star_markers(100_000).unwrap_err(),
            ResolveEvidenceError::TooManyFiles
        );
    }

    #[test]
    fn a_missing_target_is_a_resolve_error() {
        assert_eq!(
            missing_markers().unwrap_err(),
            ResolveEvidenceError::ResolveFailed
        );
    }

    #[test]
    fn garbage_source_is_a_parse_error() {
        assert_eq!(
            parse_markers().unwrap_err(),
            ResolveEvidenceError::ParseFailed
        );
        match resolve_scripted(
            &[("root.adj", "this is not adj-lang (((")],
            "root.adj",
            ImportLimits::default(),
        )
        .unwrap_err()
        {
            ImportError::Parse { canonical, .. } => assert_eq!(canonical, "root.adj"),
            other => panic!("expected Parse, got {other:?}"),
        }
    }

    #[test]
    fn limit_errors_carry_the_configured_bounds() {
        let mut owned: Vec<(String, String)> = Vec::with_capacity(41);
        for i in 0..40 {
            let next = format!("f{}.adj", i + 1);
            owned.push((format!("f{i}.adj"), marker_file(i, &[&next])));
        }
        owned.push(("f40.adj".to_string(), marker_file(40, &[])));
        let refs: Vec<(&str, &str)> = owned
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        assert_eq!(
            resolve_scripted(&refs, "f0.adj", ImportLimits::default()).unwrap_err(),
            ImportError::DepthExceeded { limit: 32 }
        );

        let mut owned: Vec<(String, String)> = Vec::with_capacity(258);
        for i in 0..257 {
            owned.push((format!("leaf{i}.adj"), marker_file(i + 1, &[])));
        }
        let mut root_src = String::new();
        for i in 0..257 {
            root_src.push_str(&format!("import \"leaf{i}.adj\"\n"));
        }
        root_src.push_str("let m0 = 0\n");
        owned.push(("root.adj".to_string(), root_src));
        let refs: Vec<(&str, &str)> = owned
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        assert_eq!(
            resolve_scripted(&refs, "root.adj", ImportLimits::default()).unwrap_err(),
            ImportError::TooManyFiles { limit: 256 }
        );
    }

    #[test]
    fn the_evidence_error_projects_every_import_error() {
        use ImportError::*;
        let cases = [
            (
                Cycle {
                    path: vec!["a".to_string()],
                },
                ResolveEvidenceError::Cycle,
            ),
            (
                DepthExceeded { limit: 32 },
                ResolveEvidenceError::DepthExceeded,
            ),
            (
                TooManyFiles { limit: 256 },
                ResolveEvidenceError::TooManyFiles,
            ),
            (
                Resolve {
                    importer: "a".to_string(),
                    literal: "b".to_string(),
                    detail: "c".to_string(),
                },
                ResolveEvidenceError::ResolveFailed,
            ),
            (
                Load {
                    canonical: "a".to_string(),
                    detail: "b".to_string(),
                },
                ResolveEvidenceError::LoadFailed,
            ),
            (
                Parse {
                    canonical: "a".to_string(),
                    detail: "b".to_string(),
                },
                ResolveEvidenceError::ParseFailed,
            ),
        ];
        for (import_error, expected) in cases {
            assert_eq!(ResolveEvidenceError::from(import_error), expected);
        }
    }

    #[test]
    fn non_marker_statements_project_to_the_sentinel() {
        let bytes = resolve_scripted(
            &[("root.adj", "? dx\nlet mx = 1\nlet x0 = 2\nlet m7 = 7\n")],
            "root.adj",
            ImportLimits::default(),
        )
        .unwrap();
        assert_eq!(decode(&bytes), vec![NON_MARKER, NON_MARKER, NON_MARKER, 7]);
    }

    #[test]
    fn bare_twins_agree_with_their_result_twins_in_domain() {
        assert_eq!(chain_bytes(3), chain_markers(3).unwrap());
        assert_eq!(star_bytes(3), star_markers(3).unwrap());
        assert_eq!(diamond_bytes(), diamond_markers().unwrap());
    }

    #[test]
    #[should_panic(expected = "chain_bytes domain is depth <= 32")]
    fn chain_bytes_panics_out_of_domain() {
        let _ = chain_bytes(33);
    }

    #[test]
    #[should_panic(expected = "star_bytes domain is fan <= 255")]
    fn star_bytes_panics_out_of_domain() {
        let _ = star_bytes(256);
    }

    #[test]
    fn a_provider_load_of_an_unknown_id_fails() {
        let provider = ScriptProvider::new(&[]);
        assert!(provider.load("nope.adj").is_err());
        assert!(provider.resolve("a.adj", "nope.adj").is_err());
    }
}
