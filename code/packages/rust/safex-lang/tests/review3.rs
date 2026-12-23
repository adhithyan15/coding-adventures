//! Small fixes from the third security review: splits inside one round of a
//! repetition are looked for, and `explain` says how to finish a comparison
//! its shared budget could not check.

use safex_lang::{compile, explain, Options, Parameters, Severity};

const H: &str = "pattern p:\n    whole text\n    ";

fn explained(body: &str, options: &Options) -> String {
    explain(&format!("{H}{body}\n"), &Parameters::new(), options).expect("parses")
}

fn warnings(body: &str) -> Vec<String> {
    let p = compile(
        &format!("{H}{body}\n"),
        None,
        &Parameters::new(),
        &Options::default(),
    )
    .unwrap_or_else(|e| panic!("{body}: {e}"));
    assert!(p
        .warnings
        .iter()
        .all(|d| d.code.severity() == Severity::Warning));
    p.warnings
        .iter()
        .map(|d| d.code.as_str().to_owned())
        .collect()
}

/// `-a` splits two ways inside one round; no capture sees the difference.
const ROUND: &str = "(\"-\", optional \"a\", optional \"a\")";

#[test]
fn low1_a_split_inside_a_repetition_is_not_called_clean() {
    for body in [
        format!("any number of {ROUND}"),
        format!("any number of (any number of {ROUND}, \";\")"),
        format!("at most 3 of {ROUND}"),
        format!("between 2 and 3 of {ROUND}"),
        format!("{ROUND}, repeated, separated by \";\""),
        format!("exactly 2 of \"x\", at most 2 of \"y\", separated by {ROUND}"),
    ] {
        assert_eq!(warnings(&body), ["SFX-AMBIG-003-W"], "{body}");
        let out = explained(&body, &Options::default());
        assert!(!out.contains("none found"), "{out}");
    }
    // A round that looks around is probed with the look-around set aside:
    // here that settles it, one reading and nothing left unanalysed.
    let looking = "any number of (\"-\", not after \"q\", optional \"b\")";
    assert!(warnings(looking).is_empty());
    assert!(explained(looking, &Options::default()).contains("issues: none found"));
    // And where the round then splits two ways, it says that it may.
    let looking = "any number of (\"-\", not after \"q\", optional \"a\", optional \"a\")";
    assert_eq!(warnings(looking), ["SFX-AMBIG-003-W"]);
    assert!(explained(looking, &Options::default()).contains("may be split"));
}

#[test]
fn low1_a_round_with_one_reading_is_still_clean() {
    for body in [
        "any number of (\"-\", digits)",
        "any number of (\"-\", exactly 2 of letter)",
        "at most 3 of \"ab\"",
    ] {
        assert!(warnings(body).is_empty(), "{body}");
        let out = explained(body, &Options::default());
        assert!(out.contains("issues: none found"), "{out}");
    }
}

#[test]
fn info1_a_comparison_over_a_small_share_says_what_to_do() {
    let mut options = Options::default();
    options.explain.max_ambiguity_check_steps = 4;
    let out = explained("capture q: \"a\", the same text as q", &options);
    assert!(out.contains("SFX-PRIM-006"), "{out}");
    assert!(out.contains("compile this pattern on its own"), "{out}");
}
