//! The slice 2 receipt row format (VER18 8.2): the new kinds and fields, forged rows refused
//! at render time, and `check` on a drifted receipt.

mod common;
use common::*;
use hw_proof::{rung_of, Claim, Code, Job, Limits, Row, RowKind, Rung};

fn make() -> (hnl_flat::FlatNetlist, RstInput, NotThree) {
    (counter(), RstInput, NotThree)
}

fn jobs<'a>(n: &'a hnl_flat::FlatNetlist, r: &'a RstInput, p: &'a NotThree) -> Vec<Job<'a>> {
    vec![
        Job {
            claim: Claim::reset("gate/r/reset", "reset", r, &[false, false]),
            net: n,
        },
        Job {
            claim: Claim::invariant("gate/r/inv", "inv", r)
                .with_predicate(p)
                .into(),
            net: n,
        },
        Job {
            claim: Claim::bmc("gate/r/bmc", "bmc", r, 3)
                .with_predicate(p)
                .into(),
            net: n,
        },
    ]
}

#[test]
fn the_new_rows_render_with_their_kind_bound_and_label() {
    let (n, r, p) = make();
    let g = gen("r", &Limits::default(), &jobs(&n, &r, &p)).unwrap();
    let find = |id: &str| g.rows.iter().find(|x| x.id == id).unwrap();
    assert_eq!(find("gate/r/reset").kind, Some(RowKind::Reset));
    assert_eq!(find("gate/r/inv/base").kind, Some(RowKind::InvariantBase));
    assert_eq!(find("gate/r/inv/step").kind, Some(RowKind::InvariantStep));
    let bmc = find("gate/r/bmc");
    assert_eq!(bmc.kind, Some(RowKind::Bmc));
    assert_eq!(bmc.bounded, Some(3));
    assert_eq!(rung_of(bmc), Rung::Bounded(3));
    assert!(
        g.text.contains(" kind bmc bounded 3 cites -\n"),
        "{}",
        g.text
    );
    assert!(g.text.contains(" kind reset bounded - cites -\n"));
    check("r", &Limits::default(), &jobs(&n, &r, &p), &g.text).unwrap();
}

#[test]
fn a_drifted_new_row_fails_check_with_hw09() {
    let (n, r, p) = make();
    let g = gen("r", &Limits::default(), &jobs(&n, &r, &p)).unwrap();
    let drifted = g
        .text
        .replacen("kind bmc bounded 3", "kind bmc bounded 2", 1);
    let e = check("r", &Limits::default(), &jobs(&n, &r, &p), &drifted).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw09), "{e}");
}

fn bmc_row() -> Row {
    let (n, r, p) = make();
    let g = gen("r", &Limits::default(), &jobs(&n, &r, &p)).unwrap();
    g.rows.into_iter().find(|x| x.id == "gate/r/bmc").unwrap()
}

#[test]
fn forged_rows_are_refused_at_render_time() {
    let base = bmc_row();
    assert!(base.render().is_ok());
    type Forge = (&'static str, fn(&mut Row));
    let forge: [Forge; 9] = [
        ("bound differs from the label", |r| r.bounded = Some(4)),
        ("a bmc label on a non-bmc row", |r| {
            r.kind = Some(RowKind::Reset)
        }),
        ("a bmc row without its label", |r| r.label = "tested".into()),
        ("a bound without a kind", |r| {
            r.kind = None;
            r.label = "tested".into()
        }),
        ("a citation without a kind", |r| {
            r.kind = None;
            r.bounded = None;
            r.label = "tested".into();
            r.cites = vec!["gate/r/x".into()];
        }),
        ("a bmc kind with another label", |r| {
            r.label = "tested".into();
        }),
        ("a citation of a kind-less row", |r| {
            r.kind = None;
            r.bounded = None;
            r.label = "tested".into();
            r.inv = Some("gate/r/i".into());
            r.reset = Some("gate/r/r".into());
            r.cites = vec!["gate/r/x".into()];
        }),
        ("a hostile cited id", |r| r.cites = vec!["a b".into()]),
        ("too many cites", |r| {
            r.cites = (0..100_000).map(|k| format!("gate/r/c{k}")).collect()
        }),
    ];
    for (what, f) in forge {
        let mut row = base.clone();
        f(&mut row);
        let e = row.render().unwrap_err();
        assert_eq!(e.code(), Some(Code::Hw10), "{what}: {e}");
    }
}
