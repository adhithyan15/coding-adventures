//! Is the miter able to see a wrong rule at all? `ingot4-isa` carries 29 deliberately broken
//! rules ([`Defect::ALL`]). Each one, put into the Rust side, must separate the two sides, and
//! the separating case must replay in the Warrant evaluator and the Rust model.

use hw_proof::Limits;
use ingot4_isa::Defect;
use ingot4_warrant::doc::{with_doc, SOURCE};
use ingot4_warrant::miter::{classes, Miter, Outcome};
use ingot4_warrant::replay::{case_of, differences, rust, warrant};

#[test]
fn all_29_broken_rules_of_the_rust_model_are_found_and_replay() {
    let all = &classes()[0];
    for defect in Defect::ALL {
        let outcome = with_doc(SOURCE, |file, checked| {
            Miter::build(file, checked, Some(defect))?.solve(all, &Limits::ROUTE)
        })
        .unwrap_or_else(|e| panic!("{defect:?}: {e}"));
        let Outcome::Differ(values) = outcome else {
            panic!("{defect:?} was not seen");
        };
        let case = case_of(&values).unwrap();
        let ours = &warrant(SOURCE, &[case]).unwrap()[0];
        let broken = rust(&case, Some(defect)).unwrap();
        assert!(
            !differences(ours, &broken).is_empty(),
            "{defect:?} {case:?}"
        );
        // and the healthy model agrees with the Warrant machine on the very same case
        assert_eq!(ours, &rust(&case, None).unwrap(), "{defect:?} {case:?}");
    }
}

#[test]
fn the_compared_outputs_are_the_whole_footprint() {
    with_doc(SOURCE, |file, checked| {
        let m = Miter::build(file, checked, None)?;
        let names = m.output_names();
        assert_eq!(names.len(), 24 + 4);
        assert_eq!(&names[..3], ["pc", "acc", "cy"]);
        assert_eq!(&names[24..], ["consumed", "clocks", "done_1", "fetch2"]);
        Ok(())
    })
    .unwrap();
}

/// A document that lacks, or reshapes, a model the footprint needs builds no miter at all.
#[test]
fn a_missing_or_reshaped_output_model_is_an_encoding_error() {
    for (find, replace) in [
        ("model isa_consumed(", "model other_consumed("),
        (
            "model isa_done1(halted: Bool, b1: Bits<8>) -> Bool = halted or not two_byte(b1)",
            "model isa_done1(halted: Bool, b1: Bits<8>) -> Bits<2> = bits<2>(0)",
        ),
    ] {
        let text = ingot4_warrant::doc::edit(SOURCE, find, replace).unwrap();
        let e = with_doc(&text, |file, checked| {
            Miter::build(file, checked, None).map(|_| ())
        })
        .unwrap_err();
        assert!(e.to_string().starts_with("encoding: "), "{e}");
    }
}

/// The evaluator refuses what the checker would: the replay reports it, it does not guess.
#[test]
fn replaying_a_document_without_a_model_is_an_error() {
    let case = ingot4_isa::concrete::Case {
        state: cpu_lockstep::ArchState::default(),
        byte0: 0,
        byte1: 0,
        test: false,
    };
    let text =
        ingot4_warrant::doc::edit(SOURCE, "model isa_fetch2(", "model other_fetch2(").unwrap();
    assert!(warrant(&text, &[case]).is_err());
}

#[test]
fn the_binary_reports_failure_with_a_status() {
    let bin = env!("CARGO_BIN_EXE_ingot4-warrant");
    let run = |args: &[&str]| {
        std::process::Command::new(bin)
            .args(args)
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .output()
            .unwrap()
    };
    assert!(run(&["check"]).status.success());
    let bad = run(&["prove"]);
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("usage"));
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        let raw = std::process::Command::new(bin)
            .arg(std::ffi::OsString::from_vec(vec![0xff]))
            .output()
            .unwrap();
        assert_eq!(raw.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&raw.stderr).contains("usage"));
    }
}
