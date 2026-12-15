//! VER04w section 9.3 / slice 2: the v2 corpus generator refuses a `profile hardware`
//! document as a whole, with the lane diagnostic W0809, and writes nothing.
//!
//! The refusal is a `GenError` with code `level` (it is a construct the generator's
//! levels do not include) whose message is the exact sentence of VER04w 9.2 with lane
//! `corpus-v2`.  Three independent barriers keep a hardware document out of a corpus
//! (VER04w 10): this refusal, W0810 forbidding every `op` in the profile, and the
//! absence of any `ir.bits` level.  This file tests the first.
//!
//! The fixture is the shared document every lane test uses
//! (`code/specs/fixtures/warrant-profile-hardware-v1/lane-refusal.warrant`).

mod support;

use std::fs;

use coding_adventures_warrant_corpus_gen::cli::run;
use coding_adventures_warrant_corpus_gen::lower::{census, lower_document, lower_partial};
use coding_adventures_warrant_corpus_gen::profile::Profile;
use coding_adventures_warrant_corpus_gen::{analyse, code, generate, GenInput};
use coding_adventures_warrant_grammar::layout::{capture_layout, LayoutLimits};
use coding_adventures_warrant_grammar::parser::{
    parse_hardware_document, ParserLimits, WarrantFile,
};
use coding_adventures_warrant_grammar::source::{SourceDocument, SourceLimits};

const LANE_REFUSAL: &str =
    include_str!("../../../../specs/fixtures/warrant-profile-hardware-v1/lane-refusal.warrant");

const SENTENCE: &str =
    "W0809 unsupported in this lane: this document uses the `hardware` profile, \
                        which only the Rust lane implements (lane: corpus-v2)";

fn with_hardware<R>(src: &str, f: impl FnOnce(&WarrantFile<'_>) -> R) -> R {
    let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).expect("admit");
    let layout = capture_layout(&doc, LayoutLimits::default()).expect("layout");
    let file = parse_hardware_document(&layout, &doc, ParserLimits::default()).expect("parse");
    f(&file)
}

#[test]
fn every_library_entry_refuses_with_the_lane_sentence() {
    with_hardware(LANE_REFUSAL, |f| {
        let e = analyse(f, &Profile::default()).expect_err("analyse refuses");
        assert_eq!(e.code, code::LEVEL, "{e}");
        assert_eq!(e.message, SENTENCE);
        assert!(e.is_level());
        // Nothing the document says is echoed: the refusal names no input byte.
        assert!(!e.to_string().contains("lane_refusal"), "{e}");

        assert_eq!(lower_document(f).unwrap_err().message, SENTENCE);
        assert_eq!(census(f).unwrap_err().message, SENTENCE);
        assert_eq!(lower_partial(f).map(|_| ()).unwrap_err().message, SENTENCE);

        let e = generate(&GenInput {
            file: f,
            spec_path: "code/specs/fixtures/warrant-profile-hardware-v1/lane-refusal.warrant",
            spec_bytes: LANE_REFUSAL.as_bytes(),
            profile_bytes: b"",
            binding_faults: None,
        })
        .map(|_| ())
        .unwrap_err();
        assert_eq!(e.code, code::LEVEL);
        assert_eq!(e.message, SENTENCE);
    });
}

#[test]
fn the_command_line_refuses_writes_nothing_and_exits_as_a_refusal() {
    // `--warrant` is recorded in the corpus, so it must be a repository-relative path:
    // run from a scratch directory.  This is the only test of this file that changes
    // the working directory, and no other test of the binary reads it.
    let dir = std::env::temp_dir().join(format!("wcg-hardware-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("lane-refusal.warrant"), LANE_REFUSAL).unwrap();
    fs::write(dir.join("corpus.profile"), "").unwrap();
    std::env::set_current_dir(&dir).unwrap();

    let args: Vec<String> = [
        "--warrant",
        "lane-refusal.warrant",
        "--profile",
        "corpus.profile",
        "--out",
        "out",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let status = run(&args, &mut out, &mut err);
    let err = String::from_utf8(err).unwrap();
    assert_eq!(
        status,
        coding_adventures_warrant_corpus_gen::cli::EXIT_REFUSED,
        "{err}"
    );
    assert!(out.is_empty());
    assert!(err.contains(SENTENCE), "{err}");
    assert!(err.contains("level"), "{err}");
    assert!(!dir.join("out").exists(), "nothing is written");

    // `--check` refuses the same way (it is not a drift).
    let mut check = args.clone();
    check.push("--check".into());
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let status = run(&check, &mut out, &mut err);
    assert_eq!(
        status,
        coding_adventures_warrant_corpus_gen::cli::EXIT_REFUSED
    );
    assert!(String::from_utf8(err).unwrap().contains(SENTENCE));
    assert!(!dir.join("out").exists());

    std::env::set_current_dir(std::env::temp_dir()).unwrap();
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn an_ordinary_document_is_untouched() {
    // Control: the refusal above is the profile's doing.  An ordinary v1 document of the
    // same shape (an op, its contracts, a model) lowers.
    let src = support::doc_with(" v1", "  model ok(a: U8) -> U8 = a\n");
    let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).unwrap();
    let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
    let file = coding_adventures_warrant_grammar::parser::parse_document(
        &layout,
        &doc,
        ParserLimits::default(),
    )
    .unwrap();
    assert!(lower_document(&file).is_ok());
}

/// The domain resolver, the census and the enumerator are public entry points too (VER04w
/// 9.1, blocker B1).  A pure document is lowered and costed, then relabelled as a hardware
/// file by hand (the `profile` field is public): each entry must still refuse it.
#[test]
fn the_domain_and_enumeration_entries_refuse_a_relabelled_hardware_file() {
    use coding_adventures_warrant_corpus_gen::census::census_document;
    use coding_adventures_warrant_corpus_gen::domains::{
        claim_domains, resolve_claim, resolve_claim_in,
    };
    use coding_adventures_warrant_corpus_gen::enumerate::{enumerate_analysed, enumerate_document};
    use coding_adventures_warrant_corpus_gen::types::Decls;
    use coding_adventures_warrant_grammar::domain::DomainEnv;
    use coding_adventures_warrant_grammar::parser::Profile as DocProfile;

    let src = support::doc_with(
        " v1",
        "  claim c:\n    forall a: Bytes<0>, b: Bytes<0>. f(a, b) == f(a, b)\n",
    );
    let doc = SourceDocument::admit(src.as_bytes(), SourceLimits::default()).unwrap();
    let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
    let mut file = coding_adventures_warrant_grammar::parser::parse_document(
        &layout,
        &doc,
        ParserLimits::default(),
    )
    .unwrap();
    let profile = Profile::default();
    let analysis = analyse(&file, &profile).expect("the pure document analyses");
    let suite = analysis.lowered.suites[0].clone();
    // Controls: the pure document passes each entry.
    let env = DomainEnv::new(&file);
    assert!(claim_domains(&file, &env, "c", 1 << 20).is_ok());
    assert!(resolve_claim(&file, &env, &suite, 1 << 20).is_ok());
    assert!(enumerate_document(&file, &profile).is_ok());
    assert!(census_document(&file, &profile).is_ok());

    file.profile = DocProfile::Hardware;
    let env = DomainEnv::new(&file);
    assert_eq!(
        claim_domains(&file, &env, "c", 1 << 20)
            .map(|_| ())
            .unwrap_err()
            .message,
        SENTENCE
    );
    assert_eq!(
        resolve_claim(&file, &env, &suite, 1 << 20)
            .map(|_| ())
            .unwrap_err()
            .message,
        SENTENCE
    );
    assert_eq!(
        resolve_claim_in(&file, &env, &suite, 1 << 20, &Decls::default())
            .map(|_| ())
            .unwrap_err()
            .message,
        SENTENCE
    );
    assert_eq!(
        enumerate_analysed(&file, &profile, analysis, &mut |_| Ok(()))
            .map(|_| ())
            .unwrap_err()
            .message,
        SENTENCE
    );
    assert_eq!(
        enumerate_document(&file, &profile)
            .map(|_| ())
            .unwrap_err()
            .message,
        SENTENCE
    );
    assert_eq!(
        census_document(&file, &profile)
            .map(|_| ())
            .unwrap_err()
            .message,
        SENTENCE
    );
}
