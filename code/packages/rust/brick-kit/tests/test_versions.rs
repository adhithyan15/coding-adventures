//! The `brick-versions.lock` test (ING05 2.2, 2.6): a module-sha change without a `vN` bump
//! fails; a bump rewrites the table.
#![allow(clippy::unwrap_used)]

mod common;
use brick_kit::versions::{
    check_transition, check_versions, parse_versions, render_versions, MAX_VERSIONS_BYTES,
    MAX_VERSION_ROWS,
};
use brick_kit::{Registration, Registry, VersionRow, VersionsError};
use common::variants;
use hw_proof::BrickKind;

fn sha(c: char) -> String {
    format!("hnlf-sha256:{}", c.to_string().repeat(64))
}

fn row(name: &str, v: u32, params: &str, c: char) -> VersionRow {
    VersionRow::new(name, v, params, &sha(c)).unwrap()
}

#[test]
fn the_table_round_trips_and_is_sorted_on_the_way_out() {
    let rows = vec![
        row("ripple-adder", 1, "width=4", 'b'),
        row("mod3-counter", 1, "states=3", 'a'),
        row("ripple-adder", 1, "width=2", 'c'),
    ];
    let text = render_versions(&rows).unwrap();
    assert_eq!(
        text,
        format!(
            "brick-versions 1\n\
             brick-version mod3-counter v1 params states=3 module-sha {}\n\
             brick-version ripple-adder v1 params width=2 module-sha {}\n\
             brick-version ripple-adder v1 params width=4 module-sha {}\n",
            sha('a'),
            sha('c'),
            sha('b')
        )
    );
    let back = parse_versions(text.as_bytes()).unwrap();
    assert_eq!(back.len(), 3);
    assert_eq!(render_versions(&back).unwrap(), text);
}

#[test]
fn a_module_sha_change_without_a_version_bump_fails() {
    let committed = [row("ripple-adder", 1, "width=4", 'a')];
    let edited = [row("ripple-adder", 1, "width=4", 'b')];
    let err = check_versions(&committed, &edited).unwrap_err();
    assert!(matches!(err, VersionsError::ShaChangedWithoutBump(_)));
    assert!(err.to_string().contains("bump the version"));
    // Other parameter sets of the same brick are unaffected by it (it is the *edited* one).
    let both_c = [
        row("ripple-adder", 1, "width=2", 'e'),
        row("ripple-adder", 1, "width=4", 'a'),
    ];
    assert!(check_versions(&both_c, &both_c).is_ok());
    let one_edited = [
        row("ripple-adder", 1, "width=2", 'e'),
        row("ripple-adder", 1, "width=4", 'b'),
    ];
    assert!(matches!(
        check_versions(&both_c, &one_edited).unwrap_err(),
        VersionsError::ShaChangedWithoutBump(k) if k.contains("width=4")
    ));
}

#[test]
fn a_bump_has_to_be_recorded_and_then_the_check_passes() {
    let committed = [row("ripple-adder", 1, "width=4", 'a')];
    let bumped = [row("ripple-adder", 2, "width=4", 'b')];
    // Bumped but the table still says v1: the table has to be rewritten.
    assert!(matches!(
        check_versions(&committed, &bumped).unwrap_err(),
        VersionsError::Unrecorded(_)
    ));
    // Rewritten: green. (And the old row is gone: it would be stale.)
    assert!(check_versions(&bumped, &bumped).is_ok());
    let both = [
        row("ripple-adder", 1, "width=4", 'a'),
        row("ripple-adder", 2, "width=4", 'b'),
    ];
    assert!(matches!(
        check_versions(&both, &bumped).unwrap_err(),
        VersionsError::Stale(_)
    ));
    // A bump that leaves the netlist alone is still a decision to record.
    let bumped_same = [row("ripple-adder", 2, "width=4", 'a')];
    assert!(check_versions(&committed, &bumped_same).is_err());
}

#[test]
fn a_new_parameter_set_a_retired_one_and_a_regression_are_each_refused() {
    let committed = [row("ripple-adder", 3, "width=4", 'a')];
    // A parameter set the table has never seen.
    let grown = [
        row("ripple-adder", 3, "width=4", 'a'),
        row("ripple-adder", 3, "width=8", 'b'),
    ];
    assert!(matches!(
        check_versions(&committed, &grown).unwrap_err(),
        VersionsError::Unrecorded(_)
    ));
    // A parameter set that was retired (the build still has another one).
    let other = [row("zed", 1, "w=1", 'c')];
    assert!(matches!(
        check_versions(&committed, &other).unwrap_err(),
        VersionsError::Unrecorded(_)
    ));
    let retired = [
        row("ripple-adder", 3, "width=4", 'a'),
        row("old", 1, "w=1", 'd'),
    ];
    assert!(matches!(
        check_versions(&retired, &committed).unwrap_err(),
        VersionsError::Stale(_)
    ));
    // An empty build vouches for nothing.
    assert_eq!(
        check_versions(&committed, &[]).unwrap_err(),
        VersionsError::EmptyCurrent
    );
    // The registration went back to v2 although the table has v3.
    let back = [row("ripple-adder", 2, "width=4", 'a')];
    let err = check_versions(&committed, &back).unwrap_err();
    assert!(matches!(err, VersionsError::VersionRegressed(_)));
    assert!(err.to_string().contains("higher version"));
    // A key twice in the current rows.
    let twice = [
        row("ripple-adder", 3, "width=4", 'a'),
        row("ripple-adder", 3, "width=4", 'a'),
    ];
    assert!(matches!(
        check_versions(&committed, &twice).unwrap_err(),
        VersionsError::DuplicateCurrent(_)
    ));
    assert!(matches!(
        render_versions(&twice).unwrap_err(),
        VersionsError::DuplicateCurrent(_)
    ));
}

#[test]
fn the_registry_feeds_the_table() {
    let mut registry = Registry::new();
    registry
        .register(
            Registration::new("ripple-adder", 1, BrickKind::Comb)
                .param_set("width=4", "ripple_adder_w4")
                .param_set("width=2", "ripple_adder_w2"),
        )
        .unwrap();
    let digests = |m: &str| Some(sha(if m.ends_with('4') { 'a' } else { 'b' }));
    let current = registry.version_rows(&digests).unwrap();
    let text = render_versions(&current).unwrap();
    let committed = parse_versions(text.as_bytes()).unwrap();
    assert!(check_versions(&committed, &current).is_ok());
    // Someone edits the width-4 builder; its module now digests differently.
    let edited = |m: &str| Some(sha(if m.ends_with('4') { 'c' } else { 'b' }));
    let now = registry.version_rows(&edited).unwrap();
    assert!(matches!(
        check_versions(&committed, &now).unwrap_err(),
        VersionsError::ShaChangedWithoutBump(_)
    ));
}

#[test]
fn the_table_is_untrusted_text() {
    let good = render_versions(&[row("ripple-adder", 1, "width=4", 'a')]).unwrap();
    let line = good.lines().nth(1).unwrap().to_string();
    let cases: Vec<(&str, Vec<u8>)> = vec![
        ("empty", vec![]),
        ("no header", format!("{line}\n").into_bytes()),
        (
            "wrong header",
            good.replace("brick-versions 1", "brick-versions 2")
                .into_bytes(),
        ),
        ("no final newline", good.trim_end().as_bytes().to_vec()),
        ("CRLF", good.replace('\n', "\r\n").into_bytes()),
        ("blank line", format!("{good}\n").into_bytes()),
        ("NUL", format!("{good}\0").into_bytes()),
        ("invalid UTF-8", vec![0xff, b'\n']),
        (
            "header only is fine but a bare word is not",
            b"brick-versions 1\nx\n".to_vec(),
        ),
        ("double space", good.replace("v1 ", "v1  ").into_bytes()),
        ("duplicate row", format!("{good}{line}\n").into_bytes()),
        ("descending", {
            let b = render_versions(&[row("zzz", 1, "w=1", 'a')]).unwrap();
            format!("{b}{line}\n").into_bytes()
        }),
        ("huge", vec![b'a'; MAX_VERSIONS_BYTES + 1]),
    ];
    for (what, bytes) in cases {
        if what.starts_with("header only") {
            assert!(parse_versions(&bytes).is_err(), "{what}");
            continue;
        }
        assert!(parse_versions(&bytes).is_err(), "{what} must be refused");
    }
    // The header alone is an empty table.
    assert_eq!(parse_versions(b"brick-versions 1\n").unwrap(), vec![]);
    // Too many rows is refused before they are parsed.
    let many = format!("brick-versions 1\n{}", "x\n".repeat(MAX_VERSION_ROWS + 1));
    assert_eq!(
        parse_versions(many.as_bytes()).unwrap_err(),
        VersionsError::File("too many rows")
    );
}

#[test]
fn every_position_of_a_row_refuses_hostile_text() {
    let good = render_versions(&[row("ripple-adder", 1, "width=4", 'a')]).unwrap();
    let line = good.lines().nth(1).unwrap().to_string();
    let (mut refused, mut accepted) = (0, 0);
    for v in variants(&line) {
        let text = format!("brick-versions 1\n{v}\n");
        match parse_versions(text.as_bytes()) {
            Err(_) => refused += 1,
            Ok(rows) => {
                // Still a row: then it is the canonical spelling of what it says.
                assert_eq!(render_versions(&rows).unwrap(), text, "{v}");
                accepted += 1;
            }
        }
    }
    assert!(
        refused > 150 && accepted < refused / 10,
        "{refused} / {accepted}"
    );
    // Named refusals.
    let bad_versions = ["v0", "v00", "v01", "v4294967296", "1", "vx"];
    for b in bad_versions {
        let t = format!(
            "brick-versions 1\n{}\n",
            line.replace(" v1 ", &format!(" {b} "))
        );
        assert!(
            matches!(
                parse_versions(t.as_bytes()),
                Err(VersionsError::Line(2, _)) | Err(VersionsError::Brick(2, _))
            ),
            "{b}"
        );
    }
}

#[test]
fn every_prefix_and_damaged_byte_of_a_table_is_a_verdict() {
    let text = render_versions(&[row("a", 1, "w=1", 'a'), row("b", 2, "w=2", 'b')]).unwrap();
    let bytes = text.as_bytes();
    for n in 0..bytes.len() {
        // Only a prefix that stops at a line boundary after the header is itself a table.
        let whole_lines = n > 0 && bytes[n - 1] == b'\n';
        let r = parse_versions(&bytes[..n]);
        assert!(r.is_err() != (whole_lines && n >= 17), "{n}: {r:?}");
    }
    for i in 0..bytes.len() {
        for b in [0u8, b' ', b'\n', b'\r', 0xc3, b'-'] {
            let mut copy = bytes.to_vec();
            copy[i] = b;
            if let Ok(rows) = parse_versions(&copy) {
                assert_eq!(
                    render_versions(&rows).unwrap().as_bytes(),
                    &copy[..],
                    "byte {i}"
                );
            }
        }
    }
}

#[test]
fn version_errors_read_as_sentences() {
    for (e, word) in [
        (VersionsError::File("why"), "why"),
        (VersionsError::Line(3, "why"), "line 3"),
        (VersionsError::Order(4), "ascending"),
        (VersionsError::Unrecorded("k".into()), "rewrite"),
        (VersionsError::Stale("k".into()), "no longer registered"),
        (VersionsError::DuplicateCurrent("k".into()), "twice"),
    ] {
        assert!(e.to_string().contains(word), "{e}");
    }
    let bad = VersionRow::new("Bad", 1, "w=1", &sha('a')).unwrap_err();
    assert!(VersionsError::Brick(2, bad).to_string().contains("line 2"));
}

#[test]
fn the_committed_table_may_not_hold_a_key_twice() {
    let a = row("a", 1, "w=1", 'a');
    let dup = [a.clone(), a.clone()];
    assert!(matches!(
        check_versions(&dup, &[a]).unwrap_err(),
        VersionsError::DuplicateCommitted(_)
    ));
}

fn parse(rows: &[VersionRow]) -> Vec<VersionRow> {
    // Both sides of a transition are read by the same reader.
    parse_versions(render_versions(rows).unwrap().as_bytes()).unwrap()
}

#[test]
fn a_change_that_regenerates_the_table_is_caught_against_the_base() {
    let base = parse(&[row("add", 1, "w=4", 'a'), row("add", 1, "w=8", 'b')]);
    // Builder edited AND table regenerated: head agrees with the build, so check_versions is
    // green, but the base shows the netlist moved under v1.
    let head = parse(&[row("add", 1, "w=4", 'c'), row("add", 1, "w=8", 'b')]);
    assert!(check_versions(&head, &head).is_ok());
    let err = check_transition(&base, &head).unwrap_err();
    assert!(matches!(err, VersionsError::ShaChangedWithoutBump(ref k) if k.contains("w=4")));
    // Unchanged, bump, new parameter set, new brick, removal: all fine.
    assert!(check_transition(&base, &base).is_ok());
    assert!(check_transition(
        &base,
        &parse(&[row("add", 2, "w=4", 'c'), row("add", 2, "w=8", 'b')])
    )
    .is_ok());
    let grown = parse(&[
        row("add", 1, "w=4", 'a'),
        row("add", 1, "w=8", 'b'),
        row("add", 1, "w=16", 'e'),
        row("new", 1, "w=1", 'f'),
    ]);
    assert!(check_transition(&base, &grown).is_ok());
    assert!(check_transition(&base, &parse(&[row("other", 1, "w=1", 'f')])).is_ok());
}

#[test]
fn a_version_going_back_or_a_retired_version_returning_is_refused() {
    let base = parse(&[row("add", 2, "w=4", 'b')]);
    // v2 back to v1 with another netlist.
    let back = parse(&[row("add", 1, "w=4", 'a')]);
    let err = check_transition(&base, &back).unwrap_err();
    assert!(matches!(err, VersionsError::MaxVersionDecreased(_)));
    assert!(err.to_string().contains("went down"));
    // v1 comes back beside v2.
    let both = parse(&[row("add", 1, "w=4", 'a'), row("add", 2, "w=4", 'b')]);
    let err = check_transition(&base, &both).unwrap_err();
    assert!(matches!(err, VersionsError::RetiredVersionReturned(_)));
    assert!(err.to_string().contains("versions only go up"));
    // A base that itself held v1 and v2 keeps both without complaint.
    assert!(check_transition(&both, &both).is_ok());
    // Duplicate keys in either side are refused.
    let dup = [row("add", 1, "w=4", 'a'), row("add", 1, "w=4", 'a')];
    assert!(check_transition(&dup, &base).is_err());
    assert!(check_transition(&base, &dup).is_err());
}

#[test]
fn over_cap_slices_are_refused_by_every_function() {
    let one = row("a", 1, "w=1", 'a');
    let many = vec![one.clone(); MAX_VERSION_ROWS + 1];
    let cap = VersionsError::File("too many rows");
    assert_eq!(
        check_versions(&many, std::slice::from_ref(&one)).unwrap_err(),
        cap
    );
    assert_eq!(
        check_versions(std::slice::from_ref(&one), &many).unwrap_err(),
        cap
    );
    assert_eq!(
        check_transition(&many, std::slice::from_ref(&one)).unwrap_err(),
        cap
    );
    assert_eq!(
        check_transition(std::slice::from_ref(&one), &many).unwrap_err(),
        cap
    );
}

#[test]
fn removing_a_brick_passes_the_transition() {
    // Pinned, not accidental: two tables cannot see a later reintroduction (K3 follow-up).
    let base = [row("a", 3, "w=1", 'a'), row("b", 1, "w=1", 'b')];
    assert!(check_transition(&base, &[row("b", 1, "w=1", 'b')]).is_ok());
    assert!(check_transition(&base, &[]).is_ok());
}
