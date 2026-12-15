//! VER04w slice 2: the `profile hardware` header, the `Bits<N>` type as the parser
//! sees it, W0808, W0810, W0811, and the parse-level hostile cases of VER04w 13.4.
//!
//! The corpus is `code/specs/fixtures/warrant-profile-hardware-v1/`: one file per
//! case, the expected outcome on the first line (`-- expect: ok|W0xxx`).  A
//! document whose header says `profile hardware` is run through the explicit
//! hardware entries (`parse_hardware_document`, then `check_hardware`); every other
//! document through the ordinary ones.  The runner then asserts the gate on every
//! hardware document: the ordinary entry refuses it with `W0809` first.
//!
//! Slice 2 stopped at the parser: `Bits<N>` parsed and the checker answered it with
//! `W0202`.  Slice 3 (`tests/bits_checker.rs` and the `pos-*` / `neg-w0301-*`
//! cases of the same corpus) replaced that stub with the real rules of VER04w 3.5
//! and 4.2; the four former `neg-w0202-*` documents are now `pos-bits-type-*`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use coding_adventures_warrant_grammar::checker::{check_hardware, check_warrant};
use coding_adventures_warrant_grammar::layout::{capture_layout, LayoutLimits};
use coding_adventures_warrant_grammar::parser::{
    parse_document, parse_hardware_document, Declaration, Expression, ParserErrorKind,
    ParserLimits, Profile, TypeExpr, Version, WarrantFile, Width,
};
use coding_adventures_warrant_grammar::source::{SourceDocument, SourceLimits};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(4)
        .expect("repository root")
        .to_path_buf()
}

fn corpus_dir() -> PathBuf {
    repo_root().join("code/specs/fixtures/warrant-profile-hardware-v1")
}

fn read(name: &str) -> String {
    std::fs::read_to_string(corpus_dir().join(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn corpus_files() -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(corpus_dir())
        .expect("corpus directory")
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".warrant"))
        .collect();
    names.sort();
    names
}

/// A refusal: the code and the byte span the diagnostic points at.
type Refusal = (String, Option<(usize, usize)>, String);

/// Parse with the **hardware** entry, then check with the hardware checker.
fn load_hardware(src: &str) -> Result<(), Refusal> {
    let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).expect("admit");
    let layout = capture_layout(&doc, LayoutLimits::default()).expect("layout");
    let file = parse_hardware_document(&layout, &doc, ParserLimits::default())
        .map_err(|e| (e.code().to_string(), e.span(), e.to_string()))?;
    check_hardware(&file).map_err(|e| (e.code.to_string(), Some(e.span), e.to_string()))?;
    Ok(())
}

/// Parse and check with the ordinary entries.
fn load_ordinary(src: &str) -> Result<(), Refusal> {
    let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).expect("admit");
    let layout = capture_layout(&doc, LayoutLimits::default()).expect("layout");
    let file = parse_document(&layout, &doc, ParserLimits::default())
        .map_err(|e| (e.code().to_string(), e.span(), e.to_string()))?;
    check_warrant(&file).map_err(|e| (e.code.to_string(), Some(e.span), e.to_string()))?;
    Ok(())
}

fn is_hardware(src: &str) -> bool {
    src.lines()
        .find(|l| l.starts_with("warrant "))
        .is_some_and(|l| l.contains("profile hardware"))
}

fn is_machine(src: &str) -> bool {
    src.lines()
        .find(|l| l.starts_with("warrant "))
        .is_some_and(|l| l.contains("profile machine"))
}

fn parse_err_hw(src: &str) -> (ParserErrorKind, String, Option<(usize, usize)>) {
    let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).expect("admit");
    let layout = capture_layout(&doc, LayoutLimits::default()).expect("layout");
    let e = parse_hardware_document(&layout, &doc, ParserLimits::default()).expect_err(src);
    (e.kind(), e.code().to_string(), e.span())
}

fn with_hw_file<R>(src: &str, f: impl FnOnce(&WarrantFile<'_>) -> R) -> R {
    let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).expect("admit");
    let layout = capture_layout(&doc, LayoutLimits::default()).expect("layout");
    let file = parse_hardware_document(&layout, &doc, ParserLimits::default()).expect("parse");
    f(&file)
}

/// The byte span of the first occurrence of `needle` in `src`.
fn span_of(src: &str, needle: &str) -> (usize, usize) {
    let at = src
        .find(needle)
        .unwrap_or_else(|| panic!("{needle:?} not in source"));
    (at, at + needle.len())
}

// ── The corpus ──────────────────────────────────────────────────────────────

#[test]
fn every_document_case_has_its_authored_outcome() {
    let mut codes = BTreeSet::new();
    let mut seen = 0;
    let mut failures: Vec<String> = Vec::new();
    for name in corpus_files() {
        let src = read(&name);
        let want = src
            .lines()
            .next()
            .and_then(|l| l.strip_prefix("-- expect:"))
            .unwrap_or_else(|| panic!("{name}: first line must start with `-- expect:`"))
            .trim()
            .to_string();
        let hw = is_hardware(&src);
        let got = if hw {
            load_hardware(&src)
        } else {
            load_ordinary(&src)
        };
        // Optional lines after `-- expect:`, in the leading comment block:
        //   `-- span: <text>`     pins WHERE the diagnostic points: the source text
        //                         covered by the reported byte span must be `<text>`;
        //   `-- message: <text>`  the diagnostic's text must be exactly `<CODE>: <text>`
        //                         (VER04w 6: every refusal by name, with its message).
        let header = |key: &str| -> Option<String> {
            src.lines()
                .take_while(|l| l.starts_with("--"))
                .find_map(|l| l.strip_prefix(key))
                .map(|t| t.strip_prefix(' ').unwrap_or(t).to_string())
        };
        let want_span = header("-- span:");
        let want_message = header("-- message:");
        if let (Some(text), Err((code, _, msg))) = (&want_message, &got) {
            assert_eq!(msg, &format!("{code}: {text}"), "{name}: message");
        }
        assert!(
            want_message.is_none() || got.is_err(),
            "{name}: a message is pinned but the case is accepted"
        );
        if let (Some(text), Err((_, span, _))) = (&want_span, &got) {
            let (a, b) = span.unwrap_or_else(|| panic!("{name}: the diagnostic has no span"));
            assert_eq!(&src[a..b], text.as_str(), "{name}: span text");
        }
        assert!(
            want_span.is_none() || got.is_err(),
            "{name}: a span is pinned but the case is accepted"
        );
        if std::env::var_os("PRINT_SPANS").is_some() {
            if let Err((c, Some((a, b)), _)) = &got {
                println!("SPAN\t{name}\t{c}\t{}", &src[*a..*b]);
            }
        }
        let got = got.map(|_| "ok".to_string()).map_err(|(c, _, _)| c);
        match (&want[..], &got) {
            ("ok", Ok(_)) => {}
            (w, Err(g)) if w == g => {}
            _ => failures.push(format!("{name}: expected {want}, got {got:?}")),
        }
        // The gate (VER04w 9.1 layer 2): the ordinary entry refuses every hardware
        // document with W0809 before it looks at the body.
        if hw {
            assert_eq!(
                load_ordinary(&src).map_err(|(c, _, _)| c),
                Err("W0809".to_string()),
                "{name}: the ordinary entry must refuse it"
            );
        }
        codes.insert(want);
        seen += 1;
    }
    assert!(
        failures.is_empty(),
        "{} case(s):\n{}",
        failures.len(),
        failures.join("\n")
    );
    assert!(seen >= 170, "the corpus shrank: {seen} document cases");
    // At least one positive and one negative per diagnostic this slice adds.
    for code in ["ok", "W0001", "W0301", "W0808", "W0810", "W0811"] {
        assert!(codes.contains(code), "no corpus case expects {code}");
    }
}

#[test]
fn no_top_level_spec_declares_the_hardware_profile() {
    // VER04w 11: two other tests read every top-level `code/specs/*.warrant`
    // non-recursively and must never be handed a hardware document.  VER04y 2 and
    // 13 (slice 8) extend the same rule to `profile machine`: it is the other member
    // of the hardware family, read by the same two tests, so it stays out of the top
    // level for the same reason.  `is_machine` reads the header the way `is_hardware`
    // does; a file may not hold both words (the parser refuses two profiles, W0801).
    let mut n = 0;
    for entry in std::fs::read_dir(repo_root().join("code/specs")).expect("code/specs") {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|x| x == "warrant") {
            let src = std::fs::read_to_string(&path).unwrap();
            assert!(
                !is_hardware(&src),
                "{} declares profile hardware",
                path.display()
            );
            assert!(
                !is_machine(&src),
                "{} declares profile machine",
                path.display()
            );
            n += 1;
        }
    }
    assert!(n > 10, "scanned only {n} documents");
}

#[test]
fn the_top_level_scan_recognises_a_machine_header() {
    // A scan that cannot fail proves nothing: the header reader must say yes to the
    // shared machine fixture and no to an ordinary document and to a hardware one.
    let machine = std::fs::read_to_string(
        repo_root().join("code/specs/fixtures/warrant-profile-machine-v1/lane-refusal.warrant"),
    )
    .unwrap();
    assert!(is_machine(&machine) && !is_hardware(&machine));
    assert!(!is_machine(
        "warrant m v1\n  model f(a: Bool) -> Bool = a\n"
    ));
    assert!(!is_machine(
        &machine.replace("profile machine", "profile hardware")
    ));
}

// ── The header ──────────────────────────────────────────────────────────────

#[test]
fn the_header_selects_the_hardware_profile() {
    with_hw_file(
        "warrant m v1 profile hardware\n  model f(a: Bool) -> Bool = a\n",
        |f| {
            assert_eq!((f.version, f.profile), (Version::V1, Profile::Hardware));
        },
    );
}

#[test]
fn a_profile_clause_still_needs_v1_and_one_known_name() {
    // `hardware` is one more accepted name; nothing else about the clause changed.
    for (src, code) in [
        ("warrant m profile hardware\n  error E = A\n", "W0801"),
        (
            "warrant m v1 profile hardware hardware\n  error E = A\n",
            "W0801",
        ),
        (
            "warrant m v1 profile hardware algorithm\n  error E = A\n",
            "W0801",
        ),
        ("warrant m v1 profile\n  error E = A\n", "W0801"),
        ("warrant m v1 profile Hardware\n  error E = A\n", "W0801"),
        ("warrant m v1 profile hardwar\n  error E = A\n", "W0801"),
    ] {
        let (_, got, _) = parse_err_hw(src);
        assert_eq!(got, code, "{src}");
    }
}

// ── W0808 ───────────────────────────────────────────────────────────────────

#[test]
fn bits_without_the_profile_is_w0808_with_a_span_on_the_type() {
    let src = "warrant m v1\n  model Nibble = Bits<4>\n";
    let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).unwrap();
    let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
    for e in [
        parse_document(&layout, &doc, ParserLimits::default()).unwrap_err(),
        parse_hardware_document(&layout, &doc, ParserLimits::default()).unwrap_err(),
    ] {
        assert_eq!(e.code(), "W0808");
        assert_eq!(e.kind(), ParserErrorKind::HardwareConstruct);
        assert_eq!(e.span(), Some(span_of(src, "Bits")));
    }
}

#[test]
fn the_profile_gate_runs_before_the_width_check() {
    // VER04w 4.2 "Precedence": `Bits<17>` without the profile is W0808, not W0811;
    // the same text in a hardware document is W0811.
    for w in ["0", "17", "32", "64", "W", "4294967297"] {
        let src = format!("warrant m v1\n  model T = Bits<{w}>\n");
        assert_eq!(parse_err_hw(&src).1, "W0808", "{w}");
        let src = format!("warrant m v1 profile hardware\n  model T = Bits<{w}>\n");
        assert_eq!(parse_err_hw(&src).1, "W0811", "{w}");
    }
}

#[test]
fn a_plain_name_bits_without_an_argument_list_is_untouched_in_a_pure_document() {
    // `Bits` is only a construct when `<` follows.  A pure v1 document that happens
    // to declare a record called `Bits` means exactly what it always meant.
    let src = "warrant m v1\n  record Bits(x: U8)\n  model f(b: Bits) -> U8 = b.x\n";
    load_ordinary(src).expect("a record named Bits still checks in a pure document");
}

// ── W0811 and the shape of TypeExpr::Bits ───────────────────────────────────

#[test]
fn a_valid_width_is_kept_exactly_in_the_ast() {
    for w in 1u32..=16 {
        let src = format!("warrant m v1 profile hardware\n  model T = Bits<{w}>\n");
        with_hw_file(&src, |f| {
            let Declaration::Model(m) = &f.declarations[0] else {
                panic!("model")
            };
            match &m.target_type {
                TypeExpr::Bits { width, span } => {
                    assert_eq!(*width, w);
                    assert_eq!(*span, span_of(&src, &format!("Bits<{w}>")));
                }
                other => panic!("expected TypeExpr::Bits, got {other:?}"),
            }
        });
    }
}

#[test]
fn leading_zeros_are_the_same_width_as_for_bytes() {
    let src = "warrant m v1 profile hardware\n  model T = Bits<004>\n";
    with_hw_file(src, |f| {
        let Declaration::Model(m) = &f.declarations[0] else {
            panic!("model")
        };
        assert!(matches!(m.target_type, TypeExpr::Bits { width: 4, .. }));
    });
}

#[test]
fn a_bad_width_points_at_the_width_token() {
    for w in [
        "0",
        "17",
        "32",
        "64",
        "W",
        "4294967297",
        "18446744073709551615",
    ] {
        let src = format!("warrant m v1 profile hardware\n  model T = Bits<{w}>\n");
        let (kind, code, span) = parse_err_hw(&src);
        assert_eq!(kind, ParserErrorKind::BadWidth, "{w}");
        assert_eq!(code, "W0811", "{w}");
        let start = src.find("Bits<").unwrap() + "Bits<".len();
        assert_eq!(span, Some((start, start + w.len())), "{w}");
    }
}

#[test]
fn a_missing_width_points_at_the_type_name() {
    let src = "warrant m v1 profile hardware\n  model T = Bits\n";
    let (kind, code, span) = parse_err_hw(src);
    assert_eq!((kind, code.as_str()), (ParserErrorKind::BadWidth, "W0811"));
    assert_eq!(span, Some(span_of(src, "Bits")));
}

#[test]
fn narrowing_never_wraps_a_width_into_range() {
    // VER04w 4.2 "No narrowing before the range check": each value below would be a
    // valid width (1, 16, 4) if truncated to 32 or 8 bits with `as`.
    for w in [
        "4294967297",           // 2^32 + 1  -> 1
        "4294967312",           // 2^32 + 16 -> 16
        "4294967300",           // 2^32 + 4  -> 4
        "18446744073709551617", // over u64 -> parse error, never a width
    ] {
        let src = format!("warrant m v1 profile hardware\n  model T = Bits<{w}>\n");
        let code = parse_err_hw(&src).1;
        assert!(code == "W0811" || code == "W0001", "{w}: {code}");
    }
    // Static arguments of the expression forms are kept as written (`u64`), so the
    // checker of slice 3 can range-check them before narrowing.
    let src = "warrant m v1 profile hardware\n  model f(a: U8) -> U8 = zext<4294967312>(a)\n";
    with_hw_file(src, |f| {
        let Declaration::Model(m) = &f.declarations[0] else {
            panic!("model")
        };
        let Some(Expression::Reference { widths, .. }) = &m.body else {
            panic!("reference");
        };
        assert_eq!(widths, &vec![Width::Literal(4_294_967_312)]);
    });
}

#[test]
fn malformed_generics_are_the_existing_parse_error() {
    for t in [
        "Bits<>",
        "Bits<-1>",
        "Bits<4",
        "Bits<4,4>",
        "Bits<Bits<4>>",
        "Bits<18446744073709551616>",
    ] {
        let src = format!("warrant m v1 profile hardware\n  model T = {t}\n");
        let (kind, code, _) = parse_err_hw(&src);
        assert_eq!(
            (kind, code.as_str()),
            (ParserErrorKind::UnexpectedToken, "W0001"),
            "{t}"
        );
    }
}

#[test]
fn bits_nests_under_every_type_constructor() {
    let src = "warrant m v1 profile hardware\n  error E = A\n  \
               model f(a: (Bits<4>, Bits<16>), b: List<Bits<1>>, c: Option<Bits<8>>) -> Result<Bits<12>, E> = a\n";
    with_hw_file(src, |f| {
        let Declaration::Model(m) = &f.declarations[1] else {
            panic!("model")
        };
        assert!(
            matches!(&m.params[0].param_type, TypeExpr::Tuple { elems, .. }
            if matches!(elems[..], [TypeExpr::Bits { width: 4, .. }, TypeExpr::Bits { width: 16, .. }]))
        );
        assert!(
            matches!(&m.params[1].param_type, TypeExpr::List { inner, .. }
            if matches!(**inner, TypeExpr::Bits { width: 1, .. }))
        );
        assert!(
            matches!(&m.params[2].param_type, TypeExpr::Option { inner, .. }
            if matches!(**inner, TypeExpr::Bits { width: 8, .. }))
        );
        assert!(matches!(&m.target_type, TypeExpr::Result { ok_type, .. }
            if matches!(**ok_type, TypeExpr::Bits { width: 12, .. })));
    });
}

// ── The slice-2 stub is gone (W0202 became real checking in slice 3) ───────

#[test]
fn a_bits_type_is_checked_not_stubbed() {
    for src in [
        "warrant m v1 profile hardware\n  model Nibble = Bits<4>\n",
        "warrant m v1 profile hardware\n  model f(a: Bits<16>) -> Bool = true\n",
        "warrant m v1 profile hardware\n  model f(a: Bool) -> Bits<1> = bits<1>(1)\n",
        "warrant m v1 profile hardware\n  record R(x: Bits<3>)\n",
    ] {
        let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).unwrap();
        let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
        let file = parse_hardware_document(&layout, &doc, ParserLimits::default()).unwrap();
        check_hardware(&file).unwrap_or_else(|e| panic!("{src}: {e}"));
    }
}

// ── W0810: what a hardware document may contain ─────────────────────────────

#[test]
fn each_excluded_declaration_is_refused_on_its_keyword() {
    for (decl, word) in [
        ("op f(a: Bool) -> Bool", "op"),
        ("op make(n: Int) -> Bytes fresh", "op"),
        ("op bump(x: inout Int) -> Int", "op"),
        ("vectors t:\n    source \"x\"", "vectors"),
        ("input eq.a:\n    hostile", "input"),
        ("bound eq:\n    steps <= 64", "bound"),
        ("labels eq:\n    a.contents secret", "labels"),
        ("ensures f:\n    result == 0", "ensures"),
    ] {
        let src = format!("warrant m v1 profile hardware\n  {decl}\n");
        let (kind, code, span) = parse_err_hw(&src);
        assert_eq!(
            (kind, code.as_str()),
            (ParserErrorKind::HardwareNotAdmitted, "W0810"),
            "{decl}"
        );
        assert_eq!(span, Some(span_of(&src, word)), "{decl}");
    }
}

#[test]
fn the_float_types_are_refused_wherever_a_type_is_written() {
    for (t, word) in [
        ("model f(x: F32) -> Bool = true", "F32"),
        ("model f(x: Bool) -> F64 = 0", "F64"),
        ("model f(x: List<F64>) -> Bool = true", "F64"),
        ("record R(x: F32)", "F32"),
    ] {
        let src = format!("warrant m v1 profile hardware\n  {t}\n");
        let (kind, _, span) = parse_err_hw(&src);
        assert_eq!(kind, ParserErrorKind::HardwareNotAdmitted, "{t}");
        assert_eq!(span, Some(span_of(&src, word)), "{t}");
    }
}

#[test]
fn w0810_is_decided_on_declarations_not_on_words() {
    // A record field, a model, a parameter or a quantifier binder that happens to be
    // called `driver`, `input`, `fresh`, ... is not a clause (VER04w 4.3).
    let src = "warrant m v1 profile hardware\n  \
               record R(driver: U8, labels: U8, bound: U8, fresh: U8)\n  \
               model input(vectors: U8) -> U8 = vectors\n  \
               model ensures2(a: U8) -> U8 = a\n";
    load_hardware(src).expect("names are not clauses");
}

#[test]
fn the_declarations_a_model_file_has_are_still_admitted() {
    let src = "warrant m v1 profile hardware\n  error E = A | B\n  \
               record P(x: U8, y: U8)\n  variant V = C(x: U8) | D\n  \
               model f(a: U8) -> U8 = a\n  example e:\n    f(7u8) == 7u8\n  claim c:\n    forall a: U8. f(a) == a\n  \
               assume platform:\n    none\n";
    load_hardware(src).expect("a model file");
}

// ── W0810: reserved names ───────────────────────────────────────────────────

const RESERVED: [&str; 5] = ["bits", "to_bits", "extract", "zext", "sext"];

#[test]
fn every_reserved_name_is_refused_in_every_binding_position_on_the_name() {
    for name in RESERVED {
        for (text, role) in [
            (format!("model {name}(a: U8) -> U8 = a"), "model"),
            (format!("model f({name}: U8) -> U8 = {name}"), "parameter"),
            (format!("claim c:\n    forall {name}: U8. true"), "quantifier binder"),
            (format!("claim c:\n    exists a: U8, {name}: U8. true"), "second binder"),
            (format!("variant V = {name} | Other"), "nullary constructor"),
            (format!("variant V = A(x: U8) | {name}(y: U8)"), "constructor with fields"),
            (format!("record {name}(x: U8)"), "record type"),
            (format!("variant {name} = A | B"), "variant type"),
            (
                format!("model f(o: Option<U8>) -> U8 = (match o with\n      None -> 0u8\n    | Some({name}) -> {name})"),
                "pattern binder",
            ),
        ] {
            let src = format!("warrant m v1 profile hardware\n  {text}\n");
            let (kind, code, span) = parse_err_hw(&src);
            assert_eq!(
                (kind, code.as_str()),
                (ParserErrorKind::HardwareNotAdmitted, "W0810"),
                "{name} as {role}"
            );
            // The span is on the name itself, the first use after the declaring keyword.
            let at = span.expect("span");
            assert_eq!(&src[at.0..at.1], name, "{name} as {role}");
        }
    }
}

#[test]
fn a_reserved_name_is_fine_as_a_field_or_without_the_profile() {
    for name in RESERVED {
        load_hardware(&format!(
            "warrant m v1 profile hardware\n  record R({name}: U8)\n  model get(r: R) -> U8 = r.{name}\n"
        ))
        .expect("a field is not a binding");
        // The same names are ordinary identifiers in a pure v1 document.
        load_ordinary(&format!(
            "warrant m v1\n  model {name}(a: U8) -> U8 = a\n  model g({name}2: U8) -> U8 = {name}2\n"
        ))
        .expect("pure documents are unchanged");
        load_ordinary(&format!("warrant m v1\n  record {name}(x: U8)\n")).expect("record");
        load_ordinary(&format!("warrant m v1\n  variant V = {name} | Other\n")).expect("ctor");
    }
}

// ── Hostile: resources and mutation ─────────────────────────────────────────

#[test]
fn deep_nesting_is_the_parser_depth_error_not_a_stack_overflow() {
    // `Option<Option<...Bits<4>...>>` to the limit and one past it.
    let limits = ParserLimits::default();
    for depth in [limits.max_depth - 4, limits.max_depth + 8, 5_000] {
        let ty = format!("{}Bits<4>{}", "Option<".repeat(depth), ">".repeat(depth));
        let src = format!("warrant m v1 profile hardware\n  model T = {ty}\n");
        let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).unwrap();
        let Ok(layout) = capture_layout(&doc, LayoutLimits::default()) else {
            continue;
        };
        match parse_hardware_document(&layout, &doc, limits) {
            Ok(_) => assert!(depth < limits.max_depth),
            Err(e) => assert!(
                matches!(
                    e.kind(),
                    ParserErrorKind::RecursionDepth
                        | ParserErrorKind::NodeBudget
                        | ParserErrorKind::Work
                ),
                "{:?}",
                e.kind()
            ),
        }
    }
}

/// A tiny deterministic generator (xorshift64*), so the fuzz is reproducible.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

/// Every width that survives into an AST is within `1..=MAX`.
fn widths_ok(t: &TypeExpr<'_>) -> bool {
    match t {
        TypeExpr::Bits { width, .. } => (1..=16).contains(width),
        TypeExpr::List { inner, .. } | TypeExpr::Option { inner, .. } => widths_ok(inner),
        TypeExpr::Result { ok_type, .. } => widths_ok(ok_type),
        TypeExpr::Tuple { elems, .. } => elems.iter().all(widths_ok),
        TypeExpr::Bytes { .. } | TypeExpr::Named { .. } => true,
    }
}

#[test]
fn seeded_byte_mutation_of_the_fixtures_never_panics_and_never_yields_a_wide_bits() {
    let known: BTreeSet<&str> = [
        "W0001", "W0101", "W0201", "W0708", "W0801", "W0802", "W0803", "W0804", "W0805", "W0808",
        "W0809", "W0810", "W0811",
    ]
    .into_iter()
    .collect();
    let seeds: Vec<String> = corpus_files().iter().map(|n| read(n)).collect();
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let alphabet = b"<>,()0123456789 \n-abBitsxz:=.";
    let mut hardware_ok = 0;
    for _ in 0..10_000 {
        let mut bytes = seeds[rng.below(seeds.len())].clone().into_bytes();
        for _ in 0..1 + rng.below(3) {
            if bytes.is_empty() {
                break;
            }
            let at = rng.below(bytes.len());
            match rng.below(4) {
                0 => bytes[at] ^= 1 << rng.below(7), // flip
                1 => bytes.insert(at, alphabet[rng.below(alphabet.len())]), // insert
                2 => {
                    bytes.remove(at); // delete
                }
                _ => {
                    // duplicate the line holding `at`
                    let start = bytes[..at]
                        .iter()
                        .rposition(|&b| b == b'\n')
                        .map_or(0, |p| p + 1);
                    let end = bytes[at..]
                        .iter()
                        .position(|&b| b == b'\n')
                        .map_or(bytes.len(), |p| at + p + 1);
                    let line: Vec<u8> = bytes[start..end].to_vec();
                    bytes.splice(start..start, line);
                }
            }
        }
        let Ok(doc) = SourceDocument::admit(&bytes, SourceLimits::default()) else {
            continue;
        };
        let Ok(layout) = capture_layout(&doc, LayoutLimits::default()) else {
            continue;
        };
        for hardware in [true, false] {
            let parsed = if hardware {
                parse_hardware_document(&layout, &doc, ParserLimits::default())
            } else {
                parse_document(&layout, &doc, ParserLimits::default())
            };
            match parsed {
                Ok(file) => {
                    if file.profile == Profile::Hardware {
                        assert!(hardware, "the ordinary entry accepted a hardware document");
                        hardware_ok += 1;
                    }
                    for d in &file.declarations {
                        match d {
                            Declaration::Model(m) => {
                                assert!(widths_ok(&m.target_type));
                                assert!(m.params.iter().all(|p| widths_ok(&p.param_type)));
                            }
                            Declaration::Record(r) => {
                                assert!(r.fields.iter().all(|f| widths_ok(&f.ty)))
                            }
                            _ => {}
                        }
                    }
                    // The checker never panics on whatever parsed.
                    let _ = check_hardware(&file);
                }
                Err(e) => assert!(known.contains(e.code()), "unexpected code {}", e.code()),
            }
        }
    }
    assert!(
        hardware_ok > 100,
        "the mutations explored too little: {hardware_ok}"
    );
}
