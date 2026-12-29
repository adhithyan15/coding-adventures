//! # From document bytes to a checked document
//!
//! The same four stages the Warrant front end runs everywhere: admit the source, capture its
//! layout tokens, parse as a hardware document, check. The parsed tree borrows the source, so
//! the caller gets it inside a closure.

use crate::diag::Diagnostic;
use coding_adventures_warrant_grammar::checker::{
    check_hardware_with_machine_limits, CheckedWarrantModule, CheckerError, CheckerLimits,
    MachineLimits,
};
use coding_adventures_warrant_grammar::layout::{capture_layout, LayoutLimits};
use coding_adventures_warrant_grammar::parser::{
    parse_hardware_document, ParserLimits, WarrantFile,
};
use coding_adventures_warrant_grammar::source::{SourceDocument, SourceLimits};

/// A source, layout or parse error.
fn syntax(e: impl std::fmt::Display) -> Diagnostic {
    Diagnostic::new("syntax", e.to_string())
}

/// A checker error, under its own code (`W0816`, ...).
fn refused(e: CheckerError) -> Diagnostic {
    Diagnostic::new(&format!("{:?}", e.code), e.to_string())
}

/// Parse and check `bytes` under the default machine limits, then run `f` on the result.
pub fn with_document<R>(
    bytes: &[u8],
    f: impl FnOnce(&WarrantFile<'_>, &CheckedWarrantModule) -> R,
) -> Result<R, Diagnostic> {
    with_document_limits(bytes, MachineLimits::default(), f)
}

/// [`with_document`] with the checker's leaf-bit and `steps` limits of VER04y section 9
/// given. A limit above its ceiling is W0602.
pub fn with_document_limits<R>(
    bytes: &[u8],
    limits: MachineLimits,
    f: impl FnOnce(&WarrantFile<'_>, &CheckedWarrantModule) -> R,
) -> Result<R, Diagnostic> {
    let doc = SourceDocument::admit(bytes, SourceLimits::default()).map_err(syntax)?;
    let layout = capture_layout(&doc, LayoutLimits::default()).map_err(syntax)?;
    let file = parse_hardware_document(&layout, &doc, ParserLimits::default()).map_err(syntax)?;
    let checked = check_hardware_with_machine_limits(&file, CheckerLimits::default(), limits)
        .map_err(refused)?;
    Ok(f(&file, &checked))
}
