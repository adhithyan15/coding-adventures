//! VER04y section 2 / slice 2: the v2 corpus generator refuses a `profile machine`
//! document as a whole, exactly as it refuses `profile hardware` (VER04w 9.3), with the
//! same lane diagnostic W0809 (lane `corpus-v2`) whose sentence names the `machine`
//! profile.  Nothing is written.
//!
//! The fixture is the shared machine-profile lane document
//! (`code/specs/fixtures/warrant-profile-machine-v1/lane-refusal.warrant`).

use std::fs;

use coding_adventures_warrant_corpus_gen::cli::run;
use coding_adventures_warrant_corpus_gen::lower::{census, lower_document, lower_partial};
use coding_adventures_warrant_corpus_gen::profile::Profile;
use coding_adventures_warrant_corpus_gen::{analyse, code, generate, GenInput};
use coding_adventures_warrant_grammar::layout::{capture_layout, LayoutLimits};
use coding_adventures_warrant_grammar::parser::{parse_hardware_document, ParserLimits};
use coding_adventures_warrant_grammar::source::{SourceDocument, SourceLimits};

const LANE_REFUSAL: &str =
    include_str!("../../../../specs/fixtures/warrant-profile-machine-v1/lane-refusal.warrant");

const SENTENCE: &str = "W0809 unsupported in this lane: this document uses the `machine` profile, \
                        which only the Rust lane implements (lane: corpus-v2)";

#[test]
fn every_library_entry_refuses_a_machine_document_with_the_lane_sentence() {
    let doc = SourceDocument::admit(LANE_REFUSAL.as_bytes(), SourceLimits::default()).unwrap();
    let layout = capture_layout(&doc, LayoutLimits::default()).unwrap();
    let f = parse_hardware_document(&layout, &doc, ParserLimits::default()).unwrap();
    let e = analyse(&f, &Profile::default()).expect_err("analyse refuses");
    assert_eq!((e.code, e.message.as_str()), (code::LEVEL, SENTENCE));
    assert_eq!(lower_document(&f).unwrap_err().message, SENTENCE);
    assert_eq!(census(&f).unwrap_err().message, SENTENCE);
    assert_eq!(lower_partial(&f).map(|_| ()).unwrap_err().message, SENTENCE);
    let e = generate(&GenInput {
        file: &f,
        spec_path: "code/specs/fixtures/warrant-profile-machine-v1/lane-refusal.warrant",
        spec_bytes: LANE_REFUSAL.as_bytes(),
        profile_bytes: b"",
        binding_faults: None,
    })
    .map(|_| ())
    .unwrap_err();
    assert_eq!((e.code, e.message.as_str()), (code::LEVEL, SENTENCE));
}

#[test]
fn the_command_line_refuses_a_machine_document_and_writes_nothing() {
    let dir = std::env::temp_dir().join(format!("wcg-machine-{}", std::process::id()));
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
    assert!(!dir.join("out").exists(), "nothing is written");
    std::env::set_current_dir(std::env::temp_dir()).unwrap();
    let _ = fs::remove_dir_all(&dir);
}
