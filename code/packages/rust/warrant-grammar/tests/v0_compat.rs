//! VER04j section 1.3: a v0 document means exactly what it did before WX-B and
//! WX-C.  Three independent proofs:
//!
//! 1. the layout tokens, parsed declarations and checker output of the two
//!    repository specifications hash to the values the *pre-change* crate
//!    produced (printed from `origin/main` before the change and pinned here);
//! 2. every `.warrant` file directly in `code/specs`, and every contract
//!    `code/specs/contracts/<c>/<c>.warrant`, parses and type-checks, and the
//!    documents that existed before WX-B (`V0_DOCUMENTS`) are still v0;
//! 3. for every package that binds a specification (`evidence.bindings`),
//!    regenerating the evidence harness reproduces the checked-in file byte for
//!    byte (the same drift check as `gen_evidence --check`), so no v0 evidence
//!    changed -- examples, exhaustive, property, fuzz and negative-control
//!    suites, and the manifest code, are all in that text.
//!
//! The first v1 adopter (`wasm-leb128.warrant`, which carries the `v1` header)
//! is held to the same standard in its own lane: it must type-check, and its
//! harness must regenerate byte for byte with the bindings' host lines (exactly
//! what `gen_evidence --check` does).  It never relaxes the v0 assertions: the
//! v0 documents are pinned by name, so a v0 document cannot silently become v1.

#[path = "support/warrant_docs.rs"]
mod warrant_docs;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use warrant_docs::warrant_documents;

use coding_adventures_sha256::sha256_hex;
use coding_adventures_warrant_grammar::binding::parse_evidence_bindings;
use coding_adventures_warrant_grammar::checker::check_warrant;
use coding_adventures_warrant_grammar::evidence::{
    compile_rust_evidence_harness_with_tables, load_document_tables, EvidenceOptions, TableSet,
};
use coding_adventures_warrant_grammar::layout::{capture_layout, LayoutLimits};
use coding_adventures_warrant_grammar::parser::{parse_document, ParserLimits, Version};
use coding_adventures_warrant_grammar::source::{SourceDocument, SourceLimits};
use coding_adventures_warrant_grammar::vectors::{read_fixture, LoadedTable, MAX_TABLE_FILE_BYTES};

const MAX_COMPAT_READ: u64 = 4 * MAX_TABLE_FILE_BYTES;

fn table_copies_match(
    package_root: &Path,
    files: &[(String, &[u8])],
    max_bytes: u64,
) -> Result<(), String> {
    for (relative_path, expected) in files {
        let actual = read_fixture(package_root, relative_path, max_bytes)?;
        if actual != *expected {
            return Err(format!("embedded table copy drift: {relative_path}"));
        }
    }
    Ok(())
}

fn check_pinned_table_shape(package: &str, tables: &[LoadedTable]) -> Result<(), String> {
    let expected: &[(&str, usize)] = match package {
        "board-vm-protocol" => &[("crc16_singletons", 256)],
        "board-vm-ir" => &[("call_u8", 256), ("call_u16", 65_536)],
        _ => return Ok(()),
    };
    let actual: Vec<(&str, usize)> = tables
        .iter()
        .map(|table| (table.name.as_str(), table.rows.len()))
        .collect();
    if actual != expected {
        return Err(format!(
            "{package}: pinned table inventory {actual:?}, expected {expected:?}"
        ));
    }
    Ok(())
}

#[test]
fn unknown_table_adopters_remain_on_the_generic_copy_path() {
    let table = LoadedTable {
        name: "future_table".to_string(),
        source: "future-fixture/table.tfv".to_string(),
        sha256: String::new(),
        bytes: b"table bytes".to_vec(),
        rows: Vec::new(),
        columns: Vec::new(),
    };
    assert!(check_pinned_table_shape("future-adopter", std::slice::from_ref(&table)).is_ok());

    let root = temporary_package_dir("future-adopter");
    let relative_path = "tests/generated/tables/future_table.tfv".to_string();
    let copy = root.join(&relative_path);
    std::fs::create_dir_all(copy.parent().unwrap()).unwrap();
    std::fs::write(&copy, &table.bytes).unwrap();
    assert!(table_copies_match(
        &root,
        &[(relative_path, table.bytes.as_slice())],
        MAX_COMPAT_READ
    )
    .is_ok());
    std::fs::remove_dir_all(root).unwrap();
}

fn temporary_package_dir(package: &str) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    for _ in 0..100 {
        let path = std::env::temp_dir().join(format!(
            "warrant-v0-compat-{package}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        match std::fs::create_dir(&path) {
            Ok(()) => return path,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => panic!("create temporary package directory: {error}"),
        }
    }
    panic!("could not allocate a unique temporary package directory");
}

fn check_table_copy_controls(package: &str, files: &[(String, &[u8])]) {
    for (relative_path, expected) in files {
        assert!(!expected.is_empty(), "{package}: empty pinned table");
        let root = temporary_package_dir(package);
        let copy = root.join(relative_path);
        std::fs::create_dir_all(copy.parent().unwrap()).unwrap();
        std::fs::write(&copy, expected).unwrap();
        assert!(
            table_copies_match(&root, &[(relative_path.clone(), expected)], MAX_COMPAT_READ)
                .is_ok()
        );

        let mut corrupted = expected.to_vec();
        corrupted[0] ^= 1;
        std::fs::write(&copy, &corrupted).unwrap();
        assert!(
            table_copies_match(&root, &[(relative_path.clone(), expected)], MAX_COMPAT_READ)
                .is_err()
        );

        std::fs::remove_file(&copy).unwrap();
        let missing =
            table_copies_match(&root, &[(relative_path.clone(), expected)], MAX_COMPAT_READ)
                .expect_err("missing copies must fail");
        assert!(missing.contains("does not exist"), "{missing}");

        std::fs::write(&copy, expected).unwrap();
        let below_size = u64::try_from(expected.len() - 1).unwrap();
        let oversized = table_copies_match(&root, &[(relative_path.clone(), expected)], below_size)
            .expect_err("over-limit copies must fail");
        assert!(oversized.contains("larger than"), "{oversized}");

        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let sentinel = copy.with_file_name("table-copy-sentinel");
            std::fs::write(&sentinel, expected).unwrap();
            std::fs::remove_file(&copy).unwrap();
            symlink(&sentinel, &copy).unwrap();
            let linked =
                table_copies_match(&root, &[(relative_path.clone(), expected)], MAX_COMPAT_READ)
                    .expect_err("linked copies must fail");
            assert!(linked.contains("passes through a symlink"), "{linked}");
            assert_eq!(std::fs::read(&sentinel).unwrap().as_slice(), *expected);
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(4)
        .expect("repository root")
        .to_path_buf()
}

/// The documents that existed before WX-B and WX-C.  They must stay v0: that
/// is what "no existing document changes meaning" rests on.
const V0_DOCUMENTS: [&str; 2] = ["ct-compare", "gf256"];

fn warrant_files() -> Vec<PathBuf> {
    warrant_documents(&repo_root().join("code/specs")).unwrap_or_else(|e| panic!("{e}"))
}

/// Admit, lay out, parse and check one document; answer its language version.
fn check_document(path: &Path) -> Result<Version, String> {
    let fail = |e: String| format!("{}: {e}", path.display());
    let bytes = std::fs::read(path).map_err(|e| fail(e.to_string()))?;
    let doc = SourceDocument::admit(&bytes, SourceLimits::default())
        .map_err(|e| fail(format!("{e:?}")))?;
    let layout =
        capture_layout(&doc, LayoutLimits::default()).map_err(|e| fail(format!("{e:?}")))?;
    let file = parse_document(&layout, &doc, ParserLimits::default())
        .map_err(|e| fail(format!("{e:?}")))?;
    check_warrant(&file).map_err(|e| fail(format!("{e:?}")))?;
    Ok(file.version)
}

#[test]
fn the_repository_specifications_hash_as_they_did_before_wx_b_and_wx_c() {
    // (name, layout tokens, declarations, checked module) from the pre-change
    // crate.  The `version` field of the new `WarrantFile` is deliberately not
    // part of the hashed text.
    let pinned = [
        (
            "ct-compare",
            "718188b45bfccaa865979f0f3f2ba36dfda3efc09e9309db76894ec395c69835",
            "98aa1c1642c7eb83a95898a46af040982b7f121e9205908625c3206d82bc666f",
            "58e250d5f141d4b96a8750ebf17de529df89cb489a4aa0df4ebd4e1300987de7",
        ),
        (
            "gf256",
            "d6d7e5819e5cfae9991c9911d4e0c4454b3c66bd7d5e0a110b7c57ae71ef624c",
            "91975bd51d0b7f793ce02fb931880c224ca44ca43dc98b80eea4249c5bf4aabc",
            "d956626c41b0fe75e81b38827deedd6ddae6739b4f222ac90bb1341446fb1580",
        ),
    ];
    for (name, tokens, declarations, checked) in pinned {
        let bytes = std::fs::read(repo_root().join(format!("code/specs/{name}.warrant"))).unwrap();
        let doc = SourceDocument::admit(&bytes, SourceLimits::default()).unwrap();
        let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
        let file = parse_document(&layout, &doc, ParserLimits::default()).unwrap();
        assert_eq!(file.version, Version::V0, "{name}");
        let module = check_warrant(&file).unwrap();
        assert_eq!(
            sha256_hex(format!("{layout:?}").as_bytes()),
            tokens,
            "{name}: layout tokens"
        );
        assert_eq!(
            sha256_hex(format!("{:?}", file.declarations).as_bytes()),
            declarations,
            "{name}: parsed declarations"
        );
        assert_eq!(
            sha256_hex(format!("{module:?}").as_bytes()),
            checked,
            "{name}: checker output"
        );
    }
}

#[test]
fn every_warrant_file_in_the_repository_still_checks_and_the_v0_ones_stay_v0() {
    let files = warrant_files();
    assert!(
        files.len() >= 2,
        "ct-compare.warrant and gf256.warrant at least"
    );
    let mut v0_seen = Vec::new();
    for path in files {
        let version = check_document(&path).unwrap_or_else(|e| panic!("{e}"));
        let stem = path.file_stem().unwrap().to_string_lossy().into_owned();
        // None of the documents that predate WX-B carries the `v1` header:
        // that is what "no existing document changes meaning" rests on.  A
        // newer document may be v1 (it opts in explicitly with the header).
        if V0_DOCUMENTS.contains(&stem.as_str()) {
            assert_eq!(version, Version::V0, "{}", path.display());
            v0_seen.push(stem);
        }
    }
    v0_seen.sort();
    assert_eq!(v0_seen, V0_DOCUMENTS, "every pinned v0 document is present");
}

/// CI-S16 transition tolerance (issue #21974): remove whole-line occurrences
/// of the panic-hook line, mirroring gen_evidence --check, so one package
/// at a time can drop it. Remove once the prelude and every harness agree.
fn strip_panic_hook_line(bytes: &[u8]) -> Vec<u8> {
    let hook: &[u8] = b"std::panic::set_hook(Box::new(|_| ()));";
    let mut out = Vec::with_capacity(bytes.len());
    for line in bytes.split(|b| *b == b'\n') {
        let trimmed: Vec<u8> = line
            .iter()
            .skip_while(|b| b.is_ascii_whitespace())
            .copied()
            .collect();
        if trimmed == hook {
            continue;
        }
        out.extend_from_slice(line);
        out.push(b'\n');
    }
    out
}

#[test]
fn every_bound_package_regenerates_its_checked_in_evidence_byte_for_byte() {
    let root = repo_root();
    let mut checked_packages = 0;
    let mut v1_packages = 0;
    let mut table_packages = Vec::new();
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(root.join("code/packages/rust"))
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.join("evidence.bindings").is_file())
        .collect();
    dirs.sort();
    for dir in dirs {
        let package = dir.file_name().unwrap().to_string_lossy().into_owned();
        let b = parse_evidence_bindings(
            &std::fs::read_to_string(dir.join("evidence.bindings")).unwrap(),
        )
        .unwrap_or_else(|e| panic!("{package}: {e}"));
        b.validate_paths(&package).unwrap();
        let spec = std::fs::read(root.join(&b.spec)).unwrap();
        let doc = SourceDocument::admit(&spec, SourceLimits::default()).unwrap();
        let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
        let file = parse_document(&layout, &doc, ParserLimits::default()).unwrap();
        let tables = load_document_tables(&file, &root.join("code/specs/fixtures"))
            .unwrap_or_else(|e| panic!("{package}: {e}"));
        let table_set = TableSet {
            dir: "tests/generated/tables",
            tables: &tables,
        };
        let table_files = table_set.files();
        check_pinned_table_shape(&package, &tables).unwrap_or_else(|e| panic!("{e}"));
        if !tables.is_empty() {
            table_copies_match(&dir, &table_files, MAX_COMPAT_READ)
                .unwrap_or_else(|e| panic!("{package}: {e}"));
            check_table_copy_controls(&package, &table_files);
            table_packages.push(package.clone());
        }
        let stem = Path::new(&b.spec)
            .file_stem()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        if V0_DOCUMENTS.contains(&stem.as_str()) {
            assert_eq!(file.version, Version::V0, "{package}'s document is v0");
        }
        let checked = check_warrant(&file).unwrap();
        if file.version == Version::V1 {
            // A v1 adopter: regenerate exactly as `gen_evidence` does, host
            // lines included, and require the checked-in file byte for byte.
            let options = EvidenceOptions {
                package_crate: b.manifest.package.clone(),
                spec_path: b.spec.clone(),
                spec_sha256: sha256_hex(&spec),
                seed: b.seed,
                property_cases: b.property_cases,
                fuzz_iterations: b.fuzz_iterations,
                negctl_fuzz_iterations: b.negctl_fuzz_iterations,
                exhaustive_budget: b.exhaustive_budget,
                arg_types: b.arg_types.clone(),
                hosts: b.hosts.clone(),
            };
            let text = compile_rust_evidence_harness_with_tables(
                &file, &checked, &b, &options, &table_set,
            )
            .unwrap_or_else(|e| panic!("{package}: {e}"));
            let on_disk = std::fs::read(root.join(&b.output)).unwrap();
            assert!(
                strip_panic_hook_line(&on_disk) == strip_panic_hook_line(text.as_bytes()),
                "{package}: the checked-in v1 evidence drifted from the generator"
            );
            assert!(
                text.contains("warrant_version"),
                "{package}: a v1 harness records its version"
            );
            v1_packages += 1;
            continue;
        }
        let options = EvidenceOptions {
            package_crate: b.manifest.package.clone(),
            spec_path: b.spec.clone(),
            spec_sha256: sha256_hex(&spec),
            seed: b.seed,
            property_cases: b.property_cases,
            fuzz_iterations: b.fuzz_iterations,
            negctl_fuzz_iterations: b.negctl_fuzz_iterations,
            exhaustive_budget: b.exhaustive_budget,
            arg_types: b.arg_types.clone(),
            hosts: Default::default(),
        };
        let text =
            compile_rust_evidence_harness_with_tables(&file, &checked, &b, &options, &table_set)
                .unwrap_or_else(|e| panic!("{package}: {e}"));
        let on_disk = std::fs::read(root.join(&b.output)).unwrap();
        assert!(
            strip_panic_hook_line(&on_disk) == strip_panic_hook_line(text.as_bytes()),
            "{package}: the checked-in evidence drifted from the generator"
        );
        // `gen_evidence` now passes the bindings' host lines through (gf256's
        // `args=u8,u32` is one).  For a v0 document that must not change a
        // byte: the v0 adapters read `arg_types`, never `hosts`.
        let with_hosts = EvidenceOptions {
            hosts: b.hosts.clone(),
            ..options
        };
        let driver_text =
            compile_rust_evidence_harness_with_tables(&file, &checked, &b, &with_hosts, &table_set)
                .unwrap_or_else(|e| panic!("{package}: {e}"));
        assert!(
            driver_text == text,
            "{package}: passing the host lines changed a v0 harness"
        );
        // The v1 machinery must not leak into a v0 harness.
        for needle in [
            "F::U8",
            "V::Fixed",
            "V::Int",
            "V::Opt",
            "warrant_version",
            "fx_edge",
            "//@",
        ] {
            assert!(
                !text.contains(needle),
                "{package}: v0 harness contains `{needle}`"
            );
        }
        checked_packages += 1;
    }
    assert!(
        checked_packages >= 2,
        "ct-compare and gf256 bind specifications"
    );
    assert!(v1_packages >= 1, "wasm-leb128 binds a v1 specification");
    assert!(
        table_packages.contains(&"board-vm-protocol".to_string()),
        "CRC table adopter was not discovered"
    );
}

// ---------------------------------------------------------------------------
// The scan itself, on throwaway trees: it must find a contract, fail on a
// broken one, and refuse every other place a document could hide.
// ---------------------------------------------------------------------------

/// A minimal document that parses and checks.
const GOOD: &str = "warrant m v1\n  error E = A\n";

/// A fresh specs directory holding `files` (relative path, contents).
fn specs_tree(label: &str, files: &[(&str, &str)]) -> PathBuf {
    let root = std::env::temp_dir().join(format!("warrant-docs-{label}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    for (rel, text) in files {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    root
}

#[test]
fn a_contract_document_is_found_and_checked() {
    let root = specs_tree(
        "found",
        &[
            ("top.warrant", GOOD),
            ("contracts/lz/lz.warrant", GOOD),
            ("contracts/lz/README.md", "prose"),
            ("contracts/README.md", "prose"),
        ],
    );
    let found = warrant_documents(&root).unwrap();
    assert_eq!(
        found,
        [
            root.join("top.warrant"),
            root.join("contracts/lz/lz.warrant")
        ]
    );
    for path in found {
        check_document(&path).unwrap();
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_contract_document_with_a_syntax_error_fails_the_check() {
    let root = specs_tree(
        "broken",
        &[("contracts/lz/lz.warrant", "warrant m v1\n  error = = =\n")],
    );
    let found = warrant_documents(&root).unwrap();
    assert_eq!(found.len(), 1, "the broken document must be scanned");
    let error = check_document(&found[0]).expect_err("a syntax error must fail");
    assert!(error.contains("lz.warrant"), "{error}");
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn misnamed_and_nested_contract_documents_are_refused() {
    for (label, rel, why) in [
        (
            "misnamed",
            "contracts/lz/other.warrant",
            "must be contracts",
        ),
        ("loose", "contracts/lz.warrant", "must be contracts"),
        ("dotted", "contracts/l.z/l.z.warrant", "must be contracts"),
        (
            "nested",
            "contracts/lz/sub/sub.warrant",
            "nested too deeply",
        ),
        ("deeper", "contracts/lz/a/b/lz.warrant", "nested too deeply"),
    ] {
        let root = specs_tree(label, &[(rel, GOOD)]);
        let error = warrant_documents(&root).expect_err(label);
        assert!(error.contains(why), "{label}: {error}");
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[cfg(unix)]
#[test]
fn symlinks_under_contracts_are_refused() {
    use std::os::unix::fs::symlink;
    // (label, the link to create, what it points at).  The targets are real
    // and legal, so the only thing wrong is the link.
    for (label, link, target) in [
        ("file", "contracts/lz/lz.warrant", "real/lz/lz.warrant"),
        ("directory", "contracts/lz", "real/lz"),
        ("root", "contracts", "real"),
        ("below", "contracts/ok/sub/link", "real"),
    ] {
        let root = specs_tree(&format!("link-{label}"), &[("real/lz/lz.warrant", GOOD)]);
        std::fs::create_dir_all(root.join(link).parent().unwrap()).unwrap();
        symlink(root.join(target), root.join(link)).unwrap();
        let error = warrant_documents(&root).expect_err(label);
        assert!(
            error.contains("symlinks are refused") || error.contains("real directory"),
            "{label}: {error}"
        );
        std::fs::remove_dir_all(root).unwrap();
    }
}
