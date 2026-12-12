//! Trusted, pinned application boundary for typed local definitions (VER35ah).
//!
//! This program analyzes one fixed input in an independently staged offline
//! root. It never runs that input. Local indices and kinds describe compiler
//! structure only: they establish neither effects nor an authenticated origin.
#![feature(rustc_private)]

extern crate rustc_driver;
extern crate rustc_hir;
extern crate rustc_interface;
extern crate rustc_middle;

use rustc_driver::{Callbacks, Compilation};
use rustc_hir::def::{CtorKind, CtorOf, DefKind};
use rustc_interface::interface::Compiler;
use rustc_middle::ty::TyCtxt;
use std::fmt::Write;

const MAX_ROWS: u32 = 4096;
const MAX_BYTES: usize = 512 * 1024;

enum Refusal {
    Unsupported,
    Premise,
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
        if index != count || count >= MAX_ROWS {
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

struct Extractor {
    result: Option<Result<(), Refusal>>,
    crate_name: &'static str,
}

impl Callbacks for Extractor {
    fn after_analysis<'tcx>(&mut self, _compiler: &Compiler, tcx: TyCtxt<'tcx>) -> Compilation {
        self.result = Some(inventory(tcx, self.crate_name).and_then(|record| {
            std::fs::write("/out/definitions.json", record).map_err(|_| Refusal::Premise)
        }));
        Compilation::Stop
    }
}

fn main() -> std::process::ExitCode {
    // Inspect at most two mode arguments. Neither a path nor compiler flags
    // come from arguments: only these two closed contexts exist (VER35ai).
    let mut modes = std::env::args_os().skip(1);
    let context = match (modes.next(), modes.next()) {
        (None, None) => Some(("ver35_definition_fixture", "/input/definition-fixture.rs")),
        (Some(mode), None) if mode == "installed-codec" => {
            Some(("wasm_leb128", "/input/codec/src/lib.rs"))
        }
        _ => None,
    };
    let Some((crate_name, source)) = context else {
        eprintln!("ver35 definition producer refused");
        return std::process::ExitCode::from(4);
    };
    let crate_flag = format!("--crate-name={crate_name}");
    let arguments: Vec<String> = [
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
    .collect();
    let mut extractor = Extractor {
        result: None,
        crate_name,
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
        Some(Err(Refusal::Premise)) | None => {
            eprintln!("ver35 definition producer refused");
            std::process::ExitCode::from(4)
        }
    }
}
