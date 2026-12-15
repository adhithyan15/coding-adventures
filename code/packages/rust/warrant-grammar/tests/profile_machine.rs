//! VER04y slice 2: the `profile machine` header, the `machine` and `refines`
//! declarations as the parser reads them, W0814 / W0815 / W0816, and the parse-level
//! hostile cases of VER04y 14.
//!
//! The corpus is `code/specs/fixtures/warrant-profile-machine-v1/`: one file per case,
//! the expected outcome on the first line (`-- expect: ok|W0xxx`).  Every case is read
//! by the explicit hardware entry (`parse_hardware_document`), which reads
//! `file.profile` and accepts `hardware` and `machine` alike (VER04y 2).  Slice 2 stops
//! at the parser: what the checker does with the declarations (W0815 / W0816 rules of
//! VER04y 4.3 and 5.4) is slice 3, so until then `check_hardware` refuses a document
//! that holds one, fail closed.
//!
//! ```text
//!   machine M:            -- profile machine: a declaration head
//!     state S             -- row word, one name, end of line
//!   refines r:
//!     steps 2             -- row word, integer literal
//!     control lo.cy 0.1   -- row word, dotted leaf paths
//!     ext 1 f             -- row word, index, name
//! ```

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use coding_adventures_warrant_grammar::checker::{check_hardware, check_warrant, DiagnosticCode};
use coding_adventures_warrant_grammar::layout::{capture_layout, LayoutLimits};
use coding_adventures_warrant_grammar::parser::{
    parse_document, parse_hardware_document, Declaration, MachineRowKind, ParserErrorKind,
    ParserLimits, Profile, RefinesRow, Version, WarrantFile, MAX_CONTROL_PATHS, MAX_MACHINE_ROWS,
    MAX_PATH_SEGMENTS, MAX_REFINES_ROWS,
};
use coding_adventures_warrant_grammar::source::{SourceDocument, SourceLimits};

fn corpus_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(4)
        .expect("repository root")
        .join("code/specs/fixtures/warrant-profile-machine-v1")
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

/// `Ok(())` or `(code, span)` of the parse refusal, through the hardware entry.
fn parse_hw(src: &str) -> Result<(), (String, Option<(usize, usize)>)> {
    with_parse(src, |r| r.map(|_| ()))
}

fn with_parse<R>(
    src: &str,
    f: impl FnOnce(Result<&WarrantFile<'_>, (String, Option<(usize, usize)>)>) -> R,
) -> R {
    let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).expect("admit");
    let layout = capture_layout(&doc, LayoutLimits::default()).expect("layout");
    match parse_hardware_document(&layout, &doc, ParserLimits::default()) {
        Ok(file) => f(Ok(&file)),
        Err(e) => f(Err((e.code().to_string(), e.span()))),
    }
}

fn parse_err_kind(src: &str) -> ParserErrorKind {
    let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).expect("admit");
    let layout = capture_layout(&doc, LayoutLimits::default()).expect("layout");
    parse_hardware_document(&layout, &doc, ParserLimits::default())
        .expect_err(src)
        .kind()
}

fn file_of<R>(src: &str, f: impl FnOnce(&WarrantFile<'_>) -> R) -> R {
    with_parse(src, |r| f(r.expect("parses")))
}

// ── The corpus ──────────────────────────────────────────────────────────────

#[test]
fn every_document_case_has_its_authored_outcome() {
    let mut codes = BTreeSet::new();
    let mut seen = 0;
    let mut failures = Vec::new();
    for name in corpus_files() {
        let src = read(&name);
        let want = src
            .lines()
            .next()
            .and_then(|l| l.strip_prefix("-- expect:"))
            .unwrap_or_else(|| panic!("{name}: first line must start with `-- expect:`"))
            .trim()
            .to_string();
        let want_span = src
            .lines()
            .take_while(|l| l.starts_with("--"))
            .find_map(|l| l.strip_prefix("-- span:"))
            .map(|t| t.trim().to_string());
        let got = parse_hw(&src);
        let got_code = match &got {
            Ok(()) => "ok".to_string(),
            Err((c, _)) => c.clone(),
        };
        if got_code != want {
            failures.push(format!("{name}: expected {want}, got {got_code}"));
            continue;
        }
        if let (Some(text), Err((_, span))) = (&want_span, &got) {
            let covered = span.map(|(a, b)| src.get(a..b).unwrap_or("<bad span>"));
            if covered != Some(text.as_str()) {
                failures.push(format!("{name}: span {covered:?}, expected {text:?}"));
            }
        }
        // The gate, on every accepted `profile machine` document: the ordinary entry
        // refuses it at the header with W0809, whatever the body holds.
        if want == "ok" && src.contains("profile machine") {
            let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).unwrap();
            let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
            let e = parse_document(&layout, &doc, ParserLimits::default())
                .expect_err("the ordinary entry refuses");
            if e.code() != "W0809" {
                failures.push(format!("{name}: ordinary entry gave {}", e.code()));
            }
        }
        codes.insert(want);
        seen += 1;
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(seen >= 80, "corpus too small: {seen}");
    let want: BTreeSet<String> = [
        "ok", "W0001", "W0801", "W0810", "W0811", "W0814", "W0815", "W0816",
    ]
    .iter()
    .map(|c| c.to_string())
    .collect();
    assert_eq!(codes, want);
}

// ── What the parser keeps ───────────────────────────────────────────────────

#[test]
fn the_accumulator_machine_is_read_row_for_row() {
    let src = read("pos-machine-accumulator.warrant");
    file_of(&src, |file| {
        assert_eq!(file.profile, Profile::Machine);
        assert_eq!(file.version, Version::V1);
        let Some(Declaration::Machine(m)) = file
            .declarations
            .iter()
            .find(|d| matches!(d, Declaration::Machine(_)))
        else {
            panic!("machine")
        };
        assert_eq!(m.name, "AccCarry");
        let rows: Vec<_> = m.rows.iter().map(|r| (r.kind, r.name)).collect();
        assert_eq!(
            rows,
            [
                (MachineRowKind::State, "AccState"),
                (MachineRowKind::Inputs, "AccIn"),
                (MachineRowKind::Init, "acc_init"),
                (MachineRowKind::Step, "acc_step"),
            ]
        );
        for r in &m.rows {
            // The row span covers the word and the name.
            assert_eq!(
                &src[r.span.0..r.span.1]
                    .split_whitespace()
                    .collect::<Vec<_>>()[..],
                &[r.kind.word(), r.name]
            );
        }
        assert_eq!(
            &src[m.span.0..m.span.1].lines().next().unwrap(),
            &"machine AccCarry:"
        );
    });
}

#[test]
fn rows_are_kept_in_source_order_with_duplicates() {
    let src = "warrant m v1 profile machine\n  machine M:\n    step b\n    step a\n    out o\n    inv i\n    state S\n";
    file_of(src, |file| {
        let Declaration::Machine(m) = &file.declarations[0] else {
            panic!()
        };
        let rows: Vec<_> = m.rows.iter().map(|r| (r.kind.word(), r.name)).collect();
        assert_eq!(
            rows,
            [
                ("step", "b"),
                ("step", "a"),
                ("out", "o"),
                ("inv", "i"),
                ("state", "S")
            ]
        );
    });
}

#[test]
fn the_two_clock_claim_is_read_row_for_row() {
    let src = read("pos-refines-two-clock.warrant");
    file_of(&src, |file| {
        let machines = file
            .declarations
            .iter()
            .filter(|d| matches!(d, Declaration::Machine(_)))
            .count();
        assert_eq!(machines, 2);
        let Some(Declaration::Refines(r)) = file
            .declarations
            .iter()
            .find(|d| matches!(d, Declaration::Refines(_)))
        else {
            panic!("refines")
        };
        assert_eq!(r.name, "acc_two_clock");
        let words: Vec<&str> = r.rows.iter().map(|x| x.word()).collect();
        assert_eq!(
            words,
            [
                "impl", "spec", "abs", "steps", "boundary", "control", "ext", "ext", "done",
                "done", "obs", "obs"
            ]
        );
        assert!(matches!(
            r.rows[0],
            RefinesRow::Impl {
                name: "AccCarry2",
                ..
            }
        ));
        assert!(matches!(
            r.rows[1],
            RefinesRow::Spec {
                name: "AccCarry",
                ..
            }
        ));
        assert!(matches!(
            r.rows[2],
            RefinesRow::Abs {
                name: "acc2_abs",
                ..
            }
        ));
        assert!(matches!(r.rows[3], RefinesRow::Steps { value: 2, .. }));
        assert!(matches!(
            r.rows[4],
            RefinesRow::Boundary {
                name: "not_phase",
                ..
            }
        ));
        let RefinesRow::Control { paths, .. } = &r.rows[5] else {
            panic!()
        };
        let names: Vec<Vec<&str>> = paths.iter().map(|p| p.segments.clone()).collect();
        assert_eq!(names, [vec!["phase"], vec!["lo"], vec!["c2"], vec!["hib"]]);
        assert!(matches!(
            r.rows[7],
            RefinesRow::Ext {
                index: 2,
                name: "ext2",
                ..
            }
        ));
        assert!(matches!(
            r.rows[9],
            RefinesRow::Done {
                index: 2,
                name: "always2",
                ..
            }
        ));
        assert!(matches!(
            r.rows[11],
            RefinesRow::Obs {
                index: 2,
                name: "obs2",
                ..
            }
        ));
        for row in &r.rows {
            let (a, b) = row.span();
            assert!(src[a..b].starts_with(row.word()), "{:?}", &src[a..b]);
        }
    });
}

#[test]
fn every_refines_row_word_has_its_variant_inv_and_inline_paths() {
    let src = read("pos-refines-all-ten-rows.warrant");
    file_of(&src, |file| {
        let Declaration::Refines(r) = &file.declarations[0] else {
            panic!()
        };
        assert!(matches!(r.rows[4], RefinesRow::Inv { name: "i", .. }));
        assert!(matches!(r.rows[5], RefinesRow::Boundary { name: "b", .. }));
        let words: Vec<&str> = r.rows.iter().map(|x| x.word()).collect();
        assert_eq!(
            words,
            ["impl", "spec", "abs", "steps", "inv", "boundary", "control", "ext", "done", "obs"]
        );
    });
}

#[test]
fn leaf_paths_keep_their_segments_and_spans() {
    let src = read("pos-refines-control-leaf-paths.warrant");
    file_of(&src, |file| {
        let Declaration::Refines(r) = &file.declarations[0] else {
            panic!()
        };
        let RefinesRow::Control { paths, .. } = &r.rows[4] else {
            panic!()
        };
        let segs: Vec<Vec<&str>> = paths.iter().map(|p| p.segments.clone()).collect();
        assert_eq!(
            segs,
            [
                vec!["pc"],
                vec!["lo", "cy"],
                vec!["0", "1"],
                vec!["a", "0", "b"],
                vec!["12"]
            ]
        );
        let text: Vec<&str> = paths.iter().map(|p| &src[p.span.0..p.span.1]).collect();
        assert_eq!(text, ["pc", "lo.cy", "0.1", "a.0.b", "12"]);
    });
}

#[test]
fn steps_keeps_the_literal_for_the_checker_to_range() {
    for (lit, want) in [
        ("0", 0u64),
        ("1", 1),
        ("8", 8),
        ("9", 9),
        ("18446744073709551615", u64::MAX),
    ] {
        let src = format!("warrant m v1 profile machine\n  refines r:\n    steps {lit}\n");
        file_of(&src, |file| {
            let Declaration::Refines(r) = &file.declarations[0] else {
                panic!()
            };
            assert!(matches!(r.rows[0], RefinesRow::Steps { value, .. } if value == want));
        });
    }
}

#[test]
fn machine_words_are_not_row_words_outside_a_block() {
    // `state` heads nothing at declaration level: the generic parse error, not W0815.
    assert_eq!(
        parse_err_kind("warrant m v1 profile machine\n  state S\n"),
        ParserErrorKind::UnexpectedToken
    );
}

// ── Code and message text ───────────────────────────────────────────────────

#[test]
fn the_new_kinds_carry_their_codes_and_messages() {
    let cases = [
        (
            "warrant m v1\n  machine M:\n    state S\n",
            ParserErrorKind::MachineConstruct,
            "W0814",
        ),
        (
            "warrant m v1 profile machine\n  machine M:\n    flavour S\n",
            ParserErrorKind::MalformedMachine,
            "W0815",
        ),
        (
            "warrant m v1 profile machine\n  refines r:\n    steps x\n",
            ParserErrorKind::MalformedRefines,
            "W0816",
        ),
    ];
    for (src, kind, code) in cases {
        let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).unwrap();
        let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
        let e = parse_hardware_document(&layout, &doc, ParserLimits::default()).expect_err(src);
        assert_eq!(e.kind(), kind);
        assert_eq!(e.code(), code);
        assert!(e.to_string().starts_with(code), "{e}");
        assert!(e.lane().is_none() && e.refused_profile().is_none());
    }
}

// ── The checker is fail closed until slice 3 ────────────────────────────────

#[test]
fn check_hardware_accepts_a_machine_document_without_machines_and_refuses_one_with() {
    let plain = read("pos-machine-no-machine-declarations.warrant");
    file_of(&plain, |file| {
        check_hardware(file).expect("a profile machine document with no machine checks");
    });
    let acc = read("pos-machine-accumulator.warrant");
    file_of(&acc, |file| {
        let e = check_hardware(file).expect_err("not yet checked");
        assert_eq!(e.code, DiagnosticCode::W0815);
        assert!(e.to_string().contains("slice 3"), "{e}");
    });
    let two = read("pos-refines-two-clock.warrant");
    file_of(&two, |file| {
        // The first declaration the checker meets is a machine.
        let e = check_hardware(file).expect_err("not yet checked");
        assert_eq!(e.code, DiagnosticCode::W0815);
    });
    let only_refines = "warrant m v1 profile machine\n  refines r:\n    impl I\n";
    file_of(only_refines, |file| {
        let e = check_hardware(file).expect_err("not yet checked");
        assert_eq!(e.code, DiagnosticCode::W0816);
    });
}

#[test]
fn a_hand_built_machine_in_another_profile_is_w0814_through_every_checker_entry() {
    let src = "warrant m v1 profile machine\n  machine M:\n    state S\n  refines r:\n    impl I\n";
    for profile in [Profile::Pure, Profile::Algorithm, Profile::Hardware] {
        file_of(src, |file| {
            let mut file = file.clone();
            file.profile = profile;
            // The hardware entry reads the profile: W0814 out of profile.  The ordinary
            // entry refuses the hardware family at the gate first (W0809).
            assert_eq!(
                check_hardware(&file).unwrap_err().code,
                DiagnosticCode::W0814,
                "{profile:?}"
            );
            let want = if profile == Profile::Hardware {
                DiagnosticCode::W0809
            } else {
                DiagnosticCode::W0814
            };
            assert_eq!(check_warrant(&file).unwrap_err().code, want, "{profile:?}");
        });
    }
    // A refines alone, the same.
    let only = "warrant m v1 profile machine\n  refines r:\n    impl I\n";
    file_of(only, |file| {
        let mut file = file.clone();
        file.profile = Profile::Pure;
        assert_eq!(
            check_warrant(&file).unwrap_err().code,
            DiagnosticCode::W0814
        );
    });
}

#[test]
fn the_checker_reserves_the_two_words_in_a_hand_built_machine_document() {
    // A pure document is parsed (the words are ordinary names there), then relabelled.
    for body in [
        "model machine(a: Bool) -> Bool = a",
        "model f(refines: Bool) -> Bool = refines",
        "record refines(a: Bool)",
    ] {
        let src = format!("warrant m v1\n  {body}\n");
        let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).unwrap();
        let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
        let mut file = parse_document(&layout, &doc, ParserLimits::default()).unwrap();
        check_warrant(&file).expect("ordinary names in a pure document");
        file.profile = Profile::Hardware;
        check_hardware(&file).expect("ordinary names in a hardware document");
        file.profile = Profile::Machine;
        let e = check_hardware(&file).expect_err(body);
        assert_eq!(e.code, DiagnosticCode::W0814, "{body}: {e}");
    }
}

#[test]
fn the_identifier_length_rule_reads_machine_and_refines_names() {
    // E20: no identifier over 128 bytes.  `check_hardware` refuses the declaration
    // itself first (slice 3 owns the rows); the ordinary checker, on a document
    // relabelled `Pure`, runs the length pass first and reports W0602.
    let long = "a".repeat(129);
    let src = format!(
        "warrant m v1 profile machine\n  machine {long}:\n    state S\n  refines {long}:\n    impl {long}\n    control {long}.{long}\n    steps 1\n"
    );
    file_of(&src, |file| {
        let e = check_hardware(file).unwrap_err();
        assert_eq!(e.code, DiagnosticCode::W0815);
        assert!(
            e.to_string().contains("not yet checked (VER04y slice 3)"),
            "{e}"
        );
        let mut p = file.clone();
        p.profile = Profile::Pure;
        let e = check_warrant(&p).unwrap_err();
        assert_eq!(e.code, DiagnosticCode::W0602);
        assert!(
            e.to_string()
                .contains("an identifier of 129 bytes is longer than the 128 bytes a v1 document allows"),
            "{e}"
        );
    });
}

#[test]
fn the_identifier_length_rule_reaches_every_machine_and_refines_name_position() {
    // Each position gets the one over-long name in turn, in a document relabelled
    // `Pure` so that the length pass (E20, W0602) runs before any other refusal.
    let long = "a".repeat(129);
    let base = |m: &str, rows: &[(&str, String)]| -> String {
        let mut s = format!("warrant m v1 profile machine\n  machine {m}:\n    state S\n");
        s.push_str("  refines r:\n");
        for (k, v) in rows {
            s.push_str(&format!("    {k} {v}\n"));
        }
        s
    };
    let positions: Vec<String> = vec![
        base(&long, &[("impl", "I".into())]),
        base("M", &[("impl", long.clone())]),
        base("M", &[("spec", long.clone())]),
        base("M", &[("abs", long.clone())]),
        base("M", &[("inv", long.clone())]),
        base("M", &[("boundary", long.clone())]),
        base("M", &[("ext 1", long.clone())]),
        base("M", &[("done 1", long.clone())]),
        base("M", &[("obs 1", long.clone())]),
        base("M", &[("control", format!("p.{long}"))]),
        base("M", &[("steps", "2".into())]),
        format!("warrant m v1 profile machine\n  refines {long}:\n    impl I\n"),
    ];
    for (i, src) in positions.iter().enumerate() {
        file_of(src, |file| {
            let mut p = file.clone();
            p.profile = Profile::Pure;
            let e = check_warrant(&p).unwrap_err();
            if i == 10 {
                // No identifier is over-long here: the declaration is out of profile.
                assert_eq!(e.code, DiagnosticCode::W0814, "{src}");
            } else {
                assert_eq!(e.code, DiagnosticCode::W0602, "{i}: {e}");
            }
        });
    }
}

#[test]
fn a_machine_document_is_checked_exactly_like_a_hardware_document() {
    // The hardware profile's own corpus, relabelled `profile machine`, must get the
    // same verdict from the checker (the family check, VER04y 3): the one allowed
    // difference is a document that uses `machine` or `refines` as a name.
    let dir = corpus_dir().join("../warrant-profile-hardware-v1");
    let mut compared = 0;
    for entry in std::fs::read_dir(&dir).expect("hardware corpus").flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.ends_with(".warrant") {
            continue;
        }
        let hw = std::fs::read_to_string(entry.path()).unwrap();
        if !hw.contains("profile hardware") || hw.contains("machine") || hw.contains("refines") {
            continue;
        }
        let mach = hw.replacen("profile hardware", "profile machine", 1);
        // A parse refusal counts too: its code must be the same under both profiles.
        let verdict = |src: &str| -> String {
            with_parse(src, |r| match r {
                Ok(f) => match check_hardware(f) {
                    Ok(_) => "ok".to_string(),
                    Err(e) => format!("check {}", e.code),
                },
                Err((code, _)) => format!("parse {code}"),
            })
        };
        // The `Bits` width codes do not depend on the profile name; compare verdicts.
        assert_eq!(verdict(&hw), verdict(&mach), "{name}");
        compared += 1;
    }
    assert!(compared > 20, "only {compared} hardware documents compared");
}

#[test]
fn the_diagnostic_codes_and_the_lane_sentence_print() {
    for (c, t) in [
        (DiagnosticCode::W0814, "W0814"),
        (DiagnosticCode::W0815, "W0815"),
        (DiagnosticCode::W0816, "W0816"),
        (DiagnosticCode::W0810, "W0810"),
    ] {
        assert_eq!(c.to_string(), t);
    }
}

#[test]
fn a_constructor_pattern_is_walked_for_reserved_names_under_profile_machine() {
    // Parsed as an ordinary document (the words are plain names there), then relabelled.
    let relabel = |body: &str, profile: Profile| -> Result<(), DiagnosticCode> {
        let src = format!("warrant m v1 profile algorithm\n  variant V = A(x: Bool) | B\n  {body}\n");
        let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).unwrap();
        let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
        let mut file = parse_document(&layout, &doc, ParserLimits::default()).unwrap();
        file.profile = profile;
        check_hardware(&file).map(|_| ()).map_err(|e| e.code)
    };
    let clean = "model f(v: V) -> Bool = (match v with\n      A(x) -> x\n    | B -> false)";
    let reserved = "model f(v: V) -> Bool = (match v with\n      A(machine) -> machine\n    | B -> false)";
    // The same document, clean: the machine profile gives the hardware verdict.
    assert_eq!(
        relabel(clean, Profile::Machine),
        relabel(clean, Profile::Hardware)
    );
    // A binder named `machine` is reserved under profile machine only.
    assert_eq!(
        relabel(reserved, Profile::Machine),
        Err(DiagnosticCode::W0814)
    );
    assert_ne!(
        relabel(reserved, Profile::Hardware),
        Err(DiagnosticCode::W0814)
    );
}

#[test]
fn an_unchecked_machine_is_never_evaluated_to_a_pass() {
    use coding_adventures_warrant_grammar::codegen::{
        run_hardware_examples, CodegenErrorKind, CodegenLimits, Evaluator,
    };
    let rows = [
        ("machine", "  machine M:\n    state S\n", DiagnosticCode::W0815),
        ("refines", "  refines r:\n    impl A\n    spec B\n", DiagnosticCode::W0816),
    ];
    for (which, decl, want) in rows {
        // With an example, and without one: both are refused, never `Ok`.
        for example in [true, false] {
            let ex = if example { "  example e:\n    true\n" } else { "" };
            let src = format!("warrant t v1 profile machine\n{ex}{decl}");
            file_of(&src, |file| {
                let e = run_hardware_examples(file, CodegenLimits::default())
                    .expect_err("an unchecked declaration is not a passing document");
                assert_eq!(e.code.to_string(), want.to_string(), "{which}: {e}");
                assert!(matches!(e.kind, CodegenErrorKind::MachineNotChecked(_)));
                assert!(e.to_string().contains("slice 3"), "{e}");
                // The evaluator itself is closed too, on every call.
                if example {
                    let Declaration::Example(x) = &file.declarations[0] else {
                        panic!()
                    };
                    let mut ev = Evaluator::new_hardware(file, CodegenLimits::default());
                    for _ in 0..2 {
                        let e = ev.eval(&x.body, &Default::default()).unwrap_err();
                        assert_eq!(e.code.to_string(), want.to_string());
                    }
                    assert_eq!(ev.work_used(), 0);
                }
            });
        }
    }
    // A hand-built relabelling is W0814, the construct being out of profile.
    file_of("warrant t v1 profile machine\n  machine M:\n    state S\n", |file| {
        let mut p = file.clone();
        p.profile = Profile::Hardware;
        let e = run_hardware_examples(&p, CodegenLimits::default()).unwrap_err();
        assert_eq!(e.code.to_string(), "W0814");
    });
    // A machine-profile document with no machine still runs its examples.
    file_of("warrant t v1 profile machine\n  example e:\n    true\n", |file| {
        let out = run_hardware_examples(file, CodegenLimits::default()).unwrap();
        assert_eq!(out, vec![("e".to_string(), true)]);
    });
}

/// The blocks of the spec that open with ```` ```text ````, in order.
fn spec_blocks() -> Vec<String> {
    let spec = std::fs::read_to_string(
        corpus_dir().join("../../VER04y-warrant-machine-refines.md"),
    )
    .expect("VER04y");
    let mut out = Vec::new();
    let mut rest = spec.as_str();
    while let Some(i) = rest.find("```text\n") {
        let body = &rest[i + 8..];
        let j = body.find("```").expect("closed fence");
        out.push(body[..j].to_string());
        rest = &body[j + 3..];
    }
    out
}

/// A fixture without its leading `--` header lines (the runner's `expect` and notes).
fn fixture_document(name: &str) -> String {
    read(name)
        .lines()
        .skip_while(|l| l.starts_with("--"))
        .map(|l| format!("{l}\n"))
        .collect()
}

#[test]
fn the_worked_examples_are_the_specs_own_text_and_they_parse_as_printed() {
    let blocks = spec_blocks();
    let acc = blocks
        .iter()
        .find(|b| b.starts_with("warrant acc_carry v1 profile machine"))
        .expect("the 4.4 example");
    assert_eq!(&fixture_document("pos-machine-accumulator.warrant"), acc);
    parse_hw(acc).expect("the 4.4 example parses exactly as printed");

    // 6.4 prints two excerpts that continue 4.4: the fixture is the 4.4 body under its
    // own header, then the two excerpts.
    let records = blocks
        .iter()
        .find(|b| b.starts_with("  record Acc2State"))
        .expect("6.4 implementation");
    let claim = blocks
        .iter()
        .find(|b| b.contains("model acc2_abs"))
        .expect("6.4 claim");
    let body = acc.split_once('\n').unwrap().1.trim_end_matches('\n');
    let two = format!(
        "warrant acc_two_clock v1 profile machine\n{body}\n\n{}\n\n{}\n",
        records.trim_end_matches('\n'),
        claim.trim_end_matches('\n')
    );
    assert_eq!(fixture_document("pos-refines-two-clock.warrant"), two);
    parse_hw(&two).expect("the 6.4 example parses exactly as printed");
}

// ── Hostile inputs (VER04y 14) ──────────────────────────────────────────────

fn admit_parse(src: &[u8]) -> Result<(), String> {
    let doc = SourceDocument::admit(src, SourceLimits::default()).map_err(|e| format!("{e:?}"))?;
    let layout = capture_layout(&doc, LayoutLimits::default()).map_err(|e| format!("{e:?}"))?;
    parse_hardware_document(&layout, &doc, ParserLimits::default())
        .map(|_| ())
        .map_err(|e| e.code().to_string())
}

#[test]
fn a_huge_machine_is_refused_at_the_row_cap_not_read_to_its_end() {
    let mut src = String::from("warrant m v1 profile machine\n  machine M:\n");
    for _ in 0..=MAX_MACHINE_ROWS {
        src.push_str("    step f\n");
    }
    assert_eq!(parse_hw(&src).unwrap_err().0, "W0815");
    // At the cap exactly it is read (the checker names the duplicates).
    let mut ok = String::from("warrant m v1 profile machine\n  machine M:\n");
    for _ in 0..MAX_MACHINE_ROWS {
        ok.push_str("    step f\n");
    }
    file_of(&ok, |f| {
        let Declaration::Machine(m) = &f.declarations[0] else {
            panic!()
        };
        assert_eq!(m.rows.len(), MAX_MACHINE_ROWS);
    });
}

#[test]
fn a_huge_refines_is_refused_at_the_row_cap() {
    let build = |rows: usize| {
        let mut src = String::from("warrant m v1 profile machine\n  refines r:\n");
        for _ in 0..rows {
            src.push_str("    impl I\n");
        }
        src
    };
    // Exactly the cap is read (the parser keeps duplicates; the checker rejects them) ...
    parse_hw(&build(MAX_REFINES_ROWS)).expect("accepted at the cap");
    // ... and one more is refused, not read to its end.
    assert_eq!(parse_hw(&build(MAX_REFINES_ROWS + 1)).unwrap_err().0, "W0816");
}

#[test]
fn a_huge_control_row_is_refused_at_the_path_cap() {
    let mut src = String::from("warrant m v1 profile machine\n  refines r:\n    control");
    for _ in 0..=MAX_CONTROL_PATHS {
        src.push_str(" p");
    }
    src.push('\n');
    assert_eq!(parse_hw(&src).unwrap_err().0, "W0816");
    let mut ok = String::from("warrant m v1 profile machine\n  refines r:\n    control");
    for _ in 0..MAX_CONTROL_PATHS {
        ok.push_str(" p");
    }
    ok.push('\n');
    file_of(&ok, |f| {
        let Declaration::Refines(r) = &f.declarations[0] else {
            panic!()
        };
        let RefinesRow::Control { paths, .. } = &r.rows[0] else {
            panic!()
        };
        assert_eq!(paths.len(), MAX_CONTROL_PATHS);
    });
}

#[test]
fn a_path_is_read_to_sixteen_segments_and_no_further() {
    let at_cap = vec!["a"; MAX_PATH_SEGMENTS].join(".");
    let src = format!("warrant m v1 profile machine\n  refines r:\n    control {at_cap}\n");
    file_of(&src, |f| {
        let Declaration::Refines(r) = &f.declarations[0] else {
            panic!()
        };
        let RefinesRow::Control { paths, .. } = &r.rows[0] else {
            panic!()
        };
        assert_eq!(paths[0].segments.len(), MAX_PATH_SEGMENTS);
    });
    // A megabyte of `a.a.a.` is refused after sixteen segments, quickly.
    let long = vec!["a"; 20_000].join(".");
    let src = format!("warrant m v1 profile machine\n  refines r:\n    control {long}\n");
    assert_eq!(parse_hw(&src).unwrap_err().0, "W0816");
}

#[test]
fn very_long_names_are_parsed_and_left_to_the_identifier_rule() {
    // The parser keeps a 100,000-byte name (E20, 128 bytes, is the checker's, slice 3
    // and `check_identifier_lengths`); it must neither panic nor copy it.
    let name = "n".repeat(100_000);
    let src = format!("warrant m v1 profile machine\n  machine {name}:\n    state {name}\n");
    file_of(&src, |f| {
        let Declaration::Machine(m) = &f.declarations[0] else {
            panic!()
        };
        assert_eq!(m.name.len(), 100_000);
        assert_eq!(check_hardware(f).unwrap_err().code, DiagnosticCode::W0815);
    });
}

#[test]
fn deep_nesting_inside_a_machine_document_is_a_diagnostic_not_a_stack_overflow() {
    // A model body nested 10,000 parentheses deep, next to a machine block.
    let deep = format!("{}true{}", "(".repeat(10_000), ")".repeat(10_000));
    let src = format!(
        "warrant m v1 profile machine\n  model f(a: Bool) -> Bool = {deep}\n  machine M:\n    state S\n"
    );
    let r = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(move || admit_parse(src.as_bytes()))
        .unwrap()
        .join()
        .unwrap();
    assert!(r.is_err(), "{r:?}");
}

#[test]
fn many_declarations_are_bounded_by_the_node_budget() {
    // 5,000 one-row machines are admitted by the source and layout stages, then run into
    // the parser's own node quota (set low so the test is quick and exact).
    let mut src = String::from("warrant m v1 profile machine\n");
    for i in 0..5_000 {
        src.push_str(&format!("  machine M{i}:\n    state S\n"));
    }
    let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).expect("admitted");
    let layout = capture_layout(&doc, LayoutLimits::default()).expect("laid out");
    let limits = ParserLimits {
        max_nodes: 1_000,
        ..ParserLimits::default()
    };
    let e = parse_hardware_document(&layout, &doc, limits).expect_err("over the node quota");
    assert_eq!(e.kind(), ParserErrorKind::NodeBudget);
    // The same document under the default limits reads, or is refused by a named
    // budget; it is never relabelled as a malformed machine.
    match parse_hardware_document(&layout, &doc, ParserLimits::default()) {
        Ok(f) => assert_eq!(f.declarations.len(), 5_000),
        Err(e) => assert!(
            matches!(
                e.kind(),
                ParserErrorKind::NodeBudget | ParserErrorKind::Work
            ),
            "{:?}",
            e.kind()
        ),
    }
}

#[test]
fn nul_unicode_tabs_and_line_endings_are_diagnostics_never_panics() {
    let cases: Vec<(&str, Vec<u8>)> = vec![
        (
            "NUL in a name",
            b"warrant m v1 profile machine\n  machine M\0:\n    state S\n".to_vec(),
        ),
        (
            "NUL in a row",
            b"warrant m v1 profile machine\n  refines r:\n    steps 1\0\n".to_vec(),
        ),
        (
            "unicode machine name",
            "warrant m v1 profile machine\n  machine M\u{e9}:\n    state S\n"
                .as_bytes()
                .to_vec(),
        ),
        (
            "unicode row name",
            "warrant m v1 profile machine\n  machine M:\n    state \u{1f980}\n"
                .as_bytes()
                .to_vec(),
        ),
        (
            "unicode digit in steps",
            "warrant m v1 profile machine\n  refines r:\n    steps \u{0663}\n"
                .as_bytes()
                .to_vec(),
        ),
        (
            "unicode path segment",
            "warrant m v1 profile machine\n  refines r:\n    control a.\u{e9}\n"
                .as_bytes()
                .to_vec(),
        ),
        (
            "tab indentation",
            b"warrant m v1 profile machine\n  machine M:\n\tstate S\n".to_vec(),
        ),
        (
            "bare carriage return",
            b"warrant m v1 profile machine\r  machine M:\r    state S\r".to_vec(),
        ),
        (
            "invalid UTF-8",
            b"warrant m v1 profile machine\n  machine M:\n    state \xff\xfe\n".to_vec(),
        ),
        ("empty", Vec::new()),
        ("header only", b"warrant m v1 profile machine".to_vec()),
        (
            "header and machine word",
            b"warrant m v1 profile machine\n  machine".to_vec(),
        ),
        (
            "truncated refines",
            b"warrant m v1 profile machine\n  refines r:\n    control a.".to_vec(),
        ),
        (
            "refines word alone",
            b"warrant m v1 profile machine\n  refines r:\n    ext".to_vec(),
        ),
    ];
    for (what, bytes) in cases {
        let r = std::thread::spawn(move || admit_parse(&bytes)).join();
        assert!(r.is_ok(), "{what}: panicked");
        assert!(r.unwrap().is_err(), "{what}: accepted");
    }
}

#[test]
fn crlf_line_endings_read_the_same_machine_as_lf() {
    let lf = "warrant m v1 profile machine\n  machine M:\n    state S\n    inputs I\n";
    let crlf = lf.replace('\n', "\r\n");
    let lf_rows = file_of(lf, |f| format!("{:?}", rows_of(f)));
    // CRLF is either read identically or refused by the source admission; it must not
    // read a *different* machine.
    match SourceDocument::admit(crlf.as_bytes(), SourceLimits::default()) {
        Err(_) => {}
        Ok(doc) => {
            let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
            if let Ok(f) = parse_hardware_document(&layout, &doc, ParserLimits::default()) {
                assert_eq!(format!("{:?}", rows_of(&f)), lf_rows);
            }
        }
    }
}

fn rows_of(f: &WarrantFile<'_>) -> Vec<(String, String)> {
    f.declarations
        .iter()
        .filter_map(|d| match d {
            Declaration::Machine(m) => Some(m),
            _ => None,
        })
        .flat_map(|m| {
            m.rows
                .iter()
                .map(|r| (r.kind.word().to_string(), r.name.to_string()))
        })
        .collect()
}

#[test]
fn a_machine_name_may_not_be_the_one_word_that_would_confuse_the_reader() {
    for (src, code) in [
        (
            "warrant m v1 profile machine\n  machine refines:\n    state S\n",
            "W0814",
        ),
        (
            "warrant m v1 profile machine\n  refines machine:\n    impl I\n",
            "W0814",
        ),
        (
            "warrant m v1 profile machine\n  machine M:\n    state machine\n",
            "W0814",
        ),
        (
            "warrant m v1 profile machine\n  refines r:\n    impl machine\n",
            "W0814",
        ),
        (
            "warrant m v1 profile machine\n  refines r:\n    ext 1 refines\n",
            "W0814",
        ),
        (
            "warrant m v1 profile machine\n  refines r:\n    abs extract\n",
            "W0810",
        ),
    ] {
        assert_eq!(parse_hw(src).unwrap_err().0, code, "{src}");
    }
}

#[test]
fn the_budgets_of_the_parser_still_apply_inside_machine_blocks() {
    let src = "warrant m v1 profile machine\n  machine M:\n    state S\n    inputs I\n    init i\n    step s\n";
    let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).unwrap();
    let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
    for (name, limits, want) in [
        (
            "work",
            ParserLimits {
                max_parse_work: 12,
                ..ParserLimits::default()
            },
            ParserErrorKind::Work,
        ),
        (
            "nodes",
            ParserLimits {
                max_nodes: 4,
                ..ParserLimits::default()
            },
            ParserErrorKind::NodeBudget,
        ),
    ] {
        let e = parse_hardware_document(&layout, &doc, limits).expect_err(name);
        // A budget failure is reported as itself, never relabelled as a malformed block.
        assert_eq!(e.kind(), want, "{name}");
    }
    let refines = "warrant m v1 profile machine\n  refines r:\n    impl I\n    spec S\n    abs a\n    steps 1\n";
    let doc = SourceDocument::admit(refines.as_bytes(), SourceLimits::default()).unwrap();
    let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
    let e = parse_hardware_document(
        &layout,
        &doc,
        ParserLimits {
            max_nodes: 4,
            ..ParserLimits::default()
        },
    )
    .expect_err("nodes");
    assert_eq!(e.kind(), ParserErrorKind::NodeBudget);
}
