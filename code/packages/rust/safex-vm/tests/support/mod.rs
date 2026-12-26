//! Shared test support: the random generator and the independent oracle.

#![allow(dead_code)] // each test binary uses a different subset

pub mod generate;
pub mod oracle;
pub mod smith;
pub mod structured;

/// `ambiguity: reject` refuses some generated patterns, but the VM must still
/// be right about them. Return the pattern under `ambiguity: report`, which
/// the core only allows without captures, so ambiguous captures are dropped.
pub fn without_ambiguity_rejection(mut pattern: safex_vm::Pattern) -> safex_vm::Pattern {
    for node in &mut pattern.nodes {
        if let safex_vm::NodeKind::Capture { child, .. } = node.kind {
            node.kind = safex_vm::NodeKind::Seq(vec![child]);
        }
    }
    pattern.policies.ambiguity = safex_vm::ir::AmbiguityPolicy::Report;
    pattern
}

/// Compile as SafeX does; if the pattern is refused as ambiguous, compile
/// its [`without_ambiguity_rejection`] form instead. Returns the pattern that
/// was compiled, and whether it was the second one. Any other error panics.
pub fn compile_either(pattern: safex_vm::Pattern) -> (safex_vm::Pattern, bool) {
    match safex_vm::CheckedPattern::compile(&pattern, safex_vm::Limits::default()) {
        Ok(_) => (pattern, false),
        Err(e) if e.id.as_str().starts_with("SFX-AMBIG-") => {
            (without_ambiguity_rejection(pattern), true)
        }
        Err(e) => panic!("compile: {e}: {:?}", pattern.nodes),
    }
}
