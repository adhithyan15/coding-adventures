//! Trusted, pinned application boundary for typed local definitions (VER35ah).
//!
//! This program analyzes one fixed input in an independently staged offline
//! root. It never runs that input. Local indices and kinds describe compiler
//! structure only: they establish neither effects nor an authenticated origin.
//!
//! VER35cw: separately pinned modular profile; compiled statement hooks still
//! require owning fixed controls and independent data admission before use.
#![feature(rustc_private)]

extern crate rustc_driver;
extern crate rustc_hir;
extern crate rustc_interface;
extern crate rustc_middle;
extern crate rustc_span;

mod statements;

use rustc_driver::{Callbacks, Compilation};
use rustc_hir::def::{CtorKind, CtorOf, DefKind, Namespace, Res};
use rustc_hir::{ItemKind, Node, UseKind};
use rustc_interface::interface::Compiler;
use rustc_middle::middle::resolve::{ModChild, Reexport};
use rustc_middle::mir::{Body, Operand, TerminatorKind};
use rustc_middle::ty::{self, TyCtxt};
use rustc_span::def_id::LOCAL_CRATE;
use rustc_span::source_map::FileLoader;
use rustc_span::{
    FileName, Pos, RemapPathScopeComponents, SourceFileHash, SourceFileHashAlgorithm,
};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const MAX_ROWS: u32 = 4096;
const MAX_BYTES: usize = 512 * 1024;

enum Refusal {
    Unsupported,
    MirUnsupported,
    DefinitionBudget,
    SourceUnsupported,
    SourceBudget,
    ExternUnsupported,
    ExternBudget,
    UseUnsupported,
    UseBudget,
    ModuleUnsupported,
    ModuleBudget,
    Premise,
}

#[derive(Clone, Copy)]
enum SourceContext {
    Fixture,
    CoreAlloc,
}

impl SourceContext {
    fn settings(self) -> (&'static str, &'static str, [&'static str; 2]) {
        match self {
            Self::Fixture => (
                "ver35_source_fixture",
                "fixed-fixture",
                ["/input/source-fixture.rs", "/input/source_module.rs"],
            ),
            Self::CoreAlloc => (
                "wasm_leb128",
                "core-alloc-v1",
                [
                    "/input/codec/src/lib.rs",
                    "/input/codec/src/capabilities.rs",
                ],
            ),
        }
    }
}

#[derive(Clone, Copy)]
enum ExternContext {
    Fixture,
    CoreAlloc,
}

impl ExternContext {
    fn settings(self) -> (&'static str, &'static str) {
        match self {
            Self::Fixture => ("ver35_definition_fixture", "fixed-fixture"),
            Self::CoreAlloc => ("wasm_leb128", "core-alloc-v1"),
        }
    }
}

#[derive(Clone, Copy)]
enum Output {
    Definitions,
    Mir,
    Callees,
    CalleeImports,
    Statements,
    Externs(ExternContext),
    Uses(ExternContext),
    Modules(ExternContext),
    Sources {
        context: SourceContext,
        wrong_hash: bool,
    },
}

// An exhaustive compiler enum match is deliberate. A future compiler variant
// must cause a build failure, never silently become a generic function row.
fn classify(kind: DefKind) -> Result<(&'static str, String), Refusal> {
    let mut payload = "{}".to_owned();
    let tag = match kind {
        DefKind::Mod => "module",
        DefKind::Struct => "struct",
        DefKind::Union => "union",
        DefKind::Enum => "enum",
        DefKind::Variant => "variant",
        DefKind::Trait => "trait",
        DefKind::TyAlias => "type_alias",
        DefKind::ForeignTy => "foreign_type",
        DefKind::TraitAlias => "trait_alias",
        DefKind::AssocTy => "associated_type",
        DefKind::TyParam => "type_parameter",
        DefKind::Fn => "function",
        DefKind::Const => "const",
        DefKind::ConstParam => "const_parameter",
        DefKind::Ctor(owner, form) => {
            let owner = match owner {
                CtorOf::Struct => "struct",
                CtorOf::Variant => "variant",
            };
            let form = match form {
                CtorKind::Fn => "function",
                CtorKind::Const => "constant",
            };
            payload = format!("{{\"form\":\"{form}\",\"owner\":\"{owner}\"}}");
            "constructor"
        }
        DefKind::AssocFn => "associated_function",
        DefKind::AssocConst => "associated_const",
        DefKind::ExternCrate => "extern_crate",
        DefKind::Use => "use",
        DefKind::ForeignMod => "foreign_module",
        DefKind::AnonConst => "anonymous_const",
        DefKind::OpaqueTy => "opaque_type",
        DefKind::Field => "field",
        DefKind::LifetimeParam => "lifetime_parameter",
        DefKind::GlobalAsm => "global_asm",
        DefKind::Impl { of_trait } => {
            payload = format!("{{\"trait_impl\":{of_trait}}}");
            "impl"
        }
        DefKind::Closure => "closure",
        DefKind::SyntheticCoroutineBody => "synthetic_coroutine_body",
        DefKind::Static { .. } | DefKind::Macro(_) | DefKind::TestBinderConstraints => {
            return Err(Refusal::Unsupported)
        }
    };
    Ok((tag, payload))
}

fn inventory(tcx: TyCtxt<'_>, crate_name: &'static str) -> Result<String, Refusal> {
    // All strings are closed ASCII constants; dynamic fields are bounded
    // integers/booleans only. No escaping, pretty names or debug output occurs.
    let mut output = String::from(concat!(
        "{\"capability_verdict\":\"not-evaluated\",",
        "\"compiler_commit\":\"0ef1bc386059596dada8fb65b50425aab2ea637a\",",
        "\"crate_name\":\""
    ));
    output.push_str(crate_name);
    output.push_str("\",\"definitions\":[");
    let mut count = 0_u32;
    for local in tcx.iter_local_def_id() {
        let index = local.local_def_index.as_u32();
        if count >= MAX_ROWS {
            return Err(Refusal::DefinitionBudget);
        }
        if index != count {
            return Err(Refusal::Premise);
        }
        let id = local.to_def_id();
        let (kind, payload) = classify(tcx.def_kind(id))?;
        // Basic definition-table access avoids span/body queries that may ICE
        // for incomplete anonymous constants. Parent shape is independently
        // checked again by the pure receiver; it is not semantic closure.
        let parent = tcx.def_key(id).parent.map(|index| index.as_u32());
        if index == 0 {
            if parent.is_some() || kind != "module" {
                return Err(Refusal::Premise);
            }
        } else if !parent.is_some_and(|parent| parent < index) {
            return Err(Refusal::Premise);
        }
        if count > 0 {
            output.push(',');
        }
        let parent = parent.map_or_else(|| "null".to_owned(), |parent| parent.to_string());
        write!(
            output,
            "{{\"index\":{index},\"kind\":\"{kind}\",\"parent\":{parent},\"payload\":{payload}}}"
        )
        .map_err(|_| Refusal::Premise)?;
        if output.len() > MAX_BYTES - 512 {
            return Err(Refusal::Premise);
        }
        count += 1;
    }
    if count == 0 {
        return Err(Refusal::Premise);
    }
    output.push_str(concat!(
        "],\"edition\":\"2021\",\"eligibility\":\"not-evaluated\",",
        "\"schema\":\"ver35-local-definitions-v1\",",
        "\"scope\":\"compiler-local-definitions-after-analysis\",",
        "\"semantic_completeness\":\"not-established\",",
        "\"target\":\"x86_64-unknown-linux-gnu\"}\n"
    ));
    if output.len() > MAX_BYTES {
        return Err(Refusal::Premise);
    }
    Ok(output)
}

// VER35ak: this is a deliberately partial typed projection. Counting statements
// is not analyzing them, and a FnDef operand does not resolve an executable
// instance, generic substitutions or dynamic trait dispatch.
fn callee<'tcx>(
    tcx: TyCtxt<'tcx>,
    body: &Body<'tcx>,
    operand: &Operand<'tcx>,
    crates: &mut BTreeMap<u32, u64>,
) -> Result<String, Refusal> {
    match *operand.ty(&body.local_decls, tcx).kind() {
        ty::FnDef(definition, _) => {
            let crate_index = definition.krate.as_u32();
            let index = definition.index.as_u32();
            if definition.is_local() {
                if !matches!(
                    tcx.def_kind(definition),
                    DefKind::Fn | DefKind::AssocFn | DefKind::Ctor(_, CtorKind::Fn)
                ) {
                    return Err(Refusal::MirUnsupported);
                }
            } else {
                crates.insert(crate_index, tcx.stable_crate_id(definition.krate).as_u64());
                if crates.len() > 1024 {
                    return Err(Refusal::Premise);
                }
            }
            Ok(format!("{{\"crate\":{crate_index},\"generic_arguments\":\"not-projected\",\"index\":{index},\"instance\":\"not-resolved\",\"kind\":\"definition\"}}"))
        }
        ty::FnPtr(..) => {
            Ok("{\"instance\":\"not-resolved\",\"kind\":\"function-pointer\"}".to_owned())
        }
        _ => Err(Refusal::MirUnsupported),
    }
}

fn numbers(values: &[u32]) -> String {
    let mut output = String::from("[");
    for (index, value) in values.iter().enumerate() {
        if index > 0 {
            output.push(',');
        }
        // Integer formatting into String is infallible; no arbitrary formatter
        // or source-supplied display implementation is invoked.
        write!(output, "{value}").expect("fixed integer format failed");
    }
    output.push(']');
    output
}

fn project_body<'tcx>(
    tcx: TyCtxt<'tcx>,
    body: &Body<'tcx>,
    owner: u32,
    crates: &mut BTreeMap<u32, u64>,
    statements: &mut usize,
) -> Result<String, Refusal> {
    if body.tainted_by_errors.is_some()
        || body.basic_blocks.is_empty()
        || body.basic_blocks.len() > 2048
    {
        return Err(Refusal::Premise);
    }
    let mut output = String::from("{\"blocks\":[");
    for (index, block) in body.basic_blocks.iter_enumerated() {
        *statements += block.statements.len();
        if *statements > 65536 {
            return Err(Refusal::Premise);
        }
        let terminator = block.terminator();
        let mut operand = "null".to_owned();
        let tag = match &terminator.kind {
            TerminatorKind::Goto { .. } => "goto",
            TerminatorKind::SwitchInt { .. } => "switch-int",
            TerminatorKind::UnwindResume => "unwind-resume",
            TerminatorKind::UnwindTerminate(_) => "unwind-terminate",
            TerminatorKind::Return => "return",
            TerminatorKind::Unreachable => "unreachable",
            TerminatorKind::Drop { .. } => "drop",
            TerminatorKind::Call { func, .. } => {
                operand = callee(tcx, body, func, crates)?;
                "call"
            }
            TerminatorKind::TailCall { func, .. } => {
                operand = callee(tcx, body, func, crates)?;
                "tail-call"
            }
            TerminatorKind::Assert { .. } => "assert",
            TerminatorKind::Yield { .. }
            | TerminatorKind::CoroutineDrop
            | TerminatorKind::FalseEdge { .. }
            | TerminatorKind::FalseUnwind { .. }
            | TerminatorKind::InlineAsm { .. } => return Err(Refusal::MirUnsupported),
        };
        let mut successors = Vec::new();
        for target in terminator.successors() {
            if successors.len() >= 256 || target.as_usize() >= body.basic_blocks.len() {
                return Err(Refusal::Premise);
            }
            successors.push(target.as_u32());
        }
        let number = index.as_u32();
        let count = block.statements.len();
        if number > 0 {
            output.push(',');
        }
        write!(output, "{{\"callee\":{operand},\"index\":{number},\"statement_count\":{count},\"successors\":{},\"terminator\":\"{tag}\"}}", numbers(&successors))
            .map_err(|_| Refusal::Premise)?;
        if output.len() > MAX_BYTES {
            return Err(Refusal::Premise);
        }
    }
    write!(output, "],\"owner\":{owner}}}").map_err(|_| Refusal::Premise)?;
    Ok(output)
}

fn mir_projection(tcx: TyCtxt<'_>, crate_name: &'static str) -> Result<String, Refusal> {
    let keys = tcx.mir_keys(());
    if keys.len() > MAX_ROWS as usize {
        return Err(Refusal::DefinitionBudget);
    }
    let mut keys: Vec<_> = keys.iter().copied().collect();
    keys.sort_by_key(|key| key.local_def_index.as_u32());
    let mut bodies = String::from("[");
    let (mut owners, mut crates) = (BTreeSet::new(), BTreeMap::new());
    let (mut unprojected, mut unavailable) = (Vec::new(), Vec::new());
    let (mut block_count, mut statements) = (0_usize, 0_usize);
    for key in keys {
        let index = key.local_def_index.as_u32();
        if !matches!(tcx.def_kind(key), DefKind::Fn | DefKind::AssocFn) {
            unprojected.push(index);
            continue;
        }
        // Ordinary constants/constructors/closures never reach this query.
        // Earlier stealable MIR is deliberately not borrowed after analysis.
        let body = tcx.optimized_mir(key.to_def_id());
        block_count += body.basic_blocks.len();
        if block_count > 2048 {
            return Err(Refusal::Premise);
        }
        let record = project_body(tcx, body, index, &mut crates, &mut statements)?;
        if !owners.is_empty() {
            bodies.push(',');
        }
        bodies.push_str(&record);
        if bodies.len() > MAX_BYTES {
            return Err(Refusal::Premise);
        }
        owners.insert(index);
    }
    bodies.push(']');
    // All selected MIR queries precede the final definition snapshot. New
    // synthetic definitions cannot disappear behind a smaller earlier count.
    let mut functions = BTreeSet::new();
    for local in tcx.iter_local_def_id() {
        if matches!(tcx.def_kind(local), DefKind::Fn | DefKind::AssocFn) {
            let index = local.local_def_index.as_u32();
            functions.insert(index);
            if !owners.contains(&index) {
                unavailable.push(index);
            }
        }
    }
    if !owners.is_subset(&functions) {
        return Err(Refusal::Premise);
    }
    let nested = inventory(tcx, crate_name)?;
    let nested = nested.strip_suffix('\n').ok_or(Refusal::Premise)?;
    let mut external = String::from("[");
    for (position, (index, stable)) in crates.iter().enumerate() {
        if position > 0 {
            external.push(',');
        }
        write!(
            external,
            "{{\"index\":{index},\"stable_crate_id\":\"{stable:016x}\"}}"
        )
        .map_err(|_| Refusal::Premise)?;
    }
    external.push(']');
    let output = format!(concat!(
        "{{\"bodies\":{bodies},\"capability_verdict\":\"not-evaluated\",",
        "\"compiler_commit\":\"0ef1bc386059596dada8fb65b50425aab2ea637a\",",
        "\"crate_name\":\"{crate_name}\",\"edition\":\"2021\",\"eligibility\":\"not-evaluated\",",
        "\"external_crates\":{external},\"inventory\":{nested},\"mir_phase\":\"optimized-mir\",",
        "\"optimization\":\"opt-level-0\",\"panic\":\"abort\",\"schema\":\"ver35-function-mir-projection-v1\",",
        "\"scope\":\"local-function-and-associated-function-terminators\",\"semantic_completeness\":\"not-established\",",
        "\"target\":\"x86_64-unknown-linux-gnu\",\"unavailable_functions\":{},\"unprojected_mir_keys\":{}}}\n"
    ), numbers(&unavailable), numbers(&unprojected), bodies=bodies, crate_name=crate_name, external=external, nested=nested);
    if output.len() > MAX_BYTES {
        return Err(Refusal::Premise);
    }
    Ok(output)
}

// VER35cj: compiler definition hashes are structural labels, never source or
// effect authentication. Freeze the same initial MIR keys before the existing
// projection's queries; late synthetic definitions must not add catalog rows
// absent from that nested snapshot. FnPtr and all other unknowns stay nested.
fn mir_callee_projection(tcx: TyCtxt<'_>, crate_name: &'static str) -> Result<String, Refusal> {
    let mut keys: Vec<_> = tcx.mir_keys(()).iter().copied().collect();
    if keys.len() > MAX_ROWS as usize {
        return Err(Refusal::DefinitionBudget);
    }
    keys.sort_by_key(|key| key.local_def_index.as_u32());
    let nested = mir_projection(tcx, crate_name)?;
    let nested = nested.strip_suffix('\n').ok_or(Refusal::Premise)?;
    let mut rows: BTreeMap<(u32, u32), (&'static str, u64, u64)> = BTreeMap::new();
    let mut stable_crates = BTreeMap::new();
    let mut local_hashes = BTreeMap::new();
    let (mut blocks, mut statements) = (0_usize, 0_usize);
    for key in keys {
        if !matches!(tcx.def_kind(key), DefKind::Fn | DefKind::AssocFn) {
            continue;
        }
        let body = tcx.optimized_mir(key.to_def_id());
        blocks = blocks
            .checked_add(body.basic_blocks.len())
            .ok_or(Refusal::Premise)?;
        if body.tainted_by_errors.is_some() || body.basic_blocks.is_empty() || blocks > 2048 {
            return Err(Refusal::Premise);
        }
        for block in body.basic_blocks.iter() {
            statements = statements
                .checked_add(block.statements.len())
                .ok_or(Refusal::Premise)?;
            if statements > 65536 {
                return Err(Refusal::Premise);
            }
            let operand = match &block.terminator().kind {
                TerminatorKind::Call { func, .. } | TerminatorKind::TailCall { func, .. } => func,
                TerminatorKind::Goto { .. }
                | TerminatorKind::SwitchInt { .. }
                | TerminatorKind::UnwindResume
                | TerminatorKind::UnwindTerminate(_)
                | TerminatorKind::Return
                | TerminatorKind::Unreachable
                | TerminatorKind::Drop { .. }
                | TerminatorKind::Assert { .. } => continue,
                TerminatorKind::Yield { .. }
                | TerminatorKind::CoroutineDrop
                | TerminatorKind::FalseEdge { .. }
                | TerminatorKind::FalseUnwind { .. }
                | TerminatorKind::InlineAsm { .. } => return Err(Refusal::MirUnsupported),
            };
            let definition = match *operand.ty(&body.local_decls, tcx).kind() {
                ty::FnDef(definition, _) if !definition.is_local() => definition,
                ty::FnDef(..) | ty::FnPtr(..) => continue,
                _ => return Err(Refusal::MirUnsupported),
            };
            let kind = match tcx.def_kind(definition) {
                DefKind::Fn => "function",
                DefKind::AssocFn => "associated_function",
                DefKind::Ctor(_, CtorKind::Fn) => "function_constructor",
                _ => return Err(Refusal::MirUnsupported),
            };
            let key = (definition.krate.as_u32(), definition.index.as_u32());
            let hash = tcx.def_path_hash(definition);
            let stable = hash.stable_crate_id().as_u64();
            let local = hash.local_hash().as_u64();
            if stable != tcx.stable_crate_id(definition.krate).as_u64() {
                return Err(Refusal::Premise);
            }
            if let Some(previous) = stable_crates.insert(stable, key.0) {
                if previous != key.0 {
                    return Err(Refusal::Premise);
                }
            }
            if let Some(previous) = local_hashes.insert((key.0, local), key.1) {
                if previous != key.1 {
                    return Err(Refusal::Premise);
                }
            }
            if let Some(previous) = rows.insert(key, (kind, stable, local)) {
                if previous != (kind, stable, local) {
                    return Err(Refusal::Premise);
                }
            }
            if rows.len() > 2048 || stable_crates.len() > 1024 {
                return Err(Refusal::Premise);
            }
        }
    }
    let mut definitions = String::from("[");
    for (position, ((krate, index), (kind, stable, local))) in rows.iter().enumerate() {
        if position > 0 {
            definitions.push(',');
        }
        write!(definitions, "{{\"crate\":{krate},\"definition_kind\":\"{kind}\",\"index\":{index},\"local_path_hash\":\"{local:016x}\",\"stable_crate_id\":\"{stable:016x}\"}}")
            .map_err(|_| Refusal::Premise)?;
        if definitions.len() > MAX_BYTES {
            return Err(Refusal::Premise);
        }
    }
    definitions.push(']');
    let output = format!(concat!(
        "{{\"capability_verdict\":\"not-evaluated\",",
        "\"compiler_commit\":\"0ef1bc386059596dada8fb65b50425aab2ea637a\",\"crate_name\":\"{crate_name}\",",
        "\"definitions\":{definitions},\"edition\":\"2021\",\"eligibility\":\"not-evaluated\",",
        "\"mir\":{nested},\"mir_phase\":\"optimized-mir\",\"optimization\":\"opt-level-0\",\"panic\":\"abort\",",
        "\"schema\":\"ver35-mir-external-definitions-v1\",\"scope\":\"projected-nonlocal-fndef-identities\",",
        "\"semantic_completeness\":\"not-established\",\"target\":\"x86_64-unknown-linux-gnu\"}}\n"
    ), crate_name=crate_name, definitions=definitions, nested=nested);
    if output.len() > MAX_BYTES {
        return Err(Refusal::Premise);
    }
    Ok(output)
}

// VER35cp: both unchanged nested packets originate from this one TyCtxt.
// The pure receiver still refuses unequal inventories or referenced crate
// identities; a shared-context marker is not source or effect authentication.
fn callee_import_context(tcx: TyCtxt<'_>, crate_name: &'static str) -> Result<String, Refusal> {
    let callees = mir_callee_projection(tcx, crate_name)?;
    let imports = extern_projection(tcx, ExternContext::CoreAlloc)?;
    let callees = callees.strip_suffix('\n').ok_or(Refusal::Premise)?;
    let imports = imports.strip_suffix('\n').ok_or(Refusal::Premise)?;
    let output = format!(concat!(
        "{{\"callees\":{callees},\"capability_verdict\":\"not-evaluated\",",
        "\"context_relation\":\"single-compiler-context-data\",\"eligibility\":\"not-evaluated\",",
        "\"extern_projection\":{imports},\"profile\":\"core-alloc-v1\",",
        "\"schema\":\"ver35-callee-import-context-v1\",\"scope\":\"single-context-callee-import-data\",",
        "\"semantic_completeness\":\"not-established\"}}\n"
    ), callees=callees, imports=imports);
    if output.len() > MAX_BYTES {
        return Err(Refusal::Premise);
    }
    Ok(output)
}

struct LocalSourceRow {
    index: u32,
    raw_length: u32,
    raw_hash: String,
    normalized_length: u32,
    normalized_hash: String,
}

fn sha256_text(hash: SourceFileHash) -> Result<String, Refusal> {
    if hash.kind != SourceFileHashAlgorithm::Sha256 {
        return Err(Refusal::SourceUnsupported);
    }
    let encoded = hash.to_string();
    let hex = encoded.strip_prefix("sha256=").ok_or(Refusal::Premise)?;
    if hex.len() != 64
        || !hex
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err(Refusal::Premise);
    }
    Ok(hex.to_owned())
}

fn source_snapshot(tcx: TyCtxt<'_>, context: SourceContext) -> Result<String, Refusal> {
    // This is one SourceMap snapshot, not an audit of every loader/binary read.
    // Imported/virtual slots retain their identities as explicitly unprojected.
    const MAX_SOURCE: u32 = 8 * 1024 * 1024;
    let (crate_name, profile, paths) = context.settings();
    let sources = tcx.sess.source_map().files();
    if sources.len() > MAX_ROWS as usize {
        return Err(Refusal::SourceBudget);
    }
    let mut local = BTreeMap::new();
    let mut imported = Vec::new();
    let mut virtuals = Vec::new();
    for (index, source) in sources.iter().enumerate() {
        let index = u32::try_from(index).map_err(|_| Refusal::SourceBudget)?;
        if source.cnum != LOCAL_CRATE {
            imported.push(index);
            continue;
        }
        let path = match &source.name {
            FileName::Real(name) => match name.path(RemapPathScopeComponents::DIAGNOSTICS).to_str()
            {
                Some(path) if path == paths[0] => paths[0],
                Some(path) if path == paths[1] => paths[1],
                _ => return Err(Refusal::SourceUnsupported),
            },
            FileName::CfgSpec(_)
            | FileName::Anon(_)
            | FileName::MacroExpansion(_)
            | FileName::ProcMacroSourceCode(_)
            | FileName::CliCrateAttr(_)
            | FileName::Custom(_)
            | FileName::DocTest(..)
            | FileName::InlineAsm(_) => {
                virtuals.push(index);
                continue;
            }
        };
        if source.unnormalized_source_len > MAX_SOURCE {
            return Err(Refusal::SourceBudget);
        }
        let text = source.src.as_ref().ok_or(Refusal::SourceUnsupported)?;
        let normalized_length = source.normalized_source_len.to_u32();
        if text.len() != normalized_length as usize
            || normalized_length > source.unnormalized_source_len
        {
            return Err(Refusal::Premise);
        }
        let row = LocalSourceRow {
            index,
            raw_length: source.unnormalized_source_len,
            raw_hash: sha256_text(source.src_hash)?,
            normalized_length,
            normalized_hash: sha256_text(SourceFileHash::new_in_memory(
                SourceFileHashAlgorithm::Sha256,
                text.as_bytes(),
            ))?,
        };
        if local.insert(path, row).is_some() {
            return Err(Refusal::SourceUnsupported);
        }
    }
    if local.len() != 2 {
        return Err(Refusal::SourceUnsupported);
    }
    let mut rows = String::from("[");
    for (position, (path, row)) in local.iter().enumerate() {
        if position > 0 {
            rows.push(',');
        }
        // Paths are closed constants and hashes checked lowercase hex, so no
        // arbitrary string escaping or source text enters the wire record.
        write!(rows, concat!(
            "{{\"index\":{index},\"kind\":\"local-text\",\"normalized_length\":{normalized_length},",
            "\"normalized_sha256\":\"{normalized_hash}\",\"path\":\"{path}\",",
            "\"raw_length\":{raw_length},\"raw_sha256\":\"{raw_hash}\"}}"
        ), index=row.index, normalized_length=row.normalized_length, normalized_hash=row.normalized_hash,
           path=path, raw_length=row.raw_length, raw_hash=row.raw_hash).map_err(|_| Refusal::Premise)?;
    }
    rows.push(']');
    let output = format!(
        concat!(
        "{{\"capability_verdict\":\"not-evaluated\",",
        "\"compiler_commit\":\"0ef1bc386059596dada8fb65b50425aab2ea637a\",",
        "\"crate_name\":\"{crate_name}\",\"edition\":\"2021\",\"eligibility\":\"not-evaluated\",",
        "\"files\":{rows},\"hash_algorithm\":\"sha256\",\"normalization\":\"utf8-bom-crlf-v1\",",
        "\"optimization\":\"opt-level-0\",\"panic\":\"abort\",\"profile\":\"{profile}\",",
        "\"schema\":\"ver35-local-source-map-v1\",\"scope\":\"local-text-source-map-snapshot\",",
        "\"semantic_completeness\":\"not-established\",\"snapshot\":\"after-analysis\",",
        "\"target\":\"x86_64-unknown-linux-gnu\",\"unprojected_imported_indices\":{imported},",
        "\"unprojected_virtual_indices\":{virtuals}}}\n"
    ),
        rows = rows,
        crate_name = crate_name,
        profile = profile,
        imported = numbers(&imported),
        virtuals = numbers(&virtuals)
    );
    if output.len() > 64 * 1024 {
        return Err(Refusal::Premise);
    }
    Ok(output)
}

fn checked_identifier(value: &str) -> Result<String, Refusal> {
    if value.is_empty()
        || value.len() > 128
        || !(value.as_bytes()[0].is_ascii_alphabetic() || value.as_bytes()[0] == b'_')
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
    {
        return Err(Refusal::ExternUnsupported);
    }
    Ok(value.to_owned())
}

fn extern_projection(tcx: TyCtxt<'_>, context: ExternContext) -> Result<String, Refusal> {
    let (crate_name, profile) = context.settings();
    let mut declarations = Vec::new();
    for (count, local) in tcx.iter_local_def_id().enumerate() {
        if count >= MAX_ROWS as usize {
            return Err(Refusal::DefinitionBudget);
        }
        if tcx.def_kind(local) == DefKind::ExternCrate {
            declarations.push(local);
        }
    }
    declarations.sort_by_key(|local| local.local_def_index.as_u32());
    let mut bindings = String::from("[");
    for (position, local) in declarations.iter().copied().enumerate() {
        let Node::Item(item) = tcx.hir_node_by_def_id(local) else {
            return Err(Refusal::ExternUnsupported);
        };
        let ItemKind::ExternCrate(original, ident) = &item.kind else {
            return Err(Refusal::ExternUnsupported);
        };
        let declared = checked_identifier(&original.unwrap_or(ident.name).as_str())?;
        let alias = checked_identifier(&ident.name.as_str())?;
        let resolved = tcx.extern_mod_stmt_cnum(local);
        let (kind, number) = if declared == "self" {
            if resolved.is_some_and(|number| number != LOCAL_CRATE) {
                return Err(Refusal::ExternUnsupported);
            }
            ("local-self", Some(0_u32))
        } else {
            match resolved {
                Some(number) if number == LOCAL_CRATE => return Err(Refusal::ExternUnsupported),
                Some(number) => ("external", Some(number.as_u32())),
                None => ("unresolved", None),
            }
        };
        let number = number.map_or_else(|| "null".to_owned(), |number| number.to_string());
        if position > 0 {
            bindings.push(',');
        }
        // Only checked ASCII names, integers/null and closed tags are emitted.
        write!(bindings, "{{\"alias\":\"{alias}\",\"crate\":{number},\"declared_name\":\"{declared}\",\"definition\":{definition},\"kind\":\"{kind}\"}}",
               definition=local.local_def_index.as_u32()).map_err(|_| Refusal::Premise)?;
        if bindings.len() > MAX_BYTES {
            return Err(Refusal::Premise);
        }
    }
    bindings.push(']');
    // Collect after resolver queries. Loaded-but-unbound crates are retained;
    // their contents/effects and these64-bit IDs remain unauthenticated.
    let loaded = tcx.crates(());
    if loaded.len() > 1024 {
        return Err(Refusal::ExternBudget);
    }
    let mut crates = BTreeMap::new();
    let mut identities = BTreeSet::new();
    for number in loaded.iter().copied() {
        if number == LOCAL_CRATE {
            return Err(Refusal::ExternUnsupported);
        }
        let name = checked_identifier(&tcx.crate_name(number).as_str())?;
        let stable = tcx.stable_crate_id(number).as_u64();
        if !identities.insert(stable) || crates.insert(number.as_u32(), (name, stable)).is_some() {
            return Err(Refusal::ExternUnsupported);
        }
    }
    let mut external = String::from("[");
    for (position, (index, (name, stable))) in crates.iter().enumerate() {
        if position > 0 {
            external.push(',');
        }
        write!(
            external,
            "{{\"index\":{index},\"name\":\"{name}\",\"stable_crate_id\":\"{stable:016x}\"}}"
        )
        .map_err(|_| Refusal::Premise)?;
    }
    external.push(']');
    let nested = inventory(tcx, crate_name)?;
    let nested = nested.strip_suffix('\n').ok_or(Refusal::Premise)?;
    let output = format!(concat!(
        "{{\"bindings\":{bindings},\"capability_verdict\":\"not-evaluated\",",
        "\"compiler_commit\":\"0ef1bc386059596dada8fb65b50425aab2ea637a\",",
        "\"crate_name\":\"{crate_name}\",\"edition\":\"2021\",\"eligibility\":\"not-evaluated\",",
        "\"external_crates\":{external},\"inventory\":{nested},\"optimization\":\"opt-level-0\",",
        "\"panic\":\"abort\",\"profile\":\"{profile}\",\"schema\":\"ver35-resolved-extern-crates-v1\",",
        "\"scope\":\"resolved-local-extern-crate-declarations\",\"semantic_completeness\":\"not-established\",",
        "\"snapshot\":\"after-analysis\",\"target\":\"x86_64-unknown-linux-gnu\"}}\n"
    ), bindings=bindings, crate_name=crate_name, profile=profile, external=external, nested=nested);
    if output.len() > MAX_BYTES {
        return Err(Refusal::Premise);
    }
    Ok(output)
}

// Names and paths do not identify a target. Each namespace keeps the actual
// resolver result; a present non-definition result remains explicitly unknown.
fn use_resolution<Id>(resolution: Option<Res<Id>>) -> Result<String, Refusal> {
    let Some(resolution) = resolution else {
        return Ok(
            "{\"crate\":null,\"definition\":null,\"kind\":\"absent\",\"target_kind\":null}"
                .to_owned(),
        );
    };
    let Res::Def(kind, id) = resolution else {
        return Ok(
            "{\"crate\":null,\"definition\":null,\"kind\":\"unknown\",\"target_kind\":null}"
                .to_owned(),
        );
    };
    let target = match kind {
        DefKind::Static { .. } => "static",
        DefKind::Macro(_) => "macro",
        DefKind::TestBinderConstraints => "test_binder_constraints",
        kind => classify(kind)?.0,
    };
    let kind = if id.is_local() { "local" } else { "external" };
    Ok(format!("{{\"crate\":{number},\"definition\":{index},\"kind\":\"{kind}\",\"target_kind\":\"{target}\"}}",
               number=id.krate.as_u32(), index=id.index.as_u32()))
}

fn use_projection(tcx: TyCtxt<'_>, context: ExternContext) -> Result<String, Refusal> {
    let (crate_name, profile) = context.settings();
    let mut rows = String::from("[");
    let mut count = 0;
    for (total, local) in tcx.iter_local_def_id().enumerate() {
        if total >= MAX_ROWS as usize {
            return Err(Refusal::DefinitionBudget);
        }
        if tcx.def_kind(local) != DefKind::Use {
            continue;
        }
        if count >= 1024 {
            return Err(Refusal::UseBudget);
        }
        let tree = match tcx.hir_node_by_def_id(local) {
            Node::Item(item) => match &item.kind {
                ItemKind::Use(tree) => tree,
                _ => return Err(Refusal::UseUnsupported),
            },
            Node::NestedUseTree(tree) => tree,
            _ => return Err(Refusal::UseUnsupported),
        };
        let (kind, alias) = match tree.kind {
            UseKind::Single(ident) => {
                let alias = checked_identifier(&ident.name.as_str())
                    .map_err(|_| Refusal::UseUnsupported)?;
                ("single", format!("\"{alias}\""))
            }
            UseKind::Glob => ("glob", "null".to_owned()),
            UseKind::Nested { .. } => ("nested", "null".to_owned()),
        };
        // Explicit named fields avoid PerNS's value/type/macro iteration order.
        // JSON keys themselves are sorted macro/type/value for canonical bytes.
        let types = use_resolution(tree.prefix.res.type_ns)?;
        let values = use_resolution(tree.prefix.res.value_ns)?;
        let macros = use_resolution(tree.prefix.res.macro_ns)?;
        if count > 0 {
            rows.push(',');
        }
        write!(rows, "{{\"alias\":{alias},\"definition\":{index},\"kind\":\"{kind}\",\"namespaces\":{{\"macro\":{macros},\"type\":{types},\"value\":{values}}}}}",
               index=local.local_def_index.as_u32()).map_err(|_| Refusal::Premise)?;
        count += 1;
        if rows.len() > MAX_BYTES {
            return Err(Refusal::UseBudget);
        }
    }
    rows.push(']');
    // Collect complete loaded crate/inventory data only after resolution. The
    // nested snapshot scopes IDs; it does not authenticate the producer.
    let nested = extern_projection(tcx, context)?;
    let nested = nested.strip_suffix('\n').ok_or(Refusal::Premise)?;
    let output = format!(concat!(
        "{{\"capability_verdict\":\"not-evaluated\",",
        "\"compiler_commit\":\"0ef1bc386059596dada8fb65b50425aab2ea637a\",",
        "\"crate_name\":\"{crate_name}\",\"edition\":\"2021\",\"eligibility\":\"not-evaluated\",",
        "\"extern_projection\":{nested},\"optimization\":\"opt-level-0\",\"panic\":\"abort\",",
        "\"profile\":\"{profile}\",\"schema\":\"ver35-resolved-local-uses-v1\",",
        "\"scope\":\"resolved-local-use-prefixes\",\"semantic_completeness\":\"not-established\",",
        "\"snapshot\":\"after-analysis\",\"target\":\"x86_64-unknown-linux-gnu\",\"uses\":{rows}}}\n"
    ), crate_name=crate_name, nested=nested, profile=profile, rows=rows);
    if output.len() > MAX_BYTES {
        return Err(Refusal::UseBudget);
    }
    Ok(output)
}

struct ModuleBudget {
    bindings: usize,
    ambiguities: usize,
    bytes: usize,
}

fn module_binding(
    tcx: TyCtxt<'_>,
    child: &ModChild,
    budget: &mut ModuleBudget,
) -> Result<String, Refusal> {
    budget.bindings += 1;
    if budget.bindings > 1024 || child.reexport_chain.len() > 16 {
        return Err(Refusal::ModuleBudget);
    }
    let name =
        checked_identifier(&child.ident.name.as_str()).map_err(|_| Refusal::ModuleUnsupported)?;
    let namespace = match child.res.ns() {
        Some(Namespace::TypeNS) => "type",
        Some(Namespace::ValueNS) => "value",
        Some(Namespace::MacroNS) => "macro",
        None => "unknown",
    };
    let resolution = use_resolution(Some(child.res))?;
    let visibility = match child.vis {
        ty::Visibility::Public => "{\"kind\":\"public\",\"module\":null}".to_owned(),
        ty::Visibility::Restricted(module) => {
            let id = module.to_def_id();
            format!("{{\"kind\":\"restricted\",\"module\":{{\"crate\":{number},\"definition\":{index}}}}}",
                    number=id.krate.as_u32(), index=id.index.as_u32())
        }
    };
    let mut reexports = Vec::new();
    for export in &child.reexport_chain {
        let (kind, target) = match export {
            Reexport::Single(id) | Reexport::Glob(id) | Reexport::ExternCrate(id) => {
                let (tag, expected) = match export {
                    Reexport::Single(_) => ("single", DefKind::Use),
                    Reexport::Glob(_) => ("glob", DefKind::Use),
                    Reexport::ExternCrate(_) => ("extern-crate", DefKind::ExternCrate),
                    _ => return Err(Refusal::ModuleUnsupported),
                };
                let kind = tcx.def_kind(*id);
                if kind != expected {
                    return Err(Refusal::ModuleUnsupported);
                }
                let target = use_resolution(Some(Res::<rustc_hir::HirId>::Def(kind, *id)))?;
                (tag, target)
            }
            Reexport::MacroUse => ("macro-use", "null".to_owned()),
            Reexport::MacroExport => ("macro-export", "null".to_owned()),
        };
        reexports.push(format!("{{\"kind\":\"{kind}\",\"target\":{target}}}"));
    }
    let output = format!("{{\"name\":\"{name}\",\"namespace\":\"{namespace}\",\"reexports\":[{reexports}],\"resolution\":{resolution},\"visibility\":{visibility}}}",
                         reexports=reexports.join(","));
    budget.bytes += output.len();
    if budget.bytes > MAX_BYTES {
        return Err(Refusal::ModuleBudget);
    }
    Ok(output)
}

fn ordered_module_rows(mut rows: Vec<String>) -> Result<String, Refusal> {
    rows.sort();
    if rows.windows(2).any(|pair| pair[0] == pair[1]) {
        // Ident hygiene is not encoded. Never erase a collision by deduping.
        return Err(Refusal::ModuleUnsupported);
    }
    Ok(format!("[{}]", rows.join(",")))
}

fn module_projection(tcx: TyCtxt<'_>, context: ExternContext) -> Result<String, Refusal> {
    let (crate_name, profile) = context.settings();
    let tables = tcx.resolutions(());
    let mut budget = ModuleBudget {
        bindings: 0,
        ambiguities: 0,
        bytes: 0,
    };
    let mut modules = Vec::new();
    for (count, local) in tcx.iter_local_def_id().enumerate() {
        if count >= MAX_ROWS as usize {
            return Err(Refusal::DefinitionBudget);
        }
        if tcx.def_kind(local) != DefKind::Mod {
            continue;
        }
        if modules.len() >= 256 {
            return Err(Refusal::ModuleBudget);
        }
        let children = tables.module_children.get(&local);
        let ambiguities = tables.ambig_module_children.get(&local);
        let mut child_rows = Vec::new();
        let mut ambiguity_rows = Vec::new();
        if let Some(children) = children {
            for child in children {
                child_rows.push(module_binding(tcx, child, &mut budget)?);
            }
        }
        if let Some(ambiguities) = ambiguities {
            for ambiguity in ambiguities {
                budget.ambiguities += 1;
                if budget.ambiguities > 128 {
                    return Err(Refusal::ModuleBudget);
                }
                let main = module_binding(tcx, &ambiguity.main, &mut budget)?;
                let second = module_binding(tcx, &ambiguity.second, &mut budget)?;
                if main == second {
                    return Err(Refusal::ModuleUnsupported);
                }
                ambiguity_rows.push(format!("{{\"main\":{main},\"second\":{second}}}"));
            }
        }
        modules.push(format!("{{\"ambiguities\":{ambiguities},\"ambiguities_present\":{ambiguities_present},\"children\":{children},\"children_present\":{children_present},\"definition\":{index}}}",
            ambiguities=ordered_module_rows(ambiguity_rows)?, ambiguities_present=ambiguities.is_some(),
            children=ordered_module_rows(child_rows)?, children_present=children.is_some(), index=local.local_def_index.as_u32()));
    }
    // The nested use projection collects extern crates last. No IDs from an
    // independent compiler invocation are substituted for this snapshot.
    let nested = use_projection(tcx, context)?;
    let nested = nested.strip_suffix('\n').ok_or(Refusal::Premise)?;
    let output = format!(concat!(
        "{{\"capability_verdict\":\"not-evaluated\",",
        "\"compiler_commit\":\"0ef1bc386059596dada8fb65b50425aab2ea637a\",",
        "\"crate_name\":\"{crate_name}\",\"edition\":\"2021\",\"eligibility\":\"not-evaluated\",",
        "\"modules\":[{modules}],\"optimization\":\"opt-level-0\",\"panic\":\"abort\",",
        "\"profile\":\"{profile}\",\"schema\":\"ver35-resolver-local-modules-v1\",",
        "\"scope\":\"local-resolver-module-children\",\"semantic_completeness\":\"not-established\",",
        "\"snapshot\":\"after-analysis\",\"target\":\"x86_64-unknown-linux-gnu\",\"use_projection\":{nested}}}\n"
    ), crate_name=crate_name, modules=modules.join(","), profile=profile, nested=nested);
    if output.len() > MAX_BYTES {
        return Err(Refusal::ModuleBudget);
    }
    Ok(output)
}

struct Extractor {
    result: Option<Result<(), Refusal>>,
    crate_name: &'static str,
    output: Output,
}

impl Callbacks for Extractor {
    fn config(&mut self, config: &mut rustc_interface::interface::Config) {
        if let Output::Sources { wrong_hash, .. } = self.output {
            config.opts.unstable_opts.src_hash_algorithm = Some(if wrong_hash {
                SourceFileHashAlgorithm::Md5
            } else {
                SourceFileHashAlgorithm::Sha256
            });
        } else if matches!(
            self.output,
            Output::Externs(_)
                | Output::Uses(_)
                | Output::Modules(_)
                | Output::CalleeImports
                | Output::Statements
        ) {
            config.opts.unstable_opts.src_hash_algorithm = Some(SourceFileHashAlgorithm::Sha256);
        }
    }

    fn after_analysis<'tcx>(&mut self, _compiler: &Compiler, tcx: TyCtxt<'tcx>) -> Compilation {
        let (result, output) = match self.output {
            Output::Statements => (
                statements::projection(tcx, self.crate_name),
                "/out/mir-statements.json",
            ),
            Output::CalleeImports => (
                callee_import_context(tcx, self.crate_name),
                "/out/callee-context.json",
            ),
            Output::Callees => (
                mir_callee_projection(tcx, self.crate_name),
                "/out/mir-callees.json",
            ),
            Output::Mir => (
                mir_projection(tcx, self.crate_name),
                "/out/mir-projection.json",
            ),
            Output::Definitions => (inventory(tcx, self.crate_name), "/out/definitions.json"),
            Output::Externs(context) => (
                extern_projection(tcx, context),
                "/out/extern-projection.json",
            ),
            Output::Uses(context) => (use_projection(tcx, context), "/out/use-projection.json"),
            Output::Modules(context) => (
                module_projection(tcx, context),
                "/out/module-projection.json",
            ),
            Output::Sources { context, .. } => {
                (source_snapshot(tcx, context), "/out/source-map.json")
            }
        };
        self.result = Some(
            result.and_then(|record| std::fs::write(output, record).map_err(|_| Refusal::Premise)),
        );
        Compilation::Stop
    }
}

// The parser receives a finite map of already retained original strings.
// This boundary covers FileLoader only; sysroot/metadata/native-library I/O
// remains under the distinct trusted tool/support and runtime assumptions.
const MAX_LOADER_SOURCE: usize = 8 * 1024 * 1024;
const MAX_LOADER_REQUESTS: usize = 1024;
const MAX_LOADER_JOURNAL: usize = 256 * 1024;

#[derive(Clone)]
struct PreloadedText {
    path: &'static str,
    text: Arc<str>,
    sha256: String,
}

struct LoaderEvent {
    operation: &'static str,
    target: &'static str,
    result: &'static str,
}

#[derive(Default)]
struct LoaderState {
    events: Vec<LoaderEvent>,
    budget_exceeded: bool,
}

#[derive(Clone)]
struct PreloadedLoader {
    context: SourceContext,
    sources: [PreloadedText; 2],
    state: Arc<Mutex<LoaderState>>,
}

impl PreloadedLoader {
    fn for_context(context: SourceContext) -> Result<Self, ()> {
        let read = |path: &'static str| -> Result<PreloadedText, ()> {
            // Only these two owner-staged paths are opened, before parsing.
            // The metadata bound precedes allocation; take also bounds a
            // changing input even though the staged root is immutable.
            let file = std::fs::File::open(path).map_err(|_| ())?;
            let metadata = file.metadata().map_err(|_| ())?;
            if !metadata.is_file() || metadata.len() > MAX_LOADER_SOURCE as u64 {
                return Err(());
            }
            let mut text = String::new();
            file.take((MAX_LOADER_SOURCE + 1) as u64)
                .read_to_string(&mut text)
                .map_err(|_| ())?;
            if text.len() > MAX_LOADER_SOURCE {
                return Err(());
            }
            let sha256 = sha256_text(SourceFileHash::new_in_memory(
                SourceFileHashAlgorithm::Sha256,
                text.as_bytes(),
            ))
            .map_err(|_| ())?;
            Ok(PreloadedText {
                path,
                text: Arc::from(text),
                sha256,
            })
        };
        let (_, _, paths) = context.settings();
        Ok(Self {
            context,
            sources: [read(paths[0])?, read(paths[1])?],
            state: Arc::new(Mutex::new(LoaderState::default())),
        })
    }

    fn index(&self, path: &Path) -> Option<usize> {
        // Compare exact OS-string bytes: no path normalization, existence
        // query, canonicalization, filesystem lookup or real-loader fallback.
        self.sources
            .iter()
            .position(|source| path.as_os_str() == std::ffi::OsStr::new(source.path))
    }

    fn target(index: Option<usize>) -> &'static str {
        match index {
            Some(0) => "root",
            Some(1) => "module",
            _ => "other",
        }
    }

    fn record(
        &self,
        operation: &'static str,
        target: &'static str,
        result: &'static str,
    ) -> io::Result<()> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| io::Error::other("ver35 loader state refused"))?;
        if state.events.len() >= MAX_LOADER_REQUESTS {
            state.budget_exceeded = true;
            return Err(io::Error::other("ver35 loader request budget exceeded"));
        }
        state.events.push(LoaderEvent {
            operation,
            target,
            result,
        });
        Ok(())
    }

    fn journal(&self) -> Result<String, ()> {
        let state = self.state.lock().map_err(|_| ())?;
        let mut requests = String::from("[");
        for (index, event) in state.events.iter().enumerate() {
            if index > 0 {
                requests.push(',');
            }
            let (length, hash) = if event.operation == "text" && event.result == "served" {
                let source = match event.target {
                    "root" => &self.sources[0],
                    "module" => &self.sources[1],
                    _ => return Err(()),
                };
                (
                    source.text.len().to_string(),
                    format!("\"{}\"", source.sha256),
                )
            } else {
                ("null".to_owned(), "null".to_owned())
            };
            write!(requests, "{{\"index\":{index},\"length\":{length},\"operation\":\"{operation}\",\"result\":\"{result}\",\"sha256\":{hash},\"target\":\"{target}\"}}",
                   operation=event.operation, result=event.result, target=event.target).map_err(|_| ())?;
            if requests.len() > MAX_LOADER_JOURNAL {
                return Err(());
            }
        }
        requests.push(']');
        // Row order is independent of root/module request roles. The core
        // profile requires capabilities.rs before lib.rs in canonical data.
        let mut ordered = self.sources.iter().collect::<Vec<_>>();
        ordered.sort_by_key(|source| source.path);
        let sources = ordered
            .into_iter()
            .map(|source| {
                format!(
                    "{{\"length\":{length},\"path\":\"{path}\",\"sha256\":\"{hash}\"}}",
                    length = source.text.len(),
                    path = source.path,
                    hash = source.sha256,
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        // All tags/paths are closed ASCII and hashes are checked lowercase
        // hex. No requested filename, source or compiler prose is serialized.
        let (crate_name, profile, _) = self.context.settings();
        let output = format!(concat!(
            "{{\"binary_policy\":\"deny-all\",\"budget_exceeded\":{budget},",
            "\"capability_verdict\":\"not-evaluated\",\"compiler_commit\":\"0ef1bc386059596dada8fb65b50425aab2ea637a\",",
            "\"crate_name\":\"{crate_name}\",\"eligibility\":\"not-evaluated\",",
            "\"metadata_loader\":\"not-covered\",\"path_policy\":\"exact-preloaded-map-v1\",",
            "\"profile\":\"{profile}\",\"requests\":{requests},\"schema\":\"ver35-preloaded-source-loader-v1\",",
            "\"scope\":\"parser-file-loader-only\",\"semantic_completeness\":\"not-established\",",
            "\"snapshot\":\"after-run\",\"sources\":[{sources}],\"working_directory\":\"/\"}}\n"
        ), budget=state.budget_exceeded, requests=requests, sources=sources, crate_name=crate_name, profile=profile);
        if output.len() > MAX_LOADER_JOURNAL {
            return Err(());
        }
        Ok(output)
    }
}

impl FileLoader for PreloadedLoader {
    fn file_exists(&self, path: &Path) -> bool {
        let index = self.index(path);
        self.record(
            "exists",
            Self::target(index),
            if index.is_some() { "present" } else { "absent" },
        )
        .is_ok()
            && index.is_some()
    }

    fn read_file(&self, path: &Path) -> io::Result<String> {
        let index = self.index(path);
        self.record(
            "text",
            Self::target(index),
            if index.is_some() { "served" } else { "denied" },
        )?;
        match index {
            Some(index) => Ok(self.sources[index].text.to_string()),
            None => Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "ver35 parser text read denied",
            )),
        }
    }

    fn read_binary_file(&self, path: &Path) -> io::Result<Arc<[u8]>> {
        self.record("binary", Self::target(self.index(path)), "denied")?;
        Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "ver35 parser binary read denied",
        ))
    }

    fn current_directory(&self) -> io::Result<PathBuf> {
        self.record("cwd", "none", "fixed")?;
        Ok(PathBuf::from("/"))
    }
}

struct LoaderCallbacks {
    loader: PreloadedLoader,
    analyzed: bool,
}

impl Callbacks for LoaderCallbacks {
    fn config(&mut self, config: &mut rustc_interface::interface::Config) {
        config.file_loader = Some(Box::new(self.loader.clone()));
        config.opts.unstable_opts.src_hash_algorithm = Some(SourceFileHashAlgorithm::Sha256);
    }

    fn after_analysis<'tcx>(&mut self, _compiler: &Compiler, _tcx: TyCtxt<'tcx>) -> Compilation {
        self.analyzed = true;
        Compilation::Stop
    }
}

fn loader_refusal() -> std::process::ExitCode {
    eprintln!("ver35 source loader refused");
    std::process::ExitCode::from(11)
}

fn run_loader(context: SourceContext) -> std::process::ExitCode {
    let Ok(loader) = PreloadedLoader::for_context(context) else {
        return loader_refusal();
    };
    let mut callbacks = LoaderCallbacks {
        loader: loader.clone(),
        analyzed: false,
    };
    let (crate_name, _, paths) = context.settings();
    let arguments = compiler_arguments(crate_name, paths[0]);
    let status = rustc_driver::catch_with_exit_code(|| {
        rustc_driver::run_compiler(&arguments, &mut callbacks)
    });
    if status != std::process::ExitCode::SUCCESS && status != std::process::ExitCode::from(1) {
        return status;
    }
    if status == std::process::ExitCode::SUCCESS && !callbacks.analyzed {
        return loader_refusal();
    }
    let Ok(journal) = loader.journal() else {
        return loader_refusal();
    };
    if std::fs::write("/out/source-loader.json", journal).is_err() {
        return loader_refusal();
    }
    // Retain a journal after ordinary compiler refusal too. A crash or an
    // unrelated error cannot become an intended loader-denial observation.
    status
}

fn compiler_arguments(crate_name: &str, source: &str) -> Vec<String> {
    let crate_flag = format!("--crate-name={crate_name}");
    [
        "ver35-definition-driver",
        "--edition=2021",
        &crate_flag,
        "--crate-type=rlib",
        "--emit=metadata",
        "--sysroot=/opt/rust",
        "-Copt-level=0",
        "-Cdebuginfo=0",
        "-Cpanic=abort",
        "-Cmetadata=ver35_fixture",
        source,
        "-o",
        "/out/fixture.rmeta",
    ]
    .iter()
    .map(|argument| (*argument).to_owned())
    .collect()
}

fn main() -> std::process::ExitCode {
    // Inspect at most two mode arguments. Neither a path nor compiler flags
    // come from arguments: only the reviewed closed contexts exist (VER35ai/ak).
    let mut modes = std::env::args_os().skip(1);
    let mut json_diagnostics = false;
    let context = match (modes.next(), modes.next()) {
        (Some(mode), None) if mode == "loader-fixture" => {
            return run_loader(SourceContext::Fixture)
        }
        (Some(mode), None) if mode == "loader-installed" => {
            return run_loader(SourceContext::CoreAlloc)
        }
        (None, None) => Some((
            "ver35_definition_fixture",
            "/input/definition-fixture.rs",
            Output::Definitions,
        )),
        (Some(mode), None) if mode == "installed-codec" => Some((
            "wasm_leb128",
            "/input/codec/src/lib.rs",
            Output::Definitions,
        )),
        (Some(mode), None) if mode == "mir-fixture" => Some((
            "ver35_definition_fixture",
            "/input/mir-fixture.rs",
            Output::Mir,
        )),
        (Some(mode), None) if mode == "mir-fixture-json" => {
            json_diagnostics = true;
            Some((
                "ver35_definition_fixture",
                "/input/mir-fixture.rs",
                Output::Mir,
            ))
        }
        (Some(mode), None) if mode == "mir-callees-fixture" => {
            json_diagnostics = true;
            Some((
                "ver35_definition_fixture",
                "/input/mir-fixture.rs",
                Output::Callees,
            ))
        }
        (Some(mode), None)
            if mode == "statement-categories-fixture"
                || mode == "statement-categories-installed" =>
        {
            json_diagnostics = true;
            Some((
                "wasm_leb128",
                if mode == "statement-categories-fixture" {
                    "/input/mir-fixture.rs"
                } else {
                    "/input/codec/src/lib.rs"
                },
                Output::Statements,
            ))
        }
        (Some(mode), None)
            if mode == "callee-context-fixture" || mode == "callee-context-installed" =>
        {
            json_diagnostics = true;
            Some((
                "wasm_leb128",
                if mode == "callee-context-fixture" {
                    "/input/mir-fixture.rs"
                } else {
                    "/input/codec/src/lib.rs"
                },
                Output::CalleeImports,
            ))
        }
        (Some(mode), None) if mode == "mir-callees-installed" => {
            json_diagnostics = true;
            Some(("wasm_leb128", "/input/codec/src/lib.rs", Output::Callees))
        }
        (Some(mode), None) if mode == "mir-installed" => {
            Some(("wasm_leb128", "/input/codec/src/lib.rs", Output::Mir))
        }
        (Some(mode), None) if mode == "source-fixture" || mode == "source-hash-control" => Some((
            "ver35_source_fixture",
            "/input/source-fixture.rs",
            Output::Sources {
                context: SourceContext::Fixture,
                wrong_hash: mode == "source-hash-control",
            },
        )),
        (Some(mode), None) if mode == "source-installed" => Some((
            "wasm_leb128",
            "/input/codec/src/lib.rs",
            Output::Sources {
                context: SourceContext::CoreAlloc,
                wrong_hash: false,
            },
        )),
        (Some(mode), None) if mode == "source-fixture-json" => {
            json_diagnostics = true;
            Some((
                "ver35_source_fixture",
                "/input/source-fixture.rs",
                Output::Sources {
                    context: SourceContext::Fixture,
                    wrong_hash: false,
                },
            ))
        }
        (Some(mode), None) if mode == "extern-fixture" => Some((
            "ver35_definition_fixture",
            "/input/extern-fixture.rs",
            Output::Externs(ExternContext::Fixture),
        )),
        (Some(mode), None) if mode == "extern-fixture-json" => {
            json_diagnostics = true;
            Some((
                "ver35_definition_fixture",
                "/input/extern-fixture.rs",
                Output::Externs(ExternContext::Fixture),
            ))
        }
        (Some(mode), None) if mode == "use-fixture" => Some((
            "ver35_definition_fixture",
            "/input/use-fixture.rs",
            Output::Uses(ExternContext::Fixture),
        )),
        (Some(mode), None) if mode == "module-fixture" => Some((
            "ver35_definition_fixture",
            "/input/module-fixture.rs",
            Output::Modules(ExternContext::Fixture),
        )),
        (Some(mode), None) if mode == "module-installed" => Some((
            "wasm_leb128",
            "/input/codec/src/lib.rs",
            Output::Modules(ExternContext::CoreAlloc),
        )),
        (Some(mode), None) if mode == "use-installed" => Some((
            "wasm_leb128",
            "/input/codec/src/lib.rs",
            Output::Uses(ExternContext::CoreAlloc),
        )),
        (Some(mode), None) if mode == "extern-installed" => Some((
            "wasm_leb128",
            "/input/codec/src/lib.rs",
            Output::Externs(ExternContext::CoreAlloc),
        )),
        _ => None,
    };
    let Some((crate_name, source, output)) = context else {
        eprintln!("ver35 definition producer refused");
        return std::process::ExitCode::from(4);
    };
    let mut arguments = compiler_arguments(crate_name, source);
    if json_diagnostics || matches!(output, Output::Uses(_) | Output::Modules(_)) {
        arguments.push("--error-format=json".to_owned());
    }
    let mut extractor = Extractor {
        result: None,
        crate_name,
        output,
    };
    let status = rustc_driver::catch_with_exit_code(|| {
        rustc_driver::run_compiler(&arguments, &mut extractor)
    });
    if status != std::process::ExitCode::SUCCESS {
        return status;
    }
    match extractor.result {
        Some(Ok(())) => std::process::ExitCode::SUCCESS,
        Some(Err(Refusal::Unsupported)) => {
            eprintln!("ver35 definition kind unsupported");
            std::process::ExitCode::from(3)
        }
        Some(Err(Refusal::MirUnsupported)) => {
            eprintln!("ver35 MIR projection unsupported");
            std::process::ExitCode::from(5)
        }
        Some(Err(Refusal::DefinitionBudget)) => {
            eprintln!("ver35 definition budget exceeded");
            std::process::ExitCode::from(6)
        }
        Some(Err(Refusal::SourceUnsupported)) => {
            eprintln!("ver35 local source map unsupported");
            std::process::ExitCode::from(7)
        }
        Some(Err(Refusal::SourceBudget)) => {
            eprintln!("ver35 local source map budget exceeded");
            std::process::ExitCode::from(8)
        }
        Some(Err(Refusal::ExternUnsupported)) => {
            eprintln!("ver35 extern projection unsupported");
            std::process::ExitCode::from(9)
        }
        Some(Err(Refusal::ExternBudget)) => {
            eprintln!("ver35 extern projection budget exceeded");
            std::process::ExitCode::from(10)
        }
        Some(Err(Refusal::UseUnsupported)) => {
            eprintln!("ver35 use projection unsupported");
            std::process::ExitCode::from(12)
        }
        Some(Err(Refusal::UseBudget)) => {
            eprintln!("ver35 use projection budget exceeded");
            std::process::ExitCode::from(13)
        }
        Some(Err(Refusal::ModuleUnsupported)) => {
            eprintln!("ver35 module projection unsupported");
            std::process::ExitCode::from(14)
        }
        Some(Err(Refusal::ModuleBudget)) => {
            eprintln!("ver35 module projection budget exceeded");
            std::process::ExitCode::from(15)
        }
        Some(Err(Refusal::Premise)) | None => {
            eprintln!("ver35 definition producer refused");
            std::process::ExitCode::from(4)
        }
    }
}
