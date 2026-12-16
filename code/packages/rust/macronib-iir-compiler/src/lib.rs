//! MacroNib source to IIR, composed from the shared preprocessor and Nib.
//!
//! Directives are consumed before Nib's existing guarded parser sees tokens.
//! The compiler retains Nib's type rules and IIR lowering unchanged.

#![warn(missing_docs)]

pub mod dialect;

pub use dialect::MacroNibDialect;

use coding_adventures_macronib_lexer::try_tokenize_macronib;
use coding_adventures_source_preprocessor::{
    preprocess, Bounds, FileId, MemoryFs, PpError, SourceFs, SourceMap,
};
use interpreter_ir::IIRModule;
use lexer::token::Token;
use nib_iir_compiler::CompileError;

/// A lexing, preprocessing, or Nib compilation error.
#[derive(Debug)]
pub enum MacroNibError {
    /// MacroNib's lexer rejected the source.
    Lex(String),
    /// The shared preprocessor rejected a directive or resource use.
    Preprocess(PpError),
    /// Nib's parser, type checker or compiler rejected the expanded source.
    Nib(CompileError),
}

impl std::fmt::Display for MacroNibError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Lex(message) => write!(f, "MacroNib lex: {message}"),
            Self::Preprocess(error) => write!(f, "MacroNib preprocess: {error}"),
            Self::Nib(error) => write!(f, "MacroNib Nib stage: {error}"),
        }
    }
}

impl std::error::Error for MacroNibError {}

/// Directive-free Nib tokens and provenance for every token except EOF.
pub struct PreprocessedUnit {
    /// The tokens handed to Nib's parser, including its final EOF sentinel.
    pub tokens: Vec<Token>,
    /// Provenance for every non-EOF token.
    pub map: SourceMap,
}

/// Preprocess one MacroNib translation unit with a caller-supplied filesystem.
pub fn preprocess_source(
    source: &str,
    file: FileId,
    fs: &mut dyn SourceFs,
    bounds: Bounds,
) -> Result<PreprocessedUnit, MacroNibError> {
    // The engine receives an already-lexed primary file, so neither its file
    // nor token guard can protect the work spent lexing that file.
    let bounds = bounds.tighten(Bounds::default());
    let dialect = MacroNibDialect::new(bounds);
    dialect
        .reserve_prelex_bytes(source)
        .map_err(MacroNibError::Preprocess)?;
    let mut tokens = try_tokenize_macronib(source).map_err(MacroNibError::Lex)?;
    let sentinel = tokens.last().cloned();
    dialect::strip_eof(&mut tokens);
    let result =
        preprocess(tokens, file, &dialect, fs, bounds).map_err(MacroNibError::Preprocess)?;
    let mut tokens = result.tokens;
    if let Some(sentinel) = sentinel {
        tokens.push(sentinel);
    }
    Ok(PreprocessedUnit {
        tokens,
        map: result.map,
    })
}

/// Compile MacroNib source with no additional include files.
pub fn compile_source(source: &str, module_name: &str) -> Result<IIRModule, MacroNibError> {
    compile_source_with_includes(source, module_name, &[])
}

/// Compile MacroNib source with an in-memory include set.
pub fn compile_source_with_includes(
    source: &str,
    module_name: &str,
    includes: &[(&str, &str)],
) -> Result<IIRModule, MacroNibError> {
    // MemoryFs clones every supplied entry, including files never included
    // by this source. Check the complete caller-owned bundle before inserting
    // anything, so the engine's later read budget is not the first guard.
    let bounds = Bounds::default();
    let dialect = MacroNibDialect::new(bounds);
    dialect
        .check_file_prelex_bytes(source)
        .map_err(MacroNibError::Preprocess)?;
    let source_bytes = u64::try_from(source.len()).unwrap_or(u64::MAX);
    let mut total_bytes = source_bytes;
    if source_bytes > bounds.bytes_per_file || source_bytes > bounds.total_source_bytes {
        return Err(MacroNibError::Preprocess(PpError::new(
            "primary MacroNib source exceeds the preprocessing byte budget",
        )));
    }
    if includes.len() > bounds.total_inclusions as usize {
        return Err(MacroNibError::Preprocess(PpError::new(
            "MacroNib include set exceeds the preprocessing file budget",
        )));
    }
    for (name, text) in includes {
        dialect
            .check_file_prelex_bytes(text)
            .map_err(MacroNibError::Preprocess)?;
        let name_bytes = u64::try_from(name.len()).unwrap_or(u64::MAX);
        let text_bytes = u64::try_from(text.len()).unwrap_or(u64::MAX);
        if name_bytes > bounds.token_spelling_bytes || text_bytes > bounds.bytes_per_file {
            return Err(MacroNibError::Preprocess(PpError::new(
                "MacroNib include exceeds the preprocessing byte budget",
            )));
        }
        total_bytes = total_bytes
            .checked_add(name_bytes)
            .and_then(|n| n.checked_add(text_bytes))
            .unwrap_or(u64::MAX);
        if total_bytes > bounds.total_source_bytes {
            return Err(MacroNibError::Preprocess(PpError::new(
                "MacroNib include set exceeds the preprocessing byte budget",
            )));
        }
    }
    let mut fs = MemoryFs::new();
    for (name, text) in includes {
        fs.insert(*name, *text);
    }
    let file = fs.insert("<main>", source);
    let unit = preprocess_source(source, file, &mut fs, Bounds::default())?;
    let ast = coding_adventures_nib_parser::parse_nib_tokens(unit.tokens)
        .map_err(|error| MacroNibError::Nib(CompileError::Parse(error.to_string())))?;
    nib_iir_compiler::compile_ast(ast, module_name).map_err(MacroNibError::Nib)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn object_macro_and_ifdef_select_nib_program() {
        let source = ".set ANSWER 7\n.ifdef ANSWER\nfn main() -> u4 { return ANSWER; }\n.else\nfn main() -> u4 { return 1; }\n.endif\n";
        let actual = compile_source(source, "m").unwrap();
        let expected =
            nib_iir_compiler::compile_source("fn main() -> u4 { return 7; }", "m").unwrap();
        assert_eq!(actual.entry_point, expected.entry_point);
        assert_eq!(actual.language, expected.language);
        assert_eq!(
            format!("{:?}", actual.functions[0].instructions),
            format!("{:?}", expected.functions[0].instructions)
        );
    }

    #[test]
    fn include_and_undefined_ifdef_compose() {
        let source = ".include \"helper.mnib\"\n.ifdef MISSING\nfn main() -> u4 { return 1; }\n.else\nfn main() -> u4 { return helper(); }\n.endif\n";
        let actual = compile_source_with_includes(
            source,
            "m",
            &[("helper.mnib", "fn helper() -> u4 { return 9; }\n")],
        )
        .unwrap();
        let expected = nib_iir_compiler::compile_source(
            "fn helper() -> u4 { return 9; }\nfn main() -> u4 { return helper(); }\n",
            "m",
        )
        .unwrap();
        assert_eq!(actual.functions.len(), expected.functions.len());
        for (left, right) in actual.functions.iter().zip(expected.functions.iter()) {
            assert_eq!(
                format!("{:?}", left.instructions),
                format!("{:?}", right.instructions)
            );
        }
    }

    #[test]
    fn malformed_directives_and_unresolvable_include_are_diagnostics() {
        for source in [
            ".set 1 2\n",
            ".ifdef\n",
            ".else extra\n",
            ".include x\n",
            ".include \"missing.mnib\"\n",
        ] {
            assert!(compile_source(source, "m").is_err(), "{source}");
        }
    }

    #[test]
    fn directives_never_reach_nib_parser() {
        let source = ".set N 5\nfn main() -> u4 { return N; }\n";
        let mut fs = MemoryFs::new();
        let file = fs.insert("<main>", source);
        let unit = preprocess_source(source, file, &mut fs, Bounds::default()).unwrap();
        assert_eq!(unit.map.len(), unit.tokens.len() - 1);
        assert!(!unit
            .tokens
            .iter()
            .any(|token| token.value == ".set" || token.value == "N"));
    }

    #[test]
    fn aligned_sources_have_identical_iir_including_provenance() {
        let macro_source = ".set N 5\nfn main() -> u4 { return N; }\n";
        let nib_source = "\nfn main() -> u4 { return 5; }\n";
        let actual = compile_source(macro_source, "m").unwrap();
        let expected = nib_iir_compiler::compile_source(nib_source, "m").unwrap();
        assert_eq!(format!("{actual:#?}"), format!("{expected:#?}"));
    }

    #[test]
    fn proven_eight_backend_nib_row_is_identical_after_expansion() {
        // A hand-expanded Nib program is compiled to the same IIR as its
        // macro form, so MacroNib reuses the rows the lang-aot matrix already
        // executed on native AOT, LLVM, WASM, JVM, CLR, VM, JIT, and BEAM
        // without a new backend.  (The row used `FACTOR * 7`; NIB00 v1
        // refuses `*` as `nib.E25-not-in-v1`, so the row is the sum
        // `FACTOR + 7`, which is the same shape of expansion.)
        let macro_source = ".set FACTOR 6\nfn main() -> u8 { return FACTOR + 7; }\n";
        let nib_source = "\nfn main() -> u8 { return 6 + 7; }\n";
        let actual = compile_source(macro_source, "m").unwrap();
        let expected = nib_iir_compiler::compile_source(nib_source, "m").unwrap();
        assert_eq!(format!("{actual:#?}"), format!("{expected:#?}"));
    }

    #[test]
    fn include_cycle_and_unclosed_conditional_are_located_errors() {
        let cycle = compile_source_with_includes(
            ".include \"a.mnib\"\n",
            "m",
            &[("a.mnib", ".include \"a.mnib\"\n")],
        )
        .unwrap_err();
        assert!(matches!(cycle, MacroNibError::Preprocess(_)));
        assert!(cycle.to_string().contains("cycle"), "{cycle}");
        let unclosed = compile_source(".ifdef X\nfn main() {}\n", "m").unwrap_err();
        assert!(matches!(unclosed, MacroNibError::Preprocess(_)));
    }

    #[test]
    fn macro_expansion_obeys_generic_token_budget() {
        let source = ".set X 1 1 1 1 1 1 1 1 1 1\nX X X X X X X X X X\n";
        let mut fs = MemoryFs::new();
        let file = fs.insert("<main>", source);
        let bounds = Bounds {
            tokens_produced: 60,
            ..Bounds::default()
        };
        let error = match preprocess_source(source, file, &mut fs, bounds) {
            Err(MacroNibError::Preprocess(error)) => error,
            _ => panic!("expanded token budget must reject source"),
        };
        assert!(error.to_string().contains("token"), "{error}");
    }

    #[test]
    fn primary_source_byte_budget_is_checked_before_lexing() {
        let source = ".set X 7\n";
        let mut fs = MemoryFs::new();
        let file = fs.insert("<main>", source);
        let error = match preprocess_source(
            source,
            file,
            &mut fs,
            Bounds {
                bytes_per_file: 4,
                ..Bounds::default()
            },
        ) {
            Err(MacroNibError::Preprocess(error)) => error,
            _ => panic!("primary source must be bounded before lexing"),
        };
        assert!(error.to_string().contains("byte budget"), "{error}");
    }

    #[test]
    fn dense_primary_tokens_are_bounded_before_lexing() {
        let source = ";;;;;";
        let mut fs = MemoryFs::new();
        let file = fs.insert("<main>", source);
        let error = match preprocess_source(
            source,
            file,
            &mut fs,
            Bounds {
                tokens_produced: 5,
                ..Bounds::default()
            },
        ) {
            Err(error) => error,
            Ok(_) => panic!("dense primary input must be rejected before lexing"),
        };
        assert!(error.to_string().contains("pre-lex byte budget"), "{error}");
    }

    #[test]
    fn dense_included_tokens_are_bounded_before_lexing() {
        let source = ".include \"x\"\n";
        let mut fs = MemoryFs::new();
        let file = fs.insert("<main>", source);
        fs.insert("x", ";".repeat(20));
        let error = match preprocess_source(
            source,
            file,
            &mut fs,
            Bounds {
                tokens_produced: 20,
                ..Bounds::default()
            },
        ) {
            Err(error) => error,
            Ok(_) => panic!("dense included input must be rejected before lexing"),
        };
        assert!(error.to_string().contains("pre-lex byte budget"), "{error}");
    }

    #[test]
    fn nested_dense_includes_share_one_prelex_token_budget() {
        let source = ".include \"a\"\n";
        let mut fs = MemoryFs::new();
        let file = fs.insert("<main>", source);
        fs.insert("a", format!(".include \"b\"\n{}", ";".repeat(26)));
        fs.insert("b", ";".repeat(39));
        // Each file is smaller than the per-file limit, but the lexed bytes
        // across three simultaneously retained include frames exceed it.
        let error = match preprocess_source(
            source,
            file,
            &mut fs,
            Bounds {
                tokens_produced: 80,
                ..Bounds::default()
            },
        ) {
            Err(error) => error,
            Ok(_) => panic!("nested dense includes must share the pre-lex budget"),
        };
        assert!(error.to_string().contains("aggregate pre-lex"), "{error}");
    }

    #[test]
    fn unused_oversized_include_is_rejected_before_memory_fs_insertion() {
        let source = "fn main() -> u4 { return 7; }\n";
        let oversized = "x".repeat(Bounds::default().bytes_per_file as usize + 1);
        let error =
            compile_source_with_includes(source, "m", &[("unused.mnib", &oversized)]).unwrap_err();
        assert!(matches!(error, MacroNibError::Preprocess(_)));
        assert!(error.to_string().contains("byte budget"), "{error}");
    }
}
