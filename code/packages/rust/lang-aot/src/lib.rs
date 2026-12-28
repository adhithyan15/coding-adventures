//! # `lang-aot` — multi-language AOT driver for the LANG VM chain.
//!
//! Compiles source code in several languages to native executables by
//! routing each language's frontend through the **same** AOT pipeline
//! the `twig-aot` crate ships for Twig:
//!
//! ```text
//! <lang> source
//!     │
//!     ▼ <lang>-iir-compiler
//! interpreter_ir::IIRModule        ← lingua franca
//!     │
//!     ▼ twig_aot::compile_module_to_{linux,windows,macos}_executable
//! native executable
//! ```
//!
//! ## Supported languages today
//!
//! Every variant below is wired through the shared IIR driver. Coverage is
//! feature-specific; see `code/specs/LANG-VM-FEATURE-COVERAGE.md` for executable
//! proofs, backend exclusions and follow-up work.
//!
//! | Language | Frontend crate |
//! |---|---|
//! | Twig | `twig-ir-compiler` |
//! | Nib | `nib-iir-compiler` |
//! | Brainfuck | `brainfuck-iir-compiler` |
//! | Dartmouth BASIC | `dartmouth-basic-iir-compiler` |
//! | Oct | `oct-iir-compiler` |
//! | MacroOct | `macrooct-iir-compiler` |
//! | McCarthy Lisp | `mccarthy-lisp-iir-compiler` |
//! | ALGOL 60 | `algol-iir-compiler` |
//! | FLOW-MATIC | `flow-matic-iir-compiler` |
//! | COBOL-60 | `cobol-iir-compiler` |
//! | Ruby | `ruby-iir-compiler` (LANG84 phases 5a/5b; any profiled release, default `3.3.6`) |
//! | Macsyma | `macsyma-iir-compiler` |
//! | Perl | `perl-iir-compiler` (LANG84; any checked release, default `5.38.0`) |
//! | Python | `python-iir-compiler` (LANG84 phases 7a/7b `py-int-print`, 7c `py2-int-print` on 2.2, 2.4, 2.6 and 2.7.18 and `py-float-print` on 3.5.10 and later; any profiled release, default `3.13.16`) |
//! | JavaScript | `javascript-iir-compiler` (LANG84 phase 6e `es-number-log`; any claiming edition es2016–es2025, default `es2020`) |
//!
//! ## Release selection (LANG84)
//!
//! A language with a release inventory compiles against exactly one of its
//! releases. [`compile_source_to_iir_at`] takes the release explicitly, the
//! CLI takes it as `--lang perl@5.004_72`, and naming none uses the
//! frontend's `DEFAULT_RELEASE`:
//!
//! ```text
//!   --lang perl            ──► LanguageRequest { Perl, None }          ──► Perl 5.38.0
//!   --lang perl@5.004_72   ──► LanguageRequest { Perl, Some("5.004_72") } ──► Perl 5.004_72
//!   --lang perl@5.38       ──► UnknownRelease   (not an inventory ID; no guessing)
//!   --lang perl@1.001      ──► ReleaseNotAvailable (inventoried, grammar pending)
//!   --lang ruby@3.3.7      ──► LanguageRequest { Ruby, Some("3.3.7") }  ──► Ruby 3.3.7
//!   --lang ruby@0.49       ──► ReleaseNotAvailable (a grammar pair, but no IIR profile)
//!   --lang python@3.0a1    ──► LanguageRequest { Python, Some("3.0a1") } ──► Python 3.0a1
//!   --lang js@es2016       ──► LanguageRequest { JavaScript, Some("es2016") } ──► ECMAScript 2016
//!   --lang js@es5          ──► ReleaseNotAvailable (a grammar pair, but no F10 table yet)
//!   --lang twig@1          ──► UnknownRelease   (Twig has no release inventory)
//! ```
//!
//! The resolved ID is recorded in the produced module's `release` field.
//!
//! ## How to add a language
//!
//! 1. Implement a new `*-iir-compiler` Rust crate whose `compile_source`
//!    returns `Result<interpreter_ir::IIRModule, _>`.  Mirror the shape
//!    of [`nib_iir_compiler::compile_source`] or
//!    [`brainfuck_iir_compiler::compile_source`].
//! 2. Add a variant to [`Language`] in this crate and wire it into
//!    [`compile_source_to_iir`].
//! 3. Add a file extension to [`detect_language_from_path`].
//! 4. Add a smoke test.
//!
//! Shared backend entry points are available to every frontend. New features
//! still need lowering support and executed conformance on each target.

#![warn(missing_docs)]
#![warn(rust_2018_idioms)]

use std::collections::HashMap;
use std::fmt;
use std::path::Path;

use interpreter_ir::module::IIRModule;

/// Lisp-family languages on the universal JIT backend.
pub mod jit_lisp;
pub use jit_lisp::{run_macsyma_on_jit, run_mccarthy_on_jit, run_mccarthy_on_jit_traced, JitRun};

/// LANG83: the nine backend columns and the compile-time standard-operation
/// check every code-generation entry point runs first.
pub mod op_check;
pub use op_check::{check_module_for, Backend, OpRefusal, UnsupportedOps};

/// Source language a `lang-aot` invocation is compiling.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    /// Twig — original language the AOT pipeline was built for.
    Twig,
    /// Nib — typed expression language, multi-language implementation.
    Nib,
    /// Brainfuck — minimalist tape language; `brainfuck-iir-compiler` frontend
    /// lowered for AOT by `lower_brainfuck_for_aot`.
    Brainfuck,
    /// Dartmouth BASIC — real arithmetic, control flow, arrays, strings and I/O via the
    /// `dartmouth-basic-iir-compiler` Rust frontend over the shared IIR.
    DartmouthBasic,
    /// Oct — integer subset (let/if/while/calls) via the `oct-iir-compiler`
    /// Rust frontend over the shared IIR; `main` is void (exits 0).
    Oct,
    /// MacroOct — **Oct, plus a preprocessor, and nothing else** (PREP01
    /// slice 1).  `@include` / `@if` / `@else` / `@end` are consumed by the
    /// generic `source-preprocessor` engine before parsing; what reaches Oct's
    /// own parser grammar, type checker and `compile_ast` is a pure Oct token
    /// stream, all three unchanged.
    ///
    /// The reason this is a separate `Language` rather than a flag on `Oct`:
    /// PREP01 holds Oct fixed as the *reference* MacroOct is checked against.
    /// A MacroOct program must lower to IIR **identical** to its hand-expanded
    /// Oct equivalent (`macrooct-iir-compiler/tests/iir_identity.rs`), which is
    /// a claim you cannot make about a language you are also editing.
    ///
    /// No backend learns anything about preprocessing — a preprocessor runs
    /// before the parser, so by the time IIR exists there is nothing left of
    /// it to know.
    MacroOct,
    /// McCarthy Lisp — the 1960 Lisp 1.0, compiled via
    /// `mccarthy-lisp-iir-compiler` over the `lispy-runtime` value model.
    McCarthyLisp,
    /// ALGOL 60 — scalars, arrays, procedures and control flow over shared IIR;
    /// full matrix coverage is tracked by the separate ALGOL campaign.
    Algol60,
    /// FLOW-MATIC (B-0) — the control-flow + scalar-field slice via the
    /// `flow-matic-iir-compiler` frontend; `main` returns an i64 exit code.
    FlowMatic,
    /// COBOL-60 — arithmetic, control flow and string operations over PICTURE-typed
    /// WORKING-STORAGE via the `cobol-iir-compiler` frontend; `main` returns an
    /// i64 exit code.
    Cobol60,
    /// Ruby — the `rb-int-puts` subset (`puts` of `+ - * / %` integer
    /// arithmetic) via `ruby-iir-compiler`, compiled against one profiled
    /// release of `code/grammars/ruby/releases.csv` (LANG84): `3.3.6` by
    /// default, or `3.3.5`/`3.3.7` through [`compile_source_to_iir_at`] /
    /// `--lang ruby@<release>` (phase 5b). The compiler walks the tree that
    /// the generic `GrammarLexer`/`GrammarParser` build from that release's
    /// `ruby<release>.tokens`/`.grammar`, and emits only LANG83 registry ops:
    /// `/` is `i64_div_floor`, `%` is `i64_mod_floor` (a zero divisor traps
    /// `Trap.DivZero`), `puts` is `print_i64`. No backend has Ruby code.
    Ruby,
    /// Macsyma — the v0 integer-arithmetic/assignment/unevaluated-symbolic-
    /// `Apply` slice via the `macsyma-iir-compiler` frontend, over the same
    /// tagged-word `dynval-runtime` value model McCarthy Lisp uses (see
    /// `code/specs/macsyma-iir-vm.md`). Not to be confused with the separate
    /// `maxima-iir-compiler` crate (Maxima is Macsyma's open-source
    /// descendant, but is wired here as a thin re-export of this same
    /// frontend rather than its own `Language` variant).
    Macsyma,
    /// Perl — the bounded integer `print` subset (LANG81) via
    /// `perl-iir-compiler`, compiled against one checked release of
    /// `code/grammars/perl/releases.csv` (LANG84): `5.38.0` by default, or any
    /// other through [`compile_source_to_iir_at`] / `--lang perl@<release>`.
    /// `print` lowers to the LANG83 `write_i64` builtin, so every backend
    /// that lowers LANG83 runs it with no Perl-specific code.
    Perl,
    /// Python — the `py-int-print` subset (`print` of `+ - * // %` integer
    /// arithmetic) and, on 3.5.10 and later, `py-float-print` (IEEE floats,
    /// true `/`, `repr` output; LANG84 7c slice 3) via `python-iir-compiler`'s release path, compiled against
    /// one profiled release of `code/grammars/python/releases.csv` (LANG84):
    /// `3.13.16` by default, or `3.0a1`, `3.5.10`, `3.6.0`, `3.11.17`,
    /// `3.12.3`, `3.16.0a1` through [`compile_source_to_iir_at`] /
    /// `--lang python@<release>` (phase 7b; 3.5.10 and 3.6.0 since 7c slice
    /// 2). `--lang python@2.2`, `@2.4`, `@2.6` and `@2.7.18` select the
    /// Python 2 subset `py2-int-print` (phase 7c): the `print` statement,
    /// classic `/`, which floors on ints and lowers like `//`, and octal,
    /// hex and `L` literals (`0o`/`0b` from 2.6). The compiler walks the tree that the generic
    /// `GrammarLexer`/`GrammarParser` build from that release's
    /// `python<release>.tokens`/`.grammar` and emits only LANG83
    /// registry ops: `+ - *` and unary `-` are the PR4 checked ops (a result
    /// outside `i64` traps `Trap.Overflow`), `//`/`%` are `i64_div_floor`/
    /// `i64_mod_floor` (a zero divisor traps `Trap.DivZero`), `print` is
    /// `print_i64`, and a float `print` is a `call` of the module's own
    /// `repr(float)` helper, `__py_write_float` (LANG83 PR7c-py:
    /// `f64_class`/`f64_signbit`/`f64_digits`/`f64_exp10` and integer
    /// code), then `putchar 10`. No backend has Python code.
    Python,
    /// JavaScript — the `es-number-log` subset (`console.log` of IEEE number
    /// arithmetic over top-level `let`/`const`) via `javascript-iir-compiler`,
    /// compiled against one claiming edition of
    /// `code/grammars/ecmascript/releases.csv` (LANG84 phase 6e): `es2020` by
    /// default, or any of `es2016` … `es2025` through
    /// [`compile_source_to_iir_at`] / `--lang javascript@<edition>`. The
    /// compiler walks the CST that the generic `GrammarLexer`/`GrammarParser`
    /// build from that edition's `es<edition>.tokens`/`.grammar` and emits
    /// only LANG83 registry ops: `+ - * /` and unary `-` are the PR6c IEEE
    /// `f64_*` ops (BEAM refuses them at compile time), `console.log` is a
    /// `call` of the module's own `String(x)` helper, `__js_write_number`
    /// (LANG83 PR7c-js: `f64_class`/`f64_digits`/`f64_exp10` and integer
    /// code), and `putchar` (the `-` of `-0` behind an `f64_signbit` >
    /// `f64_class` test), and a ReferenceError is `trap "Trap.Unbound"`
    /// (the neutral kind, LANG83 PR7d). No backend has JavaScript code.
    JavaScript,
}

impl fmt::Display for Language {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Language::Twig => write!(f, "twig"),
            Language::Nib => write!(f, "nib"),
            Language::Brainfuck => write!(f, "brainfuck"),
            Language::DartmouthBasic => write!(f, "dartmouth-basic"),
            Language::Oct => write!(f, "oct"),
            Language::MacroOct => write!(f, "macrooct"),
            Language::McCarthyLisp => write!(f, "mccarthy-lisp"),
            Language::Algol60 => write!(f, "algol60"),
            Language::FlowMatic => write!(f, "flow-matic"),
            Language::Cobol60 => write!(f, "cobol60"),
            Language::Ruby => write!(f, "ruby"),
            Language::Macsyma => write!(f, "macsyma"),
            Language::Perl => write!(f, "perl"),
            Language::Python => write!(f, "python"),
            Language::JavaScript => write!(f, "javascript"),
        }
    }
}

impl Language {
    /// Parse a `--lang` value or a short alias like `bf`.
    pub fn parse(s: &str) -> Result<Self, String> {
        match s {
            "twig" => Ok(Self::Twig),
            "nib" => Ok(Self::Nib),
            "brainfuck" | "bf" => Ok(Self::Brainfuck),
            "dartmouth-basic" | "basic" | "bas" => Ok(Self::DartmouthBasic),
            "oct" => Ok(Self::Oct),
            // No `macro-oct` alias, and no `moct`. MacroOct's whole reason to
            // exist is that it is distinguishable from Oct at every layer;
            // spelling variants would put a way to confuse the two back in.
            "macrooct" => Ok(Self::MacroOct),
            "mccarthy-lisp" | "mccarthy" | "mcl" | "lisp" => Ok(Self::McCarthyLisp),
            "algol" | "algol60" | "algol-60" | "a60" => Ok(Self::Algol60),
            "flow-matic" | "flowmatic" | "flow" | "fm" | "b0" => Ok(Self::FlowMatic),
            "cobol" | "cobol60" | "cobol-60" | "cob" => Ok(Self::Cobol60),
            "ruby" | "rb" => Ok(Self::Ruby),
            "macsyma" | "mac" => Ok(Self::Macsyma),
            "perl" | "pl" => Ok(Self::Perl),
            "python" | "py" => Ok(Self::Python),
            "javascript" | "js" => Ok(Self::JavaScript),
            other => Err(format!(
                "unknown language \"{}\"; expected one of: twig, nib, ruby (or rb), \
                 brainfuck (or bf), dartmouth-basic (or basic / bas), oct, macrooct, \
                 mccarthy-lisp (or mccarthy / mcl / lisp), algol60 \
                 (or algol / algol-60 / a60), flow-matic (or fm / b0), \
                 cobol60 (or cobol / cobol-60 / cob), macsyma (or mac), \
                 perl (or pl), python (or py), javascript (or js)", echo_release(other))),
        }
    }
}

impl Language {
    /// Whether this language's frontend resolves releases from a
    /// `releases.csv` inventory (LANG84 C4). Only those languages accept a
    /// `@<release>` suffix or a `Some(release)`.
    pub fn has_release_inventory(self) -> bool {
        matches!(
            self,
            Language::Perl | Language::Ruby | Language::Python | Language::JavaScript
        )
    }
}

/// A `--lang` value: a [`Language`] plus, optionally, the exact release
/// to compile against (LANG84 "Selection API").
///
/// `LanguageRequest::parse("perl@5.004_72")` splits on the **first** `@`;
/// the release text is passed to the frontend verbatim, which accepts only
/// an exact inventory ID. A plain [`Language`] converts into a request with
/// no release, so every `compile_file_to_*` entry point accepts either.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LanguageRequest {
    /// The source language.
    pub language: Language,
    /// The requested release ID, or `None` for the frontend's default.
    pub release: Option<String>,
}

impl LanguageRequest {
    /// Parse `<lang>` or `<lang>@<release>`.
    ///
    /// Only the shape is checked here. Whether the release exists is the
    /// frontend's question, answered at compile time with a typed
    /// [`LangAotError::UnknownRelease`] or [`LangAotError::ReleaseNotAvailable`].
    pub fn parse(s: &str) -> Result<Self, String> {
        let Some((language, release)) = s.split_once('@') else {
            return Ok(Self { language: Language::parse(s)?, release: None });
        };
        let language = Language::parse(language)?;
        if release.is_empty() {
            return Err(format!(
                "--lang {language}@ names no release; omit `@` for the default release"
            ));
        }
        Ok(Self { language, release: Some(release.to_string()) })
    }

    /// The requested release, if any.
    pub fn release(&self) -> Option<&str> {
        self.release.as_deref()
    }
}

impl From<Language> for LanguageRequest {
    fn from(language: Language) -> Self {
        Self { language, release: None }
    }
}

impl fmt::Display for LanguageRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.release {
            Some(release) => write!(f, "{}@{}", self.language, echo_release(release)),
            None => write!(f, "{}", self.language),
        }
    }
}

/// The most release text any `lang-aot` diagnostic echoes back.
const MAX_ECHOED_RELEASE_CHARS: usize = 64;

/// Bound and neutralize caller-supplied release text before it enters a
/// diagnostic: at most 64 characters, each passed through
/// `char::escape_debug`, so a newline or terminal escape in a `--lang`
/// value prints as visible `\n` / `\u{1b}` text instead of acting.
fn echo_release(release: &str) -> String {
    let mut chars = release.chars();
    let head: String = chars
        .by_ref()
        .take(MAX_ECHOED_RELEASE_CHARS)
        .flat_map(char::escape_debug)
        .collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

/// Make text from a public error field safe to print, whoever built it.
///
/// [`LangAotError::UnknownRelease`] and [`LangAotError::ReleaseNotAvailable`]
/// have public `String` fields, so `Display` cannot assume a constructor
/// already ran [`echo_release`]. This pass is the backstop, and it uses the
/// same Unicode tables as `echo_release` (`char::escape_debug`) rather than a
/// hand-picked list: every non-ASCII character that `escape_debug` considers
/// unprintable (bidi overrides, U+2028/U+2029, tag characters, Hangul
/// fillers, …) and every ASCII control becomes `\u{..}`-style text, and the
/// length is capped. `escape_debug` treats the blank Hangul fillers as
/// ordinary letters, so those four are escaped explicitly. Printable ASCII
/// — the backslash included — passes through untouched, so text
/// `echo_release` already escaped is not escaped a second time.
fn neutralize(text: &str) -> String {
    const MAX_SHOWN_CHARS: usize = 512;
    let mut chars = text.chars();
    let mut shown = String::new();
    for c in chars.by_ref().take(MAX_SHOWN_CHARS) {
        if c.is_ascii() && !c.is_ascii_control() {
            shown.push(c);
        } else if matches!(c, '\u{115F}' | '\u{1160}' | '\u{3164}' | '\u{FFA0}') {
            shown.extend(c.escape_unicode());
        } else {
            shown.extend(c.escape_debug());
        }
    }
    if chars.next().is_some() {
        shown.push('…');
    }
    shown
}

/// Detect a [`Language`] from a file extension.  Returns `None` if the
/// extension is missing or unrecognised — callers should fall back to
/// an explicit `--lang` flag in that case.
pub fn detect_language_from_path(path: &Path) -> Option<Language> {
    let ext = path.extension()?.to_str()?.to_lowercase();
    match ext.as_str() {
        "twig" => Some(Language::Twig),
        "nib" => Some(Language::Nib),
        "bf" | "b" => Some(Language::Brainfuck),
        "bas" | "basic" => Some(Language::DartmouthBasic),
        "oct" => Some(Language::Oct),
        "macrooct" => Some(Language::MacroOct),
        "mcl" | "lisp" => Some(Language::McCarthyLisp),
        "algol" | "alg" | "a60" => Some(Language::Algol60),
        "flowmatic" | "fm" | "b0" => Some(Language::FlowMatic),
        "cobol" | "cob" | "cbl" => Some(Language::Cobol60),
        "rb" => Some(Language::Ruby),
        "mac" => Some(Language::Macsyma),
        "pl" => Some(Language::Perl),
        "py" => Some(Language::Python),
        "js" => Some(Language::JavaScript),
        _ => None,
    }
}

/// Errors `lang-aot` surfaces to callers.
#[derive(Debug)]
pub enum LangAotError {
    /// The language doesn't have an IIR-emitting Rust frontend yet.
    UnsupportedLanguage {
        /// Which language was requested.
        language: Language,
        /// What the user/developer needs to do to unblock it.
        guidance: &'static str,
    },
    /// The requested release is not an inventory ID of this language
    /// (LANG84 C4.2), or the language has no release inventory at all.
    UnknownRelease {
        /// Which language the release was requested for.
        language: Language,
        /// The request, truncated and with control characters escaped.
        release: String,
        /// Up to five inventory IDs sharing the longest prefix with it.
        nearest: Vec<String>,
    },
    /// The release is in the inventory but cannot compile yet (LANG84 C4.3),
    /// for example because its grammar pair is still `pending`.
    ReleaseNotAvailable {
        /// Which language the release was requested for.
        language: Language,
        /// The inventory ID.
        release: String,
        /// Why it is not available, self-describing: `no grammar pair: pending`
        /// (Perl), `no grammar pair: grammar_stage none` or `no IIR profile…`
        /// (Ruby, Python). Shown as `release X cannot compile yet (stage)`.
        stage: String,
    },
    /// The frontend rejected the source (parse / type-check error).
    FrontendError {
        /// Which language's frontend failed.
        language: Language,
        /// Human-readable error from the frontend.
        message: String,
    },
    /// The shared AOT backend (twig-aot) rejected the IR.
    AotError(twig_aot::AotError),
    /// Filesystem I/O failure.
    Io(std::io::Error),
    /// The LLVM textual-IR backend rejected the IIR.
    ///
    /// Carries the human-readable string from `iir-to-llvm` (which already
    /// includes the failing function name and the unsupported op/type).
    LlvmBackendError(String),
    /// The universal JIT (`jit-core`) rejected or trapped while running the IIR
    /// (McCarthy W15). Carries the JIT/VM error string.
    JitBackendError(String),
    /// The RV32I backend rejected the IIR.
    ///
    /// Carries the human-readable string from `iir-to-riscv` (which
    /// already includes the failing function name and the unsupported
    /// op/type/operand).
    RiscvBackendError(String),
    /// The Intel 8008 backend rejected the IIR.
    ///
    /// Carries the human-readable string from `iir-to-intel8008`
    /// (which already includes the failing function name and the
    /// unsupported op/type/operand).
    Intel8008BackendError(String),
    /// The ARMv7 (A32) backend rejected the IIR.
    ///
    /// Carries the human-readable string from `iir-to-armv7` (which
    /// already includes the failing function name and the
    /// unsupported op/type/operand).
    Armv7BackendError(String),
    /// The Intel 4004 backend rejected the IIR.
    ///
    /// Carries the human-readable string from `iir-to-intel4004`
    /// (which already includes the failing function name and the
    /// unsupported op/type/operand).
    Intel4004BackendError(String),
    /// The GE-225 backend rejected the IIR.
    ///
    /// Carries the human-readable string from `iir-to-ge225` (which
    /// already includes the failing function name and the
    /// unsupported op/type/operand).  The GE-225 (1959) was the
    /// mainframe where Dartmouth BASIC was designed in 1964.
    Ge225BackendError(String),
    /// The IBM 704 backend rejected the IIR.
    ///
    /// Carries the human-readable string from `ibm704-backend`.
    /// L4 of the McCarthy Lisp implementation — closes the
    /// round-trip to the silicon Lisp was born on.
    Ibm704BackendError(String),
    /// The ARM1 (ARMv1) backend rejected the IIR.
    ///
    /// Carries the human-readable string from `arm1-backend` (which
    /// already includes the failing function name and the
    /// unsupported op/type/operand).  Second lane of the
    /// 9-architecture expansion following the historical-arch
    /// backend migration pattern.
    Arm1BackendError(String),
    /// The MOS 6502 backend rejected the IIR.
    ///
    /// Carries the human-readable string from `mos6502-backend` (which
    /// already includes the failing function name and the unsupported
    /// op/type/operand).  Fifth lane of the 9-architecture expansion
    /// following the historical-arch backend migration pattern.
    Mos6502BackendError(String),
    /// The Motorola 68000 backend rejected the IIR.
    ///
    /// Carries the human-readable string from `m68k-backend` (which
    /// already includes the failing function name and the unsupported
    /// op/type/operand).  Eighth lane of the 9-architecture expansion
    /// following the historical-arch backend migration pattern.
    M68kBackendError(String),
    /// The MIPS R2000 backend rejected the IIR.
    ///
    /// Carries the human-readable string from `mips-r2000-backend`
    /// (which already includes the failing function name and the
    /// unsupported op/type/operand).  First lane of the
    /// 9-architecture expansion following the historical-arch
    /// backend migration pattern.
    MipsR2000BackendError(String),
    /// The Zilog Z80 backend rejected the IIR.
    ///
    /// Carries the human-readable string from `z80-backend` (which
    /// already includes the failing function name and the
    /// unsupported op/type/operand).  Seventh lane of the
    /// 9-architecture expansion following the historical-arch backend
    /// migration pattern.  The Z80 (1976) powered the TRS-80, ZX
    /// Spectrum, MSX, the original Game Boy (via a variant core), and
    /// countless CP/M machines.
    Z80BackendError(String),
    /// The Intel 8051 (MCS-51) backend rejected the IIR.
    ///
    /// Carries the human-readable string from `intel8051-backend`
    /// (which already includes the failing function name and the
    /// unsupported op/type/operand).  Fourth lane of the
    /// 9-architecture expansion following the historical-arch
    /// backend migration pattern.
    Intel8051BackendError(String),
    /// The Intel 8086 backend rejected the IIR.
    ///
    /// Carries the human-readable string from `intel8086-backend` (which
    /// already includes the failing function name and the unsupported
    /// op/type/operand).  Ninth and **final** lane of the
    /// 9-architecture expansion following the historical-arch backend
    /// migration pattern.
    Intel8086BackendError(String),
    /// The SPARC V8 backend rejected the IIR.
    ///
    /// Carries the human-readable string from `sparc-v8-backend` (which
    /// already includes the failing function name and the
    /// unsupported op/type/operand).  Sixth lane of the
    /// 9-architecture expansion following the historical-arch
    /// backend migration pattern.
    SparcV8BackendError(String),
    /// The WebAssembly backend rejected the IIR.
    ///
    /// Carries the string from `iir-to-wasm` (a validation failure, or an
    /// op/type its WasmGC lowering does not yet handle).  WASM is the first of
    /// the modern *managed* targets the worked example reaches (LANG77 /
    /// McCarthy L3b-3).
    WasmBackendError(String),
    /// The JVM (Java class-file) backend rejected the IIR.
    ///
    /// Carries the string from `iir-to-jvm-class-file` (a validation failure, or
    /// an op/type its lowering does not yet handle).  The JVM is the second of
    /// the modern *managed* targets, replicating the WASM uniform-reference value
    /// model with `Object`/`Integer` boxing (LANG77 / McCarthy W3).
    JvmBackendError(String),
    /// The CLR (.NET CIL) backend rejected the IIR.
    ///
    /// Carries the string from `iir-to-cil-bytecode`.  The CLR is the third of
    /// the modern *managed* targets, replicating the WASM/JVM uniform-reference
    /// value model with `object`/boxing (LANG77 / McCarthy W6).
    ClrBackendError(String),
    /// The BEAM (Erlang VM) backend rejected the IIR.
    ///
    /// Carries the string from `iir-to-beam`.  BEAM uses the native **Erlang
    /// terms** value model (integers, atoms, list cells) rather than the
    /// structural uniform-reference model of WASM/JVM/CLR (LANG77 / McCarthy W9).
    BeamBackendError(String),
    /// The Intel 8080 backend rejected the IIR.
    ///
    /// Carries the human-readable string from `intel8080-backend` (which
    /// already includes the failing function name and the unsupported
    /// op/type/operand).  Third lane of the 9-architecture expansion —
    /// the 8080 (1974) is the 8008's direct successor and the CPU inside
    /// the Altair 8800.
    Intel8080BackendError(String),
    /// The module uses LANG83 standard operations the target backend refuses
    /// (`check_module_for`). Raised before any lowering pass runs, so a refused
    /// op is never miscompiled.
    UnsupportedOps(UnsupportedOps),
    /// A `host_read_byte` / `host_write_byte` use the backend cannot take:
    /// wrong operands, a read whose type hint cannot hold every result, a
    /// write not provably an integer (static backends), or a module that also
    /// uses the old I/O builtins (LANG83 A3). Raised before any lowering pass
    /// runs.
    InvalidHostOps(Vec<interpreter_ir::host_ops::HostOpError>),
    /// A rich I/O form could not be lowered onto the core prelude
    /// ([`prepare_module`]).
    CoreIo(iir_builtin_lowering::CoreIoError),
}

impl fmt::Display for LangAotError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LangAotError::UnsupportedLanguage { language, guidance } => write!(f,
                "lang-aot: no Rust IIR frontend for {language} yet — {guidance}"),
            LangAotError::UnknownRelease { language, release, nearest } => {
                // Every constructor here escapes `release` (`echo_release`,
                // or the frontend's own echo), so it is quoted rather than
                // `{:?}`-formatted, which would escape its backslashes a
                // second time; `neutralize` is the backstop for a value
                // built elsewhere, and is a no-op on escaped text.
                write!(f, "{language}: unknown release \"{}\"", neutralize(release))?;
                if !language.has_release_inventory() {
                    write!(f, " ({language} has no release inventory)")?;
                } else if !nearest.is_empty() {
                    let nearest: Vec<_> = nearest.iter().map(|id| neutralize(id)).collect();
                    write!(f, "; nearest inventory IDs: {}", nearest.join(", "))?;
                }
                Ok(())
            }
            LangAotError::ReleaseNotAvailable { language, release, stage } => write!(f,
                "{language}: release {} cannot compile yet ({})",
                neutralize(release), neutralize(stage)),
            LangAotError::FrontendError { language, message } => write!(f,
                "{language}: {message}"),
            LangAotError::AotError(e) => write!(f, "{e}"),
            LangAotError::Io(e) => write!(f, "io: {e}"),
            LangAotError::LlvmBackendError(m) => write!(f, "llvm: {m}"),
            LangAotError::JitBackendError(m) => write!(f, "jit: {m}"),
            LangAotError::WasmBackendError(m) => write!(f, "wasm: {m}"),
            LangAotError::JvmBackendError(m) => write!(f, "jvm: {m}"),
            LangAotError::ClrBackendError(m) => write!(f, "clr: {m}"),
            LangAotError::BeamBackendError(m) => write!(f, "beam: {m}"),
            LangAotError::RiscvBackendError(m) => write!(f, "riscv32: {m}"),
            LangAotError::Intel8008BackendError(m) => write!(f, "intel8008: {m}"),
            LangAotError::Armv7BackendError(m) => write!(f, "armv7: {m}"),
            LangAotError::Intel4004BackendError(m) => write!(f, "intel4004: {m}"),
            LangAotError::Ge225BackendError(m) => write!(f, "ge225: {m}"),
            LangAotError::Ibm704BackendError(m) => write!(f, "ibm704: {m}"),
            LangAotError::Arm1BackendError(m) => write!(f, "arm1: {m}"),
            LangAotError::Mos6502BackendError(m) => write!(f, "mos6502: {m}"),
            LangAotError::M68kBackendError(m) => write!(f, "m68k: {m}"),
            LangAotError::Intel8080BackendError(m) => write!(f, "intel8080: {m}"),
            LangAotError::MipsR2000BackendError(m) => write!(f, "mips-r2000: {m}"),
            LangAotError::Z80BackendError(m) => write!(f, "z80: {m}"),
            LangAotError::Intel8051BackendError(m) => write!(f, "intel8051: {m}"),
            LangAotError::Intel8086BackendError(m) => write!(f, "intel8086: {m}"),
            LangAotError::SparcV8BackendError(m) => write!(f, "sparc-v8: {m}"),
            LangAotError::UnsupportedOps(e) => write!(f, "{e}"),
            LangAotError::CoreIo(e) => write!(f, "core I/O: {e}"),
            LangAotError::InvalidHostOps(errors) => {
                let all: Vec<String> = errors.iter().map(ToString::to_string).collect();
                write!(f, "invalid host op: {}", all.join("; "))
            }
        }
    }
}

impl std::error::Error for LangAotError {}

impl From<twig_aot::AotError> for LangAotError {
    fn from(e: twig_aot::AotError) -> Self { LangAotError::AotError(e) }
}

impl From<std::io::Error> for LangAotError {
    fn from(e: std::io::Error) -> Self { LangAotError::Io(e) }
}

/// The most bytes any `compile_file_*` entry point reads from a source
/// file: 16 MiB, LANG84 C5's ceiling for a trusted caller.  No frontend
/// `lang-aot` drives accepts more (Twig refuses past 1 MiB, the LANG84
/// release paths past their `FrontendBudgets`), so reading more could only
/// be wasted memory; each frontend still applies its own, smaller budget
/// to what is read.
pub const MAX_SOURCE_FILE_BYTES: u64 = 16 << 20;

/// Read a source file within [`MAX_SOURCE_FILE_BYTES`] (#18474 security
/// review).
///
/// Every `compile_file_*` entry point used `std::fs::read_to_string`, which
/// reads a whole file before anything can measure it: a 10 GB file cost
/// 10 GB, `/dev/zero` never returned and a FIFO blocked forever.
/// `bounded_source_file` refuses anything but a regular file (without
/// blocking), checks the size first, and reads at most the limit plus one
/// byte.  Failures stay `LangAotError::Io`: `InvalidInput` for not a
/// regular file, `FileTooLarge` for over the limit.
fn read_source_file(src: &Path) -> std::io::Result<String> {
    bounded_source_file::read_to_string(src, MAX_SOURCE_FILE_BYTES)
}

impl From<UnsupportedOps> for LangAotError {
    fn from(e: UnsupportedOps) -> Self { LangAotError::UnsupportedOps(e) }
}

/// How the target engine knows what a value is at run time, which decides
/// what [`prepare_host_ops`] has to settle before code generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ValueTyping {
    /// Typed registers, no run-time tag (every native and managed column).
    Static,
    /// Every value carries its type, so a non-integer write traps by itself
    /// (BEAM).
    Tagged,
}

/// The shared part of lowering the LANG83 A3 host byte ops, run by every
/// code-generation entry point after the registry check:
///
/// 1. refuse a malformed instruction (shape, or the read's type hint) and a
///    module that mixes host ops with the old I/O builtins;
/// 2. on a [`ValueTyping::Static`] engine, refuse a write whose value is not
///    provably an integer or provably something else; and
/// 3. turn a write of a provably non-integer value into the `Trap.Type` it
///    means, so a backend with typed registers only ever writes integers.
fn prepare_host_ops(module: &mut IIRModule, typing: ValueTyping) -> Result<(), LangAotError> {
    let mut errors = interpreter_ir::host_ops::host_op_errors(module);
    if errors.is_empty() && typing == ValueTyping::Static {
        errors = interpreter_ir::host_ops::unproven_static_writes(module);
    }
    if !errors.is_empty() {
        return Err(LangAotError::InvalidHostOps(errors));
    }
    interpreter_ir::host_ops::trap_static_non_integer_writes(module);
    Ok(())
}

/// Compile source text to an [`IIRModule`] using the matching frontend.
///
/// `module_name` is used for diagnostics and as the IR module's
/// identifier; pick something descriptive (usually the input file's
/// stem).
///
/// All `Language` variants now have working Rust frontends — every
/// dispatch arm returns [`Ok`] on a well-formed program.  Errors
/// surface as [`LangAotError::FrontendError`] (parse / type / unsupported
/// construct).  `LangAotError::UnsupportedLanguage` is no longer
/// reachable from this function; it stays in the enum so adding a new
/// `Language` variant continues to be a single-arm change.
pub fn compile_source_to_iir(
    language: Language,
    source: &str,
    module_name: &str,
) -> Result<IIRModule, LangAotError> {
    compile_source_to_iir_at(language, None, source, module_name)
}

/// Compile source text to an [`IIRModule`] against exactly one release
/// (LANG84 "Selection API").
///
/// `release` is `None` for the frontend's `DEFAULT_RELEASE`, or an exact
/// inventory ID such as `Some("5.004_72")`. The produced module records the
/// resolved ID in `IIRModule::release`. Nothing falls back: an ID that is not
/// in the inventory is [`LangAotError::UnknownRelease`] (with up to five
/// suggestions), an inventoried ID without a grammar pair is
/// [`LangAotError::ReleaseNotAvailable`], and `Some(_)` for a language with
/// no release inventory is `UnknownRelease` too.
pub fn compile_source_to_iir_at(
    language: Language,
    release: Option<&str>,
    source: &str,
    module_name: &str,
) -> Result<IIRModule, LangAotError> {
    let mut module = frontend_iir_at(language, release, source, module_name)?;
    prepare_module(&mut module)?;
    Ok(module)
}

/// Make a module ready for an engine (LANG108 §17.3): every rich I/O form
/// (`print_i64`, `input_str`, …) becomes a call of a core prelude function
/// over the host byte ops. No engine implements those names, so every path
/// into one runs this: the source pipeline above and each `compile_iir_to_*`
/// entry point. Running it twice is the same as running it once.
///
/// An embedder that builds IIR itself and hands it to an engine calls this
/// (or [`iir_builtin_lowering::lower_core_io`], which it is) first.
pub fn prepare_module(module: &mut IIRModule) -> Result<(), LangAotError> {
    iir_builtin_lowering::lower_core_io(module).map_err(LangAotError::CoreIo)
}

/// The frontend half of [`compile_source_to_iir_at`]: source to the module as
/// the language's compiler writes it, rich forms and all.
///
/// No engine accepts this module as it is: pass it to [`prepare_module`] first.
/// It is for tools and tests that ask what a *frontend* emitted.
pub fn frontend_iir_at(
    language: Language,
    release: Option<&str>,
    source: &str,
    module_name: &str,
) -> Result<IIRModule, LangAotError> {
    if let (Some(release), false) = (release, language.has_release_inventory()) {
        return Err(LangAotError::UnknownRelease {
            language,
            release: echo_release(release),
            nearest: Vec::new(),
        });
    }
    match language {
        Language::Twig => {
            twig_ir_compiler::compile_source(source, module_name)
                .map_err(|e| LangAotError::FrontendError {
                    language,
                    message: format!("{e:?}"),
                })
        }
        Language::Nib => {
            nib_iir_compiler::compile_source(source, module_name)
                .map_err(|e| LangAotError::FrontendError {
                    language,
                    message: format!("{e:?}"),
                })
        }
        Language::Brainfuck => {
            let mut module = brainfuck_iir_compiler::compile_source(source, module_name)
                .map_err(|e| LangAotError::FrontendError {
                    language,
                    message: e,
                })?;
            lower_brainfuck_for_aot(&mut module);
            Ok(module)
        }
        Language::DartmouthBasic => {
            dartmouth_basic_iir_compiler::compile_source(source, module_name)
                .map_err(|e| LangAotError::FrontendError {
                    language,
                    message: format!("{e}"),
                })
        }
        Language::Oct => {
            oct_iir_compiler::compile_source(source, module_name)
                .map_err(|e| LangAotError::FrontendError {
                    language,
                    message: format!("{e}"),
                })
        }
        // Identical in shape to the `Oct` arm above, and that is the claim
        // PREP01 slice 1 set out to test: adding a preprocessor to a language
        // costs one frontend crate and one match arm. No lowering pass, no
        // backend change, and nothing downstream of here can tell the two
        // apart — `macrooct-iir-compiler` hands Oct's own `compile_ast` a pure
        // Oct token stream, so the module it returns is one Oct could have
        // produced from the hand-expanded source.
        Language::MacroOct => {
            coding_adventures_macrooct_iir_compiler::compile_source(source, module_name)
                .map_err(|e| LangAotError::FrontendError {
                    language,
                    message: format!("{e}"),
                })
        }
        Language::McCarthyLisp => {
            mccarthy_lisp_iir_compiler::compile_source(source, module_name)
                .map_err(|e| LangAotError::FrontendError {
                    language,
                    message: format!("{e}"),
                })
        }
        Language::Algol60 => {
            algol_iir_compiler::compile_source(source, module_name)
                .map_err(|e| LangAotError::FrontendError {
                    language,
                    message: format!("{e}"),
                })
        }
        Language::FlowMatic => {
            flow_matic_iir_compiler::compile_source(source, module_name)
                .map_err(|e| LangAotError::FrontendError {
                    language,
                    message: format!("{e}"),
                })
        }
        Language::Cobol60 => {
            cobol_iir_compiler::compile_source(source, module_name)
                .map_err(|e| LangAotError::FrontendError {
                    language,
                    message: format!("{e}"),
                })
        }
        // LANG84 phase 5b: exactly one profiled release (3.3.5–3.3.7), chosen
        // by the caller or `DEFAULT_RELEASE` (3.3.6), with the untrusted
        // budgets. The frontend's release errors map one for one onto the
        // same typed variants Perl's do; its `requested` is already bounded
        // and escaped, and its reason (`stage`) is self-describing.
        Language::Ruby => {
            use ruby_iir_compiler::FrontendError as Ruby;
            ruby_iir_compiler::compile_source_at(
                source,
                release,
                module_name,
                &ruby_iir_compiler::FrontendBudgets::default(),
            )
            .map_err(|e| match e {
                Ruby::UnknownRelease { requested, suggestions } => LangAotError::UnknownRelease {
                    language,
                    release: requested,
                    nearest: suggestions,
                },
                Ruby::ReleaseNotAvailable { release, stage } => {
                    LangAotError::ReleaseNotAvailable { language, release, stage }
                }
                other => LangAotError::FrontendError {
                    language,
                    message: format!("{other}"),
                },
            })
        }
        Language::Macsyma => {
            macsyma_iir_compiler::compile_source(source, module_name)
                .map_err(|e| LangAotError::FrontendError {
                    language,
                    message: format!("{e}"),
                })
        }
        // LANG84: exactly one checked release, chosen by the caller or the
        // frontend's DEFAULT_RELEASE. The frontend already bounds and escapes
        // any release text it echoes. The module uses only LANG83 registry
        // ops — `print` is `write_i64` — so no backend needs a Perl case.
        Language::Perl => {
            use perl_iir_compiler::FrontendError as Perl;
            perl_iir_compiler::compile_source_at(
                source,
                release,
                module_name,
                &perl_iir_compiler::FrontendBudgets::default(),
            )
            .map_err(|e| match e {
                Perl::UnknownRelease { release, nearest } => LangAotError::UnknownRelease {
                    language,
                    release,
                    nearest: nearest.iter().map(|id| id.to_string()).collect(),
                },
                Perl::ReleaseNotAvailable { release, stage } => {
                    LangAotError::ReleaseNotAvailable {
                        language,
                        release,
                        stage: format!("no grammar pair: {stage}"),
                    }
                }
                other => LangAotError::FrontendError {
                    language,
                    message: format!("{other}"),
                },
            })
        }
        // LANG84 phase 7b: exactly one profiled release (2.2 … 3.16.0a1),
        // chosen by the caller or `DEFAULT_RELEASE` (3.13.16), with the
        // untrusted budgets; the errors map exactly as Ruby's do. LANG79's
        // float pilot (`python_iir_compiler::compile_source`) is not
        // reachable from here.
        Language::Python => {
            use python_iir_compiler::FrontendError as Python;
            python_iir_compiler::compile_source_at(
                source,
                release,
                module_name,
                &python_iir_compiler::FrontendBudgets::default(),
            )
            .map_err(|e| match e {
                Python::UnknownRelease { requested, suggestions } => LangAotError::UnknownRelease {
                    language,
                    release: requested,
                    nearest: suggestions,
                },
                Python::ReleaseNotAvailable { release, stage } => {
                    LangAotError::ReleaseNotAvailable { language, release, stage }
                }
                other => LangAotError::FrontendError {
                    language,
                    message: format!("{other}"),
                },
            })
        }
        // LANG84 phase 6e: exactly one claiming edition (es2016 … es2025),
        // chosen by the caller or `DEFAULT_RELEASE` (es2020); the errors map
        // exactly as Ruby's and Python's do. The module is LANG83 registry
        // ops only, so no backend needs a JavaScript case.
        Language::JavaScript => {
            use javascript_iir_compiler::FrontendError as JavaScript;
            javascript_iir_compiler::compile_source_at(source, release, module_name).map_err(|e| {
                match e {
                    JavaScript::UnknownRelease { requested, suggestions } => {
                        LangAotError::UnknownRelease { language, release: requested, nearest: suggestions }
                    }
                    JavaScript::ReleaseNotAvailable { release, stage } => {
                        LangAotError::ReleaseNotAvailable { language, release, stage }
                    }
                    other => LangAotError::FrontendError { language, message: format!("{other}") },
                }
            })
        }
    }
}

/// The one place a `compile_file_to_*` entry point turns its source into
/// IIR, so a `--lang perl@<release>` request reaches the frontend from every
/// one of them (a plain [`Language`] is a request with no release).
fn compile_request_to_iir(
    request: impl Into<LanguageRequest>,
    source: &str,
    module_name: &str,
) -> Result<IIRModule, LangAotError> {
    let request = request.into();
    let module = compile_source_to_iir_at(request.language, request.release(), source, module_name)?;
    check_string_literals(&module)?;
    Ok(module)
}

/// The string-literal checks every column runs (`IIRModule::str_literal_errors`:
/// a literal over the string ceiling, a raw-byte `Operand::Bytes` outside
/// `str_const`'s literal), run on every module a source pipeline builds.
///
/// The native pipelines below hand each function straight to
/// `aot_core::specialise::aot_specialise`, which lifts a raw-byte literal to a
/// reserved CIR name that is not its bytes, and no other check stands in
/// front of those backends (LANG83 PR5b security re-review, L2-a). The
/// pipelines with their own validator (WASM, JVM, CLR, BEAM, LLVM, twig-aot)
/// run the same check again, which costs one pass.
fn check_string_literals(module: &IIRModule) -> Result<(), LangAotError> {
    let errors = module.str_literal_errors();
    if errors.is_empty() {
        Ok(())
    } else {
        Err(LangAotError::AotError(twig_aot::AotError::Compile(errors.join("; "))))
    }
}

// ---------------------------------------------------------------------------
// End-to-end pipelines: source → IIR → executable
//
// Each function is cfg-gated to the host that can actually link for the
// target — same policy as twig-aot.  Cross-OS object emission goes
// through `compile_object_to_disk` instead.
// ---------------------------------------------------------------------------

/// Cross-platform: source → IIR → textual LLVM IR (`.ll`) on disk.
///
/// Unlike the native-executable pipelines below, this one does **not** link
/// or run the LLVM toolchain — it just writes a `.ll` file.  Downstream
/// `llc` / `opt` invocations are the caller's responsibility.
///
/// No `cfg(target_os = ...)` gating: emitting text is platform-agnostic.
/// Pair this with `--emit=llvm-ir` on the `lang-aot` CLI.
///
/// Errors:
///
/// * `FrontendError` — the language-specific frontend rejected the source.
/// * `LlvmBackendError` — the IIR contained an op or type the LLVM backend
///   does not yet handle (the error message names the function and op).
/// * `UnsupportedOps` — the module uses a LANG83 registry op the LLVM
///   backend declares `Refused`.
/// * `Io` — failed to read the input or write the output.
pub fn compile_file_to_llvm_ir(
    src: &Path,
    out: &Path,
    language: impl Into<LanguageRequest>,
) -> Result<(), LangAotError> {
    let source = read_source_file(src)?;
    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("lang");
    let mut module = compile_request_to_iir(language, &source, stem)?;
    // LANG83: this textual-IR path lowers directly rather than through
    // `compile_iir_to_llvm`, so it must run the registry check itself —
    // every code-generation entry point refuses unsupported ops before
    // any backend sees them.
    prepare_module(&mut module)?;
    check_module_for(Backend::Llvm, &module)?;
    prepare_host_ops(&mut module, ValueTyping::Static)?;

    // Use the stem as both the LLVM module-id and the default triple stays
    // at iir-to-llvm's deterministic `x86_64-unknown-linux-gnu` so test
    // output is reproducible across CI runners.
    let cfg = iir_to_llvm::IIRLlvmConfig::new(stem);
    let ll = iir_to_llvm::lower_iir_to_llvm(&module, &cfg)
        .map_err(|e| LangAotError::LlvmBackendError(format!("{e}")))?;

    std::fs::write(out, ll)?;
    Ok(())
}


/// Is a **parameter** of this type part of a tagged calling boundary?
///
/// Any reference type is, `ref<any>` included. This is a statement about the
/// ABI, not about the heap: a caller boxes its argument to satisfy a `ref<any>`
/// parameter, so narrowing that callee to a machine type breaks the contract on
/// both sides. `((LAMBDA (X) X) 5)` narrowed its lambda to `i32` while `main`
/// still boxed the 5, and the CLR died unboxing a value that was never a box —
/// `System.AccessViolationException` inside `CastHelpers.Unbox`.
fn is_tagged_boundary_param(t: &str) -> bool {
    t == "symbol" || t.starts_with("ref<")
}

/// Is this **instruction** type hint evidence that a function runs on the
/// heap/tagged model, and so must not be narrowed?
///
/// A concrete reference (`ref<LispyPair>`, `ref<Foo>`) or a `symbol` is. A bare
/// `ref<any>` is **not**: as an instruction hint it says "this value is
/// dynamic", which is a statement about how much the frontend knew, not about
/// whether a heap object exists. A McCarthy program that is just `42` has a
/// `ref<any>` result and touches no heap at all, and narrowing it is exactly
/// what lets its entry return an `int` the process can exit with.
///
/// Real heap use is detected from the ops (`alloc`/`field_load`/… and the lisp
/// builtins), which is evidence a type hint cannot fake.
fn is_heap_evidence_hint(t: &str) -> bool {
    t == "symbol" || (t.starts_with("ref<") && t != "ref<any>")
}

/// Is this a *dynamic* type hint that a provably-scalar function may narrow to a
/// concrete machine type?
///
/// `ref<any>` (a tagged dynamic value) and bare `any` / `polymorphic` (a
/// statically unresolved one) are different statements — see `is_heap_model_type`
/// — but both are narrowable once the surrounding function is known to be
/// scalar.
fn is_narrowable_dynamic(t: &str) -> bool {
    t == "any" || t == "polymorphic" || t == "ref<any>"
}

/// Concretise a **scalar** module's dynamic values to `i64` for the
/// LLVM backend (LANG77 / McCarthy W12a). The LLVM backend is a typed SSA IR, so
/// — like wasm/JVM/CLR/BEAM — a polymorphic scalar value must be given a concrete
/// type before lowering; for a pure-integer McCarthy program that type is `i64`.
/// Heap/reference functions (cons/symbols/lambda — the tagged-word value model
/// routed through `dynval_runtime.c`, W12b+) are left alone.
fn concretize_scalar_any_for_llvm(module: &mut IIRModule) {
    // `box`/`unbox` are heap-model evidence too. The old code caught them
    // incidentally, because a `ref<any>` instruction hint counted as evidence;
    // now that it does not, a module whose ONLY tagged-model signal is a
    // box/unbox pair would be narrowed while those ops survive.
    const HEAP_OPS: &[&str] =
        &["alloc", "field_load", "field_store", "is_null", "box", "unbox"];
    // Both spellings: the frontend's names, and the `dyn_*` names the earlier
    // representation passes rename them to. Whichever form survives to this
    // point is unfakeable evidence that the function is on the tagged value
    // model — unlike a `ref<any>` type hint, which only says the value is
    // dynamic. `(ATOM 7)` reaches here as `dyn_is_pair` (its `not` is inline word tests) and has no
    // other evidence, so omitting these names silently narrowed a tagged
    // program to machine ints.
    const LISP_BUILTINS: &[&str] = &[
        "cons", "car", "cdr", "pair?", "not", "equal?", "null?",
        // LANG83 PR7f's registered dynamic-value primitives (Lisp's truthiness,
        // `not`, `equal?` and exit code are module IIR over them since PR7f-2).
        "dyn_pair_new", "dyn_pair_first", "dyn_pair_rest", "dyn_is_pair", "dyn_is_nil",
        "dyn_box_int", "dyn_unbox_int", "dyn_tag", "dyn_nil", "dyn_symbol",
    ];
    let module_uses_lisp = module.functions.iter().any(|func| {
        func.params.iter().any(|(_, t)| is_tagged_boundary_param(t))
            || func.instructions.iter().any(|i| {
                HEAP_OPS.contains(&i.op.as_str())
                    || (i.op == "call_builtin"
                        && matches!(i.srcs.first(),
                            Some(interpreter_ir::Operand::Var(n)) if LISP_BUILTINS.contains(&n.as_str())))
                    || is_heap_evidence_hint(&i.type_hint)
            })
    });
    for func in &mut module.functions {
        // Whole-module, not per-function — a `call` couples caller and callee
        // value models (see the CLR/JVM helpers for the failure this prevents).
        let uses_lisp = module_uses_lisp;
        if uses_lisp {
            continue; // tagged-word C-runtime value model — W12b+.
        }
        if is_narrowable_dynamic(&func.return_type) {
            func.return_type = "i64".to_string();
        }
        for instr in &mut func.instructions {
            if is_narrowable_dynamic(&instr.type_hint) {
                instr.type_hint = "i64".to_string();
            }
        }
    }
}

/// Cross-platform: source → IIR → **LLVM IR text** (`.ll`) for the default,
/// reproducible target (`x86_64-unknown-linux-gnu`) — McCarthy W12a.
///
/// The fifth `--emit` value model and the first **tagged-word** target (the
/// LLVM/AOT/JIT family that links the shared `dynval_runtime.c`, as opposed to the
/// managed object models of wasm/JVM/CLR or BEAM's native terms). This scalar
/// run-foundation concretises `any`→`i64` and lowers to LLVM IR; the cons /
/// predicate / symbol / lambda lowering (`call __dyn_*`) is W12b+.
pub fn compile_source_to_llvm(
    language: Language,
    source: &str,
    module_name: &str,
) -> Result<String, LangAotError> {
    compile_source_to_llvm_with_target(language, source, module_name, "x86_64-unknown-linux-gnu")
}

/// As [`compile_source_to_llvm`], but with a caller-chosen target triple. The
/// **verify-by-running** harness passes the *host* triple (`clang -dumpmachine`)
/// so `clang -x ir <out>.ll` produces a native executable that runs on the test
/// machine — the LLVM analogue of `wasm-runtime` / the `clr-simulator` / real
/// `erl`, but using the real `clang` already on the box.
pub fn compile_source_to_llvm_with_target(
    language: Language,
    source: &str,
    module_name: &str,
    target_triple: &str,
) -> Result<String, LangAotError> {
    let module = compile_source_to_iir(language, source, module_name)?;
    compile_iir_to_llvm(module, module_name, target_triple)
}

/// The IIR-level LLVM entry point: an already-built [`IIRModule`] → textual
/// LLVM IR for `target_triple`. [`compile_source_to_llvm_with_target`] is this
/// plus the frontend; a test or tool that builds IIR directly (the LANG83
/// conformance corpus) calls it without a source language.
///
/// Runs [`check_module_for`] first (LANG83), so a standard op LLVM refuses is a
/// typed [`LangAotError::UnsupportedOps`] before any lowering pass runs.
pub fn compile_iir_to_llvm(
    mut module: IIRModule,
    module_name: &str,
    target_triple: &str,
) -> Result<String, LangAotError> {
    prepare_module(&mut module)?;
    check_module_for(Backend::Llvm, &module)?;
    prepare_host_ops(&mut module, ValueTyping::Static)?;
    // The program's own functions may not take a runtime symbol's name
    // (`__twig_*`, `__gc_*`, any `__dyn_*` but the pass helpers) or share a
    // name. The executable links the same C runtime and gc-core-capi as the
    // native column, and a program `define i64 @__gc_alloc_kind(…)` would
    // stand in for the collector's allocator for every caller in the runtime.
    // It is twig-aot's link-step check, shared so the two columns refuse the
    // same names (security review).
    twig_aot::check_program_function_names(&module).map_err(|e| {
        LangAotError::LlvmBackendError(match e {
            twig_aot::AotError::Linker { stderr, .. } => stderr,
            other => other.to_string(),
        })
    })?;
    // E6d-8: lower dynamic `global_get`/`global_set` → `global_load`/`global_store`
    // before the value-model passes (as the native twig-aot path does).
    iir_builtin_lowering::lower_global_io(&mut module);
    // The TAGGED-WORD lisp pipeline (McCarthy W12b) — the SAME passes the native
    // AOT path runs, NOT the managed structural pass. `lower_heap_builtins_runtime`
    // turns cons/car/cdr/pair?/equal?/not into `call_builtin "dyn_*"`;
    // `intern_symbols` assigns each symbol a tagged immediate; `lower_dyn_repr`
    // boxes integer literals to tagged words and inserts the final `dyn_unbox_int`
    // so the result is a plain `i64`. `iir-to-llvm` then lowers each `dyn_*` to a
    // `call @__dyn_*` into `dynval_runtime.c`. A no-op for a scalar program.
    // E6d-7a-LLVM: closures on the LLVM column. The dispatcher's dynamic `=`
    // index test needed the `iir-to-llvm` comparison-width fix (a `"bool"`-typed
    // `cmp_eq` no longer emits `icmp i1` on an i64); with that landed, LLVM joins
    // NativeAot + WASM. Runs before the runtime heap lowering (which lowers the
    // `cons`/`car`/`cdr` this pass emits).
    iir_builtin_lowering::lower_closures_to_heap(&mut module).map_err(|e| LangAotError::LlvmBackendError(e.to_string()))?;
    iir_builtin_lowering::lower_heap_builtins_runtime(&mut module).map_err(|e| LangAotError::LlvmBackendError(e.to_string()))?;
    iir_builtin_lowering::lower_dynamic_arith(&mut module);
    iir_builtin_lowering::intern_symbols(&mut module);
    // Refuses a module that defines or calls a compiler-reserved `__lisp_*`
    // name (LANG83 PR7f-2 security review): the pass marks its Lisp rules with
    // those names, so a program function carrying one could stand in for them.
    iir_builtin_lowering::lower_dyn_repr(&mut module).map_err(|e| LangAotError::LlvmBackendError(e.to_string()))?;
    // E6d-2b: rewrite the generic `box`/`unbox` ops that `lower_dynamic_arith`
    // emitted into `dyn_box_int`/`dyn_unbox_int` runtime calls — the tagged-i64
    // (LLVM) representation, which `iir-to-llvm`'s `DYN_BUILTINS` table lowers to
    // `call @__dyn_box_int` / `__dyn_unbox_int`. (The structural backends keep
    // the generic ops; this runs only on the native/LLVM pipeline.)
    iir_builtin_lowering::lower_box_unbox_to_runtime_calls(&mut module);
    // Concretise any residual scalar `any` (a pure-integer program never enters
    // the lisp passes above) to `i64`.
    concretize_scalar_any_for_llvm(&mut module);
    let cfg = iir_to_llvm::IIRLlvmConfig::new(module_name).with_target(target_triple);
    iir_to_llvm::lower_iir_to_llvm(&module, &cfg)
        .map_err(|e| LangAotError::LlvmBackendError(format!("{e}")))
}

/// Concretise the polymorphic `"any"`/`"polymorphic"` type hints of a **purely
/// scalar** function to `"i64"`, so it can flow through the typed WASM backend
/// (LANG77 / McCarthy L3b-3a-2).
///
/// `iir-to-wasm` requires concrete types — it rejects `"any"` (a lisp
/// `LispyValue`, which on the native path is just a tagged machine word but on
/// WasmGC is `anyref`). For a function with **no heap / reference ops**
/// (`alloc`/`field_*`/`is_null` or any `dyn_*`/`cons`/`car`/`cdr` builtin),
/// every value is a machine integer, so `"any"` safely means `"i64"`. We do
/// **not** touch functions that use the heap (cons cells, symbols) — those
/// need the boxed-`anyref` value model, a follow-up slice (L3b-3a-3).
fn concretize_scalar_any_for_wasm(module: &mut IIRModule) {
    // Per-function, using the EXACT SAME partition `lower_dyn_repr_structural`
    // (the sibling structural/boxing pass) uses to decide which functions get
    // the uniform-anyref treatment — `iir_builtin_lowering::lisp_functions`,
    // which seeds from heap ops / lisp params per function and then closes
    // under *calling* (a caller of a lisp function is itself lisp, which is
    // the caller/callee-coupling safety net a `call` needs: see that
    // function's own doc comment).
    //
    // This used to be a separate whole-module heuristic here ("does ANY
    // function anywhere in the module show heap evidence?"), which mostly
    // agreed with `lower_dyn_repr_structural`'s per-function partition but
    // disagreed for a closure body with no heap evidence of its own — e.g. a
    // Twig `(lambda (x) x)` compiles to `fn __lambda_0(x: any) { ret x }`,
    // whose body has no `alloc`/`box`/heap-builtin anywhere. The structural
    // pass correctly left it alone (it is a raw-model closure body, not a
    // tagged one — its only caller, the synthesized closure dispatcher,
    // already unboxes the argument and re-boxes the result around it). But
    // the whole-module check here saw heap evidence elsewhere in the SAME
    // module (that dispatcher) and skipped concretizing every function,
    // including this one — so its `ret x` instruction's `"any"` type hint
    // reached `iir-to-wasm`'s validator unconcretized and was rejected
    // outright: `ValidationFailed(["UntypedInstruction: ... has type_hint
    // \"any\""])` (`closure_identity_returns_captured_value`). Reusing one
    // function for both passes' partitions makes that disagreement
    // structurally impossible: a function is either lisp or it isn't, and
    // both passes now ask the identical question.
    let lisp_funcs = iir_builtin_lowering::lisp_functions(module);
    for func in &mut module.functions {
        if lisp_funcs.contains(&func.name) {
            continue; // boxed-anyref value model — out of scope for the scalar slice.
        }
        // Pure scalar function: every `any`/`polymorphic` value is an i64.
        if is_narrowable_dynamic(&func.return_type) {
            func.return_type = "i64".to_string();
        }
        // Concretize the **parameters** too, not just the return type and the
        // instruction hints — mirroring `concretize_scalar_any_for_jvm`'s own
        // param loop (same reasoning: a caller/callee signature must agree).
        // This was unreachable dead code for as long as this pass never
        // actually touched a closure body (every such function was skipped by
        // the old whole-module check above); now that a raw-model closure
        // body like `fn __lambda_0(x: any) { ret x }` reaches this loop, its
        // `x: any` param needs concretizing exactly like its `ret` does — the
        // synthesized dispatcher already calls it with an unboxed `i64`
        // argument (see `closure_heap::build_dispatcher`'s `extract` helper),
        // so leaving the declared param type at `any` (which `iir-to-wasm`
        // falls back to mapping as `i32`) produced a real call-site type
        // mismatch: `TypeMismatch: expected I64, found I32`.
        for (_, ty) in &mut func.params {
            if is_narrowable_dynamic(ty) {
                *ty = "i64".to_string();
            }
        }
        for instr in &mut func.instructions {
            if is_narrowable_dynamic(&instr.type_hint) {
                instr.type_hint = "i64".to_string();
            }
        }
    }
}

/// Cross-platform: source → IIR → **WebAssembly** module bytes (LANG77 / L3b-3a).
///
/// The first of the modern *managed* `--emit` targets. Unlike the native
/// pipeline — which routes the lisp value model through the linked C runtime
/// (tagged `LispyValue`s) — the managed backends have their own typed object
/// model, so we run the **structural** heap lowering
/// (`iir_builtin_lowering::lower_heap_builtins`: `cons`/`car`/`cdr`/`null?` →
/// `alloc`/`field_*`/`is_null`, materialised by `iir-to-wasm` as WasmGC
/// `$LispyPair` structs), then concretise scalar `"any"` values to `i64`.
///
/// **As of L3b-3a-2, scalar McCarthy programs emit a runnable `.wasm`** (e.g.
/// `42` → a module whose `main` returns `i64 42`, verified by running it on the
/// in-repo `wasm-runtime`). Cons/symbol programs need the boxed-`anyref` value
/// model (a follow-up slice) and are not yet supported here.
///
/// Emitting bytes is platform-agnostic — no `cfg(target_os = ...)` gate.
///
/// # Errors
/// * `FrontendError` — the frontend rejected the source.
/// * `WasmBackendError` — `iir-to-wasm` rejected the (lowered) IIR.
pub fn compile_source_to_wasm(
    language: Language,
    source: &str,
    module_name: &str,
) -> Result<Vec<u8>, LangAotError> {
    compile_iir_to_wasm(compile_source_to_iir(language, source, module_name)?)
}

/// The IIR-level WASM entry point: an already-built [`IIRModule`] → encoded
/// wasm bytes. Runs [`check_module_for`] first (LANG83).
pub fn compile_iir_to_wasm(mut module: IIRModule) -> Result<Vec<u8>, LangAotError> {
    prepare_module(&mut module)?;
    check_module_for(Backend::Wasm, &module)?;
    prepare_host_ops(&mut module, ValueTyping::Static)?;
    // E6d-8: lower `call_builtin "global_get"/"global_set"` (a forward-referenced
    // or closure-captured Twig `define`) to `global_load`/`global_store` — the
    // typed-global ops the code-gen backends accept. The native `twig-aot`
    // pipeline already runs this as step 0; the managed pipelines were missing it,
    // so a dynamic global reached the backend as an unsupported `call_builtin`.
    // A no-op for a module with no global builtins. Runs first (before the repr
    // passes), matching twig-aot's ordering.
    iir_builtin_lowering::lower_global_io(&mut module);
    // E6d-7a: lower closures to the cons-heap form + a synthesized dispatcher
    // BEFORE `lower_heap_builtins`, so the `cons`/`car`/`cdr` this pass emits are
    // then lowered by it. WASM has no native closure model (JVM/CLR/native/LLVM
    // do), so this is the WASM-only path; a no-op for a closure-free module.
    iir_builtin_lowering::lower_closures_to_heap(&mut module).map_err(|e| LangAotError::WasmBackendError(e.to_string()))?;
    // Managed backends consume the structural cons form (not the native
    // runtime-call form). A no-op for a module without cons builtins.
    iir_builtin_lowering::lower_heap_builtins(&mut module).map_err(|e| LangAotError::WasmBackendError(e.to_string()))?;
    iir_builtin_lowering::lower_dynamic_arith(&mut module);
    // Intern symbol literals to distinct integers in a reserved range, so each
    // distinct symbol is a unique value (boxed as `i31ref`) and `EQ` compares
    // them with `i32.eq` — `(EQ 'A 'A)` true, `(EQ 'A 'B)` false (LANG77 / W1).
    // A no-op for a module with no symbol literals. Before the repr pass.
    iir_builtin_lowering::intern_symbols_structural(&mut module);
    // The two representation passes partition the module's functions:
    //   • heap-using functions → the structural pass boxes their integer atoms
    //     as `i31ref` and unboxes the entry result (uniform-anyref value model);
    //   • pure-scalar functions → `concretize_scalar_any_for_wasm` retypes their
    //     `any` to `i64`.
    // Together they leave every value concretely typed (LANG77 / L3b-3a-3c).
    iir_builtin_lowering::lower_dyn_repr_structural(&mut module);
    concretize_scalar_any_for_wasm(&mut module);
    // Stack backends address every value operand through a slot, so an inline
    // literal (COBOL's `ADD 7 TO R` → `add _acc0, 7`) is a shape they cannot
    // lower even though the IIR contract allows it. Materialize those literals
    // into `const` temporaries LAST, after every other pass has finished
    // rewriting instructions — a pass that runs earlier would miss the operands
    // its successors introduce.
    iir_builtin_lowering::materialize_immediate_operands(&mut module);

    let config = iir_to_wasm::IIRWasmConfig::default();
    let wasm = iir_to_wasm::lower_iir_to_wasm(&module, &config)
        .map_err(|e| LangAotError::WasmBackendError(format!("{e:?}")))?;
    iir_to_wasm::encode_module(&wasm)
        .map_err(|e| LangAotError::WasmBackendError(format!("{e:?}")))
}

/// Does this module print or read a **number** through the core prelude?
///
/// The I/O forms a frontend writes (`print_i64`, `input_i64`, …) are gone by
/// the time a backend sees the module: [`prepare_module`] has turned each into
/// a `call` of a `__prelude_*` function. What remains of "this module prints a
/// 64-bit number" is *which* prelude function it reaches.
///
/// | prelude function      | the `i64` in it is    | wide? |
/// |-----------------------|-----------------------|-------|
/// | `__prelude_write_i64` | the number printed    | yes   |
/// | `__prelude_print_i64` | the number printed    | yes   |
/// | `__prelude_input_i64` | the number read       | yes   |
/// | `__prelude_input_more`| a flag, wide as before| yes   |
/// | `__prelude_putchar`   | one byte              | no    |
/// | the string helpers    | lengths and bytes     | no    |
///
/// The declared types cannot make this call: `putchar(i64)` takes a byte, and
/// every program that prints a line reaches it. Counting it would leave COBOL's
/// `DISPLAY` modules on the wide model, which the JVM backend cannot yet emit
/// for an `and`/`or` of two comparisons. The bodies are no help either:
/// `write_i64` is built from width-agnostic `div` / `mul` / `sub` and small
/// constants, and nothing in it says "64 bits".
///
/// Why it matters: narrowing turns `__prelude_write_i64(J)V` into `(I)V`, and
/// `100000 * 100000` then prints `1410065408` with no error anywhere.
fn reaches_number_prelude(module: &IIRModule) -> bool {
    use interpreter_ir::core_prelude::{INPUT_I64, INPUT_MORE, PRINT_I64, WRITE_I64};
    let carries_number = |name: &str| [WRITE_I64, PRINT_I64, INPUT_I64, INPUT_MORE].contains(&name);
    module.functions.iter().any(|func| {
        carries_number(&func.name)
            || func.instructions.iter().any(|i| {
                i.op == "call"
                    && matches!(i.srcs.first(),
                        Some(interpreter_ir::Operand::Var(n)) if carries_number(n))
            })
    })
}

/// Retype a **scalar** module's `any`/`polymorphic`/`i64` values to JVM `i32`,
/// for the JVM run-foundation (LANG77 / McCarthy W3a). Like
/// `concretize_scalar_any_for_wasm`, but the managed target here is the JVM, and
/// the in-repo `jvm-simulator` (used to verify) is a 32-bit integer machine — so
/// a scalar program's entry returns `int` (`ireturn`), not `long`. We leave
/// heap/reference functions alone (cons/symbols/lambda are W3b+, where the
/// uniform-`Object` value model lands).
fn concretize_scalar_any_for_jvm(module: &mut IIRModule) {
    // `box`/`unbox` are heap-model evidence too. The old code caught them
    // incidentally, because a `ref<any>` instruction hint counted as evidence;
    // now that it does not, a module whose ONLY tagged-model signal is a
    // box/unbox pair would be narrowed while those ops survive.
    const HEAP_OPS: &[&str] =
        &["alloc", "field_load", "field_store", "is_null", "box", "unbox"];
    // Both spellings: the frontend's names, and the `dyn_*` names the earlier
    // representation passes rename them to. Whichever form survives to this
    // point is unfakeable evidence that the function is on the tagged value
    // model — unlike a `ref<any>` type hint, which only says the value is
    // dynamic. `(ATOM 7)` reaches here as `dyn_is_pair` (its `not` is inline word tests) and has no
    // other evidence, so omitting these names silently narrowed a tagged
    // program to machine ints.
    const LISP_BUILTINS: &[&str] = &[
        "cons", "car", "cdr", "pair?", "not", "equal?", "null?",
        // LANG83 PR7f's registered dynamic-value primitives (Lisp's truthiness,
        // `not`, `equal?` and exit code are module IIR over them since PR7f-2).
        "dyn_pair_new", "dyn_pair_first", "dyn_pair_rest", "dyn_is_pair", "dyn_is_nil",
        "dyn_box_int", "dyn_unbox_int", "dyn_tag", "dyn_nil", "dyn_symbol",
    ];
    // Concretization is a **whole-module** decision, not a per-function one,
    // because a `call` couples a caller and callee's value models: the caller
    // pushes the argument and consumes the result at the callee's *declared*
    // width, so if the two functions disagree the emitted bytecode is invalid.
    //
    // Concretely: if **any** function in the module needs the wide i64 model,
    // the whole scalar module stays at i64, keeping every cross-function call
    // signature consistent — `main` would otherwise `invokestatic` a narrowed
    // helper with a `long` argument and real `java` would reject the class.
    //
    // LANG83 PR1b: the `i64_div_floor` / `i64_mod_floor` ops are *defined* on
    // i64 (their `MIN / -1` edge is an i64 fact) — narrowing a module that uses
    // them to i32 would change their semantics, so they keep the module wide.
    //
    // LANG83 PR4: the same holds for the overflow-checked `i64_*_ovf` ops,
    // whose trap fires at the i64 bounds. Rather than extend a hand-kept list
    // (which is how a new i64 op gets forgotten), the op side is *derived*:
    // every registry Op with an `i64` operand type is wide-model evidence.
    //
    // LANG83 PR7b: an Op that reads an `f64` (`f64_digits`, whose integer
    // result reaches 10^17) is evidence too. Such a module computes with
    // reals, and real modules keep their declared widths (see
    // `module_uses_real_values` below) — but that check reads type hints,
    // and an `f64` literal propagated straight into the op leaves none.
    //
    // No I/O builtin appears here (LANG108): `prepare_module` has already
    // lowered them to calls of prelude functions, which are judged by name
    // instead (`reaches_number_prelude` below).
    let is_wide_i64_op = |op: &str| {
        interpreter_ir::op_registry::lookup(op).is_some_and(|spec| {
            spec.kind == interpreter_ir::op_registry::OpKind::Op
                && (spec.operand_types.contains(&"i64") || spec.operand_types.contains(&"f64"))
        })
    };
    let module_has_wide_i64_op = module
        .functions
        .iter()
        .any(|f| f.instructions.iter().any(|i| is_wide_i64_op(&i.op)));
    // A module that prints or reads a number computes values the host sees at
    // 64 bits.
    let module_does_number_io = reaches_number_prelude(module);
    // Narrowing an explicit i64 constant that does not fit in i32 is a semantic
    // change, even when the module does not use a wide host builtin. COBOL's
    // fixed-point lowering is the first frontend to make this observable: a
    // nested COMPUTE division materialises 10^12 for its scale-12 intermediate.
    // Converting that instruction to `const i32` truncated the multiplier and
    // made real Java print 000000 instead of 000533.
    //
    // Keep the decision module-wide for the same call-signature reason as
    // `module_has_wide_i64_op`: callers and callees must agree on one scalar width.
    let module_has_wide_i64_constant = module.functions.iter().any(|func| {
        func.instructions.iter().any(|instr| {
            instr.type_hint == "i64"
                && instr.srcs.iter().any(|src| {
                    matches!(src, interpreter_ir::Operand::Int(value)
                        if i32::try_from(*value).is_err())
                })
        })
    });
    // The i32 rewrite exists only for the legacy integer-only simulator.
    // Mixed real/integer modules already require real Java, so preserve their
    // declared integer widths too. Small literals do not imply small results:
    // BASIC RND's 48271 * 48271 overflows i32 before its modulo, even though
    // neither operand nor modulus needs a wide literal. Retain the decision
    // module-wide so helper signatures and global accesses stay consistent.
    let is_real = |ty: &str| matches!(ty, "f32" | "f64");
    let module_uses_real_values = module.functions.iter().any(|func| {
        is_real(&func.return_type)
            || func.params.iter().any(|(_, ty)| is_real(ty))
            || func.instructions.iter().any(|instr| is_real(&instr.type_hint))
    });
    // Whole-module, not per-function: a `call` couples a caller's and callee's
    // value models. Narrowing `main` while its callee `lambda_0` keeps a tagged
    // `object` boundary produced a caller that stores the call's `object` result
    // into an `int32` local — `System.InvalidProgramException` on the CLR, and a
    // verifier rejection on the JVM. If ANY function is on the tagged model, no
    // function in the module is narrowed.
    let module_uses_lisp = module.functions.iter().any(|func| {
        func.params.iter().any(|(_, t)| is_tagged_boundary_param(t))
            || func.instructions.iter().any(|i| {
                HEAP_OPS.contains(&i.op.as_str())
                    || (i.op == "call_builtin"
                        && matches!(i.srcs.first(),
                            Some(interpreter_ir::Operand::Var(n)) if LISP_BUILTINS.contains(&n.as_str())))
                    || is_heap_evidence_hint(&i.type_hint)
            })
    });
    for func in &mut module.functions {
        if module_uses_lisp {
            continue; // uniform-Object value model — JVM W3b+.
        }
        // A module with a wide op, number I/O, a wide constant or
        // real values keeps the **wide** i64 value model, to preserve values and stay
        // call-signature-consistent across callers and callees. (Concretization
        // exists only because the in-repo `jvm-simulator` is a 32-bit machine.)
        if module_has_wide_i64_op
            || module_does_number_io
            || module_has_wide_i64_constant
            || module_uses_real_values
        {
            continue;
        }
        let to_i32 = |t: &str| is_narrowable_dynamic(t) || t == "i64";
        if to_i32(&func.return_type) {
            func.return_type = "i32".to_string();
        }
        // Concretize the **parameters** too, not just the return type and the
        // instruction hints. A scalar helper such as Nib's `double(x: u8)` widens
        // its parameter to `i64`; if we retype the body to `i32` but leave the
        // parameter `i64`, the emitted method's signature is the inconsistent
        // `(J)I` and its body does `iadd`/`ireturn` on a `long` parameter. Array
        // formals need the same lockstep: an `array<i64>` descriptor must become
        // `array<i32>` when its element accesses become `iaload`/`iastore`.
        // Otherwise the signature accepts a `long[]` while the body expects an
        // `int[]`, which a real JVM rejects during verification. The lisp/`any`
        // parameters were already skipped by the `uses_lisp` guard above.
        for (_, ty) in &mut func.params {
            if to_i32(ty) {
                *ty = "i32".to_string();
            } else if let Some(elem) = interpreter_ir::opcodes::array_elem_type(ty) {
                if to_i32(&elem) {
                    *ty = interpreter_ir::opcodes::make_array_type("i32");
                }
            }
        }
        for instr in &mut func.instructions {
            if to_i32(&instr.type_hint) {
                instr.type_hint = "i32".to_string();
            } else if let Some(elem) = interpreter_ir::opcodes::array_elem_type(&instr.type_hint) {
                // LANG-FULL E5: narrow an `array<i64>` handle to `array<i32>` in
                // lockstep with the scalar narrowing above. Otherwise `alloc_array`
                // would build a `long[]` while the (now-`i32`) `array_get`/
                // `array_set` element hints emit `iaload`/`iastore` — a `long[]`
                // with `iaload` fails real `java`'s verifier. Aligning the element
                // type across alloc/get/set makes the whole array `int[]`.
                if to_i32(&elem) {
                    instr.type_hint = interpreter_ir::opcodes::make_array_type("i32");
                }
            }
        }
    }
}

/// Cross-platform: source → IIR → **JVM class file** bytes (LANG77 / McCarthy W3).
///
/// The second of the modern *managed* `--emit` targets. The JVM has its own
/// uniform-reference value model (`Object` references, `Integer` boxing) — the
/// analogue of the WASM `anyref`/`i31ref` model. **W3a (this slice)** wires the
/// pipeline and runs **scalar** programs: source → IIR → `concretize_scalar_any_for_jvm`
/// → `iir-to-jvm-class-file` → a serialized `.class`. The cons/symbol/lambda value
/// model (the uniform-`Object` replication of the WASM passes) lands in W3b+.
///
/// Verified end-to-end by *running* the emitted class's entry method on the
/// in-repo `jvm-simulator` (see the `jvm_emit` tests) — no external `java`.
///
/// # Errors
/// * `FrontendError` — the frontend rejected the source.
/// * `JvmBackendError` — `iir-to-jvm-class-file` rejected the (lowered) IIR.
pub fn compile_source_to_jvm(
    language: Language,
    source: &str,
    class_name: &str,
) -> Result<Vec<u8>, LangAotError> {
    let class = compile_source_to_jvm_class(language, source, class_name)?;
    Ok(iir_to_jvm_class_file::serialize_jvm_class_file(&class))
}

/// Cross-platform: source → IIR → a **`JvmClassFile`** (the structured class,
/// pre-serialization).
///
/// The shared core of [`compile_source_to_jvm`]; exposed so a caller can inspect
/// or augment the class before serializing — e.g. a test that injects a
/// `main([Ljava/lang/String;)V` launcher to run the entry method on a real JVM.
///
/// Runs the **managed value-model pipeline**, identical to the wasm path: the
/// structural passes emit *backend-agnostic* `box`/`unbox`/`alloc`/`field_*`
/// ops, and the JVM backend lowers them to `Integer.valueOf`/`intValue` +
/// `Object[]` cons cells (where wasm uses `i31ref`/`$LispyPair`). That shared
/// representation is exactly the reusable primitive a future lisp-family language
/// inherits for free.
pub fn compile_source_to_jvm_class(
    language: Language,
    source: &str,
    class_name: &str,
) -> Result<iir_to_jvm_class_file::JvmClassFile, LangAotError> {
    compile_iir_to_jvm_class(compile_source_to_iir(language, source, class_name)?, class_name)
}

/// The IIR-level JVM entry point: an already-built [`IIRModule`] → a
/// [`iir_to_jvm_class_file::JvmClassFile`]. Runs [`check_module_for`] first (LANG83).
pub fn compile_iir_to_jvm_class(
    mut module: IIRModule,
    class_name: &str,
) -> Result<iir_to_jvm_class_file::JvmClassFile, LangAotError> {
    prepare_module(&mut module)?;
    check_module_for(Backend::Jvm, &module)?;
    prepare_host_ops(&mut module, ValueTyping::Static)?;
    // E6d-8: dynamic global builtins → typed global_load/global_store.
    iir_builtin_lowering::lower_global_io(&mut module);
    // Closures first: `lower_closures_to_heap` emits `cons`/`car`/`cdr`, which
    // `lower_heap_builtins` then makes structural. Running it here gives the
    // managed backends the same closure model wasm already had, instead of the
    // `UnsupportedOp alloc_closure` refusal.
    iir_builtin_lowering::lower_closures_to_heap(&mut module).map_err(|e| LangAotError::JvmBackendError(e.to_string()))?;
    iir_builtin_lowering::lower_heap_builtins(&mut module).map_err(|e| LangAotError::JvmBackendError(e.to_string()))?;
    iir_builtin_lowering::lower_dynamic_arith(&mut module);
    iir_builtin_lowering::intern_symbols_structural(&mut module);
    iir_builtin_lowering::lower_dyn_repr_structural(&mut module);
    concretize_scalar_any_for_jvm(&mut module);
    // Stack backends address every value operand through a slot, so an inline
    // literal (COBOL's `ADD 7 TO R` → `add _acc0, 7`) is a shape they cannot
    // lower even though the IIR contract allows it. Materialize those literals
    // into `const` temporaries LAST, after every other pass has finished
    // rewriting instructions — a pass that runs earlier would miss the operands
    // its successors introduce.
    iir_builtin_lowering::materialize_immediate_operands(&mut module);

    let config = iir_to_jvm_class_file::IIRJvmConfig::new(class_name);
    iir_to_jvm_class_file::lower_iir_to_jvm(&module, &config)
        .map_err(|e| LangAotError::JvmBackendError(format!("{e:?}")))
}

/// Retype a **scalar** module's dynamic values to a concrete CLR integer type,
/// for the CLR run-foundation (LANG77 / McCarthy W6a). The CLR twin of
/// `concretize_scalar_any_for_jvm`. Heap/reference functions (cons/symbols/
/// lambda — W6b+) are left for the uniform-`object` value model.
///
/// `narrow_i64` is the difference between the CLR's **two** back ends, and it is
/// a property of the *machine*, not of the program:
///
/// * **`true` — the binary artifact path.** `lower_iir_to_cil` produces raw
///   method bodies for the in-repo `clr-simulator`, which is a 32-bit integer
///   machine. A genuine `i64` has nowhere to live there, so it is narrowed to
///   `i32` before lowering.
/// * **`false` — the textual `.il` path.** `emit_il` produces `.il` that real
///   `ilasm` assembles and real CoreCLR runs, and CoreCLR has a native `int64`
///   stack type. Narrowing there would be throwing away a width the target
///   actually has — and it made a whole class of program *inexpressible*:
///   COBOL's `COMPUTE R = A / B + C` over `PIC 9(4)V99` carries the division at
///   a fixed scale-12 intermediate, so `10^12` is inherent to the arithmetic.
///   Narrowed to `i32`, the backend could only (correctly) refuse the literal.
///
/// Bare `any`/`polymorphic`/`ref<any>` narrow to `i32` on **both** paths: an
/// unresolved dynamic value carries no evidence that it needs 64 bits, and the
/// CIL entry method returns `int32` regardless.
fn concretize_scalar_any_for_cil(module: &mut IIRModule, narrow_i64: bool) {
    // `box`/`unbox` are heap-model evidence too. The old code caught them
    // incidentally, because a `ref<any>` instruction hint counted as evidence;
    // now that it does not, a module whose ONLY tagged-model signal is a
    // box/unbox pair would be narrowed while those ops survive.
    const HEAP_OPS: &[&str] =
        &["alloc", "field_load", "field_store", "is_null", "box", "unbox"];
    // Both spellings: the frontend's names, and the `dyn_*` names the earlier
    // representation passes rename them to. Whichever form survives to this
    // point is unfakeable evidence that the function is on the tagged value
    // model — unlike a `ref<any>` type hint, which only says the value is
    // dynamic. `(ATOM 7)` reaches here as `dyn_is_pair` (its `not` is inline word tests) and has no
    // other evidence, so omitting these names silently narrowed a tagged
    // program to machine ints.
    const LISP_BUILTINS: &[&str] = &[
        "cons", "car", "cdr", "pair?", "not", "equal?", "null?",
        // LANG83 PR7f's registered dynamic-value primitives (Lisp's truthiness,
        // `not`, `equal?` and exit code are module IIR over them since PR7f-2).
        "dyn_pair_new", "dyn_pair_first", "dyn_pair_rest", "dyn_is_pair", "dyn_is_nil",
        "dyn_box_int", "dyn_unbox_int", "dyn_tag", "dyn_nil", "dyn_symbol",
    ];
    // Whole-module, not per-function: a `call` couples a caller's and callee's
    // value models. Narrowing `main` while its callee `lambda_0` keeps a tagged
    // `object` boundary produced a caller that stores the call's `object` result
    // into an `int32` local — `System.InvalidProgramException` on the CLR, and a
    // verifier rejection on the JVM. If ANY function is on the tagged model, no
    // function in the module is narrowed.
    let module_uses_lisp = module.functions.iter().any(|func| {
        func.params.iter().any(|(_, t)| is_tagged_boundary_param(t))
            || func.instructions.iter().any(|i| {
                HEAP_OPS.contains(&i.op.as_str())
                    || (i.op == "call_builtin"
                        && matches!(i.srcs.first(),
                            Some(interpreter_ir::Operand::Var(n)) if LISP_BUILTINS.contains(&n.as_str())))
                    || is_heap_evidence_hint(&i.type_hint)
            })
    });
    for func in &mut module.functions {
        if module_uses_lisp {
            continue; // uniform-object value model — CLR W6b+.
        }
        let to_i32 = |t: &str| is_narrowable_dynamic(t) || (narrow_i64 && t == "i64");
        if to_i32(&func.return_type) {
            func.return_type = "i32".to_string();
        }
        // Concretize the **parameters** too — the same fix the JVM path needed.
        // A scalar helper such as Nib's `double(x: u8)` widens its parameter to
        // `i64`; if the body is retyped to `i32` but the parameter is left `i64`,
        // the emitted CIL method signature is the inconsistent `int32(int64)` and
        // its body does `int32` arithmetic on an `int64` argument — CoreCLR's
        // verifier rejects the mismatch. The lisp/`any`-param functions were
        // already skipped by the `uses_lisp` guard, so every parameter reaching
        // here is a concrete scalar — safe to bring down to `i32`.
        for (_, ty) in &mut func.params {
            if to_i32(ty) {
                *ty = "i32".to_string();
            }
        }
        for instr in &mut func.instructions {
            if to_i32(&instr.type_hint) {
                instr.type_hint = "i32".to_string();
            }
        }
    }
}

/// Cross-platform: source → IIR → a **CLR CIL artifact** (LANG77 / McCarthy W6).
///
/// The third of the modern *managed* `--emit` targets. The CLR has its own
/// uniform-reference value model (`object` references, value-type boxing) — the
/// analogue of the WASM `anyref` / JVM `Object` models. **W6a (this slice)** wires
/// the pipeline and runs **scalar** programs: source → IIR →
/// `concretize_scalar_any_for_cil` → `iir-to-cil-bytecode`. The cons/symbol/lambda
/// value model (the uniform-`object` replication of the shared structural passes)
/// lands in W6b+.
///
/// Verified end-to-end by *running* the emitted entry method's CIL on the in-repo
/// `clr-simulator` (see the `cil_emit` tests) — no external `dotnet`.
///
/// # Errors
/// * `FrontendError` — the frontend rejected the source.
/// * `ClrBackendError` — `iir-to-cil-bytecode` rejected the (lowered) IIR.
pub fn compile_source_to_cil_artifact(
    language: Language,
    source: &str,
    name: &str,
) -> Result<iir_to_cil_bytecode::CILProgramArtifact, LangAotError> {
    compile_iir_to_cil_artifact(compile_source_to_iir(language, source, name)?, name)
}

/// The IIR-level binary-CIL entry point (the in-repo `clr-simulator` path).
/// Runs [`check_module_for`] first (LANG83). The CLR column's `op_support`
/// describes the textual path; this path also consults
/// [`iir_to_cil_bytecode::binary_op_support`], which refuses the host byte ops
/// as a typed [`LangAotError::UnsupportedOps`]. Its other, older gaps are
/// still reported through `ClrBackendError`.
pub fn compile_iir_to_cil_artifact(
    mut module: IIRModule,
    name: &str,
) -> Result<iir_to_cil_bytecode::CILProgramArtifact, LangAotError> {
    prepare_module(&mut module)?;
    check_module_for(Backend::Clr, &module)?;
    op_check::check_module_with(Backend::Clr, iir_to_cil_bytecode::binary_op_support, &module)?;
    prepare_host_ops(&mut module, ValueTyping::Static)?;
    // E6d-8: dynamic global builtins → typed global_load/global_store.
    iir_builtin_lowering::lower_global_io(&mut module);
    // The managed value-model pipeline — the same backend-agnostic structural
    // passes the wasm/JVM paths use. The CLR backend lowers `box`/`unbox`/
    // `alloc`/`field_*` to `box [int32]`/`unbox.any` + `object[]` cons cells
    // (where wasm uses `i31ref`/`$LispyPair` and the JVM `Integer`/`Object[]`).
    // A no-op for a module without cons/symbols (W6a scalar still flows through).
    // Closures first: `lower_closures_to_heap` emits `cons`/`car`/`cdr`, which
    // `lower_heap_builtins` then makes structural. Running it here gives the
    // managed backends the same closure model wasm already had, instead of the
    // `UnsupportedOp alloc_closure` refusal.
    iir_builtin_lowering::lower_closures_to_heap(&mut module).map_err(|e| LangAotError::ClrBackendError(e.to_string()))?;
    iir_builtin_lowering::lower_heap_builtins(&mut module).map_err(|e| LangAotError::ClrBackendError(e.to_string()))?;
    iir_builtin_lowering::lower_dynamic_arith(&mut module);
    iir_builtin_lowering::intern_symbols_structural(&mut module);
    iir_builtin_lowering::lower_dyn_repr_structural(&mut module);
    // `narrow_i64: true` — this path targets the in-repo 32-bit `clr-simulator`.
    concretize_scalar_any_for_cil(&mut module, true);
    // Stack backends address every value operand through a slot, so an inline
    // literal (COBOL's `ADD 7 TO R` → `add _acc0, 7`) is a shape they cannot
    // lower even though the IIR contract allows it. Materialize those literals
    // into `const` temporaries LAST, after every other pass has finished
    // rewriting instructions — a pass that runs earlier would miss the operands
    // its successors introduce.
    iir_builtin_lowering::materialize_immediate_operands(&mut module);

    let config = iir_to_cil_bytecode::IIRClrConfig::new(name);
    iir_to_cil_bytecode::lower_iir_to_cil(&module, &config)
        .map_err(|e| LangAotError::ClrBackendError(format!("{e:?}")))
}

/// Compile source through the opt-in strict scalar encoded CIL ABI.
///
/// The frontend IIR is passed unchanged to strict lowering. Only programs
/// already satisfying its exact types, single assignment and forward-flow
/// rules are accepted; dynamic and narrow types are not inferred or rewritten.
/// Load the complete artifact into the simulator to observe full-width results.
/// This does not change the default encoded API, textual CIL, or CLI routing.
pub fn compile_source_to_typed_cil_artifact(
    language: Language,
    source: &str,
    name: &str,
) -> Result<iir_to_cil_bytecode::CILProgramArtifact, LangAotError> {
    let mut module = compile_source_to_iir(language, source, name)?;
    check_module_for(Backend::Clr, &module)?;
    op_check::check_module_with(Backend::Clr, iir_to_cil_bytecode::binary_op_support, &module)?;
    prepare_host_ops(&mut module, ValueTyping::Static)?;
    let config = iir_to_cil_bytecode::IIRClrConfig::new(name);
    iir_to_cil_bytecode::lower_typed_scalars_to_cil(&module, &config)
        .map_err(|e| LangAotError::ClrBackendError(format!("{e:?}")))
}

/// Compile `source` to **textual CIL** (`.il`) for the **real CoreCLR** path
/// (CLR-real C1). Where [`compile_source_to_cil_artifact`] yields raw method bodies
/// for the in-repo `clr-simulator`, this emits `.il` source that real `ilasm`
/// assembles into a loadable PE assembly which runs on real `dotnet` — the CLR
/// analog of [`compile_source_to_llvm`] (textual LLVM IR → real `clang`).
///
/// C1 covers scalar McCarthy; later slices grow the `iir-to-cil-bytecode::emit_il`
/// op match (cons, predicates, `COND`, symbols, lambda).
pub fn compile_source_to_cil_text(
    language: Language,
    source: &str,
    name: &str,
) -> Result<String, LangAotError> {
    compile_iir_to_cil_text(compile_source_to_iir(language, source, name)?, name)
}

/// The IIR-level textual-CIL entry point (real `ilasm` + CoreCLR, the CLR
/// column). Runs [`check_module_for`] first (LANG83).
pub fn compile_iir_to_cil_text(mut module: IIRModule, name: &str) -> Result<String, LangAotError> {
    prepare_module(&mut module)?;
    check_module_for(Backend::Clr, &module)?;
    prepare_host_ops(&mut module, ValueTyping::Static)?;
    // E6d-8: dynamic global builtins → typed global_load/global_store.
    iir_builtin_lowering::lower_global_io(&mut module);
    // The same managed value-model pipeline the binary CIL path uses, so the
    // textual and binary emitters lower an identical program.
    // Closures first: `lower_closures_to_heap` emits `cons`/`car`/`cdr`, which
    // `lower_heap_builtins` then makes structural. Running it here gives the
    // managed backends the same closure model wasm already had, instead of the
    // `UnsupportedOp alloc_closure` refusal.
    iir_builtin_lowering::lower_closures_to_heap(&mut module).map_err(|e| LangAotError::ClrBackendError(e.to_string()))?;
    iir_builtin_lowering::lower_heap_builtins(&mut module).map_err(|e| LangAotError::ClrBackendError(e.to_string()))?;
    iir_builtin_lowering::lower_dynamic_arith(&mut module);
    iir_builtin_lowering::intern_symbols_structural(&mut module);
    iir_builtin_lowering::lower_dyn_repr_structural(&mut module);
    // `narrow_i64: false` — real CoreCLR has a native `int64`, and `emit_il` now
    // gives it a real int64 register model, so an `i64` keeps its width.
    concretize_scalar_any_for_cil(&mut module, false);
    // Stack backends address every value operand through a slot, so an inline
    // literal (COBOL's `ADD 7 TO R` → `add _acc0, 7`) is a shape they cannot
    // lower even though the IIR contract allows it. Materialize those literals
    // into `const` temporaries LAST, after every other pass has finished
    // rewriting instructions — a pass that runs earlier would miss the operands
    // its successors introduce.
    iir_builtin_lowering::materialize_immediate_operands(&mut module);

    let config = iir_to_cil_bytecode::IIRClrConfig::new(name);
    iir_to_cil_bytecode::emit_il(&module, &config)
        .map_err(|e| LangAotError::ClrBackendError(format!("{e:?}")))
}

/// Concretise a **scalar** module's `any`/`polymorphic` values to `i64` for the
/// BEAM run-foundation (LANG77 / McCarthy W9a). Unlike the WASM/JVM/CLR
/// simulators (32-bit), the BEAM has **native arbitrary-precision integers**, so
/// the natural concrete type is `i64` (the `iir-to-beam` backend's integer
/// width). The `iir-to-beam` validator rejects `any`/`polymorphic`, so a scalar
/// program must be concretised before lowering. Heap/reference functions
/// (cons/symbols/lambda — W9+, the native Erlang-terms model) are left alone.
fn concretize_scalar_any_for_beam(module: &mut IIRModule) {
    // The BEAM is **dynamically typed** — every value is an Erlang *term* — so the
    // natural concrete type for an `any`/`polymorphic` lisp value is `i64` (a
    // native Erlang integer; the term carries its real runtime shape regardless).
    // We concretize **per instruction**, not per function (W9b): a cons program's
    // scalar results — e.g. the `car`/`cdr` of a cell, or the final `ret` of an
    // integer — become `i64`, while the cons cells themselves keep their
    // `ref<LispyPair>` type for `iir-to-beam`'s `put_list`/`get_hd`/`get_tl`
    // lowering. We never rewrite a `ref<…>` type: those ARE the native list cells.
    // (`get_hd` returning a sub-list is still sound — the `i64` hint is a lowering
    // placeholder, never an unboxing op; BEAM resolves the real term at runtime.)
    let to_i64 = |t: &str| is_narrowable_dynamic(t);
    for func in &mut module.functions {
        if to_i64(&func.return_type) {
            func.return_type = "i64".to_string();
        }
        for instr in &mut func.instructions {
            // BEAM values are already dynamically typed Erlang terms. The generic
            // dynamic-arithmetic pass emits `box`/`unbox` for structural/tagged
            // targets, but both operations are identity moves on BEAM integers.
            // Erase the representation-only boundary before validation rather than
            // teaching the backend a fake boxing scheme it does not need.
            if instr.op == "box" || instr.op == "unbox" {
                instr.op = "mov".to_string();
            }
            if to_i64(&instr.type_hint) {
                instr.type_hint = "i64".to_string();
            }
        }
    }
}

/// Cross-platform: source → IIR → a **BEAM module** (`.beam` bytes) (LANG77 / W9).
///
/// The fourth managed `--emit` target — and the first on the **Erlang VM**, whose
/// native value model (integers, atoms, list cells) replaces the structural
/// uniform-reference model of WASM/JVM/CLR. **W9a (this slice)** wires the
/// pipeline and runs **scalar** programs: source → IIR →
/// `concretize_scalar_any_for_beam` → `iir-to-beam` → `encode_beam`. The cons/
/// symbol/lambda Erlang-terms lowering lands in W9+.
///
/// `module_name` must be a valid Erlang atom (lowercase, `[a-z][a-z0-9_]*`); the
/// emitted module exports `main/0`, so a runner loads it and calls
/// `<module_name>:main()`. Verified end-to-end by running on a real `erl` (OTP).
///
/// # Errors
/// * `FrontendError` — the frontend rejected the source.
/// * `BeamBackendError` — `iir-to-beam` rejected the (lowered) IIR.
pub fn compile_source_to_beam(
    language: Language,
    source: &str,
    module_name: &str,
) -> Result<Vec<u8>, LangAotError> {
    compile_iir_to_beam(compile_source_to_iir(language, source, module_name)?, module_name)
}

/// The IIR-level BEAM entry point: an already-built [`IIRModule`] → `.beam`
/// bytes. Runs [`check_module_for`] first (LANG83).
pub fn compile_iir_to_beam(mut module: IIRModule, module_name: &str) -> Result<Vec<u8>, LangAotError> {
    prepare_module(&mut module)?;
    check_module_for(Backend::Beam, &module)?;
    prepare_host_ops(&mut module, ValueTyping::Tagged)?;
    // E6d-8: dynamic global builtins → typed global_load/global_store.
    iir_builtin_lowering::lower_global_io(&mut module);
    // BEAM uses the NATIVE Erlang-terms value model, not the managed structural
    // pass: `lower_heap_builtins` turns McCarthy `cons`/`car`/`cdr` into
    // `alloc ref<LispyPair>` + `field_store`/`field_load`, which `iir-to-beam`
    // maps directly to BEAM list ops — `put_list` (a cons cell `[H|T]`) and
    // `get_hd`/`get_tl` (`hd`/`tl`). Integers stay native Erlang integers; there
    // is NO boxing (unlike wasm/JVM/CLR). A no-op for a scalar-only module.
    iir_builtin_lowering::lower_heap_builtins(&mut module).map_err(|e| LangAotError::BeamBackendError(e.to_string()))?;
    iir_builtin_lowering::lower_dynamic_arith(&mut module);
    // McCarthy symbols (F6): intern each distinct symbol to a stable `i32` id
    // (`SYMBOL_ID_BASE = 1<<29`). The BEAM carries it as a native Erlang integer,
    // and `EQ` on symbols becomes integer equality (`is_eq_exact`). We use the
    // SAME structural interning the wasm/JVM/CLR backends use, so a given symbol
    // gets the SAME id on every "intern-to-integer" backend (it matters for the
    // cross-backend conformance suite). Lambda (F7) needs nothing extra — it is
    // already a method `call`, which `iir-to-beam` lowers natively (a BEAM fun).
    iir_builtin_lowering::intern_symbols_structural(&mut module);
    concretize_scalar_any_for_beam(&mut module);

    let config = iir_to_beam::IIRBeamConfig::new(module_name);
    let beam = iir_to_beam::lower_iir_to_beam(&module, &config)
        .map_err(|e| LangAotError::BeamBackendError(format!("{e:?}")))?;
    Ok(iir_to_beam::encode_beam(&beam))
}

/// Cross-platform: source file → IIR → JVM class file (`.class`) on disk.
///
/// Thin wrapper over [`compile_source_to_jvm`]. Pair with `--emit=jvm`.
pub fn compile_file_to_jvm(
    src: &Path,
    out: &Path,
    language: impl Into<LanguageRequest>,
) -> Result<(), LangAotError> {
    let source = read_source_file(src)?;
    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("Main");
    let class = compile_iir_to_jvm_class(compile_request_to_iir(language, &source, stem)?, stem)?;
    let bytes = iir_to_jvm_class_file::serialize_jvm_class_file(&class);
    std::fs::write(out, bytes)?;
    Ok(())
}

/// Cross-platform: source file → IIR → WebAssembly binary (`.wasm`) on disk.
///
/// Thin wrapper over [`compile_source_to_wasm`]. Pair with `--emit=wasm`. No
/// `cfg` gate (emitting bytes is platform-agnostic).
pub fn compile_file_to_wasm(
    src: &Path,
    out: &Path,
    language: impl Into<LanguageRequest>,
) -> Result<(), LangAotError> {
    let source = read_source_file(src)?;
    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("lang");
    let bytes = compile_iir_to_wasm(compile_request_to_iir(language, &source, stem)?)?;
    std::fs::write(out, bytes)?;
    Ok(())
}

/// Cross-platform: source → IIR → RV32I machine code (`.bin`) on disk.
///
/// Unlike the native-executable pipelines, this one does **not** link or
/// run any toolchain — it just writes a flat `.bin` of little-endian
/// 32-bit RV32I instruction words.  Downstream consumers:
///
/// * [`riscv-simulator`](../riscv-simulator) — load + execute in-process.
/// * `qemu-riscv32` — `qemu-riscv32 -kernel out.bin`.
/// * A physical flash loader on a SiFive / ESP32-C3 / etc. board.
///
/// No `cfg(target_os = ...)` gating: emitting bytes is platform-agnostic.
///
/// # Wire format
///
/// Each emitted word is written as **little-endian** bytes per the RISC-V
/// spec (Volume I §1.4): bit `[7:0]` of the word goes to the lowest-
/// address byte.  `Vec<u32>::iter().flat_map(u32::to_le_bytes)` is the
/// canonical Rust expression of that encoding.
///
/// # Errors
///
/// * `FrontendError` — the language-specific frontend rejected the source.
/// * `RiscvBackendError` — the IIR contained an op or type the RV32I
///   backend does not yet handle (the message names the function and
///   op).
/// * `Io` — failed to read the input or write the output.
pub fn compile_file_to_riscv32_bin(
    src: &Path,
    out: &Path,
    language: impl Into<LanguageRequest>,
) -> Result<(), LangAotError> {
    let source = read_source_file(src)?;
    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("lang");
    let mut module = compile_request_to_iir(language, &source, stem)?;
    prepare_host_ops(&mut module, ValueTyping::Static)?;

    // Route through aot_core::infer + aot_core::specialise, then let the
    // RISC-V backend lay out the whole module. This keeps the selected entry
    // at address zero and lets it patch direct module-local `jal` calls.
    let _ = stem;
    let mut cir_functions = Vec::with_capacity(module.functions.len());
    for f in &module.functions {
        let inferred = aot_core::infer::infer_types(f);
        cir_functions.push(aot_core::specialise::aot_specialise(f, Some(&inferred)));
    }
    let functions: Vec<_> = module
        .functions
        .iter()
        .zip(&cir_functions)
        .map(|(function, cir)| riscv_backend::ModuleFunction {
            context: jit_core::backend::FunctionContext {
                name: function.name.as_str(),
                params: &function.params,
                return_type: function.return_type.as_str(),
            },
            cir,
        })
        .collect();
    let bytes = riscv_backend::compile_module(&functions, module.entry_point.as_deref()).map_err(
        |e| LangAotError::RiscvBackendError(format!("module {:?}: {e}", module.name)),
    )?;

    std::fs::write(out, &bytes)?;
    Ok(())
}

/// Cross-platform: source → IIR → Intel 8008 machine code (`.bin`) on disk.
///
/// Unlike the native-executable pipelines, this one does **not** link
/// or run any toolchain — it just writes a flat `.bin` of 8-bit Intel
/// 8008 opcode bytes.  Downstream consumers:
///
/// * [`intel8008-simulator`](../intel8008-simulator) — load + execute
///   in-process via `Simulator::run`.
/// * An external 8008 emulator that consumes raw byte streams.
/// * A 1702 EPROM burner — Oct's intended deployment path.  The 8008
///   is Oct's native target ISA.
///
/// No `cfg(target_os = ...)` gating: emitting bytes is platform-agnostic.
///
/// # Wire format
///
/// Intel 8008 instructions are 1, 2, or 3 bytes each, in the order
/// the silicon's instruction pointer walks them.  No endianness
/// conversion — each byte is written exactly as `iir-to-intel8008`
/// emits it.  Multi-byte instructions (MVI, JMP, CAL, conditional
/// branches) lay out as `<opcode> <low_byte> [<high_byte>]` per the
/// 8008 spec (the address bus is 14 bits wide, so the high byte's
/// top 2 bits are zero).
///
/// # Why no host gating?
///
/// The 8008 is a historical ISA with no modern host equivalent — we
/// never produce a "native" binary the host can execute.  The
/// downstream consumer is always an emulator (in-tree
/// `intel8008-simulator` or external), an EPROM burner, or actual
/// 8008 silicon.  All host OSes can write a flat byte file, so the
/// pipeline is universally available.
///
/// # Errors
///
/// * `FrontendError` — the language-specific frontend rejected the source.
/// * `Intel8008BackendError` — the IIR contained an op or type the
///   Intel 8008 backend does not yet handle (the message names the
///   function and op).
/// * `Io` — failed to read the input or write the output.
///
/// # Example downstream invocation
///
/// ```bash
/// lang-aot foo.oct --emit=intel8008 -o foo.bin
/// # Then load foo.bin into the simulator:
/// intel8008-simulator foo.bin
/// ```
pub fn compile_file_to_intel8008_bin(
    src: &Path,
    out: &Path,
    language: impl Into<LanguageRequest>,
) -> Result<(), LangAotError> {
    let source = read_source_file(src)?;
    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("lang");
    let module = compile_request_to_iir(language, &source, stem)?;

    // Phase 6 of the historical-arch backend migration: route
    // through aot_core::infer + aot_core::specialise +
    // intel8008_backend::compile per function, same pattern as
    // Phases 3-5.
    let _ = stem;
    let mut bytes = Vec::new();
    let empty_params: Vec<(String, String)> = Vec::new();
    for f in &module.functions {
        let inferred = aot_core::infer::infer_types(f);
        let cir = aot_core::specialise::aot_specialise(f, Some(&inferred));
        let ctx = jit_core::backend::FunctionContext {
            name: f.name.as_str(),
            params: &empty_params,
            return_type: f.return_type.as_str(),
        };
        let fn_bytes = intel8008_backend::compile(&ctx, &cir)
            .map_err(|e| LangAotError::Intel8008BackendError(format!("{e}")))?;
        bytes.extend_from_slice(&fn_bytes);
    }
    if bytes.is_empty() {
        bytes.push(intel8008_encoder::HLT);
    }

    std::fs::write(out, &bytes)?;
    Ok(())
}

/// Cross-platform: source → IIR → ARMv7 (A32) machine code (`.bin`) on disk.
///
/// Unlike the native-executable pipelines, this one does **not** link
/// or run any toolchain — it just writes a flat `.bin` of 32-bit
/// ARMv7-A instruction words encoded as little-endian bytes.
/// Downstream consumers:
///
/// * [`arm-simulator`](../arm-simulator) — load + execute in-process.
/// * `qemu-arm` — `qemu-arm -kernel out.bin`.
/// * `objcopy` + a phone-class Linux linker for an ELF executable on
///   a Cortex-A7/A8/A9-era SoC.
///
/// No `cfg(target_os = ...)` gating: emitting bytes is platform-
/// agnostic.
///
/// # Wire format
///
/// Each emitted A32 word is written as **little-endian** bytes.
/// ARMv7 is configurable-endian but defaults to little-endian on
/// every modern Linux / Android distribution, on QEMU, and on the
/// in-tree `arm-simulator`.  `Vec<u32>::iter().flat_map(u32::to_le_bytes)`
/// is the canonical Rust expression of that encoding.
///
/// # Why no host gating?
///
/// ARMv7 host execution would require an ARM Cortex-A class CPU.
/// Most LANG VM developers don't have one as their dev host, so we
/// never produce a "native" binary the host can execute — the
/// downstream consumer is always a simulator (in-tree
/// `arm-simulator`, `qemu-arm`), a phone-class Linux board, or a
/// flash loader.  All host OSes can write a flat byte file, so the
/// pipeline is universally available.
///
/// # Errors
///
/// * `FrontendError` — the language-specific frontend rejected the source.
/// * `Armv7BackendError` — the IIR contained an op or type the ARMv7
///   backend does not yet handle (the message names the function and
///   op).
/// * `Io` — failed to read the input or write the output.
///
/// # Example downstream invocation
///
/// ```bash
/// lang-aot foo.twig --emit=armv7 -o foo.bin
/// # Then load foo.bin into the simulator or QEMU:
/// qemu-arm -kernel foo.bin
/// ```
pub fn compile_file_to_armv7_bin(
    src: &Path,
    out: &Path,
    language: impl Into<LanguageRequest>,
) -> Result<(), LangAotError> {
    let source = read_source_file(src)?;
    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("lang");
    let module = compile_request_to_iir(language, &source, stem)?;

    // Phase 5 of the historical-arch backend migration: route
    // through `aot_core` + `armv7-backend` (which itself returns
    // little-endian-flattened bytes), same pattern as Phases 3+4
    // for GE-225 and Intel 4004.
    let _ = stem;
    let mut bytes = Vec::new();
    let empty_params: Vec<(String, String)> = Vec::new();
    for f in &module.functions {
        let inferred = aot_core::infer::infer_types(f);
        let cir = aot_core::specialise::aot_specialise(f, Some(&inferred));
        let ctx = jit_core::backend::FunctionContext {
            name: f.name.as_str(),
            params: &empty_params,
            return_type: f.return_type.as_str(),
        };
        let fn_bytes = armv7_backend::compile(&ctx, &cir)
            .map_err(|e| LangAotError::Armv7BackendError(format!("{e}")))?;
        bytes.extend_from_slice(&fn_bytes);
    }

    std::fs::write(out, &bytes)?;
    Ok(())
}

/// Cross-platform: source → IIR → ARM1 (ARMv1) machine code (`.bin`) on
/// disk.
///
/// Unlike the native-executable pipelines, this one does **not** link
/// or run any toolchain — it just writes a flat `.bin` of 32-bit ARM1
/// instruction words encoded as **little-endian** bytes (ARM1's byte
/// order — see `arm1_simulator::ARM1::read_word`/`write_word`, which
/// use `u32::from_le_bytes`/`to_le_bytes`).  Downstream consumers:
///
/// * [`arm1-simulator`](../arm1-simulator) — load + execute
///   in-process.
/// * Any external ARM1/ARMv1 emulator that consumes little-endian
///   byte streams.
///
/// No `cfg(target_os = ...)` gating: emitting bytes is platform-
/// agnostic.
///
/// # Wire format
///
/// Each emitted ARM1 word is written as **little-endian** bytes,
/// mirroring `compile_file_to_armv7_bin`.
///
/// # Why no host gating?
///
/// ARM1 (1985) is Acorn's original RISC chip — no modern host is
/// ARM1 silicon.  The downstream consumer is always a simulator
/// (in-tree `arm1-simulator` or external) or replica hardware.  All
/// host OSes can write a flat byte file, so the pipeline is
/// universally available.
///
/// # Errors
///
/// * `FrontendError` — the language-specific frontend rejected the source.
/// * `Arm1BackendError` — the IIR contained an op or type the ARM1
///   backend does not yet handle (the message names the function and
///   op).
/// * `Io` — failed to read the input or write the output.
///
/// # Example downstream invocation
///
/// ```bash
/// lang-aot foo.twig --emit=arm1 -o foo.bin
/// # Then load foo.bin into arm1-simulator
/// ```
pub fn compile_file_to_arm1_bin(
    src: &Path,
    out: &Path,
    language: impl Into<LanguageRequest>,
) -> Result<(), LangAotError> {
    let source = read_source_file(src)?;
    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("lang");
    let module = compile_request_to_iir(language, &source, stem)?;

    // Second lane of the 9-architecture expansion: route through
    // `aot_core` + `arm1-backend` (which itself returns
    // little-endian-flattened bytes), same per-function-loop pattern
    // as `compile_file_to_armv7_bin`/`compile_file_to_mips_r2000_bin`.
    let _ = stem;
    let mut bytes = Vec::new();
    let empty_params: Vec<(String, String)> = Vec::new();
    for f in &module.functions {
        let inferred = aot_core::infer::infer_types(f);
        let cir = aot_core::specialise::aot_specialise(f, Some(&inferred));
        let ctx = jit_core::backend::FunctionContext {
            name: f.name.as_str(),
            params: &empty_params,
            return_type: f.return_type.as_str(),
        };
        let fn_bytes = arm1_backend::compile(&ctx, &cir)
            .map_err(|e| LangAotError::Arm1BackendError(format!("{e}")))?;
        bytes.extend_from_slice(&fn_bytes);
    }
    if bytes.is_empty() {
        bytes.extend_from_slice(&arm1_encoder::HALT_WORD.to_le_bytes());
    }

    std::fs::write(out, &bytes)?;
    Ok(())
}

/// Cross-platform: source → IIR → MOS 6502 machine code (`.bin`) on disk.
///
/// Unlike the fixed-width-word targets above (ARM1, MIPS R2000, RV32I),
/// the MOS 6502 is a byte-oriented ISA with no word endianness — each
/// `mos6502-backend`-compiled function's bytes are already the wire
/// format, so no endianness flattening step is needed before writing
/// them to disk (unlike `compile_file_to_arm1_bin`'s
/// `to_le_bytes()`/`compile_file_to_mips_r2000_bin`'s big-endian
/// `assemble`).
///
/// Downstream consumers:
///
/// * [`mos6502-simulator`](../mos6502-simulator) — load + execute.
/// * Any external MOS 6502 emulator that consumes flat byte streams.
///
/// The MOS 6502 (1975) is Chuck Peddle's $25 chip that powered the Apple
/// II, Commodore 64, Atari 8-bit line, BBC Micro, and (via the Ricoh
/// 2A03 variant) the NES/Famicom — one of the most influential 8-bit
/// CPUs ever made.
///
/// # Errors
///
/// * `UnsupportedLanguage` / `FrontendError` — no Rust IIR frontend for
///   `language`, or the frontend rejected the source.
/// * `Mos6502BackendError` — the IIR contained an op or type the MOS
///   6502 backend does not yet handle (the message names the failing
///   function and op).
/// * `Io` — failed to read the input or write the output.
///
/// # Example downstream invocation
///
/// ```bash
/// lang-aot foo.twig --emit=mos6502 -o foo.bin
/// # Then load foo.bin into mos6502-simulator
/// ```
pub fn compile_file_to_mos6502_bin(
    src: &Path,
    out: &Path,
    language: impl Into<LanguageRequest>,
) -> Result<(), LangAotError> {
    let source = read_source_file(src)?;
    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("lang");
    let module = compile_request_to_iir(language, &source, stem)?;

    // Fifth lane of the 9-architecture expansion: route through
    // `aot_core` + `mos6502-backend`, same per-function-loop pattern as
    // `compile_file_to_arm1_bin`/`compile_file_to_mips_r2000_bin`.
    let mut bytes = Vec::new();
    let empty_params: Vec<(String, String)> = Vec::new();
    for f in &module.functions {
        let inferred = aot_core::infer::infer_types(f);
        let cir = aot_core::specialise::aot_specialise(f, Some(&inferred));
        let ctx = jit_core::backend::FunctionContext {
            name: f.name.as_str(),
            params: &empty_params,
            return_type: f.return_type.as_str(),
        };
        let fn_bytes = mos6502_backend::compile(&ctx, &cir)
            .map_err(|e| LangAotError::Mos6502BackendError(format!("{e}")))?;
        bytes.extend_from_slice(&fn_bytes);
    }
    if bytes.is_empty() {
        bytes.push(mos6502_encoder::HALT_BYTE);
    }

    std::fs::write(out, &bytes)?;
    Ok(())
}

/// Cross-platform: source → IIR → Motorola 68000 machine code (`.bin`) on
/// disk.
///
/// Like the MOS 6502 pipeline above (and unlike `compile_file_to_arm1_bin`'s
/// `to_le_bytes()` flattening step), each `m68k-backend`-compiled
/// function's bytes are already the wire format — `m68k-encoder` emits
/// big-endian bytes directly (the 68000's native byte order), so no
/// endianness conversion is needed before writing them to disk.
///
/// Downstream consumers:
///
/// * [`m68k-simulator`](../m68k-simulator) — load + execute.
/// * Any external Motorola 68000 emulator that consumes big-endian byte
///   streams.
///
/// The Motorola 68000 (1979) is the landmark 16/32-bit processor behind
/// the original Apple Macintosh, Commodore Amiga, Atari ST, early Sun
/// workstations, and the Sega Genesis/Mega Drive — eighth lane of the
/// 9-architecture expansion.
///
/// # Errors
///
/// * `UnsupportedLanguage` / `FrontendError` — no Rust IIR frontend for
///   `language`, or the frontend rejected the source.
/// * `M68kBackendError` — the IIR contained an op or type the M68K
///   backend does not yet handle (the message names the failing
///   function and op).
/// * `Io` — failed to read the input or write the output.
///
/// # Example downstream invocation
///
/// ```bash
/// lang-aot foo.twig --emit=m68k -o foo.bin
/// # Then load foo.bin into m68k-simulator
/// ```
pub fn compile_file_to_m68k_bin(
    src: &Path,
    out: &Path,
    language: impl Into<LanguageRequest>,
) -> Result<(), LangAotError> {
    let source = read_source_file(src)?;
    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("lang");
    let module = compile_request_to_iir(language, &source, stem)?;

    // Eighth lane of the 9-architecture expansion: route through
    // `aot_core` + `m68k-backend`, same per-function-loop pattern as
    // `compile_file_to_arm1_bin`/`compile_file_to_mos6502_bin`.
    let mut bytes = Vec::new();
    let empty_params: Vec<(String, String)> = Vec::new();
    for f in &module.functions {
        let inferred = aot_core::infer::infer_types(f);
        let cir = aot_core::specialise::aot_specialise(f, Some(&inferred));
        let ctx = jit_core::backend::FunctionContext {
            name: f.name.as_str(),
            params: &empty_params,
            return_type: f.return_type.as_str(),
        };
        let fn_bytes = m68k_backend::compile(&ctx, &cir)
            .map_err(|e| LangAotError::M68kBackendError(format!("{e}")))?;
        bytes.extend_from_slice(&fn_bytes);
    }
    if bytes.is_empty() {
        bytes.extend_from_slice(&m68k_encoder::HALT_BYTES);
    }

    std::fs::write(out, &bytes)?;
    Ok(())
}

/// Cross-platform: source → IIR → MIPS R2000 machine code (`.bin`) on disk.
///
/// Unlike the native-executable pipelines, this one does **not** link
/// or run any toolchain — it just writes a flat `.bin` of 32-bit
/// MIPS R2000 instruction words encoded as **big-endian** bytes (MIPS
/// R2000's default byte order — unlike RISC-V/ARMv7/x86, which are
/// little-endian).  Downstream consumers:
///
/// * [`mips-r2000-simulator`](../mips-r2000-simulator) — load + execute
///   in-process.
/// * Any external MIPS R2000/MIPS I emulator that consumes big-endian
///   byte streams.
///
/// No `cfg(target_os = ...)` gating: emitting bytes is platform-agnostic.
///
/// # Wire format
///
/// Each emitted R2000 word is written as **big-endian** bytes: bit
/// `[31:24]` of the word goes to the lowest-address byte.
/// `u32::to_be_bytes()` is the canonical Rust expression of that
/// encoding — see `mips_r2000_simulator::encoding::assemble`.
///
/// # Why no host gating?
///
/// MIPS R2000 host execution would require MIPS silicon (SGI IRIS,
/// DEC DECstation, or embedded-controller class hardware), which is not
/// a common dev host today.  The downstream consumer is always a
/// simulator (in-tree `mips-r2000-simulator` or external) or replica
/// hardware.  All host OSes can write a flat byte file, so the
/// pipeline is universally available — same rationale as
/// `compile_file_to_armv7_bin`.
///
/// # Errors
///
/// * `FrontendError` — the language-specific frontend rejected the source.
/// * `MipsR2000BackendError` — the IIR contained an op or type the
///   MIPS R2000 backend does not yet handle (the message names the
///   function and op).
/// * `Io` — failed to read the input or write the output.
///
/// # Example downstream invocation
///
/// ```bash
/// lang-aot foo.twig --emit=mips-r2000 -o foo.bin
/// # Then load foo.bin into mips-r2000-simulator
/// ```
pub fn compile_file_to_mips_r2000_bin(
    src: &Path,
    out: &Path,
    language: impl Into<LanguageRequest>,
) -> Result<(), LangAotError> {
    let source = read_source_file(src)?;
    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("lang");
    let module = compile_request_to_iir(language, &source, stem)?;

    // First lane of the 9-architecture expansion: route through
    // `aot_core` + `mips-r2000-backend` (which itself returns
    // big-endian-flattened bytes), same per-function-loop pattern as
    // `compile_file_to_armv7_bin`/`compile_file_to_intel8008_bin`.
    let mut bytes = Vec::new();
    let empty_params: Vec<(String, String)> = Vec::new();
    for f in &module.functions {
        let inferred = aot_core::infer::infer_types(f);
        let cir = aot_core::specialise::aot_specialise(f, Some(&inferred));
        let ctx = jit_core::backend::FunctionContext {
            name: f.name.as_str(),
            params: &empty_params,
            return_type: f.return_type.as_str(),
        };
        let fn_bytes = mips_r2000_backend::compile(&ctx, &cir)
            .map_err(|e| LangAotError::MipsR2000BackendError(format!("{e}")))?;
        bytes.extend_from_slice(&fn_bytes);
    }
    if bytes.is_empty() {
        bytes.extend_from_slice(&mips_r2000_encoder::RET_WORD.to_be_bytes());
    }

    std::fs::write(out, &bytes)?;
    Ok(())
}

/// Cross-platform: source → IIR → Zilog Z80 machine code (`.bin`) on
/// disk.
///
/// Unlike the native-executable pipelines, this one does **not** link
/// or run any toolchain — it just writes a flat `.bin` of 1- to 4-byte
/// Z80 opcode sequences.  No endianness conversion: like the 8080 and
/// 8008, the Z80 has no concept of word endianness — every instruction
/// is a byte sequence, and 16-bit immediates within an instruction are
/// already written little-endian by `z80-encoder`.  Downstream
/// consumers:
///
/// * [`z80-simulator`](../z80-simulator) — load + execute in-process
///   via `Z80Simulator::run`.
/// * Any external Z80 emulator that consumes raw byte streams.
/// * An EPROM burner for a Z80 dev board, or a CP/M `.COM` file loader
///   (with the appropriate `0x0100` origin).
///
/// No `cfg(target_os = ...)` gating: emitting bytes is platform-agnostic.
///
/// # Why no host gating?
///
/// The Z80 is a historical ISA with no modern host equivalent — we
/// never produce a "native" binary the host can execute.  The
/// downstream consumer is always an emulator (in-tree `z80-simulator`
/// or external), an EPROM burner, or actual Z80 silicon (still in
/// production as of this writing).  All host OSes can write a flat byte
/// file, so the pipeline is universally available.
///
/// # Errors
///
/// * `FrontendError` — the language-specific frontend rejected the source.
/// * `Z80BackendError` — the IIR contained an op or type the Z80
///   backend does not yet handle (the message names the function and
///   op).
/// * `Io` — failed to read the input or write the output.
///
/// # Example downstream invocation
///
/// ```bash
/// lang-aot foo.twig --emit=z80 -o foo.bin
/// # Then load foo.bin into z80-simulator or an external Z80 emulator.
/// ```
pub fn compile_file_to_z80_bin(
    src: &Path,
    out: &Path,
    language: impl Into<LanguageRequest>,
) -> Result<(), LangAotError> {
    let source = read_source_file(src)?;
    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("lang");
    let module = compile_request_to_iir(language, &source, stem)?;

    // Seventh lane of the 9-architecture expansion: route through
    // `aot_core` + `z80-backend`, same per-function-loop pattern as
    // `compile_file_to_arm1_bin`/`compile_file_to_intel8008_bin`.
    let mut bytes = Vec::new();
    let empty_params: Vec<(String, String)> = Vec::new();
    for f in &module.functions {
        let inferred = aot_core::infer::infer_types(f);
        let cir = aot_core::specialise::aot_specialise(f, Some(&inferred));
        let ctx = jit_core::backend::FunctionContext {
            name: f.name.as_str(),
            params: &empty_params,
            return_type: f.return_type.as_str(),
        };
        let fn_bytes = z80_backend::compile(&ctx, &cir)
            .map_err(|e| LangAotError::Z80BackendError(format!("{e}")))?;
        bytes.extend_from_slice(&fn_bytes);
    }
    if bytes.is_empty() {
        bytes.push(z80_encoder::HALT);
    }

    std::fs::write(out, &bytes)?;
    Ok(())
}

/// Cross-platform: source → IIR → Intel 8051 (MCS-51) machine code
/// (`.bin`) on disk.
///
/// Unlike the native-executable pipelines, this one does **not** link
/// or run any toolchain — it just writes the flat byte sequence
/// `intel8051-backend` emits (no endianness conversion needed; every
/// 8051 instruction is a byte sequence, like Intel 8008/4004, not a
/// fixed-width word like ARM1/ARMv7/RV32I).  Downstream consumers:
///
/// * [`intel8051-simulator`](../intel8051-simulator) — load + execute
///   in-process.
/// * Any external 8051/MCS-51 emulator or in-circuit debugger that
///   consumes a flat byte stream.
/// * An EPROM/flash burner for a real 8051-family part (AT89S52 and
///   similar dev boards remain in production).
///
/// No `cfg(target_os = ...)` gating: emitting bytes is platform-
/// agnostic.
///
/// # Why no host gating?
///
/// The 8051 (1980) is a microcontroller architecture, not a
/// workstation CPU — no modern development host is 8051 silicon. The
/// downstream consumer is always a simulator (in-tree
/// `intel8051-simulator` or external) or physical MCS-51-family
/// hardware. All host OSes can write a flat byte file, so the
/// pipeline is universally available.
///
/// # Errors
///
/// * `FrontendError` — the language-specific frontend rejected the source.
/// * `Intel8051BackendError` — the IIR contained an op or type the
///   Intel 8051 backend does not yet handle (the message names the
///   function and op).
/// * `Io` — failed to read the input or write the output.
///
/// # Example downstream invocation
///
/// ```bash
/// lang-aot foo.twig --emit=intel8051 -o foo.bin
/// # Then load foo.bin into intel8051-simulator
/// ```
pub fn compile_file_to_intel8051_bin(
    src: &Path,
    out: &Path,
    language: impl Into<LanguageRequest>,
) -> Result<(), LangAotError> {
    let source = read_source_file(src)?;
    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("lang");
    let module = compile_request_to_iir(language, &source, stem)?;

    // Fourth lane of the 9-architecture expansion: route through
    // `aot_core` + `intel8051-backend`, same per-function-loop pattern
    // as `compile_file_to_arm1_bin`/`compile_file_to_intel8008_bin`.
    let mut bytes = Vec::new();
    let empty_params: Vec<(String, String)> = Vec::new();
    for f in &module.functions {
        let inferred = aot_core::infer::infer_types(f);
        let cir = aot_core::specialise::aot_specialise(f, Some(&inferred));
        let ctx = jit_core::backend::FunctionContext {
            name: f.name.as_str(),
            params: &empty_params,
            return_type: f.return_type.as_str(),
        };
        let fn_bytes = intel8051_backend::compile(&ctx, &cir)
            .map_err(|e| LangAotError::Intel8051BackendError(format!("{e}")))?;
        bytes.extend_from_slice(&fn_bytes);
    }
    if bytes.is_empty() {
        bytes.push(intel8051_encoder::encode_halt());
    }

    std::fs::write(out, &bytes)?;
    Ok(())
}

/// Cross-platform: source → IIR → Intel 8086 machine code (`.bin`) on disk.
///
/// Like `compile_file_to_mos6502_bin`, `intel8086-backend`'s compiled
/// function bytes are already the wire format (multi-byte immediates
/// are little-endian *within* each instruction, but there's no fixed
/// instruction-word width to flatten across the whole output the way
/// `compile_file_to_arm1_bin`/`compile_file_to_mips_r2000_bin` need to)
/// — no endianness-flattening step is needed before writing them to
/// disk.
///
/// Downstream consumers:
///
/// * [`intel8086-simulator`](../intel8086-simulator) — load + execute
///   (accounting for the segmented `CS:IP` addressing model —  see that
///   crate's module doc for why that can't be flattened away).
/// * Any external Intel 8086/8088 emulator that consumes flat byte
///   streams.
///
/// The Intel 8086 (1978) is the direct architectural ancestor of every
/// x86 CPU made today. Its cheaper 8-bit-external-bus sibling, the
/// 8088, shipped in the original IBM PC (1981), founding the
/// "PC-compatible" industry; the 8086's segmented memory model —
/// `physical = segment×16 + offset` — was its defining, and later
/// controversial, architectural choice.
///
/// # Errors
///
/// * `UnsupportedLanguage` / `FrontendError` — no Rust IIR frontend for
///   `language`, or the frontend rejected the source.
/// * `Intel8086BackendError` — the IIR contained an op or type the
///   Intel 8086 backend does not yet handle (the message names the
///   failing function and op).
/// * `Io` — failed to read the input or write the output.
///
/// # Example downstream invocation
///
/// ```bash
/// lang-aot foo.twig --emit=intel8086 -o foo.bin
/// # Then load foo.bin into intel8086-simulator
/// ```
pub fn compile_file_to_intel8086_bin(
    src: &Path,
    out: &Path,
    language: impl Into<LanguageRequest>,
) -> Result<(), LangAotError> {
    let source = read_source_file(src)?;
    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("lang");
    let module = compile_request_to_iir(language, &source, stem)?;

    // Ninth and final lane of the 9-architecture expansion: route
    // through `aot_core` + `intel8086-backend`, same per-function-loop
    // pattern as `compile_file_to_mos6502_bin`/`compile_file_to_arm1_bin`.
    let mut bytes = Vec::new();
    let empty_params: Vec<(String, String)> = Vec::new();
    for f in &module.functions {
        let inferred = aot_core::infer::infer_types(f);
        let cir = aot_core::specialise::aot_specialise(f, Some(&inferred));
        let ctx = jit_core::backend::FunctionContext {
            name: f.name.as_str(),
            params: &empty_params,
            return_type: f.return_type.as_str(),
        };
        let fn_bytes = intel8086_backend::compile(&ctx, &cir)
            .map_err(|e| LangAotError::Intel8086BackendError(format!("{e}")))?;
        bytes.extend_from_slice(&fn_bytes);
    }
    if bytes.is_empty() {
        bytes.push(intel8086_encoder::HALT_BYTE);
    }

    std::fs::write(out, &bytes)?;
    Ok(())
}

/// Cross-platform: source → IIR → SPARC V8 machine code (`.bin`) on
/// disk.
///
/// Unlike the native-executable pipelines, this one does **not** link
/// or run any toolchain — it just writes a flat `.bin` of 32-bit
/// SPARC V8 instruction words encoded as **big-endian** bytes (SPARC's
/// byte order — see `sparc_v8_simulator::simulator::SparcV8Simulator`,
/// which reads/writes memory big-endian, matching MIPS R2000 and
/// unlike RISC-V/ARM/x86).  Downstream consumers:
///
/// * [`sparc-v8-simulator`](../sparc-v8-simulator) — load + execute
///   in-process.
/// * Any external SPARC V8 emulator that consumes big-endian byte
///   streams.
///
/// No `cfg(target_os = ...)` gating: emitting bytes is platform-
/// agnostic.
///
/// # Wire format
///
/// Each emitted SPARC V8 word is written as **big-endian** bytes,
/// mirroring `compile_file_to_mips_r2000_bin`'s convention (SPARC and
/// MIPS R2000 are the only two big-endian targets in this lane; every
/// other historical-arch target here is little-endian).
///
/// # Why no host gating?
///
/// SPARC V8 (1987) predates every common modern development host —
/// the downstream consumer is always a simulator (in-tree
/// `sparc-v8-simulator` or external) or replica/emulated hardware.
/// All host OSes can write a flat byte file, so the pipeline is
/// universally available.
///
/// # Errors
///
/// * `FrontendError` — the language-specific frontend rejected the source.
/// * `SparcV8BackendError` — the IIR contained an op or type the
///   SPARC V8 backend does not yet handle (the message names the
///   function and op).
/// * `Io` — failed to read the input or write the output.
///
/// # Example downstream invocation
///
/// ```bash
/// lang-aot foo.twig --emit=sparc-v8 -o foo.bin
/// # Then load foo.bin into sparc-v8-simulator
/// ```
pub fn compile_file_to_sparc_v8_bin(
    src: &Path,
    out: &Path,
    language: impl Into<LanguageRequest>,
) -> Result<(), LangAotError> {
    let source = read_source_file(src)?;
    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("lang");
    let module = compile_request_to_iir(language, &source, stem)?;

    // Sixth lane of the 9-architecture expansion: route through
    // `aot_core` + `sparc-v8-backend` (which itself returns
    // big-endian-flattened bytes), same per-function-loop pattern as
    // `compile_file_to_arm1_bin`/`compile_file_to_mips_r2000_bin`.
    let mut bytes = Vec::new();
    let empty_params: Vec<(String, String)> = Vec::new();
    for f in &module.functions {
        let inferred = aot_core::infer::infer_types(f);
        let cir = aot_core::specialise::aot_specialise(f, Some(&inferred));
        let ctx = jit_core::backend::FunctionContext {
            name: f.name.as_str(),
            params: &empty_params,
            return_type: f.return_type.as_str(),
        };
        let fn_bytes = sparc_v8_backend::compile(&ctx, &cir)
            .map_err(|e| LangAotError::SparcV8BackendError(format!("{e}")))?;
        bytes.extend_from_slice(&fn_bytes);
    }
    if bytes.is_empty() {
        bytes.extend_from_slice(&sparc_v8_encoder::HALT_WORD.to_be_bytes());
    }

    std::fs::write(out, &bytes)?;
    Ok(())
}

/// Cross-platform: source → IIR → Intel 4004 machine code (`.bin`) on disk.
///
/// Unlike the native-executable pipelines, this one does **not** link
/// or run any toolchain — it just writes a flat `.bin` of 1- or
/// 2-byte Intel 4004 opcodes.  Downstream consumers:
///
/// * Any 4004 simulator (in-tree, MAME, custom emulator).
/// * The in-tree `intel-4004-assembler` for round-trip
///   disassembly.
/// * An EPROM burner for a 4004 dev board (the 4004 was paired
///   with 1702 EPROMs).
///
/// No `cfg(target_os = ...)` gating: emitting bytes is platform-
/// agnostic.
///
/// # Wire format
///
/// 4004 instructions are 1 or 2 bytes each, in the order the
/// silicon's program counter walks them.  No endianness conversion
/// needed — every byte is written exactly as `iir-to-intel4004`
/// emits it.  This is the same byte-aligned format as
/// `iir-to-intel8008`'s output.
///
/// # Why no host gating?
///
/// The 4004 is a 1971-era 4-bit microprocessor with no modern
/// host equivalent.  Downstream is always a simulator, an
/// assembler round-trip tool, or an EPROM burner.  All host OSes
/// can write a flat byte file, so the pipeline is universally
/// available.
///
/// # Errors
///
/// * `FrontendError` — the language-specific frontend rejected the source.
/// * `Intel4004BackendError` — the IIR contained an op or type the
///   Intel 4004 backend does not yet handle (the message names the
///   function and op).
/// * `Io` — failed to read the input or write the output.
///
/// # Example downstream invocation
///
/// ```bash
/// lang-aot foo.twig --emit=intel4004 -o foo.bin
/// # Then disassemble or load into a simulator
/// ```
pub fn compile_file_to_intel4004_bin(
    src: &Path,
    out: &Path,
    language: impl Into<LanguageRequest>,
) -> Result<(), LangAotError> {
    let source = read_source_file(src)?;
    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("lang");
    let module = compile_request_to_iir(language, &source, stem)?;

    // Phase 4 of the historical-arch backend migration: route
    // through `aot_core` + `intel4004-backend` instead of the
    // legacy `iir_to_intel4004::lower_iir_to_intel4004`.  Same
    // pipeline as `compile_file_to_ge225_bin` (Phase 3).
    let _ = stem;
    let compiled_functions: Vec<_> = module
        .functions
        .iter()
        .map(|function| {
            let inferred = aot_core::infer::infer_types(function);
            let cir = aot_core::specialise::aot_specialise(function, Some(&inferred));
            (function, cir)
        })
        .collect();

    // The 4004 has no linker-managed data section: module globals live in
    // RAM characters. Build one first-seen map for the whole module so every
    // function uses the same bank/register/character address for a name.
    let mut global_slots = HashMap::new();
    for (_, cir) in &compiled_functions {
        for instr in cir {
            if instr.op == "global_load"
                || instr.op == "global_store"
                || instr.op.starts_with("global_load_")
                || instr.op.starts_with("global_store_")
            {
                if let Some(name) = instr
                    .srcs
                    .first()
                    .and_then(jit_core::cir::CIROperand::as_var)
                {
                    let next = global_slots.len();
                    global_slots.entry(name.to_string()).or_insert(next);
                }
            }
        }
    }

    let mut bytes = Vec::new();
    let empty_params: Vec<(String, String)> = Vec::new();
    for (f, cir) in compiled_functions {
        let ctx = jit_core::backend::FunctionContext {
            name: f.name.as_str(),
            params: &empty_params,
            return_type: f.return_type.as_str(),
        };
        let fn_bytes = intel4004_backend::compile_with_global_slots(&ctx, &cir, &global_slots)
            .map_err(|e| LangAotError::Intel4004BackendError(format!("{e}")))?;
        bytes.extend_from_slice(&fn_bytes);
    }
    if bytes.is_empty() {
        bytes.extend_from_slice(&intel4004_encoder::HALT_LOOP);
    }

    std::fs::write(out, &bytes)?;
    Ok(())
}

/// Cross-platform: source → IIR → GE-225 machine code (`.bin`) on disk.
///
/// Unlike the native-executable pipelines, this one does **not** link
/// or run any toolchain — it just writes a flat `.bin` of 20-bit
/// GE-225 instruction words, each packed as 3 bytes (24 bits) big-
/// endian with the top 4 bits of byte 0 zero.  Downstream consumers:
///
/// * Any GE-225 simulator (historical software, the in-tree
///   `ge225-simulator` once it lands).
/// * A custom disassembler / decoder that reads 3 bytes per word
///   and masks off the top 4 bits.
///
/// No `cfg(target_os = ...)` gating: emitting bytes is platform-
/// agnostic.
///
/// # Wire format
///
/// GE-225 instructions are 20 bits each; `iir-to-ge225` packs them
/// as 3 bytes per word, big-endian, with the top 4 bits of byte 0
/// always zero (since 20 bits < 24 bits in 3 bytes).  This file
/// writes those bytes in order — no endianness conversion at the
/// file-format layer because we already chose big-endian inside the
/// word.
///
/// # Why no host gating?
///
/// The GE-225 is a 1959-era mainframe with no modern host equivalent.
/// Downstream is always a simulator or a custom decoder.  All host
/// OSes can write a flat byte file, so the pipeline is universally
/// available — same rationale as `compile_file_to_intel4004_bin`.
///
/// # Why is this Dartmouth BASIC's birthplace?
///
/// The GE-225 at Dartmouth College ran the very first BASIC program
/// in 1964.  Kemeny and Kurtz designed the language to fit this
/// machine's accumulator-anchored ISA and 20-bit word size — BASIC's
/// 16-bit integer defaults and single-letter variable names still
/// bear the imprint.  Compiling BASIC source through this pipeline
/// round-trips the language to the silicon it was designed for.
///
/// # Errors
///
/// * `FrontendError` — the language-specific frontend rejected the source.
/// * `Ge225BackendError` — the IIR contained an op or type the
///   GE-225 backend does not yet handle (the message names the
///   function and op).
/// * `Io` — failed to read the input or write the output.
///
/// # Example downstream invocation
///
/// ```bash
/// lang-aot foo.bas --emit=ge225 -o foo.bin
/// # Then load into a GE-225 simulator or decode 3 bytes at a time
/// ```
pub fn compile_file_to_ge225_bin(
    src: &Path,
    out: &Path,
    language: impl Into<LanguageRequest>,
) -> Result<(), LangAotError> {
    let source = read_source_file(src)?;
    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("lang");
    let module = compile_request_to_iir(language, &source, stem)?;

    // Phase 3 of the historical-arch backend migration: route
    // through `aot_core` + `ge225-backend` instead of the legacy
    // `iir_to_ge225::lower_iir_to_ge225`.
    //
    // Pipeline per function:
    //   1. `aot_core::infer::infer_types` — produce a name→type map.
    //   2. `aot_core::specialise::aot_specialise` — lift IIR to
    //      monomorphised CIR (`add_i64`, `cmp_lt_u32`, …).
    //   3. `ge225_backend::compile` — lower CIR to GE-225 bytes.
    //
    // Per-function byte streams are concatenated in declaration
    // order, mirroring `iir-to-ge225` v0.9.0's per-function layout
    // (every function's last instruction is a HLT or RTS, so
    // concatenation produces a well-formed program).  This matches
    // what the e2e smoke tests pin byte-for-byte.
    //
    // Cross-function `call` is currently not resolved here —
    // `ge225-backend` v0.1.0 returns `UnsupportedOp` for it and a
    // future increment will add module-level relocations.  All
    // existing tests (Twig literals, BASIC LET/PRINT/END,
    // Brainfuck empty programs) only exercise intra-function
    // control flow, so this is fine for v0.1.0.
    let mut bytes = Vec::new();
    let empty_params: Vec<(String, String)> = Vec::new();
    for f in &module.functions {
        let inferred = aot_core::infer::infer_types(f);
        let cir = aot_core::specialise::aot_specialise(f, Some(&inferred));
        let ctx = jit_core::backend::FunctionContext {
            name: f.name.as_str(),
            params: &empty_params,
            return_type: f.return_type.as_str(),
        };
        let fn_bytes = ge225_backend::compile(&ctx, &cir)
            .map_err(|e| LangAotError::Ge225BackendError(format!("{e}")))?;
        bytes.extend_from_slice(&fn_bytes);
    }

    // Empty-module guard — mirror `ge225_backend::compile` which
    // emits a HLT for empty CIR.
    if bytes.is_empty() {
        bytes.extend_from_slice(&ge225_encoder::HALT_WORD);
    }

    std::fs::write(out, &bytes)?;
    Ok(())
}

/// Cross-platform: source → IIR → IBM 704 machine code (`.bin`) on disk.
///
/// L4 of the McCarthy Lisp implementation.  Unlike the native-
/// executable pipelines, this one does **not** link or run any
/// toolchain — it just writes a flat `.bin` of 36-bit IBM 704
/// words, packed five bytes per word in canonical big-endian order
/// with the first byte's high nibble zeroed. Downstream consumers:
///
/// * A future in-tree `ibm704-simulator` (not yet shipped).
/// * Any IBM 704 emulator that consumes 5-byte-per-word streams.
/// * Period scholarship / replica hardware.
///
/// No `cfg(target_os = ...)` gating: emitting bytes is platform-
/// agnostic.
///
/// # Why the IBM 704?
///
/// The IBM 704 is the vacuum-tube mainframe John McCarthy and his
/// MIT students first ran Lisp on, in 1959.  `CAR` and `CDR` —
/// the two universal Lisp accessors — were literally IBM 704
/// instruction-word field names (**C**ontents of the
/// **A**ddress / **D**ecrement part of **R**egister).  Compiling
/// McCarthy Lisp source through this pipeline round-trips the
/// language to the silicon it was born on — the symmetric
/// counterpart of the Dartmouth BASIC → GE-225 round-trip.
///
/// # Wire format
///
/// One 36-bit instruction or literal per five-byte big-endian word.
/// The high nibble of the first byte is reserved and zero. Per-function
/// byte streams are relocated to their absolute word offsets before they are
/// concatenated, and the complete image is limited to 32K words.
///
/// # Errors
///
/// * `FrontendError` — the language-specific frontend rejected the source.
/// * `Ibm704BackendError` — the IIR contained an op or type the
///   IBM 704 backend does not yet handle (the message names the
///   function and op).  Per the v0.1.0 scope decision, CONS-using
///   programs are out of scope for every historical-arch backend.
/// * `Io` — failed to read the input or write the output.
///
/// # Example downstream invocation
///
/// ```bash
/// lang-aot foo.lisp --emit=ibm704 -o foo.bin
/// # Each 5-byte chunk decodes to a 36-bit IBM 704 word.
/// ```
pub fn compile_file_to_ibm704_bin(
    src: &Path,
    out: &Path,
    language: impl Into<LanguageRequest>,
) -> Result<(), LangAotError> {
    let source = read_source_file(src)?;
    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("lang");
    let module = compile_request_to_iir(language, &source, stem)?;

    // L4: route through aot_core::infer + aot_core::specialise +
    // ibm704_backend::compile_at per function, same pattern as the
    // historical-arch migration's Phases 3-7.  ibm704-backend emits
    // 5-byte-per-word output directly; compile_at relocates each function's
    // absolute literal addresses and enforces the complete 32K-word bound.
    let mut bytes = Vec::new();
    let empty_params: Vec<(String, String)> = Vec::new();
    for f in &module.functions {
        let inferred = aot_core::infer::infer_types(f);
        let cir = aot_core::specialise::aot_specialise(f, Some(&inferred));
        let ctx = jit_core::backend::FunctionContext {
            name: f.name.as_str(),
            params: &empty_params,
            return_type: f.return_type.as_str(),
        };
        let load_address = bytes.len() / ibm704_encoder::BYTES_PER_WORD;
        let fn_bytes = ibm704_backend::compile_at(&ctx, &cir, load_address)
            .map_err(|e| LangAotError::Ibm704BackendError(format!("{e}")))?;
        bytes.extend_from_slice(&fn_bytes);
    }

    // Empty-module guard — mirror `ibm704_backend::compile` which
    // emits HTR 0 for empty CIR.
    if bytes.is_empty() {
        bytes.extend_from_slice(&ibm704_encoder::HTR_HALT_BYTES);
    }

    std::fs::write(out, &bytes)?;
    Ok(())
}

/// Cross-platform: source → IIR → Intel 8080 machine code (`.bin`) on disk.
///
/// Third lane of the 9-architecture expansion.  Like the other
/// historical-arch pipelines, this does **not** link or run any
/// toolchain — it just writes a flat `.bin` of variable-length
/// (1/2/3-byte) Intel 8080 opcode bytes.  Downstream consumers:
///
/// * [`intel8080-simulator`](../intel8080-simulator) — load + execute
///   in-process via `Intel8080Simulator::run`.
/// * An external 8080 emulator that consumes raw byte streams.
/// * An EPROM burner.
///
/// No `cfg(target_os = ...)` gating: emitting bytes is platform-agnostic.
///
/// # Why the Intel 8080?
///
/// The 8080 (1974) is the Intel 8008's direct architectural successor —
/// still an 8-bit accumulator machine with a real `HLT` opcode, so this
/// backend's `const → accumulator, ret → HLT` shape mirrors
/// `intel8008-backend` almost directly.  It is also the CPU inside the
/// Altair 8800 (1975), the machine that launched the personal-computer
/// era; CP/M targeted it, and Microsoft was founded to write BASIC for it.
///
/// # Wire format
///
/// Intel 8080 instructions are 1, 2, or 3 bytes each, in execution
/// order.  No endianness conversion at this layer — each byte is
/// written exactly as `intel8080-backend` emits it.  Multi-byte
/// instructions (`MVI`, `LXI`, `JMP`, `CALL`, `STA`/`LDA`, …) lay out as
/// `<opcode> [<low_byte> [<high_byte>]]` per the 8080 spec (16-bit
/// address/immediate operands are little-endian within the
/// instruction).
///
/// # Errors
///
/// * `FrontendError` — the language-specific frontend rejected the source.
/// * `Intel8080BackendError` — the IIR contained an op or type the
///   Intel 8080 backend does not yet handle (the message names the
///   function and op).
/// * `Io` — failed to read the input or write the output.
///
/// # Example downstream invocation
///
/// ```bash
/// lang-aot foo.twig --emit=intel8080 -o foo.bin
/// # Then load foo.bin into the simulator:
/// intel8080-simulator foo.bin
/// ```
pub fn compile_file_to_intel8080_bin(
    src: &Path,
    out: &Path,
    language: impl Into<LanguageRequest>,
) -> Result<(), LangAotError> {
    let source = read_source_file(src)?;
    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("lang");
    let module = compile_request_to_iir(language, &source, stem)?;

    // Third lane of the 9-architecture expansion: route through
    // aot_core::infer + aot_core::specialise + intel8080_backend::compile
    // per function, same pattern as the intel8008/mips-r2000 lanes.
    let mut bytes = Vec::new();
    let empty_params: Vec<(String, String)> = Vec::new();
    for f in &module.functions {
        let inferred = aot_core::infer::infer_types(f);
        let cir = aot_core::specialise::aot_specialise(f, Some(&inferred));
        let ctx = jit_core::backend::FunctionContext {
            name: f.name.as_str(),
            params: &empty_params,
            return_type: f.return_type.as_str(),
        };
        let fn_bytes = intel8080_backend::compile(&ctx, &cir)
            .map_err(|e| LangAotError::Intel8080BackendError(format!("{e}")))?;
        bytes.extend_from_slice(&fn_bytes);
    }
    if bytes.is_empty() {
        bytes.push(intel8080_encoder::HLT);
    }

    std::fs::write(out, &bytes)?;
    Ok(())
}

/// Linux x86-64: source → IIR → ELF → executable (Linux host only).
#[cfg(target_os = "linux")]
pub fn compile_file_to_linux_executable(
    src: &Path,
    out: &Path,
    language: impl Into<LanguageRequest>,
) -> Result<(), LangAotError> {
    let source = read_source_file(src)?;
    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("lang");
    let module = compile_request_to_iir(language, &source, stem)?;
    compile_iir_to_host_executable(&module, out)
}

/// The IIR-level native entry point: an already-built [`IIRModule`] → a native
/// executable for this host (x86-64 ELF on Linux, x86-64 PE on Windows, ARM64
/// Mach-O on macOS — see [`Backend::native_host`]). Runs [`check_module_for`]
/// first (LANG83).
#[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
pub fn compile_iir_to_host_executable(module: &IIRModule, out: &Path) -> Result<(), LangAotError> {
    let mut module = module.clone();
    prepare_module(&mut module)?;
    check_module_for(Backend::native_host(), &module)?;
    prepare_host_ops(&mut module, ValueTyping::Static)?;
    let module = &module;
    #[cfg(target_os = "linux")]
    twig_aot::compile_module_to_linux_executable(module, out)?;
    #[cfg(target_os = "windows")]
    twig_aot::compile_module_to_windows_executable(module, out)?;
    #[cfg(target_os = "macos")]
    twig_aot::compile_module_to_macos_executable(module, out)?;
    Ok(())
}

/// Windows x86-64: source → IIR → PE → executable (Windows host only).
#[cfg(target_os = "windows")]
pub fn compile_file_to_windows_executable(
    src: &Path,
    out: &Path,
    language: impl Into<LanguageRequest>,
) -> Result<(), LangAotError> {
    let source = read_source_file(src)?;
    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("lang");
    let module = compile_request_to_iir(language, &source, stem)?;
    compile_iir_to_host_executable(&module, out)
}

/// macOS ARM64: source → IIR → Mach-O → executable (Unix host only).
#[cfg(unix)]
pub fn compile_file_to_macos_executable(
    src: &Path,
    out: &Path,
    language: impl Into<LanguageRequest>,
) -> Result<(), LangAotError> {
    let source = read_source_file(src)?;
    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("lang");
    let mut module = compile_request_to_iir(language, &source, stem)?;
    // Always the ARM64 Mach-O path (on any Unix host), so check the AArch64
    // declaration explicitly rather than `Backend::native_host()`.
    check_module_for(Backend::Aarch64, &module)?;
    prepare_host_ops(&mut module, ValueTyping::Static)?;
    twig_aot::compile_module_to_macos_executable(&module, out)?;
    Ok(())
}

// ===========================================================================
// BF07 — Brainfuck → LANG76 lowering pass
// ===========================================================================
//
// The `brainfuck-iir-compiler` crate emits IIR that targets a hypothetical
// VM with an implicit byte tape: `load_mem v, ptr` reads `*ptr`,
// `store_mem ptr, v` writes `*ptr = v`, and `ptr` is just a cell index
// (0..30000).  That shape works for `vm-core`, `jit-core`, and
// `iir-to-wasm` — they each materialise the tape themselves.
//
// The AOT chain has no implicit tape: the backends only know about
// `alloc_bytes` + `load_byte` + `store_byte` (LANG76).  This pass
// rewrites a Brainfuck-shaped `IIRModule` into a LANG76-shaped one
// without touching the frontend (so existing consumers keep working):
//
// 1. Prepend `const __bf_tape_size = 30000` and `alloc_bytes
//    __bf_tape_size -> __bf_tape` to `main`.
// 2. Rewrite `load_mem v, ptr` (one src) → `load_byte __bf_tape, ptr -> v`.
// 3. Rewrite `store_mem ptr, v` (two srcs) → `store_byte __bf_tape, ptr, v`.
// 4. Change `main`'s return type from `void` to `i64` and replace the
//    trailing `ret_void` with `const r = 0; ret r` — Brainfuck has no
//    exit code so we always return 0 from main, which the LANG VM AOT
//    chain requires (the entry-point's return value is the process
//    exit code).
// 5. Widen every narrow-integer `type_hint` (`u8`/`u32` — the BF frontend's
//    cell and pointer widths) to `i64`, so the AOT/LLVM value model is a
//    uniform machine word. Byte width survives **only at the tape boundary**:
//    `load_byte` zero-extends the 8-bit cell to `i64` and `store_byte`
//    truncates back, so cell wrap-around (`255 + 1 == 0`) is still correct.
//    This is the LANG-MATRIX LM-L-Brainfuck fix: `iir-to-llvm` promotes any
//    reassigned variable (BF's `ptr`/`v`/`c`/`k`) to an `alloca i64` stack
//    slot, so a narrow `add i32`/`add i8` reading an `i64` slot-load would be
//    a type error (`'%__ld' defined with type 'i64' but expected 'i8'`).
//    Widening here makes every register `i64`, matching the slot model
//    without touching `iir-to-llvm`'s (McCarthy-critical) slot allocator.
//    We do it in this BF-specific pass rather than the frontend so the
//    frontend's `u8`/`u32` hints still reach `vm-core`/`jit-core`, whose
//    `specialise` step keys CIR opcode widths (`add_u8`/`add_u32`) off them.
//    Native AOT is unaffected: its byte ops already ignore the hint (they
//    zero-extend / truncate at the asm level) and its arithmetic runs in
//    64-bit registers regardless.

fn lower_brainfuck_for_aot(module: &mut IIRModule) {
    use interpreter_ir::instr::{IIRInstr, Operand};

    const TAPE: &str = "__bf_tape";
    const TAPE_SIZE_VAR: &str = "__bf_tape_size";

    for func in &mut module.functions {
        if func.name != "main" {
            // Defensive: BF compiler today only emits a single `main`,
            // but the pass is correct regardless.  Functions other than
            // `main` are passed through untouched.
            continue;
        }

        // Step 1 — preamble: const TAPE_SIZE = 30000; alloc_bytes -> TAPE.
        let mut new_instrs = Vec::with_capacity(func.instructions.len() + 2);
        new_instrs.push(IIRInstr::new(
            "const",
            Some(TAPE_SIZE_VAR.to_string()),
            vec![Operand::Int(30_000)],
            "i64",
        ));
        new_instrs.push(IIRInstr::new(
            "alloc_bytes",
            Some(TAPE.to_string()),
            vec![Operand::Var(TAPE_SIZE_VAR.to_string())],
            "i64",
        ));

        // Step 2 & 3 — rewrite load_mem / store_mem.
        for instr in std::mem::take(&mut func.instructions) {
            match instr.op.as_str() {
                // load_mem  v <- ptr   ⇒   load_byte v <- TAPE, ptr
                "load_mem" => {
                    let mut srcs = Vec::with_capacity(2);
                    srcs.push(Operand::Var(TAPE.to_string()));
                    if let Some(ptr) = instr.srcs.into_iter().next() {
                        srcs.push(ptr);
                    }
                    new_instrs.push(IIRInstr::new(
                        "load_byte",
                        instr.dest,
                        srcs,
                        instr.type_hint,
                    ));
                }
                // store_mem ptr, v   ⇒   store_byte TAPE, ptr, v
                "store_mem" => {
                    let mut srcs = Vec::with_capacity(3);
                    srcs.push(Operand::Var(TAPE.to_string()));
                    srcs.extend(instr.srcs);
                    new_instrs.push(IIRInstr::new(
                        "store_byte",
                        None,
                        srcs,
                        instr.type_hint,
                    ));
                }
                // Step 4 — replace `ret_void` with `const r=0; ret r`.
                //
                // We synthesise a fresh register name (`__bf_ret`) to
                // avoid colliding with the BF compiler's fixed names
                // `ptr` / `v` / `c` / `k`.
                "ret_void" => {
                    new_instrs.push(IIRInstr::new(
                        "const",
                        Some("__bf_ret".to_string()),
                        vec![Operand::Int(0)],
                        "i64",
                    ));
                    new_instrs.push(IIRInstr::new(
                        "ret",
                        None,
                        vec![Operand::Var("__bf_ret".to_string())],
                        "i64",
                    ));
                }
                _ => new_instrs.push(instr),
            }
        }
        // Step 5 — widen narrow-integer hints to i64 (see the function-level
        // comment). `void`/`i64`/`u64`/`bool`/floats/lisp refs are left as-is;
        // only the BF cell/pointer widths (`u8`/`u32`, plus their signed and
        // 16-bit cousins for completeness) become `i64`.
        for instr in &mut new_instrs {
            if is_narrow_int_hint(&instr.type_hint) {
                instr.type_hint = "i64".to_string();
            }
        }

        func.instructions = new_instrs;
        // Reflect the step-4 return-type change so downstream type
        // propagation in twig-aot sees i64 instead of void.
        func.return_type = "i64".to_string();
    }
}

/// True when `hint` is a narrow (< 64-bit) machine integer type that the
/// Brainfuck-for-AOT pass widens to `i64`. Used by [`lower_brainfuck_for_aot`]
/// Step 5. We deliberately do **not** widen `u64`/`i64` (already a word),
/// `void`, `bool`, floats, `any`, `symbol`, or any `ref<…>` lisp type.
fn is_narrow_int_hint(hint: &str) -> bool {
    matches!(hint, "i8" | "u8" | "i16" | "u16" | "i32" | "u32")
}

// ===========================================================================
// Tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// #18474 review: source files are read within `MAX_SOURCE_FILE_BYTES`,
    /// regular files only. A sparse file one byte over and a directory are
    /// refused as `LangAotError::Io` before they are read; a small Twig file
    /// still compiles.
    #[test]
    fn source_files_are_read_within_the_budget() {
        use std::io::ErrorKind;
        let dir = std::env::temp_dir().join(format!("lang_aot_read_budget_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("out.ll");
        let kind = |src: &Path| match compile_file_to_llvm_ir(src, &out, Language::Twig) {
            Err(LangAotError::Io(e)) => Some(e.kind()),
            Err(other) => panic!("expected an I/O refusal, got {other}"),
            Ok(()) => None,
        };
        let over = dir.join("over.tw");
        std::fs::File::create(&over).unwrap().set_len(MAX_SOURCE_FILE_BYTES + 1).unwrap();
        assert_eq!(kind(&over), Some(ErrorKind::FileTooLarge));
        assert_eq!(kind(&dir), Some(ErrorKind::InvalidInput));
        let ok = dir.join("ok.tw");
        std::fs::write(&ok, "42").unwrap();
        assert_eq!(kind(&ok), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// CLR-int64: the two CLR back ends concretize differently, and the
    /// difference is a property of the machine, not the program. The binary
    /// artifact path narrows `i64` for the 32-bit in-repo `clr-simulator`; the
    /// textual `.il` path keeps it, because real CoreCLR has a native `int64`.
    /// Bare `any` narrows to `i32` on both.
    ///
    /// This is what makes COBOL's inherent scale-12 intermediate (`10^12`)
    /// expressible on the real-CoreCLR column: narrowed to `i32` the backend
    /// could only — correctly — refuse the literal.
    /// LANG83 PR5b (security re-review, L2-a): the source pipelines refuse a
    /// module that breaks the string-literal rules before any function reaches
    /// `aot_specialise`.
    #[test]
    fn source_pipelines_check_the_string_literal_rules() {
        use interpreter_ir::{IIRFunction, IIRInstr, Operand};
        let mut module = IIRModule::new("m", "test");
        module.add_or_replace(IIRFunction::new("main", vec![], "void", vec![
            IIRInstr::new("call_builtin", None, vec![Operand::Bytes(b"record".to_vec())], "void"),
            IIRInstr::new("ret_void", None, vec![], "void"),
        ]));
        let err = check_string_literals(&module).unwrap_err();
        assert!(format!("{err}").contains("BytesOperand"), "{err}");
        let ok = compile_request_to_iir(Language::Twig, "(define (main) 0)", "m").expect("a Twig module");
        assert!(check_string_literals(&ok).is_ok());
    }

    #[test]
    fn cil_concretization_narrows_i64_only_for_the_simulator_path() {
        let scalar = || {
            let mut m = IIRModule::new("Main", "cobol60");
            m.entry_point = Some("main".into());
            m.functions.push(interpreter_ir::IIRFunction::new("main", vec![], "i64", vec![
                interpreter_ir::IIRInstr::new("const", Some("p".into()),
                    vec![interpreter_ir::Operand::Int(1_000_000_000_000)], "i64"),
                interpreter_ir::IIRInstr::new("const", Some("d".into()),
                    vec![interpreter_ir::Operand::Int(0)], "any"),
                interpreter_ir::IIRInstr::new("ret", None,
                    vec![interpreter_ir::Operand::Var("p".into())], "i64"),
            ]));
            m
        };

        let mut narrowed = scalar();
        concretize_scalar_any_for_cil(&mut narrowed, true);
        let hints: Vec<&str> =
            narrowed.functions[0].instructions.iter().map(|i| i.type_hint.as_str()).collect();
        assert_eq!(hints, ["i32", "i32", "i32"], "the simulator path narrows i64 → i32");

        let mut kept = scalar();
        concretize_scalar_any_for_cil(&mut kept, false);
        let hints: Vec<&str> =
            kept.functions[0].instructions.iter().map(|i| i.type_hint.as_str()).collect();
        assert_eq!(hints, ["i64", "i32", "i64"],
            "the real-CoreCLR path keeps i64 and still narrows bare `any`");
        assert_eq!(kept.functions[0].return_type, "i64", "the return type keeps its width too");
    }

    /// LANG84 "Selection API": `<lang>@<release>` splits on the FIRST `@`
    /// and leaves the release text to the frontend.
    #[test]
    fn language_request_parses_an_optional_release() {
        assert_eq!(
            LanguageRequest::parse("perl").unwrap(),
            LanguageRequest { language: Language::Perl, release: None }
        );
        assert_eq!(
            LanguageRequest::parse("pl@5.004_72").unwrap(),
            LanguageRequest { language: Language::Perl, release: Some("5.004_72".into()) }
        );
        // Only the first `@` splits; the rest is the frontend's to refuse.
        assert_eq!(LanguageRequest::parse("perl@a@b").unwrap().release(), Some("a@b"));
        assert!(LanguageRequest::parse("perl@").unwrap_err().contains("names no release"));
        assert!(LanguageRequest::parse("klingon@1").unwrap_err().contains("unknown language"));
        // A bare `Language` is a request for the default release.
        assert_eq!(LanguageRequest::from(Language::Twig).release(), None);
        assert_eq!(LanguageRequest::parse("perl@5.38.0").unwrap().to_string(), "perl@5.38.0");
        // `Language::parse` itself never accepts a release suffix.
        assert!(Language::parse("perl@5.38.0").is_err());
    }

    #[test]
    fn compile_source_to_iir_at_selects_and_records_one_release() {
        let src = "print(1 + 2);";
        let default = compile_source_to_iir(Language::Perl, src, "p").unwrap();
        assert_eq!(default.release.as_deref(), Some("5.38.0"));
        for release in ["5.38.0", "5.004_72", "1.000"] {
            let module = compile_source_to_iir_at(Language::Perl, Some(release), src, "p").unwrap();
            assert_eq!(module.release.as_deref(), Some(release));
            assert_eq!(format!("{:?}", module.functions), format!("{:?}", default.functions));
        }
        // Languages without an inventory record no release.
        assert_eq!(compile_source_to_iir(Language::Twig, "42", "t").unwrap().release, None);
    }

    #[test]
    fn release_errors_are_typed_and_never_fall_back() {
        let src = "print(1);";
        match compile_source_to_iir_at(Language::Perl, Some("5.38"), src, "p") {
            Err(LangAotError::UnknownRelease { language: Language::Perl, release, nearest }) => {
                assert_eq!(release, "5.38");
                assert!(!nearest.is_empty() && nearest.len() <= 5, "{nearest:?}");
                assert!(nearest.iter().all(|id| id.starts_with("5.38")), "{nearest:?}");
            }
            other => panic!("expected UnknownRelease, got {other:?}"),
        }
        match compile_source_to_iir_at(Language::Perl, Some("1.001"), src, "p") {
            Err(e @ LangAotError::ReleaseNotAvailable { language: Language::Perl, .. }) => {
                assert_eq!(
                    e.to_string(),
                    "perl: release 1.001 cannot compile yet (no grammar pair: pending)"
                );
            }
            other => panic!("expected ReleaseNotAvailable, got {other:?}"),
        }
        assert!(matches!(
            compile_source_to_iir_at(Language::Perl, Some(""), src, "p"),
            Err(LangAotError::UnknownRelease { .. })
        ));
        // A language with no inventory refuses any release, and hostile
        // release text is bounded and escaped before it is echoed.
        let hostile = format!("1\n\u{1b}[2J{}", "x".repeat(10_000));
        let error = compile_source_to_iir_at(Language::Twig, Some(&hostile), "42", "t").unwrap_err();
        let LangAotError::UnknownRelease { language: Language::Twig, ref release, ref nearest } = error
        else {
            panic!("expected UnknownRelease, got {error:?}");
        };
        assert!(nearest.is_empty());
        assert!(release.ends_with('…') && release.len() < 200, "{release:?}");
        let message = error.to_string();
        assert!(!message.chars().any(char::is_control), "{message:?}");
        assert!(message.contains("twig has no release inventory"), "{message}");
        // Errors after resolution name the release they ran against.
        let parse = compile_source_to_iir_at(Language::Perl, Some("5.004_72"), "print(", "p")
            .unwrap_err()
            .to_string();
        assert!(parse.starts_with("perl: Perl 5.004_72: "), "{parse}");
    }

    /// Security review (LANG84 4b): `Display` escapes release text even when
    /// a caller builds the public error variants directly, without escaping
    /// twice what `echo_release` already escaped; `Language::parse` bounds
    /// what it echoes.
    #[test]
    fn release_errors_neutralize_text_built_outside_this_crate() {
        let hidden = |c: char| {
            c.is_control()
                || ('\u{202a}'..='\u{202e}').contains(&c)
                || ('\u{2066}'..='\u{2069}').contains(&c)
                || matches!(c, '\u{2028}' | '\u{2029}' | '\u{3164}')
                || ('\u{e0000}'..='\u{e007f}').contains(&c)
        };
        let forged = LangAotError::ReleaseNotAvailable {
            language: Language::Perl,
            release: "1\u{1b}[2J\u{202e}\u{2028}\u{e0041}\u{3164}".into(),
            stage: "\r\n".into(),
        }
        .to_string();
        assert!(!forged.chars().any(hidden), "{forged:?}");
        assert!(forged.contains("\\u{1b}") && forged.contains("\\u{202e}"), "{forged}");
        assert!(forged.contains("\\u{2028}") && forged.contains("\\u{e0041}"), "{forged}");
        // Printable non-ASCII text is shown as itself.
        assert_eq!(neutralize("5.38.0-é"), "5.38.0-é");
        let forged = LangAotError::UnknownRelease {
            language: Language::Perl,
            release: "x".repeat(10_000),
            nearest: vec!["\u{7}".into()],
        }
        .to_string();
        assert!(forged.len() < 1_000 && !forged.chars().any(char::is_control), "{forged:?}");
        // Already-escaped text passes through unchanged (no double escape).
        assert_eq!(neutralize(&echo_release("a\nb")), "a\\nb");
        let long = format!("{}\u{1b}", "q".repeat(100_000));
        let error = Language::parse(&long).unwrap_err();
        assert!(error.len() < 1_000 && !error.chars().any(char::is_control), "{}", error.len());
    }

    #[test]
    fn file_entry_points_honour_a_release_request() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("p.pl");
        // 251 digits: lexes under 1.000 (unbounded scanner, then refused as
        // out of range) but not under 5.38.0, whose toke.c bounds it at 250.
        std::fs::write(&src, format!("print({});", "9".repeat(251))).unwrap();
        let out = dir.path().join("p.ll");
        let error = |request: LanguageRequest| {
            compile_file_to_llvm_ir(&src, &out, request).unwrap_err().to_string()
        };
        assert!(error(LanguageRequest::parse("perl").unwrap()).contains("Perl 5.38.0: Perl parse failed"));
        assert!(error(LanguageRequest::parse("perl@1.000").unwrap()).contains("Perl 1.000: Perl integer exceeds"));
        let pending = compile_file_to_llvm_ir(&src, &out, LanguageRequest::parse("perl@1.001").unwrap());
        assert!(matches!(pending, Err(LangAotError::ReleaseNotAvailable { .. })));
        std::fs::write(&src, "print(6 * 7);").unwrap();
        compile_file_to_llvm_ir(&src, &out, LanguageRequest::parse("perl@5.004_72").unwrap()).unwrap();
        compile_file_to_llvm_ir(&src, &out, Language::Perl).unwrap();
        assert!(std::fs::read_to_string(&out).unwrap().contains("define"));
    }

    #[test]
    fn parse_language_aliases() {
        assert_eq!(Language::parse("twig").unwrap(), Language::Twig);
        assert_eq!(Language::parse("nib").unwrap(), Language::Nib);
        assert_eq!(Language::parse("brainfuck").unwrap(), Language::Brainfuck);
        assert_eq!(Language::parse("bf").unwrap(), Language::Brainfuck);
        assert_eq!(Language::parse("basic").unwrap(), Language::DartmouthBasic);
        assert_eq!(Language::parse("oct").unwrap(), Language::Oct);
        assert_eq!(Language::parse("mccarthy-lisp").unwrap(), Language::McCarthyLisp);
        assert_eq!(Language::parse("mccarthy").unwrap(), Language::McCarthyLisp);
        assert_eq!(Language::parse("mcl").unwrap(), Language::McCarthyLisp);
        assert_eq!(Language::parse("lisp").unwrap(), Language::McCarthyLisp);
        assert_eq!(Language::parse("algol60").unwrap(), Language::Algol60);
        assert_eq!(Language::parse("algol").unwrap(), Language::Algol60);
        assert_eq!(Language::parse("a60").unwrap(), Language::Algol60);
        assert!(Language::parse("bogus").is_err());
    }

    #[test]
    fn mccarthy_language_displays_and_round_trips() {
        assert_eq!(Language::McCarthyLisp.to_string(), "mccarthy-lisp");
        assert_eq!(
            Language::parse(&Language::McCarthyLisp.to_string()).unwrap(),
            Language::McCarthyLisp
        );
    }

    /// LANG84 phase 7a: `--lang python`/`py` and `.py` reach
    /// `python-iir-compiler`'s release path on its default release, and its
    /// typed errors surface as frontend errors naming that release.
    #[test]
    fn python_language_parses_displays_detects_and_compiles() {
        for alias in ["python", "py"] {
            assert_eq!(Language::parse(alias).unwrap(), Language::Python);
        }
        assert_eq!(Language::Python.to_string(), "python");
        assert_eq!(Language::parse(&Language::Python.to_string()).unwrap(), Language::Python);
        assert_eq!(detect_language_from_path(Path::new("prog.py")), Some(Language::Python));
        assert!(Language::parse("bogus").unwrap_err().contains("python (or py)"));
        let module = compile_source_to_iir(Language::Python, "print(7 // -2 + 7 % -2 * 3)\n", "m").unwrap();
        let ops: Vec<_> = module.functions[0].instructions.iter().map(|i| i.op.as_str()).collect();
        for op in ["i64_div_floor", "i64_mod_floor", "i64_add_ovf", "i64_mul_ovf"] {
            assert!(ops.contains(&op), "{op} missing from {ops:?}");
        }
        assert_eq!(module.functions[0].return_type, "i64");
        // LANG84 7c slice 3: floats are in the default release's subset, and
        // a float `//` is a typed refusal naming the release.
        let module = compile_source_to_iir(Language::Python, "print(7 / 2 + 0.5)\n", "m").unwrap();
        let ops: Vec<_> = module.functions[0].instructions.iter().map(|i| i.op.as_str()).collect();
        for op in ["int_to_real", "f64_div", "f64_add"] {
            assert!(ops.contains(&op), "{op} missing from {ops:?}");
        }
        let error = compile_source_to_iir(Language::Python, "print(7.5 // 2)\n", "m").unwrap_err();
        assert!(
            matches!(&error, LangAotError::FrontendError { language: Language::Python, message } if message.contains("3.13.16")),
            "{error:?}"
        );
        // 3.0a1 (profile `py30`) has no floats.
        assert!(compile_source_to_iir_at(Language::Python, Some("3.0a1"), "print(7 / 2)\n", "m").is_err());
    }

    /// LANG84 phase 7b: Python is an inventory language. `python@<release>`
    /// selects exactly one profiled release and the module records it; an ID
    /// that is not a row and a row with no grammar pair are typed refusals,
    /// and nothing falls back.
    #[test]
    fn python_release_requests_select_record_and_refuse_exactly() {
        assert!(Language::Python.has_release_inventory());
        let src = "print(6 * 7)\n";
        let default = compile_source_to_iir(Language::Python, src, "p").unwrap();
        assert_eq!(default.release.as_deref(), Some("3.13.16"));
        for release in ["3.0a1", "3.11.17", "3.12.3", "3.13.16", "3.16.0a1"] {
            let request = LanguageRequest::parse(&format!("python@{release}")).unwrap();
            let module = compile_request_to_iir(request, src, "p").unwrap();
            assert_eq!(module.release.as_deref(), Some(release));
            assert_eq!(format!("{:?}", module.functions), format!("{:?}", default.functions));
        }
        // `3.13` names a line, not a release: refused with suggestions.
        match compile_source_to_iir_at(Language::Python, Some("3.13"), src, "p") {
            Err(LangAotError::UnknownRelease { language: Language::Python, release, nearest }) => {
                assert_eq!(release, "3.13");
                assert!(!nearest.is_empty() && nearest.len() <= 5, "{nearest:?}");
                assert!(nearest.iter().all(|id| id.starts_with("3.13")), "{nearest:?}");
            }
            other => panic!("expected UnknownRelease, got {other:?}"),
        }
        match compile_source_to_iir_at(Language::Python, Some("3.12.2"), src, "p") {
            Err(e @ LangAotError::ReleaseNotAvailable { language: Language::Python, .. }) => assert_eq!(
                e.to_string(),
                "python: release 3.12.2 cannot compile yet (no grammar pair: grammar_stage none)"
            ),
            other => panic!("expected ReleaseNotAvailable, got {other:?}"),
        }
        // Hostile release text is bounded and escaped by the frontend.
        let hostile = format!("3\n\u{1b}[2J{}", "x".repeat(10_000));
        let error = compile_source_to_iir_at(Language::Python, Some(&hostile), src, "p").unwrap_err();
        let message = error.to_string();
        assert!(matches!(error, LangAotError::UnknownRelease { .. }), "{error:?}");
        assert!(message.len() < 1_000 && !message.chars().any(char::is_control), "{message:?}");
        // Errors after resolution name the release they ran against.
        let parse = compile_source_to_iir_at(Language::Python, Some("3.0a1"), "print(\n", "p").unwrap_err();
        assert!(parse.to_string().contains("Python 3.0a1"), "{parse}");
        // Phase 7c: the Python 2 releases speak Python 2. The same product
        // as a print statement lowers to the same instructions, in any
        // Python 2 spelling of its operands (slice 2: octal, hex, long).
        for release in ["2.2", "2.4", "2.6", "2.7.18"] {
            let spelled = compile_source_to_iir_at(Language::Python, Some(release), "print 06 * 0x7L\n", "p").unwrap();
            assert_eq!(format!("{:?}", spelled.functions), format!("{:?}", default.functions), "{release}");
            let request = LanguageRequest::parse(&format!("python@{release}")).unwrap();
            let module = compile_request_to_iir(request, "print 6 * 7\n", "p").unwrap();
            assert_eq!(module.release.as_deref(), Some(release));
            assert_eq!(format!("{:?}", module.functions), format!("{:?}", default.functions));
            let call = compile_source_to_iir_at(Language::Python, Some(release), src, "p");
            assert!(call.is_ok(), "{release}: `print(6 * 7)` is the statement `print (6 * 7)`");
            let two = compile_source_to_iir_at(Language::Python, Some(release), "print(1, 2)\n", "p").unwrap_err();
            assert!(two.to_string().contains(&format!("Python {release}")), "{two}");
        }
        // And Python 3 refuses the statement.
        assert!(compile_source_to_iir_at(Language::Python, None, "print 6 * 7\n", "p").is_err());
    }

    /// LANG84 phase 6e: `--lang javascript`/`js` and `.js` reach
    /// `javascript-iir-compiler` on its default edition (es2020); any claiming
    /// edition is selectable, and the typed release errors surface as
    /// `UnknownRelease` / `ReleaseNotAvailable`, never a fallback.
    #[test]
    fn javascript_language_parses_detects_and_selects_editions() {
        for alias in ["javascript", "js"] {
            assert_eq!(Language::parse(alias).unwrap(), Language::JavaScript);
        }
        assert_eq!(Language::JavaScript.to_string(), "javascript");
        assert_eq!(detect_language_from_path(Path::new("prog.js")), Some(Language::JavaScript));
        assert!(Language::parse("bogus").unwrap_err().contains("javascript (or js)"));
        assert!(Language::JavaScript.has_release_inventory());

        let src = "let x = 1 / 0; console.log(x, -x * 0);\n";
        let default = compile_source_to_iir(Language::JavaScript, src, "j").unwrap();
        assert_eq!(default.release.as_deref(), Some("es2020"));
        assert_eq!(default.language, "javascript");
        for edition in ["es2016", "es2021", "es2025"] {
            let request = LanguageRequest::parse(&format!("js@{edition}")).unwrap();
            let module = compile_request_to_iir(request, src, "j").unwrap();
            assert_eq!(module.release.as_deref(), Some(edition));
            // Different editions, the same program: the same IIR.
            assert_eq!(format!("{:?}", module.functions), format!("{:?}", default.functions));
        }
        // Not an inventory ID: no guessing.
        match compile_source_to_iir_at(Language::JavaScript, Some("es20"), src, "j") {
            Err(LangAotError::UnknownRelease { language: Language::JavaScript, release, nearest }) => {
                assert_eq!(release, "es20");
                assert!(!nearest.is_empty());
            }
            other => panic!("{other:?}"),
        }
        // An inventoried edition that cannot compile the subset yet.
        for edition in ["es5", "es2015"] {
            match compile_source_to_iir_at(Language::JavaScript, Some(edition), src, "j") {
                Err(e @ LangAotError::ReleaseNotAvailable { language: Language::JavaScript, .. }) => {
                    assert!(e.to_string().starts_with(&format!("javascript: release {edition} cannot compile yet")), "{e}")
                }
                other => panic!("{edition}: {other:?}"),
            }
        }
        // Edition-specific syntax: numeric separators are ES2021.
        assert!(compile_source_to_iir_at(Language::JavaScript, Some("es2021"), "console.log(1_0);", "j").is_ok());
        let error = compile_source_to_iir_at(Language::JavaScript, Some("es2020"), "console.log(1_0);", "j").unwrap_err();
        assert!(
            matches!(&error, LangAotError::FrontendError { language: Language::JavaScript, message } if message.contains("es2020")),
            "{error}"
        );
    }

    /// LANG84 phase 5a: `--lang ruby`/`rb` and `.rb` reach `ruby-iir-compiler`
    /// on its default release, and its typed errors surface as frontend errors.
    #[test]
    fn ruby_language_parses_displays_detects_and_compiles() {
        for alias in ["ruby", "rb"] {
            assert_eq!(Language::parse(alias).unwrap(), Language::Ruby);
        }
        assert_eq!(Language::Ruby.to_string(), "ruby");
        assert_eq!(Language::parse(&Language::Ruby.to_string()).unwrap(), Language::Ruby);
        assert_eq!(detect_language_from_path(Path::new("prog.rb")), Some(Language::Ruby));
        assert!(Language::parse("bogus").unwrap_err().contains("ruby (or rb)"));
        let module = compile_source_to_iir(Language::Ruby, "puts(7 / -2, 7 % -2)", "m").unwrap();
        let ops: Vec<_> = module.functions[0].instructions.iter().map(|i| i.op.as_str()).collect();
        assert!(ops.contains(&"i64_div_floor") && ops.contains(&"i64_mod_floor"), "{ops:?}");
        let error = compile_source_to_iir(Language::Ruby, "puts -7", "m").unwrap_err();
        assert!(
            matches!(&error, LangAotError::FrontendError { language: Language::Ruby, message } if message.contains("3.3.6")),
            "{error:?}"
        );
    }

    /// LANG84 phase 5b: Ruby is an inventory language. `ruby@<release>`
    /// selects exactly one profiled release and the module records it; an ID
    /// that is not a row, a row with no grammar pair, and a row with a pair
    /// but no IIR profile are three typed refusals, and nothing falls back.
    #[test]
    fn ruby_release_requests_select_record_and_refuse_exactly() {
        assert!(Language::Ruby.has_release_inventory());
        let src = "puts(6 * 7)";
        let default = compile_source_to_iir(Language::Ruby, src, "r").unwrap();
        assert_eq!(default.release.as_deref(), Some("3.3.6"));
        for release in ["3.3.5", "3.3.6", "3.3.7"] {
            let request = LanguageRequest::parse(&format!("ruby@{release}")).unwrap();
            let module = compile_request_to_iir(request, src, "r").unwrap();
            assert_eq!(module.release.as_deref(), Some(release));
            assert_eq!(format!("{:?}", module.functions), format!("{:?}", default.functions));
        }
        // `3.3` names a line, not a release: refused with suggestions.
        match compile_source_to_iir_at(Language::Ruby, Some("3.3"), src, "r") {
            Err(e @ LangAotError::UnknownRelease { language: Language::Ruby, .. }) => {
                let LangAotError::UnknownRelease { ref nearest, .. } = e else { unreachable!() };
                assert!(!nearest.is_empty() && nearest.len() <= 5, "{nearest:?}");
                assert!(nearest.iter().all(|id| id.starts_with("3.3")), "{nearest:?}");
                assert!(e.to_string().starts_with("ruby: unknown release \"3.3\"; nearest"), "{e}");
            }
            other => panic!("expected UnknownRelease, got {other:?}"),
        }
        // A row with no grammar pair, and one with a pair but no profile.
        let refused = |release: &str| match compile_source_to_iir_at(Language::Ruby, Some(release), src, "r") {
            Err(e @ LangAotError::ReleaseNotAvailable { language: Language::Ruby, .. }) => e.to_string(),
            other => panic!("{release}: expected ReleaseNotAvailable, got {other:?}"),
        };
        assert_eq!(
            refused("3.3.4"),
            "ruby: release 3.3.4 cannot compile yet (no grammar pair: grammar_stage none)"
        );
        let no_profile = refused("0.49");
        assert!(no_profile.starts_with("ruby: release 0.49 cannot compile yet (no IIR profile: "), "{no_profile}");
        // Hostile release text is bounded and escaped by the frontend.
        let hostile = format!("3\n\u{1b}[2J{}", "x".repeat(10_000));
        let error = compile_source_to_iir_at(Language::Ruby, Some(&hostile), src, "r").unwrap_err();
        let message = error.to_string();
        assert!(matches!(error, LangAotError::UnknownRelease { .. }), "{error:?}");
        assert!(message.len() < 1_000 && !message.chars().any(char::is_control), "{message:?}");
        // Errors after resolution name the release they ran against.
        let parse = compile_source_to_iir_at(Language::Ruby, Some("3.3.7"), "puts(", "r").unwrap_err();
        assert!(parse.to_string().contains("Ruby 3.3.7"), "{parse}");
    }

    #[test]
    fn detect_language_from_extension() {
        let p = |s: &str| std::path::PathBuf::from(s);
        assert_eq!(detect_language_from_path(&p("foo.twig")), Some(Language::Twig));
        assert_eq!(detect_language_from_path(&p("foo.nib")), Some(Language::Nib));
        assert_eq!(detect_language_from_path(&p("foo.bf")),
                   Some(Language::Brainfuck));
        assert_eq!(detect_language_from_path(&p("foo.bas")),
                   Some(Language::DartmouthBasic));
        assert_eq!(detect_language_from_path(&p("foo.oct")), Some(Language::Oct));
        assert_eq!(detect_language_from_path(&p("foo.mcl")), Some(Language::McCarthyLisp));
        assert_eq!(detect_language_from_path(&p("foo.lisp")), Some(Language::McCarthyLisp));
        assert_eq!(detect_language_from_path(&p("foo.algol")), Some(Language::Algol60));
        assert_eq!(detect_language_from_path(&p("foo.alg")), Some(Language::Algol60));
        assert_eq!(detect_language_from_path(&p("foo.a60")), Some(Language::Algol60));
        assert_eq!(detect_language_from_path(&p("foo.txt")), None);
        assert_eq!(detect_language_from_path(&p("README")), None);
    }

    #[test]
    fn algol_compiles_to_iir() {
        let src = "begin integer result; result := 42 end";
        let iir = compile_source_to_iir(Language::Algol60, src, "algol")
            .expect("ALGOL scalar program must compile");
        assert_eq!(iir.entry_point.as_deref(), Some("main"));
        assert!(iir.validate().is_empty());
    }

    #[test]
    fn jvm_concretization_narrows_array_formals_with_array_operations() {
        let src = "begin integer array values[4:5]; integer result; \
                   integer procedure fill(a); value a; integer array a; \
                     begin a[4] := 40; a[5] := 2; fill := a[4] + a[5] end; \
                   result := fill(values) end";
        let mut module = compile_source_to_iir(Language::Algol60, src, "algol_array_param")
            .expect("ALGOL array parameter program must compile");
        concretize_scalar_any_for_jvm(&mut module);

        let fill = module.get_function("fill").expect("fill function exists");
        assert_eq!(
            fill.params,
            vec![
                ("a".to_string(), "array<i32>".to_string()),
                ("__algol_array_param_a_lower".to_string(), "i32".to_string()),
            ],
            "the JVM method descriptor must use int[] with i32 indices"
        );
        let main = module.get_function("main").expect("main function exists");
        assert!(
            main.instructions.iter().any(|instr| {
                instr.op == "alloc_array" && instr.type_hint == "array<i32>"
            }),
            "the allocation must narrow to the same int[] descriptor"
        );
    }

    #[test]
    fn jvm_concretization_preserves_mixed_real_integer_intermediates() {
        let mut module = compile_source_to_iir(
            Language::DartmouthBasic,
            "10 PRINT RND(1)\n20 END\n",
            "mixed_numeric_widths",
        ).expect("BASIC RND must compile");
        concretize_scalar_any_for_jvm(&mut module);
        let helper = module.get_function("__basic_rnd").expect("RND helper exists");
        let product = helper.instructions.iter().find(|instr| {
            instr.op == "mul" && instr.dest.as_deref() == Some("product")
        }).expect("the RNG multiplies its state before modulo");
        assert_eq!(product.type_hint, "i64", "small RNG operands can produce a wide product");
    }

    /// A module that prints keeps the JVM's wide model. `prepare_module` has
    /// turned `print_i64` into a prelude call by then, so the evidence is the
    /// prelude function it calls; `100000 * 100000` has small operands
    /// and no wide constant, and used to be narrowed to `int` and print
    /// `1410065408`.
    #[test]
    fn jvm_concretization_keeps_modules_that_print_integers_wide() {
        use interpreter_ir::{IIRFunction, IIRInstr, IIRModule, Operand};
        let src = "begin integer a; a := 100000; print(a * a) end";
        let mut module = compile_source_to_iir(Language::Algol60, src, "algol_wide_print")
            .expect("ALGOL must compile");
        prepare_module(&mut module).expect("core I/O lowering");
        concretize_scalar_any_for_jvm(&mut module);
        let write = module.get_function("__prelude_write_i64").expect("linked prelude");
        assert_eq!(write.params, vec![("v".to_string(), "i64".to_string())]);
        let main = module.get_function("main").expect("main");
        let product = main.instructions.iter().find(|i| i.op == "mul").expect("a * a");
        assert_eq!(product.type_hint, "i64");

        // A `call` alone is evidence too, before the callee is linked in.
        let mut call_only = IIRModule::new("m", "test");
        call_only.add_or_replace(IIRFunction::new("main", vec![], "i64", vec![
            IIRInstr::new("call", Some("n".into()),
                vec![Operand::Var("__prelude_input_i64".into())], "i64"),
            IIRInstr::new("ret", None, vec![Operand::Var("n".into())], "i64"),
        ]));
        assert!(reaches_number_prelude(&call_only));
        concretize_scalar_any_for_jvm(&mut call_only);
        assert_eq!(call_only.get_function("main").expect("main").return_type, "i64");
    }

    /// Printing text is not number I/O. `DISPLAY` reaches
    /// `__prelude_putchar(i64)`, and counting that signature as wide evidence
    /// kept these modules on `long`, where the backend emits `land` over two
    /// `int` comparison results ("operand stack underflow"). The level-88
    /// condition name is the `or`/`and` of comparisons that shows it.
    #[test]
    fn jvm_concretization_narrows_modules_that_only_print_text() {
        let src = "000000 IDENTIFICATION DIVISION.\n\
                   000000 PROGRAM-ID. P.\n\
                   000000 DATA DIVISION.\n\
                   000000 WORKING-STORAGE SECTION.\n\
                   000000 01  N  PIC 99 VALUE 6.\n\
                   000000 88  COND  VALUE 1 5 THRU 7 9.\n\
                   000000 PROCEDURE DIVISION.\n\
                   000000 MAIN.\n\
                   000000     IF COND DISPLAY \"OK\" ELSE DISPLAY \"NO\".\n\
                   000000     STOP RUN.";
        let mut module = compile_source_to_iir(Language::Cobol60, src, "cobol_display")
            .expect("COBOL must compile");
        prepare_module(&mut module).expect("core I/O lowering");
        assert!(module.get_function("__prelude_putchar").is_some(), "DISPLAY uses putchar");
        assert!(!reaches_number_prelude(&module));
        concretize_scalar_any_for_jvm(&mut module);
        assert_eq!(module.get_function("main").expect("main").return_type, "i32");
        compile_source_to_jvm(Language::Cobol60, src, "Main").expect("the class must emit");
    }

    /// Exactly the number-carrying prelude functions are wide evidence, by
    /// definition or by call.
    #[test]
    fn number_prelude_evidence_covers_each_prelude_function() {
        use interpreter_ir::core_prelude::*;
        use interpreter_ir::{IIRFunction, IIRInstr, IIRModule, Operand};
        let table = [
            (WRITE_I64, true),
            (PRINT_I64, true),
            (INPUT_I64, true),
            (INPUT_MORE, true),
            (PUTCHAR, false),
            (PRINT_STR, false),
            (NEXT_BYTE, false),
            (INPUT_STR, false),
        ];
        // A function added to the prelude must be classified here.
        let listed: std::collections::BTreeSet<&str> = table.iter().map(|(n, _)| *n).collect();
        assert_eq!(listed, ALL.into_iter().collect(), "the table covers exactly the prelude");
        assert_eq!(table.len(), ALL.len(), "each prelude function is listed once");
        for (name, wide) in table {
            let mut defined = IIRModule::new("m", "test");
            defined.add_or_replace(function(name).expect("shipped prelude function"));
            assert_eq!(reaches_number_prelude(&defined), wide, "definition of {name}");

            let mut called = IIRModule::new("m", "test");
            let call = IIRInstr::new("call", None, vec![Operand::Var(name.into())], "void");
            called.add_or_replace(IIRFunction::new("main", vec![], "void", vec![call]));
            assert_eq!(reaches_number_prelude(&called), wide, "call of {name}");
        }
    }

    /// LANG83: every registry op defined on i64 (PR1b's floor ops, PR4's
    /// `i64_*_ovf`) keeps a module on the JVM's wide model even with no
    /// `print_i64` — the evidence is derived from the registry, so a module
    /// whose only i64 fact is the op itself is not narrowed to `int`. A module
    /// with only width-agnostic ops still narrows.
    #[test]
    fn jvm_concretization_keeps_modules_using_i64_registry_ops_wide() {
        use interpreter_ir::{IIRFunction, IIRInstr, IIRModule, Operand};
        let module_with = |op: &str| {
            let v = |n: &str| Operand::Var(n.into());
            let mut m = IIRModule::new("m", "test");
            m.add_or_replace(IIRFunction::new(
                "main",
                vec![],
                "i64",
                vec![
                    IIRInstr::new("const", Some("a".into()), vec![Operand::Int(2_000_000_000)], "i64"),
                    IIRInstr::new(op, Some("r".into()), vec![v("a"), v("a")], "i64"),
                    IIRInstr::new("ret", None, vec![v("r")], "i64"),
                ],
            ));
            m
        };
        for op in ["i64_add_ovf", "i64_sub_ovf", "i64_mul_ovf", "i64_div_floor", "i64_mod_floor"] {
            let mut m = module_with(op);
            concretize_scalar_any_for_jvm(&mut m);
            let main = m.get_function("main").unwrap();
            assert_eq!(main.return_type, "i64", "{op} keeps the module wide");
            assert!(main.instructions.iter().all(|i| i.type_hint == "i64"), "{op}: {:?}", main.instructions);
        }
        // The legacy, width-agnostic `add` carries no such evidence.
        let mut m = module_with("add");
        concretize_scalar_any_for_jvm(&mut m);
        assert_eq!(m.get_function("main").unwrap().return_type, "i32", "plain add still narrows");
        // LANG83 PR7b: `f64_digits` of a float LITERAL leaves no `f64` type
        // hint behind, yet its result (up to 10^17) needs the wide model.
        let mut m = IIRModule::new("m", "test");
        m.add_or_replace(IIRFunction::new(
            "main",
            vec![],
            "i64",
            vec![
                IIRInstr::new("f64_digits", Some("d".into()), vec![Operand::Float(0.1 + 0.2)], "i64"),
                IIRInstr::new("ret", None, vec![Operand::Var("d".into())], "i64"),
            ],
        ));
        concretize_scalar_any_for_jvm(&mut m);
        let main = m.get_function("main").unwrap();
        assert_eq!(main.return_type, "i64", "f64_digits keeps the module wide");
        assert!(main.instructions.iter().all(|i| i.type_hint == "i64"), "{:?}", main.instructions);
    }

    #[test]
    fn jvm_concretization_preserves_wide_cobol_decimal_intermediates() {
        let src = "000000 IDENTIFICATION DIVISION.\n\
                   000000 PROGRAM-ID. P.\n\
                   000000 DATA DIVISION.\n\
                   000000 WORKING-STORAGE SECTION.\n\
                   000000 01  A  PIC 9(3) VALUE 10.\n\
                   000000 01  B  PIC 9(3) VALUE 3.\n\
                   000000 01  C  PIC 9(3) VALUE 2.\n\
                   000000 01  R  PIC 9(4)V99.\n\
                   000000 PROCEDURE DIVISION.\n\
                   000000 MAIN.\n\
                   000000     COMPUTE R = A / B + C.\n\
                   000000     DISPLAY R.\n\
                   000000     STOP RUN.";
        let mut module = compile_source_to_iir(Language::Cobol60, src, "cobol_wide_decimal")
            .expect("COBOL nested division must compile");

        concretize_scalar_any_for_jvm(&mut module);

        let main = module.get_function("main").expect("main function exists");
        let scale = main
            .instructions
            .iter()
            .find(|instr| {
                instr.op == "const"
                    && instr
                        .srcs
                        .iter()
                        .any(|src| matches!(src, interpreter_ir::Operand::Int(1_000_000_000_000)))
            })
            .expect("nested division must materialize its scale-12 multiplier");
        assert_eq!(
            scale.type_hint, "i64",
            "a non-i32 constant must keep the JVM module on its long model"
        );
        assert!(
            main.instructions
                .iter()
                .filter(|instr| instr.type_hint == "i64")
                .count()
                > 1,
            "the whole scalar module must keep one call-compatible width"
        );
    }

    #[test]
    fn mccarthy_lisp_compiles_to_iir() {
        // `lang-aot` routes McCarthy source through
        // `mccarthy-lisp-iir-compiler`.  We exercise a spread of the
        // language — a scalar literal, the symbol/cons-returning worked
        // example, and a closure — and check each yields a valid module
        // with a `main` entry point.  (Whether a *backend* can lower a
        // symbol/cons program is a separate, per-backend concern — L3b.)
        for src in ["42", "(CAR '(A B C))", "(CONS 'A 'B)", "((LAMBDA (X) X) 'Q)"] {
            let iir = compile_source_to_iir(Language::McCarthyLisp, src, "mcl")
                .unwrap_or_else(|e| panic!("McCarthy {src:?} must compile: {e:?}"));
            assert_eq!(iir.entry_point.as_deref(), Some("main"), "{src:?}");
            assert!(iir.validate().is_empty(), "{src:?} must validate");
        }
    }

    #[test]
    fn mccarthy_lisp_frontend_error_is_surfaced() {
        // A lex/parse error (lowercase is not a McCarthy symbol) comes back
        // as a `FrontendError` tagged with the language, not a panic.
        let err = compile_source_to_iir(Language::McCarthyLisp, "car", "mcl").unwrap_err();
        assert!(matches!(
            err,
            LangAotError::FrontendError { language: Language::McCarthyLisp, .. }
        ));
    }

    #[test]
    fn brainfuck_compiles_to_iir() {
        // Smallest meaningful BF program — increment cell and output ASCII.
        // We don't check the exact IIR shape (that's brainfuck-iir-compiler's
        // job); just that `lang-aot` routes the call correctly and we get
        // back a module.
        let iir = compile_source_to_iir(
            Language::Brainfuck, "++++++++++++++++++++++++++++++++.", "bf"
        ).expect("brainfuck must compile");
        assert!(!iir.functions.is_empty(), "BF module must have at least main");
    }

    /// BF07: verify the Brainfuck lowering pass rewrites the module
    /// shape correctly — `load_mem` / `store_mem` become `load_byte` /
    /// `store_byte`, the `alloc_bytes` preamble is prepended, and the
    /// implicit `ret_void` becomes an `i64` return of 0.
    #[test]
    fn brainfuck_lowering_inserts_tape_and_byte_ops() {
        let iir = compile_source_to_iir(
            Language::Brainfuck, "+.", "bf"
        ).expect("brainfuck must compile");
        let main = iir.functions.iter().find(|f| f.name == "main")
            .expect("BF main must exist");

        // Step 1: first two instructions must be the tape preamble.
        let ops: Vec<&str> = main.instructions.iter()
            .map(|i| i.op.as_str()).collect();
        assert_eq!(ops[0], "const",
                   "first instr must be const for tape size; got {ops:?}");
        assert_eq!(ops[1], "alloc_bytes",
                   "second instr must be alloc_bytes; got {ops:?}");

        // Step 2/3: no `load_mem` or `store_mem` should remain.
        for op in &ops {
            assert_ne!(*op, "load_mem", "load_mem leaked through lowering");
            assert_ne!(*op, "store_mem", "store_mem leaked through lowering");
        }

        // At least one load_byte and one store_byte must be present
        // (the `+` command writes back, the `.` command loads).
        assert!(ops.contains(&"load_byte"),
                "lowered module must contain load_byte; got {ops:?}");
        assert!(ops.contains(&"store_byte"),
                "lowered module must contain store_byte; got {ops:?}");

        // Step 4: ret_void must be gone, replaced by `const __bf_ret = 0; ret`.
        assert!(!ops.contains(&"ret_void"),
                "ret_void must be replaced by ret i64 0");
        assert_eq!(main.return_type, "i64",
                   "main return type must be i64 after lowering");
        // Last two instrs are `const __bf_ret = 0; ret __bf_ret`.
        let last_two = &ops[ops.len()-2..];
        assert_eq!(last_two, &["const", "ret"],
                   "epilogue must be `const; ret`; got {last_two:?}");
    }

    /// Step 5: every narrow-integer `type_hint` the BF frontend emits (`u8` for
    /// cells, `u32` for the pointer) must be widened to `i64` after lowering, so
    /// the AOT/LLVM value model is a uniform machine word. Byte width survives
    /// only inside `load_byte`/`store_byte` (the backend zero-extends/truncates).
    /// `void` stays `void`. This is the LANG-MATRIX LM-L-Brainfuck fix that makes
    /// `iir-to-llvm`'s i64-only slot model accept Brainfuck.
    #[test]
    fn brainfuck_lowering_widens_narrow_hints_to_i64() {
        // A program that exercises cells (`+`/`-`), the pointer (`>`/`<`),
        // a loop guard, and output (`.`).
        let iir = compile_source_to_iir(
            Language::Brainfuck, "+>+<[->+<].", "bf"
        ).expect("brainfuck must compile");
        let main = iir.functions.iter().find(|f| f.name == "main")
            .expect("BF main must exist");

        for instr in &main.instructions {
            // No narrow integer hint may survive.
            assert!(
                !matches!(instr.type_hint.as_str(),
                          "u8" | "u32" | "u16" | "i8" | "i16" | "i32"),
                "instr {:?} kept a narrow hint {:?} — must be widened to i64",
                instr.op, instr.type_hint,
            );
            // Every hint is now either i64 (registers + tape ops) or void
            // (control flow / store_byte / putchar).
            assert!(
                instr.type_hint == "i64" || instr.type_hint == "void",
                "instr {:?} has unexpected hint {:?}; expected i64 or void",
                instr.op, instr.type_hint,
            );
        }
        // The tape ops carry the widened i64 hint specifically.
        let load_byte = main.instructions.iter().find(|i| i.op == "load_byte").unwrap();
        assert_eq!(load_byte.type_hint, "i64", "load_byte hint widened to i64");
    }

    /// `is_narrow_int_hint` widens only sub-64-bit machine integers; it leaves
    /// `i64`/`u64`, `void`, `bool`, floats, and lisp/`any` types alone.
    #[test]
    fn is_narrow_int_hint_classifies_widths() {
        for narrow in ["i8", "u8", "i16", "u16", "i32", "u32"] {
            assert!(is_narrow_int_hint(narrow), "{narrow} should widen");
        }
        for wide in ["i64", "u64", "void", "bool", "f32", "f64", "any", "symbol", "ref<LispyPair>"] {
            assert!(!is_narrow_int_hint(wide), "{wide} must NOT widen");
        }
    }

    #[test]
    fn twig_compiles_to_iir() {
        let iir = compile_source_to_iir(Language::Twig, "42", "twig")
            .expect("Twig must compile");
        assert!(!iir.functions.is_empty());
    }

    /// PL05 — Dartmouth BASIC now compiles to IIR.  Previously this
    /// returned `UnsupportedLanguage`; with the new
    /// `dartmouth-basic-iir-compiler` crate we get a real module back.
    #[test]
    fn dartmouth_basic_compiles_to_iir() {
        let iir = compile_source_to_iir(
            Language::DartmouthBasic, "10 PRINT 42\n20 END\n", "basic"
        ).expect("dartmouth-basic must compile");
        assert!(!iir.functions.is_empty(),
                "BASIC module must have at least main");
        assert_eq!(iir.functions[0].name, "main");
    }

    /// OCT02 phase 4 — Oct now compiles to IIR (was UnsupportedLanguage).
    #[test]
    fn oct_compiles_to_iir() {
        let iir = compile_source_to_iir(
            Language::Oct, "fn main() { let x: u8 = 42; }", "oct"
        ).expect("oct should compile");
        assert!(!iir.functions.is_empty(),
                "Oct module must have at least main");
        assert_eq!(iir.functions[0].name, "main");
    }

    /// PREP01 slice 1 — MacroOct dispatches through the preprocessor and
    /// arrives at Oct's own lowering.
    #[test]
    fn macrooct_compiles_to_iir() {
        let iir = compile_source_to_iir(
            Language::MacroOct,
            "@if 1\nfn main() { out(1, 42); }\n@else\nfn main() { out(1, 7); }\n@end\n",
            "macrooct",
        ).expect("macrooct should compile");
        let own: Vec<&str> = iir
            .functions
            .iter()
            .map(|f| f.name.as_str())
            .filter(|n| !n.starts_with(interpreter_ir::core_prelude::PRELUDE_PREFIX))
            .collect();
        assert_eq!(own, ["main"], "only the taken branch's `main` should survive");
        assert_eq!(iir.functions[0].name, "main");
        // `compile_ast` is Oct's, so the module identifies as Oct -- which is
        // true: after preprocessing, the program being lowered IS Oct. The
        // identity oracle in `tests/lang_matrix.rs` depends on this.
        assert_eq!(iir.language, "oct");
    }

    /// Every Oct program is also a MacroOct program, and compiles identically.
    /// A directive-free source must pass through the preprocessor untouched.
    #[test]
    fn macrooct_accepts_plain_oct_unchanged() {
        let src = "fn main() { out(1, 200 + 100); }";
        let a = compile_source_to_iir(Language::MacroOct, src, "m").expect("macrooct");
        let b = compile_source_to_iir(Language::Oct, src, "m").expect("oct");
        assert_eq!(format!("{a:#?}"), format!("{b:#?}"));
    }

    /// `@define` lowers through the production entry point.
    ///
    /// This test asserted the opposite until slice 2 landed the macro
    /// table -- it required `@define` to be REFUSED. The matrix rows were
    /// updated when the feature arrived and this one was not, so it would
    /// have failed CI on an `unwrap_err()` against an `Ok`.
    ///
    /// Worth keeping rather than deleting: it is the only check that the
    /// `Language::MacroOct` arm of `compile_source_to_iir` -- the real
    /// production path, not the frontend crate's own API -- handles a
    /// definition at all.
    #[test]
    fn macrooct_define_lowers_through_the_production_entry_point() {
        let module = compile_source_to_iir(
            Language::MacroOct,
            "@define PORT 1
fn main() { out(PORT, 42); }
",
            "macrooct",
        )
        .expect("@define must lower since PREP01 slice 2");

        // The expanded program is the one Oct would have written by hand.
        let expanded = compile_source_to_iir(
            Language::Oct,
            "fn main() { out(1, 42); }
",
            "macrooct",
        )
        .expect("the hand-expanded twin must compile");

        assert_eq!(
            module.functions.len(),
            expanded.functions.len(),
            "a defined macro must reach the lowered program"
        );
    }

    /// MacroOct and Oct are distinguishable at every layer — which is the
    /// point of making it a separate `Language` rather than a flag on `Oct`.
    #[test]
    fn macrooct_is_its_own_language_at_every_entry_point() {
        let p = |s: &str| std::path::PathBuf::from(s);
        assert_eq!(Language::parse("macrooct").unwrap(), Language::MacroOct);
        assert_eq!(Language::MacroOct.to_string(), "macrooct");
        assert_eq!(detect_language_from_path(&p("foo.macrooct")), Some(Language::MacroOct));
        // And `.oct` still means Oct. A dialect that quietly captured its
        // parent's extension would be a very quiet way to modify Oct.
        assert_eq!(detect_language_from_path(&p("foo.oct")), Some(Language::Oct));
        assert_ne!(Language::MacroOct, Language::Oct);
    }

    /// 8008 intrinsics still produce a clean error (Unsupported8008Intrinsic
    /// propagates through `FrontendError`, not `UnsupportedLanguage`).
    #[test]
    fn oct_8008_intrinsic_reports_frontend_error() {
        let err = compile_source_to_iir(
            Language::Oct, "fn main() { let x: u8 = in(1); }", "oct"
        ).unwrap_err();
        match err {
            LangAotError::FrontendError { language, message } => {
                assert_eq!(language, Language::Oct);
                assert!(message.contains("8008") || message.contains("intrinsic"),
                        "expected 8008 intrinsic mention; got: {message}");
            }
            other => panic!("expected FrontendError, got {other:?}"),
        }
    }
}
