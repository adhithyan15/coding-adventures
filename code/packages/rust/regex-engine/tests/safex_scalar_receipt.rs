//! Consumer-owned source-bound proof receipt for SAFEX09's scalar classifier.
//!
//! This test proves equivalence of the selected source function after the
//! confined Rust frontend lowers it to WIR. It explicitly does not prove Rust
//! source-to-WIR semantic faithfulness or linked production reachability.

#[path = "support/safex_scalar_model.rs"]
mod scalar_model;

use bit_blaster::aig::Aig;
use coding_adventures_sha256::{sha256, sha256_hex};
use coding_adventures_test_bootstrap::manifest::frame_sources;
use coding_adventures_warrant_ir::rust_subset::{
    parse_rust_file, BinOp, Expr, Item, Lit, RustType, Stmt, Visibility,
};
use coding_adventures_warrant_ir::sym::{
    verify_equivalence_artifact, EquivalenceMiterKind, EquivalenceProofArtifact,
    EquivalenceProofResult, ExpectedObligationResult, Prover, SymMemory, SymVal, SymbolicConfig,
};
use coding_adventures_warrant_ir::{lower_function, Function, WirType};
use std::collections::HashSet;
use std::io::Write;
use std::path::{Component, Path, PathBuf};

const CLAIM_ID: &str = "SFX-CLAIM-RANGE-001";
const CLAIM_STATEMENT: &str =
    "all u32 triples classify below-first as 0, above as 2, inside closed interval as 1";
const PROFILE_ID: &str = "safex-scalar-range-v1";
const MODEL_ID: &str = "safex-scalar-range-bits-v1";
const MODEL_VERSION: &str = "1";
const HELPER_PATH: &str = "scalar.rs";
const HELPER_SOURCE_ID: &str = "src/scalar.rs";
const MODULE_PATH: &str = "lib.rs";
const CALLER_PATH: &str = "program.rs";
const CALL_EXPRESSION: &str =
    "scalar_range_relation(u32::from(ch), u32::from(range.start), u32::from(range.end))";
const CALLER_FUNCTION_HEADER: &[u8] = b"fn class_matches_checked(";
const MODULE_DECLARATION: &str = "mod scalar;";
const PINNED_HELPER_FN_AST_SPAN: (usize, usize) = (303, 473);
const PINNED_HELPER_BODY_AST_SPAN: (usize, usize) = (365, 473);
const PINNED_MODULE_DECLARATION_SPAN: (usize, usize) = (2204, 2215);
const PINNED_CALLER_HEADER_START: usize = 65416;
const PINNED_CALLER_BODY_SPAN: (usize, usize) = (65613, 66198);
const PINNED_CALLSITE_SPAN: (usize, usize) = (65846, 65928);
const KERNEL_NAME: &str = "drat-check";
const KERNEL_VERSION: &str = "0.1.0";
const PINNED_SOURCE_MANIFEST: [(&str, &str); 8] = [
    (
        "ast.rs",
        "defa660fd090dbce606efb2f04ad815c36ee10296bde13c062812f974eec2eb3",
    ),
    (
        "casefold.rs",
        "cea5cea92cf3ec66cd5ee4241bc6f97099d273dcdb4258e7fc66612f590f7f7e",
    ),
    (
        "checked.rs",
        "7c84d33c2a00f238193f6b4b2ef2b328ece9cfc000e5c0ddf71b7f22ee74d080",
    ),
    (
        "checked/runtime.rs",
        "6d9ab1379c9659a1ae5213e51d7c376991ac8be156c9a63626c66074334b746c",
    ),
    (
        "lib.rs",
        "87d8dd1fb10547de6a9e207a21b74140eb82d32674859c03964a37bc0e523aea",
    ),
    (
        "program.rs",
        "8bc681f7b80bc4025e9f36c268fb94650ae289580304facfb9e10966ad4b4de0",
    ),
    (
        "scalar.rs",
        "63a55c18738cd526119740be97b104b4f9d71c1c3560988855be8c66d01ebf23",
    ),
    (
        "unicode_tables.rs",
        "446973f7f740038a9c4be4e3460eaade43b85cd926865e9087ed078d2d91a69c",
    ),
];
const MAX_SOURCE_FILE_BYTES: usize = 256 * 1024;
const MAX_SOURCE_TOTAL_BYTES: usize = 512 * 1024;
const MAX_SOURCE_FRAME_BYTES: usize = 1024 * 1024;
const MAX_SOURCE_INVENTORY_ENTRIES: usize = 64;
const MAX_SOURCE_INVENTORY_DEPTH: usize = 8;
const MAX_SOURCE_COMPONENT_BYTES: usize = 64;
const MAX_SOURCE_RELATIVE_PATH_BYTES: usize = 128;
const RECEIPT_LIMIT_PROFILE: &str = "source=8 files/256KiB each/512KiB total/1MiB frame;symbolic=steps1000/paths16/unroll16/memory1024/conflicts200000;artifact=fn1048576/dimacs8388608/drat16777216/clauses50000/literals250000/proofsteps50000/proofliterals250000";
const MODEL_BYTES: &[u8] = include_bytes!("support/safex_scalar_model.rs");
const PINNED_MODEL_SOURCE_SHA256: &str =
    "bc307f1dca4a3ea56952ef940feef5fe3e2b9f4c3d0c857584acbc19c5218553";

#[derive(Debug, Clone, PartialEq, Eq)]
struct Receipt {
    schema: &'static str,
    claim_id: &'static str,
    profile_id: &'static str,
    model_id: &'static str,
    model_version: &'static str,
    source_to_wir_semantics: &'static str,
    linked_production_reachability: &'static str,
    kernel_name: &'static str,
    kernel_version: &'static str,
    kernel_result: &'static str,
    frame_digest: [u8; 32],
    helper_file_digest: [u8; 32],
    function_span: (usize, usize),
    body_span: (usize, usize),
    helper_slice_digest: [u8; 32],
    wir_digest: [u8; 32],
    module_declaration_digest: [u8; 32],
    module_declaration_span: (usize, usize),
    caller_function_span: (usize, usize),
    caller_body_digest: [u8; 32],
    caller_callsite_span: (usize, usize),
    caller_callsite_digest: [u8; 32],
    model_source_digest: [u8; 32],
    expected_dimacs_digest: [u8; 32],
    miter_kind: EquivalenceMiterKind,
    obligation_identity: [u8; 32],
    artifact_digest: [u8; 32],
    receipt_identity: [u8; 32],
}

#[derive(Debug)]
struct SelectedSource {
    frame_digest: [u8; 32],
    helper_digest: [u8; 32],
    function_span: (usize, usize),
    body_span: (usize, usize),
    module_declaration_digest: [u8; 32],
    module_declaration_span: (usize, usize),
    caller_function_span: (usize, usize),
    caller_body_digest: [u8; 32],
    caller_callsite_span: (usize, usize),
    caller_callsite_digest: [u8; 32],
    helper_slice_digest: [u8; 32],
    wir: Function,
    wir_digest: [u8; 32],
}

fn hash_fields(fields: &[&[u8]]) -> [u8; 32] {
    let mut encoded = Vec::new();
    encoded.extend_from_slice(b"safex-source-bound-receipt-v1\0");
    for field in fields {
        encoded.extend_from_slice(&(field.len() as u64).to_le_bytes());
        encoded.extend_from_slice(field);
    }
    sha256(&encoded)
}

fn source_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

fn read_bounded(path: &Path) -> Result<Vec<u8>, String> {
    let metadata = std::fs::metadata(path).map_err(|error| error.to_string())?;
    let len = usize::try_from(metadata.len()).map_err(|_| "source size overflow")?;
    if len > MAX_SOURCE_FILE_BYTES {
        return Err(format!(
            "source file exceeds profile quota: {}",
            path.display()
        ));
    }
    let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
    if bytes.len() != len || bytes.len() > MAX_SOURCE_FILE_BYTES {
        return Err(format!(
            "source changed or exceeded quota: {}",
            path.display()
        ));
    }
    Ok(bytes)
}

fn canonical_component(name: &std::ffi::OsStr) -> Result<&str, String> {
    let name = name
        .to_str()
        .ok_or_else(|| "source inventory contains non-UTF-8 component".to_owned())?;
    if name.is_empty()
        || name.len() > MAX_SOURCE_COMPONENT_BYTES
        || name == "."
        || name == ".."
        || name.bytes().any(|byte| matches!(byte, b'/' | b'\\' | b':'))
        || !name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
    {
        return Err("source inventory contains noncanonical component".into());
    }
    let mut components = Path::new(name).components();
    if !matches!(components.next(), Some(Component::Normal(_))) || components.next().is_some() {
        return Err("source inventory contains noncanonical component".into());
    }
    Ok(name)
}

fn record_rust_path(
    relative: String,
    seen: &mut HashSet<String>,
    rust_paths: &mut Vec<String>,
) -> Result<(), String> {
    if !seen.insert(relative.clone()) {
        return Err(format!(
            "source inventory has duplicate Rust path: {relative}"
        ));
    }
    rust_paths.push(relative);
    Ok(())
}

fn enumerate_source_paths(root: &Path) -> Result<Vec<String>, String> {
    let root_metadata = std::fs::symlink_metadata(root)
        .map_err(|_| "source inventory root is unavailable".to_owned())?;
    if root_metadata.file_type().is_symlink() {
        return Err("source inventory root is a symlink".into());
    }
    if !root_metadata.is_dir() {
        return Err("source inventory root is not a directory".into());
    }

    let mut pending = vec![(root.to_path_buf(), String::new(), 0usize)];
    let mut rust_paths = Vec::with_capacity(PINNED_SOURCE_MANIFEST.len());
    let mut seen = HashSet::with_capacity(PINNED_SOURCE_MANIFEST.len());
    let mut visited_entries = 0usize;
    while let Some((directory, prefix, depth)) = pending.pop() {
        let entries = std::fs::read_dir(&directory)
            .map_err(|_| "source inventory directory could not be read".to_owned())?;
        for entry in entries {
            let entry = entry.map_err(|_| "source inventory entry could not be read".to_owned())?;
            visited_entries = visited_entries
                .checked_add(1)
                .ok_or("source inventory entry counter overflow")?;
            if visited_entries > MAX_SOURCE_INVENTORY_ENTRIES {
                return Err("source inventory entry limit exceeded".into());
            }

            let name = entry.file_name();
            let component = canonical_component(&name)?;
            let separator_bytes = usize::from(!prefix.is_empty());
            let relative_len = prefix
                .len()
                .checked_add(separator_bytes)
                .and_then(|length| length.checked_add(component.len()))
                .ok_or("source inventory path length overflow")?;
            if relative_len > MAX_SOURCE_RELATIVE_PATH_BYTES {
                return Err("source inventory relative path limit exceeded".into());
            }
            let relative = if prefix.is_empty() {
                component.to_owned()
            } else {
                format!("{prefix}/{component}")
            };
            let entry_type = entry
                .file_type()
                .map_err(|_| "source inventory entry type unavailable".to_owned())?;
            if entry_type.is_symlink() {
                return Err(format!("source inventory symlink entry: {relative}"));
            }
            if relative.ends_with(".rs") && !entry_type.is_file() {
                return Err(format!(
                    "source inventory has non-regular Rust path: {relative}"
                ));
            }
            if entry_type.is_dir() {
                let child_depth = depth
                    .checked_add(1)
                    .ok_or("source inventory depth overflow")?;
                if child_depth > MAX_SOURCE_INVENTORY_DEPTH {
                    return Err("source inventory depth limit exceeded".into());
                }
                pending.push((entry.path(), relative, child_depth));
            } else if entry_type.is_file() {
                if relative.ends_with(".rs") {
                    record_rust_path(relative, &mut seen, &mut rust_paths)?;
                }
            } else {
                return Err(format!(
                    "source inventory has unsupported entry: {relative}"
                ));
            }
        }
    }
    rust_paths.sort_unstable();
    Ok(rust_paths)
}

fn validate_source_inventory(root: &Path) -> Result<Vec<String>, String> {
    let actual = enumerate_source_paths(root)?;
    let expected = PINNED_SOURCE_MANIFEST
        .iter()
        .map(|(path, _)| *path)
        .collect::<Vec<_>>();
    for expected_path in &expected {
        if actual
            .binary_search_by(|path| path.as_str().cmp(expected_path))
            .is_err()
        {
            return Err(format!(
                "source inventory missing trusted path: {expected_path}"
            ));
        }
    }
    for actual_path in &actual {
        if expected.binary_search(&actual_path.as_str()).is_err() {
            return Err(format!(
                "source inventory contains untrusted path: {actual_path}"
            ));
        }
    }
    Ok(actual)
}

fn canonical_source_files_from(root: &Path) -> Result<Vec<(String, Vec<u8>)>, String> {
    let actual_paths = validate_source_inventory(root)?;
    let mut admitted = Vec::with_capacity(PINNED_SOURCE_MANIFEST.len());
    let mut total = 0usize;
    for ((relative, expected_digest), actual) in PINNED_SOURCE_MANIFEST.iter().zip(actual_paths) {
        if *relative != actual {
            return Err("source inventory order differs from registered profile".into());
        }
        let path = root.join(relative);
        let metadata = std::fs::symlink_metadata(&path).map_err(|error| error.to_string())?;
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Err(format!("pinned source is not a regular file: {relative}"));
        }
        let len = usize::try_from(metadata.len()).map_err(|_| "source size overflow")?;
        if len > MAX_SOURCE_FILE_BYTES {
            return Err(format!("source file exceeds profile quota: {relative}"));
        }
        total = total
            .checked_add(len)
            .ok_or("source aggregate size overflow")?;
        if total > MAX_SOURCE_TOTAL_BYTES {
            return Err("source inventory exceeds profile aggregate quota".into());
        }
        admitted.push((*relative, *expected_digest, path, len));
    }

    let mut files = Vec::with_capacity(PINNED_SOURCE_MANIFEST.len());
    for (relative, expected_digest, path, expected_len) in admitted {
        let contents = read_bounded(&path)?;
        if contents.len() != expected_len || sha256_hex(&contents) != expected_digest {
            return Err(format!("trusted source pin changed: {relative}"));
        }
        files.push((relative.to_owned(), contents));
    }
    Ok(files)
}

fn canonical_source_files() -> Result<Vec<(String, Vec<u8>)>, String> {
    canonical_source_files_from(&source_root())
}

fn get_snapshot_file<'a>(
    snapshot: &'a coding_adventures_warrant_ir::source_frame::SourceTreeSnapshot<'a>,
    path: &str,
) -> Result<&'a [u8], String> {
    snapshot
        .files
        .iter()
        .find(|file| file.path == path)
        .map(|file| file.contents)
        .ok_or_else(|| format!("required profile path absent: {path}"))
}

fn path_is(expression: &Expr, name: &str) -> bool {
    matches!(expression, Expr::Path(path, _) if path.as_slice() == [name])
}

fn branch_is(statement: &Stmt, operator: BinOp, rhs: &str, result: u128) -> bool {
    let Stmt::Expr(Expr::If(condition, then_block, None, _), _) = statement else {
        return false;
    };
    let Expr::Binary(actual_operator, left, right, _) = condition.as_ref() else {
        return false;
    };
    let is_result = matches!(
        then_block.stmts.as_slice(),
        [Stmt::Return(Some(Expr::Lit(Lit::Int(value, Some(suffix)), _)), _)]
            if *value == result && suffix == "u8"
    ) && then_block.expr.is_none();
    *actual_operator == operator && path_is(left, "value") && path_is(right, rhs) && is_result
}

fn scalar_ast_matches(function: &coding_adventures_warrant_ir::rust_subset::FnDecl) -> bool {
    function.attrs.is_empty()
        && !function.is_inline_always
        && !function.is_inline_never
        && !function.params.iter().any(|param| param.is_mut)
        && matches!(function.body.stmts.as_slice(), [first, second]
            if branch_is(first, BinOp::Lt, "start", 0)
                && branch_is(second, BinOp::Gt, "end", 2))
        && matches!(function.body.expr.as_deref(),
            Some(Expr::Lit(Lit::Int(1, Some(suffix)), _)) if suffix == "u8")
}

fn validate_and_lower_from_root(frame: &[u8], root: &Path) -> Result<SelectedSource, String> {
    validate_source_inventory(root)?;
    // Frame size is checked before the bounded structural parser allocates its
    // file table. The parser then validates file count, paths, and content.
    if frame.len() > MAX_SOURCE_FRAME_BYTES {
        return Err("source frame exceeds adopter quota".into());
    }
    let snapshot = coding_adventures_warrant_ir::source_frame::parse_warrant_source_frame(frame)
        .map_err(|error| format!("source frame rejected: {error}"))?;
    if snapshot.files.len() != PINNED_SOURCE_MANIFEST.len()
        || snapshot
            .files
            .iter()
            .map(|file| file.path)
            .ne(PINNED_SOURCE_MANIFEST.iter().map(|(path, _)| *path))
    {
        return Err("source frame inventory differs from registered profile".into());
    }
    let mut total = 0usize;
    for file in &snapshot.files {
        if file.contents.len() > MAX_SOURCE_FILE_BYTES {
            return Err(format!("source file exceeds adopter quota: {}", file.path));
        }
        total = total
            .checked_add(file.contents.len())
            .ok_or("source inventory size overflow")?;
        if total > MAX_SOURCE_TOTAL_BYTES {
            return Err("source inventory exceeds adopter aggregate quota".into());
        }
    }

    // Compare all borrowed frame file bytes against the registered profile
    // before Rust parsing, lowering, source-copy operations, or symbolic input
    // creation. The expected digests are trusted constants from the reviewed
    // source commit, not derived from this frame.
    for (file, (expected_path, expected_digest)) in
        snapshot.files.iter().zip(PINNED_SOURCE_MANIFEST)
    {
        if file.path != expected_path || sha256_hex(file.contents) != expected_digest {
            return Err(format!("trusted source pin changed: {expected_path}"));
        }
    }

    // The caller and module records come from the approved native-with-MicroVM
    // source. Their immutable profile pins are checked on borrowed slices
    // before Rust source
    // parsing, lowering, copies, or symbolic inputs. A self-consistent edited
    // frame therefore cannot manufacture a new caller/module trust pin.
    let module_bytes = get_snapshot_file(&snapshot, MODULE_PATH)?;
    if module_bytes.get(PINNED_MODULE_DECLARATION_SPAN.0..PINNED_MODULE_DECLARATION_SPAN.1)
        != Some(MODULE_DECLARATION.as_bytes())
    {
        return Err("pinned module declaration span changed".into());
    }
    let caller_bytes = get_snapshot_file(&snapshot, CALLER_PATH)?;
    if caller_bytes
        .get(PINNED_CALLER_HEADER_START..PINNED_CALLER_HEADER_START + CALLER_FUNCTION_HEADER.len())
        != Some(CALLER_FUNCTION_HEADER)
        || caller_bytes
            .get(PINNED_CALLER_BODY_SPAN.0..PINNED_CALLER_BODY_SPAN.1)
            .is_none()
        || caller_bytes.get(PINNED_CALLSITE_SPAN.0..PINNED_CALLSITE_SPAN.1)
            != Some(CALL_EXPRESSION.as_bytes())
    {
        return Err("pinned caller selector/span changed".into());
    }

    // Model pin is derived from trusted compiled bytes, then compared to the
    // actual source used by the test build before any symbolic input is made.
    let model_path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/support/safex_scalar_model.rs");
    let model_bytes = read_bounded(&model_path)?;
    if sha256_hex(MODEL_BYTES) != PINNED_MODEL_SOURCE_SHA256
        || model_bytes.as_slice() != MODEL_BYTES
    {
        return Err("private model source differs from compiled model pin".into());
    }

    let helper_bytes = get_snapshot_file(&snapshot, HELPER_PATH)?;
    let helper = std::str::from_utf8(helper_bytes).map_err(|_| "helper source is not UTF-8")?;
    let parsed =
        parse_rust_file(helper).map_err(|error| format!("helper parse refused: {error:?}"))?;
    let functions = parsed
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Function(function) if function.name == "scalar_range_relation" => Some(function),
            _ => None,
        })
        .collect::<Vec<_>>();
    if functions.len() != 1 {
        return Err("expected exactly one scalar_range_relation selector".into());
    }
    let function = functions[0];
    if function.vis != Visibility::PublicSuper
        || function.is_unsafe
        || !function.const_generics.is_empty()
        || function.params.len() != 3
        || function.params[0].name != "value"
        || function.params[0].ty != RustType::U32
        || function.params[1].name != "start"
        || function.params[1].ty != RustType::U32
        || function.params[2].name != "end"
        || function.params[2].ty != RustType::U32
        || function.return_type != Some(RustType::U8)
    {
        return Err("helper signature/visibility is outside registered profile".into());
    }
    if !scalar_ast_matches(function) {
        return Err("helper AST differs from registered scalar relation profile".into());
    }
    let function_span = (function.span.start, function.span.end);
    let body_span = (function.body.span.start, function.body.span.end);
    if function_span != PINNED_HELPER_FN_AST_SPAN || body_span != PINNED_HELPER_BODY_AST_SPAN {
        return Err("helper parser AST spans differ from registered selector".into());
    }
    let source_bytes = helper.as_bytes();
    let fn_slice = source_bytes
        .get(function.span.start..function.span.end)
        .ok_or("helper function span is outside source")?;
    let _body_slice = source_bytes
        .get(function.body.span.start..function.body.span.end)
        .ok_or("helper body span is outside source")?;
    let wir = lower_function(function, &[])
        .map_err(|error| format!("helper lowering refused: {error:?}"))?;
    if wir.params.len() != 3
        || wir.params.iter().any(|(_, ty, _)| *ty != WirType::U32)
        || wir.return_type != WirType::U8
    {
        return Err("lowered WIR signature differs from registered profile".into());
    }

    let module_declaration_digest = sha256(
        module_bytes
            .get(PINNED_MODULE_DECLARATION_SPAN.0..PINNED_MODULE_DECLARATION_SPAN.1)
            .ok_or("pinned module declaration span outside source")?,
    );
    let module_declaration_span = PINNED_MODULE_DECLARATION_SPAN;
    let caller_span = PINNED_CALLER_BODY_SPAN;
    let caller_body = caller_bytes
        .get(caller_span.0..caller_span.1)
        .ok_or("pinned caller body span outside source")?;
    let call_span = PINNED_CALLSITE_SPAN;

    let helper_digest = sha256(helper_bytes);
    let helper_slice_digest = sha256(fn_slice);
    let wir_debug = format!("{wir:#?}");
    Ok(SelectedSource {
        frame_digest: sha256(frame),
        helper_digest,
        function_span,
        body_span,
        module_declaration_digest,
        module_declaration_span,
        caller_function_span: caller_span,
        caller_body_digest: sha256(caller_body),
        caller_callsite_span: call_span,
        caller_callsite_digest: sha256(
            caller_bytes
                .get(PINNED_CALLSITE_SPAN.0..PINNED_CALLSITE_SPAN.1)
                .ok_or("pinned callsite span outside source")?,
        ),
        helper_slice_digest,
        wir: wir.clone(),
        wir_digest: sha256(wir_debug.as_bytes()),
    })
}

fn validate_and_lower(frame: &[u8]) -> Result<SelectedSource, String> {
    validate_and_lower_from_root(frame, &source_root())
}

fn proof_config() -> SymbolicConfig {
    SymbolicConfig {
        max_steps: 1_000,
        max_paths: 16,
        unroll_bound: 16,
        max_memory_bytes: 1_024,
        solver_conflict_budget: Some(200_000),
    }
}

fn symbolic_args(prover: &mut Prover) -> Vec<SymVal> {
    vec![
        SymVal::Bits(prover.executor.create_input_bits("value", 32)),
        SymVal::Bits(prover.executor.create_input_bits("start", 32)),
        SymVal::Bits(prover.executor.create_input_bits("end", 32)),
    ]
}

fn reconstruct_expected(
    selected: &SelectedSource,
) -> Result<(String, EquivalenceMiterKind), String> {
    let mut prover = Prover::with_config(proof_config());
    let args = symbolic_args(&mut prover);
    let result = prover.build_expected_equivalence_obligation(
        &selected.wir,
        args,
        SymMemory::new(),
        |aig: &mut Aig, args, _memory| scalar_model::scalar_range_model(aig, args),
    );
    match result {
        ExpectedObligationResult::Built(expected)
            if expected.miter_kind == EquivalenceMiterKind::BitBlasted =>
        {
            Ok((expected.dimacs, expected.miter_kind))
        }
        ExpectedObligationResult::Built(_) => Err("receipt requires a bit-blasted miter".into()),
        ExpectedObligationResult::Unknown(reason) => {
            Err(format!("expected obligation unknown: {reason}"))
        }
    }
}

fn produce_artifact(selected: &SelectedSource) -> Result<EquivalenceProofArtifact, String> {
    let mut prover = Prover::with_config(proof_config());
    let args = symbolic_args(&mut prover);
    let result = prover.prove_equivalence_with_artifact(
        &selected.wir,
        args,
        SymMemory::new(),
        |aig: &mut Aig, args, _memory| scalar_model::scalar_range_model(aig, args),
    );
    match result {
        EquivalenceProofResult::Proved(artifact)
            if artifact.miter_kind == EquivalenceMiterKind::BitBlasted =>
        {
            Ok(artifact)
        }
        EquivalenceProofResult::Proved(_) => Err("producer returned non-bit-blasted proof".into()),
        EquivalenceProofResult::Falsified { counterexample } => Err(format!(
            "registered model was falsified: {counterexample:?}"
        )),
        EquivalenceProofResult::Unknown(reason) => Err(format!("proof producer unknown: {reason}")),
    }
}

fn receipt_identity(receipt: &Receipt) -> [u8; 32] {
    let span_fields = format!(
        "{}:{}:{}:{}",
        receipt.function_span.0, receipt.function_span.1, receipt.body_span.0, receipt.body_span.1
    );
    let miter = format!("{:?}", receipt.miter_kind);
    hash_fields(&[
        receipt.schema.as_bytes(),
        receipt.claim_id.as_bytes(),
        CLAIM_STATEMENT.as_bytes(),
        receipt.profile_id.as_bytes(),
        receipt.model_id.as_bytes(),
        receipt.model_version.as_bytes(),
        receipt.source_to_wir_semantics.as_bytes(),
        receipt.linked_production_reachability.as_bytes(),
        receipt.kernel_name.as_bytes(),
        receipt.kernel_version.as_bytes(),
        receipt.kernel_result.as_bytes(),
        RECEIPT_LIMIT_PROFILE.as_bytes(),
        &receipt.frame_digest,
        HELPER_SOURCE_ID.as_bytes(),
        MODULE_PATH.as_bytes(),
        CALLER_PATH.as_bytes(),
        &receipt.helper_file_digest,
        b"scalar_range_relation(value:u32,start:u32,end:u32)->u8;pub(super)",
        span_fields.as_bytes(),
        &receipt.helper_slice_digest,
        &receipt.wir_digest,
        &receipt.module_declaration_digest,
        format!(
            "{}:{}",
            receipt.module_declaration_span.0, receipt.module_declaration_span.1
        )
        .as_bytes(),
        format!(
            "{}:{}",
            receipt.caller_function_span.0, receipt.caller_function_span.1
        )
        .as_bytes(),
        &receipt.caller_body_digest,
        format!(
            "{}:{}",
            receipt.caller_callsite_span.0, receipt.caller_callsite_span.1
        )
        .as_bytes(),
        &receipt.caller_callsite_digest,
        &receipt.model_source_digest,
        &receipt.expected_dimacs_digest,
        miter.as_bytes(),
        &receipt.obligation_identity,
        &receipt.artifact_digest,
    ])
}

fn build_receipt(frame: &[u8], artifact: &EquivalenceProofArtifact) -> Result<Receipt, String> {
    let selected = validate_and_lower(frame)?;
    let (expected_dimacs, miter_kind) = reconstruct_expected(&selected)?;
    verify_equivalence_artifact(&selected.wir, &expected_dimacs, miter_kind, artifact)
        .map_err(|error| format!("artifact verification failed: {error:?}"))?;
    let expected_model_digest = sha256(MODEL_BYTES);
    let artifact_digest = hash_fields(&[
        artifact.schema.as_bytes(),
        &artifact.obligation_identity,
        artifact.function_encoding.as_bytes(),
        artifact.dimacs.as_bytes(),
        artifact.drat.as_bytes(),
    ]);
    let mut receipt = Receipt {
        schema: "safex-source-bound-wir-receipt-v1",
        claim_id: CLAIM_ID,
        profile_id: PROFILE_ID,
        model_id: MODEL_ID,
        model_version: MODEL_VERSION,
        source_to_wir_semantics: "assumed",
        linked_production_reachability: "not_established",
        kernel_name: KERNEL_NAME,
        kernel_version: KERNEL_VERSION,
        kernel_result: "accepted",
        frame_digest: selected.frame_digest,
        helper_file_digest: selected.helper_digest,
        function_span: selected.function_span,
        body_span: selected.body_span,
        module_declaration_digest: selected.module_declaration_digest,
        module_declaration_span: selected.module_declaration_span,
        caller_function_span: selected.caller_function_span,
        caller_body_digest: selected.caller_body_digest,
        caller_callsite_span: selected.caller_callsite_span,
        caller_callsite_digest: selected.caller_callsite_digest,
        helper_slice_digest: selected.helper_slice_digest,
        wir_digest: selected.wir_digest,
        model_source_digest: expected_model_digest,
        expected_dimacs_digest: sha256(expected_dimacs.as_bytes()),
        miter_kind,
        obligation_identity: artifact.obligation_identity,
        artifact_digest,
        receipt_identity: [0; 32],
    };
    receipt.receipt_identity = receipt_identity(&receipt);
    Ok(receipt)
}

fn verify_receipt(
    frame: &[u8],
    expected_receipt: &Receipt,
    artifact: &EquivalenceProofArtifact,
) -> Result<(), String> {
    let reconstructed = build_receipt(frame, artifact)?;
    if &reconstructed != expected_receipt
        || receipt_identity(expected_receipt) != expected_receipt.receipt_identity
    {
        return Err("receipt identity or reconstructed evidence differs".into());
    }
    Ok(())
}

fn source_frame_from_root(root: &Path) -> Result<Vec<u8>, String> {
    Ok(frame_sources(&canonical_source_files_from(root)?))
}

fn source_frame() -> Vec<u8> {
    source_frame_from_root(&source_root()).expect("read canonical bounded source inventory")
}

struct ScratchSourceTree(PathBuf);

impl ScratchSourceTree {
    fn copy_of_current_sources() -> Self {
        use std::sync::atomic::{AtomicUsize, Ordering};

        static NEXT_ID: AtomicUsize = AtomicUsize::new(0);
        let base = std::fs::canonicalize(std::env::temp_dir()).unwrap();
        let root = loop {
            let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
            let candidate = base.join(format!(
                "safex-source-inventory-{}-{id}",
                std::process::id()
            ));
            match std::fs::create_dir(&candidate) {
                Ok(()) => break candidate,
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("create scratch source tree: {error}"),
            }
        };
        for (relative, bytes) in canonical_source_files().unwrap() {
            let path = root.join(relative);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, bytes).unwrap();
        }
        Self(root)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for ScratchSourceTree {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).unwrap();
    }
}

fn write_scratch_file(root: &Path, relative: &str) {
    let path = root.join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, b"fixture").unwrap();
}

fn frame_sources_in_order(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut frame = b"warrant-src-v1\0".to_vec();
    frame.extend_from_slice(&(files.len() as u64).to_le_bytes());
    for (path, contents) in files {
        frame.extend_from_slice(&(path.len() as u64).to_le_bytes());
        frame.extend_from_slice(path.as_bytes());
        frame.extend_from_slice(&(contents.len() as u64).to_le_bytes());
        frame.extend_from_slice(contents);
    }
    frame
}

#[test]
fn bounded_source_inventory_accepts_exact_pinned_tree_and_round_trips_frame() {
    let tree = ScratchSourceTree::copy_of_current_sources();
    let paths = validate_source_inventory(tree.path()).unwrap();
    assert_eq!(
        paths,
        PINNED_SOURCE_MANIFEST
            .iter()
            .map(|(path, _)| (*path).to_owned())
            .collect::<Vec<_>>()
    );
    let frame = source_frame_from_root(tree.path()).unwrap();
    assert!(frame.len() <= MAX_SOURCE_FRAME_BYTES);
    assert!(validate_and_lower_from_root(&frame, tree.path()).is_ok());
}

#[test]
fn added_missing_and_reordered_source_paths_fail_closed() {
    let added = ScratchSourceTree::copy_of_current_sources();
    let valid_frame = source_frame_from_root(added.path()).unwrap();
    let mut reordered = canonical_source_files_from(added.path()).unwrap();
    reordered.reverse();
    assert_eq!(
        validate_and_lower_from_root(&frame_sources_in_order(&reordered), added.path())
            .unwrap_err(),
        "source frame rejected: source frame paths are not strictly sorted and unique"
    );
    let mut duplicated = canonical_source_files_from(added.path()).unwrap();
    duplicated[7].0 = duplicated[0].0.clone();
    assert_eq!(
        validate_and_lower_from_root(&frame_sources_in_order(&duplicated), added.path())
            .unwrap_err(),
        "source frame rejected: source frame paths are not strictly sorted and unique"
    );

    write_scratch_file(added.path(), "extra.rs");
    let extra_error = "source inventory contains untrusted path: extra.rs";
    assert_eq!(
        canonical_source_files_from(added.path()).unwrap_err(),
        extra_error
    );
    assert_eq!(
        validate_and_lower_from_root(b"not a frame", added.path()).unwrap_err(),
        extra_error,
        "inventory admission must precede frame parsing"
    );

    let missing = ScratchSourceTree::copy_of_current_sources();
    std::fs::remove_file(missing.path().join("scalar.rs")).unwrap();
    assert_eq!(
        validate_source_inventory(missing.path()).unwrap_err(),
        "source inventory missing trusted path: scalar.rs"
    );
    assert_eq!(
        validate_and_lower_from_root(b"not a frame", missing.path()).unwrap_err(),
        "source inventory missing trusted path: scalar.rs",
        "missing paths must be rejected before frame parsing"
    );
    assert!(valid_frame.len() <= MAX_SOURCE_FRAME_BYTES);
}

#[cfg(unix)]
#[test]
fn source_inventory_rejects_root_file_and_directory_symlinks() {
    use std::os::unix::fs::symlink;

    let target = ScratchSourceTree::copy_of_current_sources();
    let root_alias = target.path().with_extension("root-link");
    symlink(target.path(), &root_alias).unwrap();
    assert_eq!(
        enumerate_source_paths(&root_alias).unwrap_err(),
        "source inventory root is a symlink"
    );
    std::fs::remove_file(&root_alias).unwrap();

    let file_link = ScratchSourceTree::copy_of_current_sources();
    symlink(
        file_link.path().join("scalar.rs"),
        file_link.path().join("alias.txt"),
    )
    .unwrap();
    assert!(enumerate_source_paths(file_link.path())
        .unwrap_err()
        .contains("source inventory symlink entry: alias.txt"));

    let directory_link = ScratchSourceTree::copy_of_current_sources();
    symlink(
        directory_link.path().join("checked"),
        directory_link.path().join("alias-dir"),
    )
    .unwrap();
    assert!(enumerate_source_paths(directory_link.path())
        .unwrap_err()
        .contains("source inventory symlink entry: alias-dir"));
}

#[test]
fn source_inventory_rejects_duplicate_noncanonical_and_missing_paths() {
    let mut seen = HashSet::new();
    let mut paths = Vec::new();
    record_rust_path("duplicate.rs".into(), &mut seen, &mut paths).unwrap();
    assert!(
        record_rust_path("duplicate.rs".into(), &mut seen, &mut paths)
            .unwrap_err()
            .contains("duplicate Rust path")
    );

    let tree = ScratchSourceTree::copy_of_current_sources();
    write_scratch_file(tree.path(), "bad name.rs");
    assert!(enumerate_source_paths(tree.path())
        .unwrap_err()
        .contains("noncanonical component"));
}

#[test]
fn source_inventory_rejects_directory_with_rust_source_suffix() {
    let tree = ScratchSourceTree::copy_of_current_sources();
    let rust_directory = tree.path().join("extra.rs");
    std::fs::create_dir(&rust_directory).unwrap();
    std::fs::write(rust_directory.join("ignored.txt"), b"not source").unwrap();
    assert_eq!(
        enumerate_source_paths(tree.path()).unwrap_err(),
        "source inventory has non-regular Rust path: extra.rs"
    );
}

#[test]
fn source_inventory_entry_depth_component_and_path_limits_are_bounded() {
    let exact_entries = ScratchSourceTree::copy_of_current_sources();
    // The pinned tree has nine directory entries: eight files and `checked/`.
    for index in 0..(MAX_SOURCE_INVENTORY_ENTRIES - 9) {
        write_scratch_file(exact_entries.path(), &format!("note-{index}.txt"));
    }
    assert!(enumerate_source_paths(exact_entries.path()).is_ok());
    write_scratch_file(
        exact_entries.path(),
        &format!("note-{}.txt", MAX_SOURCE_INVENTORY_ENTRIES - 9),
    );
    assert_eq!(
        enumerate_source_paths(exact_entries.path()).unwrap_err(),
        "source inventory entry limit exceeded"
    );

    let exact_depth = ScratchSourceTree::copy_of_current_sources();
    let nested = (1..=MAX_SOURCE_INVENTORY_DEPTH)
        .map(|depth| format!("d{depth}"))
        .collect::<Vec<_>>()
        .join("/");
    write_scratch_file(exact_depth.path(), &format!("{nested}/note.txt"));
    assert!(enumerate_source_paths(exact_depth.path()).is_ok());
    let over_depth = format!("{nested}/too-deep/note.txt");
    write_scratch_file(exact_depth.path(), &over_depth);
    assert_eq!(
        enumerate_source_paths(exact_depth.path()).unwrap_err(),
        "source inventory depth limit exceeded"
    );

    let exact_component = ScratchSourceTree::copy_of_current_sources();
    let component = "c".repeat(MAX_SOURCE_COMPONENT_BYTES);
    write_scratch_file(exact_component.path(), &component);
    assert!(enumerate_source_paths(exact_component.path()).is_ok());
    let over_component = "d".repeat(MAX_SOURCE_COMPONENT_BYTES + 1);
    write_scratch_file(exact_component.path(), &over_component);
    assert!(enumerate_source_paths(exact_component.path())
        .unwrap_err()
        .contains("noncanonical component"));

    let exact_path = ScratchSourceTree::copy_of_current_sources();
    let parent = "p".repeat(MAX_SOURCE_COMPONENT_BYTES);
    let filename = format!(
        "{}.rs",
        "f".repeat(MAX_SOURCE_RELATIVE_PATH_BYTES - parent.len() - 1 - 3)
    );
    assert_eq!(
        parent.len() + 1 + filename.len(),
        MAX_SOURCE_RELATIVE_PATH_BYTES
    );
    write_scratch_file(exact_path.path(), &format!("{parent}/{filename}"));
    assert!(enumerate_source_paths(exact_path.path()).is_ok());
    let over_filename = format!(
        "{}.rs",
        "g".repeat(MAX_SOURCE_RELATIVE_PATH_BYTES - parent.len() - 3)
    );
    assert_eq!(
        parent.len() + 1 + over_filename.len(),
        MAX_SOURCE_RELATIVE_PATH_BYTES + 1
    );
    write_scratch_file(exact_path.path(), &format!("{parent}/{over_filename}"));
    assert_eq!(
        enumerate_source_paths(exact_path.path()).unwrap_err(),
        "source inventory relative path limit exceeded"
    );
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn write_export_file(output: &Path, name: &str, contents: &[u8]) -> Result<(), String> {
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output.join(name))
        .map_err(|error| error.to_string())?;
    file.write_all(contents).map_err(|error| error.to_string())
}

fn write_export_files(output: &Path, files: &[(&str, &[u8])]) -> Result<(), String> {
    std::fs::create_dir(output).map_err(|error| error.to_string())?;
    for (name, contents) in files {
        write_export_file(output, name, contents)?;
    }
    let checksums = files
        .iter()
        .map(|(name, contents)| format!("{}  {name}\n", hex(&sha256(contents))))
        .collect::<String>();
    write_export_file(output, "SHA256SUMS", checksums.as_bytes())?;
    Ok(())
}

fn export_positive_evidence(
    frame: &[u8],
    selected: &SelectedSource,
    artifact: &EquivalenceProofArtifact,
    receipt: &Receipt,
) -> Result<(), String> {
    let Ok(output) = std::env::var("SAFEX_SOURCE_RECEIPT_OUT") else {
        return Ok(());
    };
    let output = Path::new(&output);
    let (expected_dimacs, miter_kind) = reconstruct_expected(selected)?;
    if expected_dimacs != artifact.dimacs || miter_kind != artifact.miter_kind {
        return Err("export expected CNF differs from the retained artifact".into());
    }
    let function_wir = format!("{:#?}\n", selected.wir);
    let report = format!(
        "schema={}\nclaim={}\nprofile={}\nmodel={}@{}\nsource_frame_sha256={}\nhelper_file_sha256={}\nhelper_span={:?}\nhelper_body_span={:?}\nhelper_wir_sha256={}\nmodel_source_sha256={}\nexpected_dimacs_sha256={}\nmiter={:?}\nobligation_identity={}\nartifact_sha256={}\nreceipt_identity={}\nkernel={}@{}\nkernel_result={}\nsource_to_wir_semantics={}\nlinked_production_reachability={}\n",
        receipt.schema,
        receipt.claim_id,
        receipt.profile_id,
        receipt.model_id,
        receipt.model_version,
        hex(&receipt.frame_digest),
        hex(&receipt.helper_file_digest),
        receipt.function_span,
        receipt.body_span,
        hex(&receipt.wir_digest),
        hex(&receipt.model_source_digest),
        hex(&receipt.expected_dimacs_digest),
        receipt.miter_kind,
        hex(&receipt.obligation_identity),
        hex(&receipt.artifact_digest),
        hex(&receipt.receipt_identity),
        receipt.kernel_name,
        receipt.kernel_version,
        receipt.kernel_result,
        receipt.source_to_wir_semantics,
        receipt.linked_production_reachability,
    );
    write_export_files(
        output,
        &[
            ("source-frame.bin", frame),
            ("model-source.rs", MODEL_BYTES),
            ("expected.dimacs", expected_dimacs.as_bytes()),
            ("artifact.dimacs", artifact.dimacs.as_bytes()),
            ("artifact.drat", artifact.drat.as_bytes()),
            ("function.wir.txt", function_wir.as_bytes()),
            (
                "artifact.function.txt",
                artifact.function_encoding.as_bytes(),
            ),
            ("receipt.txt", report.as_bytes()),
            (
                "kernel-result.txt",
                b"verify_equivalence_artifact returned Ok; DRAT kernel accepted retained proof\n",
            ),
        ],
    )
}

struct ScratchOutputRoot(PathBuf);

impl ScratchOutputRoot {
    fn new() -> Self {
        use std::sync::atomic::{AtomicUsize, Ordering};

        static NEXT_ID: AtomicUsize = AtomicUsize::new(0);
        let base = std::fs::canonicalize(std::env::temp_dir()).unwrap();
        loop {
            let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
            let candidate = base.join(format!("safex-receipt-export-{}-{id}", std::process::id()));
            match std::fs::create_dir(&candidate) {
                Ok(()) => return Self(candidate),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("create scratch export root: {error}"),
            }
        }
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for ScratchOutputRoot {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn positive_export_refuses_existing_directory_and_preserves_leaf() {
    let scratch = ScratchOutputRoot::new();
    let output = scratch.path().join("existing-output");
    std::fs::create_dir(&output).unwrap();
    let sentinel = output.join("source-frame.bin");
    std::fs::write(&sentinel, b"inert sentinel").unwrap();

    assert!(write_export_files(&output, &[("source-frame.bin", b"new proof bytes")]).is_err());
    assert_eq!(std::fs::read(sentinel).unwrap(), b"inert sentinel");
}

#[test]
fn positive_export_refuses_existing_file_root_without_changing_it() {
    let scratch = ScratchOutputRoot::new();
    let output = scratch.path().join("existing-file");
    std::fs::write(&output, b"inert root sentinel").unwrap();

    assert!(write_export_files(&output, &[("source-frame.bin", b"new proof bytes")]).is_err());
    assert_eq!(std::fs::read(output).unwrap(), b"inert root sentinel");
}

#[cfg(unix)]
#[test]
fn positive_export_refuses_symlink_root_and_preserves_victim() {
    use std::os::unix::fs::symlink;

    let scratch = ScratchOutputRoot::new();
    let victim = scratch.path().join("victim");
    std::fs::create_dir(&victim).unwrap();
    let sentinel = victim.join("source-frame.bin");
    std::fs::write(&sentinel, b"inert victim sentinel").unwrap();
    let output = scratch.path().join("symlink-output");
    symlink(&victim, &output).unwrap();

    assert!(write_export_files(&output, &[("source-frame.bin", b"new proof bytes")]).is_err());
    assert_eq!(std::fs::read(sentinel).unwrap(), b"inert victim sentinel");
}

#[cfg(unix)]
#[test]
fn positive_export_refuses_leaf_symlink_and_preserves_victim() {
    use std::os::unix::fs::symlink;

    let scratch = ScratchOutputRoot::new();
    let output = scratch.path().join("new-output");
    std::fs::create_dir(&output).unwrap();
    let victim = scratch.path().join("victim.bin");
    std::fs::write(&victim, b"inert victim sentinel").unwrap();
    symlink(&victim, output.join("source-frame.bin")).unwrap();

    assert!(write_export_file(&output, "source-frame.bin", b"new proof bytes").is_err());
    assert_eq!(std::fs::read(victim).unwrap(), b"inert victim sentinel");
}

#[cfg(unix)]
#[test]
fn positive_export_refuses_checksum_manifest_symlink_and_preserves_victim() {
    use std::os::unix::fs::symlink;

    let scratch = ScratchOutputRoot::new();
    let output = scratch.path().join("new-output");
    std::fs::create_dir(&output).unwrap();
    let victim = scratch.path().join("victim-checksums");
    std::fs::write(&victim, b"inert manifest sentinel").unwrap();
    symlink(&victim, output.join("SHA256SUMS")).unwrap();

    assert!(write_export_file(&output, "SHA256SUMS", b"new checksum manifest\n").is_err());
    assert_eq!(std::fs::read(victim).unwrap(), b"inert manifest sentinel");
}

fn resign_receipt(receipt: &mut Receipt) {
    receipt.receipt_identity = receipt_identity(receipt);
}

fn replace_source(files: &mut [(String, Vec<u8>)], path: &str, old: &str, new: &str) {
    let (_, contents) = files
        .iter_mut()
        .find(|(candidate, _)| candidate == path)
        .unwrap();
    let source = std::str::from_utf8(contents).unwrap();
    assert_eq!(source.matches(old).count(), 1);
    *contents = source.replacen(old, new, 1).into_bytes();
}

#[test]
fn scalar_classifier_receipt_reconstructs_and_replays_exact_obligation() {
    let files = canonical_source_files().unwrap();
    let frame = frame_sources(&files);
    assert!(frame.len() <= MAX_SOURCE_FRAME_BYTES);
    let selected = validate_and_lower(&frame).unwrap();
    assert_eq!(selected.function_span, PINNED_HELPER_FN_AST_SPAN);
    assert_eq!(selected.body_span, PINNED_HELPER_BODY_AST_SPAN);
    let artifact = produce_artifact(&selected).unwrap();
    let receipt = build_receipt(&frame, &artifact).unwrap();
    assert_eq!(receipt.claim_id, CLAIM_ID);
    assert_eq!(receipt.profile_id, PROFILE_ID);
    assert_eq!(receipt.model_id, MODEL_ID);
    assert_eq!(receipt.source_to_wir_semantics, "assumed");
    assert_eq!(receipt.linked_production_reachability, "not_established");
    assert_eq!(receipt.miter_kind, EquivalenceMiterKind::BitBlasted);
    assert_ne!(receipt.receipt_identity, [0; 32]);
    verify_receipt(&frame, &receipt, &artifact).unwrap();
    export_positive_evidence(&frame, &selected, &artifact, &receipt).unwrap();
    eprintln!(
        "scalar receipt: identity={:02x?} frame={:02x?} model={:02x?} obligation={:02x?}",
        receipt.receipt_identity,
        receipt.frame_digest,
        receipt.model_source_digest,
        receipt.obligation_identity
    );
}

#[test]
fn stale_source_claim_profile_or_certificate_mutations_fail_closed() {
    let frame = source_frame();
    let selected = validate_and_lower(&frame).unwrap();
    let artifact = produce_artifact(&selected).unwrap();
    let receipt = build_receipt(&frame, &artifact).unwrap();

    let mut changed_frame = frame.clone();
    let marker = CALL_EXPRESSION.as_bytes();
    let offset = changed_frame
        .windows(marker.len())
        .position(|window| window == marker)
        .unwrap();
    changed_frame[offset] ^= 1;
    assert_eq!(
        verify_receipt(&changed_frame, &receipt, &artifact).unwrap_err(),
        "trusted source pin changed: program.rs"
    );

    let mut changed_claim = receipt.clone();
    changed_claim.claim_id = "SFX-CLAIM-OTHER";
    resign_receipt(&mut changed_claim);
    assert_eq!(
        verify_receipt(&frame, &changed_claim, &artifact).unwrap_err(),
        "receipt identity or reconstructed evidence differs"
    );
    let mut changed_profile = receipt.clone();
    changed_profile.profile_id = "other-profile";
    resign_receipt(&mut changed_profile);
    assert_eq!(
        verify_receipt(&frame, &changed_profile, &artifact).unwrap_err(),
        "receipt identity or reconstructed evidence differs"
    );
    let mut changed_model_id = receipt.clone();
    changed_model_id.model_id = "unregistered-model";
    resign_receipt(&mut changed_model_id);
    assert_eq!(
        verify_receipt(&frame, &changed_model_id, &artifact).unwrap_err(),
        "receipt identity or reconstructed evidence differs"
    );
    let mut changed_model_version = receipt.clone();
    changed_model_version.model_version = "2";
    resign_receipt(&mut changed_model_version);
    assert_eq!(
        verify_receipt(&frame, &changed_model_version, &artifact).unwrap_err(),
        "receipt identity or reconstructed evidence differs"
    );
    let mut changed_span = receipt.clone();
    changed_span.body_span.0 += 1;
    resign_receipt(&mut changed_span);
    assert_eq!(
        verify_receipt(&frame, &changed_span, &artifact).unwrap_err(),
        "receipt identity or reconstructed evidence differs"
    );
    let mut changed_function_span = receipt.clone();
    changed_function_span.function_span.0 += 1;
    resign_receipt(&mut changed_function_span);
    assert_eq!(
        verify_receipt(&frame, &changed_function_span, &artifact).unwrap_err(),
        "receipt identity or reconstructed evidence differs"
    );
    let mut changed_model_pin = receipt.clone();
    changed_model_pin.model_source_digest[0] ^= 1;
    resign_receipt(&mut changed_model_pin);
    assert_eq!(
        verify_receipt(&frame, &changed_model_pin, &artifact).unwrap_err(),
        "receipt identity or reconstructed evidence differs"
    );
    let mut changed_callsite = receipt.clone();
    changed_callsite.caller_callsite_span.0 += 1;
    resign_receipt(&mut changed_callsite);
    assert_eq!(
        verify_receipt(&frame, &changed_callsite, &artifact).unwrap_err(),
        "receipt identity or reconstructed evidence differs"
    );
    let mut changed_expected = receipt.clone();
    changed_expected.expected_dimacs_digest[0] ^= 1;
    resign_receipt(&mut changed_expected);
    assert_eq!(
        verify_receipt(&frame, &changed_expected, &artifact).unwrap_err(),
        "receipt identity or reconstructed evidence differs"
    );
    let mut changed_kind = receipt.clone();
    changed_kind.miter_kind = EquivalenceMiterKind::StructurallyFalse;
    resign_receipt(&mut changed_kind);
    assert_eq!(
        verify_receipt(&frame, &changed_kind, &artifact).unwrap_err(),
        "receipt identity or reconstructed evidence differs"
    );

    let mut changed_artifact = artifact.clone();
    changed_artifact.drat.push_str("\n1 -1 0\n");
    // A semantically valid extra DRAT step can still be a valid proof, but it
    // cannot satisfy the identity in this retained receipt.
    assert_eq!(
        verify_receipt(&frame, &receipt, &changed_artifact).unwrap_err(),
        "receipt identity or reconstructed evidence differs"
    );
    let mut invalid_proof = artifact.clone();
    invalid_proof.drat = "not a DRAT proof".into();
    assert!(verify_receipt(&frame, &receipt, &invalid_proof)
        .unwrap_err()
        .starts_with("artifact verification failed:"));
    let mut missing_proof = artifact.clone();
    missing_proof.drat.clear();
    assert!(verify_receipt(&frame, &receipt, &missing_proof)
        .unwrap_err()
        .starts_with("artifact verification failed:"));
    let mut wrong_kind = artifact.clone();
    wrong_kind.miter_kind = EquivalenceMiterKind::StructurallyFalse;
    assert!(verify_receipt(&frame, &receipt, &wrong_kind)
        .unwrap_err()
        .starts_with("artifact verification failed:"));
    let mut changed_formula = artifact.clone();
    changed_formula.dimacs.push('\n');
    assert!(verify_receipt(&frame, &receipt, &changed_formula)
        .unwrap_err()
        .starts_with("artifact verification failed:"));
    let mut changed_function = artifact.clone();
    changed_function.function_encoding.push(' ');
    assert!(verify_receipt(&frame, &receipt, &changed_function)
        .unwrap_err()
        .starts_with("artifact verification failed:"));

    let mut files = canonical_source_files().unwrap();
    files[0].1.push(b'\n');
    let changed_unselected_file = frame_sources(&files);
    assert_eq!(
        verify_receipt(&changed_unselected_file, &receipt, &artifact).unwrap_err(),
        "trusted source pin changed: ast.rs"
    );
    assert_eq!(
        validate_and_lower(&vec![0; MAX_SOURCE_FRAME_BYTES + 1]).unwrap_err(),
        "source frame exceeds adopter quota"
    );
    files.remove(0);
    assert_eq!(
        validate_and_lower(&frame_sources(&files)).unwrap_err(),
        "source frame inventory differs from registered profile"
    );

    let mut too_large_file = canonical_source_files().unwrap();
    too_large_file[0].1 = vec![b'a'; MAX_SOURCE_FILE_BYTES + 1];
    assert_eq!(
        validate_and_lower(&frame_sources(&too_large_file)).unwrap_err(),
        "source file exceeds adopter quota: ast.rs"
    );
    let aggregate_over = canonical_source_files()
        .unwrap()
        .into_iter()
        .map(|(path, _)| (path, vec![b'a'; 65 * 1024]))
        .collect::<Vec<_>>();
    assert_eq!(
        validate_and_lower(&frame_sources(&aggregate_over)).unwrap_err(),
        "source inventory exceeds adopter aggregate quota"
    );
}

#[test]
fn every_pinned_source_file_rejects_a_byte_mutation_before_lowering() {
    let files = canonical_source_files().unwrap();
    assert_eq!(files.len(), PINNED_SOURCE_MANIFEST.len());
    for (index, (expected_path, _)) in PINNED_SOURCE_MANIFEST.iter().enumerate() {
        let mut candidate = files.clone();
        let (path, contents) = &mut candidate[index];
        assert_eq!(path, expected_path);
        let offset = contents
            .iter()
            .position(u8::is_ascii_alphabetic)
            .expect("every pinned Rust source contains an ASCII identifier");
        contents[offset] = if contents[offset] == b'A' { b'B' } else { b'A' };

        assert_eq!(
            validate_and_lower(&frame_sources(&candidate)).unwrap_err(),
            format!("trusted source pin changed: {expected_path}"),
            "a source mutation must be refused before parsing/lowering: {expected_path}"
        );
    }
}

#[test]
fn changed_helper_signature_and_caller_edge_are_rejected() {
    let frame = source_frame();
    for (needle, replacement) in [
        (
            "scalar_range_relation(value: u32, start: u32, end: u32)",
            "scalar_range_relation(value: u64, start: u32, end: u32)",
        ),
        ("if value < start {", "if value <= start {"),
    ] {
        let mut files = canonical_source_files().unwrap();
        replace_source(&mut files, HELPER_PATH, needle, replacement);
        let changed_frame = frame_sources(&files);
        assert_eq!(
            validate_and_lower(&changed_frame).unwrap_err(),
            "trusted source pin changed: scalar.rs"
        );
    }
    assert!(validate_and_lower(&frame).is_ok());

    for (path, old, new, reason) in [
        (
            MODULE_PATH,
            "\nmod scalar;\n",
            "\n// comment decoy: mod scalar;\n",
            "trusted source pin changed: lib.rs",
        ),
        (
            CALLER_PATH,
            CALL_EXPRESSION,
            "/* decoy expression: scalar_range_relation(u32::from(ch), u32::from(range.start), u32::from(range.end)) */",
            "trusted source pin changed: program.rs",
        ),
        (
            CALLER_PATH,
            "            meter.charge()?;\n            let mid",
            "            let mid",
            "trusted source pin changed: program.rs",
        ),
        (
            CALLER_PATH,
            "0 => high = mid",
            "0 => low = mid",
            "trusted source pin changed: program.rs",
        ),
    ] {
        let mut files = canonical_source_files().unwrap();
        replace_source(&mut files, path, old, new);
        let candidate_frame = frame_sources(&files);
        assert_eq!(validate_and_lower(&candidate_frame).unwrap_err(), reason);
    }

    let mut files = canonical_source_files().unwrap();
    let raw_string_decoy = format!("r#\"{CALL_EXPRESSION}\"#");
    replace_source(&mut files, CALLER_PATH, CALL_EXPRESSION, &raw_string_decoy);
    let candidate_frame = frame_sources(&files);
    assert_eq!(
        validate_and_lower(&candidate_frame).unwrap_err(),
        "trusted source pin changed: program.rs"
    );
}

#[test]
fn wrong_priority_and_exclusive_endpoint_models_are_not_receipts() {
    let frame = source_frame();
    let selected = validate_and_lower(&frame).unwrap();
    for mutant in [WrongModel::AboveFirst, WrongModel::ExclusiveEnd] {
        let mut prover = Prover::with_config(proof_config());
        let args = symbolic_args(&mut prover);
        let result = prover.prove_equivalence_with_artifact(
            &selected.wir,
            args,
            SymMemory::new(),
            |aig, args, _memory| mutant.build(aig, args),
        );
        assert!(matches!(result, EquivalenceProofResult::Falsified { .. }));
    }
}

#[derive(Clone, Copy)]
enum WrongModel {
    AboveFirst,
    ExclusiveEnd,
}

impl WrongModel {
    fn build(
        self,
        aig: &mut Aig,
        args: &[SymVal],
    ) -> Result<SymVal, coding_adventures_warrant_ir::sym::SymbolicError> {
        let value = args[0].to_bits()?;
        let start = args[1].to_bits()?;
        let end = args[2].to_bits()?;
        let below = bit_blaster::bv::ult(aig, &value, &start);
        let above = match self {
            Self::AboveFirst => bit_blaster::bv::ugt(aig, &value, &end),
            Self::ExclusiveEnd => bit_blaster::bv::uge(aig, &value, &end),
        };
        let (inside, upper) = match self {
            Self::AboveFirst => (!aig.or(below, above), above),
            Self::ExclusiveEnd => (!aig.or(below, above), aig.and(!below, above)),
        };
        let mut bits = vec![inside, upper];
        bits.resize(8, bit_blaster::aig::Edge::FALSE);
        Ok(SymVal::Bits(bit_blaster::bv::BitVec { bits }))
    }
}
