//! # `doc`: the Warrant source, admitted, parsed and checked
//!
//! The document is compiled into the program (`include_str!`), so what is checked is exactly
//! what the receipt's digest names.
//!
//! ```text
//!   bytes --admit--> SourceDocument --layout--> tokens --parse--> WarrantFile --check--> module
//! ```
//!
//! Two parses are needed for two readers. [`Doc::load`] hands the whole document (with its
//! `machine` block) to the checker. The Warrant *evaluator* refuses a document that holds a
//! `machine` declaration until VER04y slice 4 lands, so [`models_only`] cuts the block off and
//! the evaluator runs the same model text.

use crate::Error;
use coding_adventures_warrant_grammar::checker::{check_hardware, CheckedWarrantModule};
use coding_adventures_warrant_grammar::layout::{capture_layout, LayoutLimits};
use coding_adventures_warrant_grammar::parser::{
    parse_hardware_document, ParserLimits, WarrantFile,
};
use coding_adventures_warrant_grammar::source::{SourceDocument, SourceLimits};

/// The committed Warrant ISA machine.
pub const SOURCE: &str = include_str!("../warrant/ingot4-isa.warrant");

/// The name of the machine the document declares.
pub const MACHINE: &str = "Ingot4Isa";

/// Run `f` on the parsed and checked form of `source`.
///
/// A closure, because the parsed file borrows from buffers that live only here.
pub fn with_doc<T>(
    source: &str,
    f: impl FnOnce(&WarrantFile<'_>, &CheckedWarrantModule) -> Result<T, Error>,
) -> Result<T, Error> {
    let bad = |e: String| Error::Document(e);
    let admitted = SourceDocument::admit(source.as_bytes(), SourceLimits::default())
        .map_err(|e| bad(format!("{e:?}")))?;
    let layout =
        capture_layout(&admitted, LayoutLimits::default()).map_err(|e| bad(format!("{e:?}")))?;
    let file = parse_hardware_document(&layout, &admitted, ParserLimits::default())
        .map_err(|e| bad(format!("{e:?}")))?;
    let checked = check_hardware(&file).map_err(|e| bad(format!("{e:?}")))?;
    f(&file, &checked)
}

/// `source` without its `machine` declaration (which is the last thing in the document).
///
/// Refused unless there is exactly one `machine` line, so a document that grew a second one is
/// not silently half-read.
pub fn models_only(source: &str) -> Result<&str, Error> {
    let mut cuts = source.match_indices("\n  machine ");
    match (cuts.next(), cuts.next()) {
        (Some((at, _)), None) => Ok(&source[..=at]),
        _ => Err(Error::Document(
            "expected exactly one `machine` declaration".into(),
        )),
    }
}

/// Apply one textual edit that must match exactly once (used for the sabotage controls).
pub fn edit(source: &str, find: &str, replace: &str) -> Result<String, Error> {
    let n = source.matches(find).count();
    if n == 1 {
        Ok(source.replacen(find, replace, 1))
    } else {
        Err(Error::Document(format!(
            "the edit `{find}` matches {n} times, not once"
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use coding_adventures_warrant_grammar::parser::Declaration;

    #[test]
    fn the_committed_document_checks_and_declares_the_machine() {
        with_doc(SOURCE, |file, checked| {
            let names: Vec<&str> = file
                .declarations
                .iter()
                .filter_map(|d| match d {
                    Declaration::Machine(m) => Some(m.name),
                    _ => None,
                })
                .collect();
            assert_eq!(names, [MACHINE]);
            assert!(checked.models.contains_key("isa_step"));
            Ok(())
        })
        .expect("the document checks");
    }

    #[test]
    fn a_broken_document_is_refused_at_every_stage() {
        let huge = "x".repeat(8 << 20);
        for text in [
            huge.as_str(),
            "warrant x v1 profile machine\n\tmodel f() -> Bool = true\n",
            "warrant x v1 profile machine\n  model f( -> Bool = true\n",
            "warrant x v1 profile machine\n  model f(a: Bool) -> Bits<4> = a\n",
        ] {
            assert!(matches!(
                with_doc(text, |_, _| Ok(())),
                Err(Error::Document(_))
            ));
        }
    }

    #[test]
    fn cutting_the_machine_and_editing_refuse_ambiguity() {
        assert!(!models_only(SOURCE).unwrap().contains("state IsaState"));
        assert!(models_only("warrant x v1\n").is_err());
        assert!(models_only("a\n  machine A:\n  machine B:\n").is_err());
        assert_eq!(edit("abc", "b", "B").unwrap(), "aBc");
        assert!(edit("aa", "a", "b").is_err());
        assert!(edit("aa", "z", "b").is_err());
    }
}
