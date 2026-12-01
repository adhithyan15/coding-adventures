//! VOS-028c3c-3b-1a (VOS-D141): `results::compare_verify` is the one per-row rule of a
//! verification, factored out of the two sites that used to spell it out (the in-process quick
//! rows of `results::rerun_collect_budgeted` and the full-tier children of `spot::rerun_one_row`).
//!
//! The refactor must not change what any row is judged by.  Before it, a verifying site computed
//!
//! ```text
//!   compare_rerun(rec, now)  ++  compare_timing(rec, now)
//! ```
//!
//! and nothing else, so that is the OLD behaviour, spelled out here as `old_rule`; each test pairs
//! a recorded row with a re-run of one comparison class (Exact, WallWhole, Minimal) and asserts
//! `compare_verify` returns exactly what `old_rule` does.  The classes themselves are pinned by
//! `compare_classes.rs`; what is pinned here is that composing them changed nothing, in
//! particular that the timing band still applies to an Exact pair and to nothing else.
//!
//! Pure, so it runs on every platform.

use vos_capacity_probe::results::{
    compare_class, compare_rerun, compare_timing, compare_verify, green, CompareClass,
};
use vos_capacity_probe::row::{Control, Knob, Kv, Row};

/// What every verifying site computed before `compare_verify` existed.
fn old_rule(rec: &Row, now: &Row) -> Vec<String> {
    let mut v = compare_rerun(rec, now);
    v.extend(compare_timing(rec, now));
    v
}

/// A completed (`unsat`, no cap), exactly-comparable row.
fn exact(exp: &str, seed: u64) -> Row {
    let mut r = Row::new(
        exp,
        Knob::of(&[("length", Kv::I(50))]),
        "monolithic",
        seed,
        5,
    );
    r.result = "unsat".into();
    r.cap = "none".into();
    r.instance_sha256 = "aa".repeat(32);
    r.control_instance_sha256 = "cc".repeat(32);
    r.ands = 100;
    r.vars = 200;
    r.clauses = 300;
    r.entropy_bits = 8;
    r.declared_bits = 16;
    r.conflicts = 1_000;
    r.propagations = 90_000;
    r.steps = 3;
    r.solve_ms = 400.0;
    r.worst_step_solve_ms = 400.0;
    r.peak_rss_kb = 100_000;
    // `compare_timing` recomputes `green` from the row's own figures and compares it with the
    // recorded flag, so a row that is meant to be clean must carry the flag it would compute.
    r.green = green(&r);
    r
}

/// A row stopped by the wall clock.
fn walled(exp: &str, seed: u64) -> Row {
    let mut r = exact(exp, seed);
    r.result = "unknown".into();
    r.cap = "wall".into();
    r.conflicts = 860_024;
    r.solve_ms = 120_000.0;
    r.worst_step_solve_ms = 120_000.0;
    r
}

#[test]
fn an_exact_pair_gets_the_counter_comparison_and_the_timing_band() {
    let rec = exact("B2", 1);
    assert_eq!(compare_class(&rec, &rec), CompareClass::Exact);
    assert!(compare_verify(&rec, &rec.clone()).differences.is_empty());

    // A counter differing exactly: found by compare_rerun, reported through compare_verify.
    let mut counter = rec.clone();
    counter.conflicts += 1;
    let v = compare_verify(&rec, &counter);
    assert_eq!(v.differences, old_rule(&rec, &counter));
    assert!(
        v.differences.join("|").contains("conflicts differs"),
        "{v:?}"
    );

    // A time outside the two-sided band: found by compare_timing only, and still found.
    let mut slow = rec.clone();
    slow.solve_ms = 400.0 * 10.0 + 1_000.0;
    let v = compare_verify(&rec, &slow);
    assert_eq!(v.differences, old_rule(&rec, &slow));
    assert!(compare_rerun(&rec, &slow).is_empty(), "no counter moved");
    assert!(
        v.differences.join("|").contains("solve_ms is outside"),
        "{v:?}"
    );

    // The resident set is banded as well, and a changed `green` is a finding.
    let mut fat = rec.clone();
    fat.peak_rss_kb = 100_000 * 8;
    let v = compare_verify(&rec, &fat);
    assert_eq!(v.differences, old_rule(&rec, &fat));
    assert!(
        v.differences.join("|").contains("peak_rss_kb is outside"),
        "{v:?}"
    );

    // Both kinds at once: the counters first, then the band, as before.
    let mut both = counter.clone();
    both.solve_ms = slow.solve_ms;
    let v = compare_verify(&rec, &both);
    assert_eq!(v.differences, old_rule(&rec, &both));
    let at_counter = v
        .differences
        .iter()
        .position(|m| m.contains("conflicts differs"));
    let at_band = v
        .differences
        .iter()
        .position(|m| m.contains("solve_ms is outside"));
    assert!(at_counter < at_band, "{v:?}");
}

#[test]
fn a_wall_whole_pair_ignores_counters_and_is_not_banded() {
    let rec = walled("B2", 1);
    assert_eq!(compare_class(&rec, &rec), CompareClass::WallWhole);
    // Counters, time and resident set all differ, as an honest re-run's would: no finding.
    let mut now = rec.clone();
    now.conflicts = 740_026;
    now.propagations = 7;
    now.solve_ms = 1.0;
    now.worst_step_solve_ms = 1.0;
    now.peak_rss_kb = 9_000_000;
    assert_eq!(compare_class(&rec, &now), CompareClass::WallWhole);
    assert!(compare_verify(&rec, &now).differences.is_empty());
    assert_eq!(compare_verify(&rec, &now).differences, old_rule(&rec, &now));

    // What the class still holds is still held: the instance digest.
    let mut edited = now.clone();
    edited.instance_sha256 = "00".repeat(32);
    let v = compare_verify(&rec, &edited);
    assert_eq!(v.differences, old_rule(&rec, &edited));
    assert!(
        v.differences.join("|").contains("instance_sha256 differs"),
        "{v:?}"
    );
}

#[test]
fn a_minimal_pair_is_compared_on_identity_result_and_cap_alone() {
    // A segmented (chain) wall-capped row: D4.
    let rec = walled("D4", 1);
    assert_eq!(compare_class(&rec, &rec), CompareClass::Minimal);
    let mut now = rec.clone();
    now.instance_sha256 = "00".repeat(32);
    now.ands += 5;
    now.conflicts = 3;
    now.solve_ms = 1.0;
    assert!(compare_verify(&rec, &now).differences.is_empty());
    assert_eq!(compare_verify(&rec, &now).differences, old_rule(&rec, &now));
    // The non-live UNSAT flip is tolerated and reported as a boundary note.
    let mut flip = rec.clone();
    flip.result = "unsat".into();
    flip.cap = "none".into();
    let v = compare_verify(&rec, &flip);
    assert!(v.differences.is_empty());
    assert_eq!(v.boundary_notes.len(), 1);

    // A killed re-run of an exact recording is Minimal too: unmeasurable, not banded.
    let rec = exact("B2", 1);
    let mut rec = rec;
    rec.green = true;
    let mut killed = rec.clone();
    killed.result = "killed".into();
    killed.cap = "wall".into();
    killed.solve_ms = 1.0;
    assert_eq!(compare_class(&rec, &killed), CompareClass::Minimal);
    let v = compare_verify(&rec, &killed);
    assert_eq!(v.differences, old_rule(&rec, &killed));
    assert!(v.differences.join("|").contains("result differs"), "{v:?}");
    assert!(!v.differences.join("|").contains("band"), "{v:?}");
}

#[test]
fn compare_verify_is_the_old_rule_over_a_grid_of_pairs() {
    // Every combination of recorded and re-run kind, with and without a counter and a time gap:
    // the composition is the old rule, row for row.
    let kinds: Vec<(&str, Row)> = vec![
        ("exact", exact("B2", 1)),
        ("wall-whole", walled("B2", 1)),
        ("wall-chain", walled("D4", 1)),
        ("killed", {
            let mut r = exact("B2", 1);
            r.result = "killed".into();
            r.cap = "wall".into();
            r
        }),
        ("oom", {
            let mut r = exact("B2", 1);
            r.result = "oom".into();
            r
        }),
        ("crashed", {
            let mut r = exact("B2", 1);
            r.result = "crashed".into();
            r
        }),
    ];
    let mut seen_classes = std::collections::BTreeSet::new();
    for (_, rec) in &kinds {
        for (_, now) in &kinds {
            for tweak in 0..4 {
                let mut n = now.clone();
                match tweak {
                    1 => n.conflicts += 7,
                    2 => n.solve_ms *= 20.0,
                    3 => n.peak_rss_kb *= 9,
                    _ => {}
                }
                seen_classes.insert(format!("{:?}", compare_class(rec, &n)));
                let compared = compare_verify(rec, &n);
                let old = old_rule(rec, &n);
                let wall_killed = ((rec.result == "unknown" && rec.cap == "wall")
                    && n.result == "killed")
                    || ((n.result == "unknown" && n.cap == "wall") && rec.result == "killed");
                let wall_stop =
                    |r: &Row| (r.result == "unknown" && r.cap == "wall") || r.result == "killed";
                let unsat_row = if rec.result == "unsat" { rec } else { &n };
                let non_live_unsat = ((wall_stop(rec) && n.result == "unsat")
                    || (wall_stop(&n) && rec.result == "unsat"))
                    && !unsat_row.green;
                if wall_killed || non_live_unsat {
                    // The fixture grid deliberately crosses experiment identities; identity is
                    // never waived by a boundary tolerance.
                    assert!(
                        compared
                            .differences
                            .iter()
                            .all(|d| d.contains("experiment differs")),
                        "unexpected finding for {} / {} / tweak {tweak}: {:?}",
                        rec.result,
                        n.result,
                        compared.differences
                    );
                    assert_eq!(compared.boundary_notes.len(), 1);
                } else {
                    assert_eq!(
                        compared.differences, old,
                        "{} / {} / tweak {tweak}",
                        rec.result, n.result
                    );
                }
            }
        }
    }
    assert_eq!(seen_classes.len(), 3, "the grid reaches all three classes");
}

fn live_unsat(exp: &str) -> Row {
    let mut r = exact(exp, 7);
    r.control = Control {
        result: "sat".into(),
        model_checks_cnf: true,
        replayed: true,
    };
    r.drat_bytes = Some(10);
    r.pass_default_limits = Some(true);
    r.worst_step_conflicts = Some(10);
    r.check_work = Some(10);
    r.peak_rss_kb = 100_000;
    if exp == "B5" {
        r.metrics = vec![("sweep_ms".into(), 100.0)];
    }
    r.green = green(&r);
    r
}

#[test]
fn budget_cap_races_are_notes_but_keep_identity_structure_and_wall_time() {
    let rec = walled("B2", 1);
    let mut now = rec.clone();
    now.cap = "conflicts".into();
    now.conflicts = 1_000_000;
    let compared = compare_verify(&rec, &now);
    assert!(
        compared.differences.is_empty(),
        "{:?}",
        compared.differences
    );
    assert_eq!(compared.boundary_notes.len(), 1);
    assert!(compared.boundary_notes[0].contains("item 1"));

    let mut edited = now.clone();
    edited.instance_sha256 = "00".repeat(32);
    let compared = compare_verify(&rec, &edited);
    assert_eq!(compared.differences.len(), 1);
    assert!(compared.differences[0].contains("instance_sha256 differs"));
    assert_eq!(compared.boundary_notes.len(), 1);

    let mut wall_time_changed = now.clone();
    wall_time_changed.wall_s = Some(wall_time_changed.wall_s.unwrap_or(0) + 1);
    assert!(compare_verify(&rec, &wall_time_changed)
        .differences
        .iter()
        .any(|d| d.contains("wall_s differs")));

    // Segmented rows keep the minimal identity and wall checks while tolerating the cap race.
    let rec = walled("D4", 1);
    let mut now = rec.clone();
    now.cap = "conflicts".into();
    let compared = compare_verify(&rec, &now);
    assert!(compared.differences.is_empty());
    assert_eq!(compared.boundary_notes.len(), 1);

    now.seed += 1;
    let compared = compare_verify(&rec, &now);
    assert!(!compared.differences.is_empty());

    let mut conflict_again = rec.clone();
    conflict_again.cap = "conflicts".into();
    let exact = compare_verify(&conflict_again, &conflict_again.clone());
    assert!(exact.boundary_notes.is_empty());
    let mut conflict_changed = conflict_again.clone();
    conflict_changed.conflicts += 1;
    assert!(compare_verify(&conflict_again, &conflict_changed)
        .differences
        .iter()
        .any(|d| d.contains("conflicts differs")));
}

#[test]
fn wall_against_unsat_is_findings_only_when_the_unsat_row_is_live() {
    let wall = walled("B2", 7);
    let mut non_live = exact("B2", 7);
    non_live.result = "unsat".into();
    non_live.cap = "none".into();
    non_live.green = false;
    for (rec, now) in [(&wall, &non_live), (&non_live, &wall)] {
        let compared = compare_verify(rec, now);
        assert!(
            compared.differences.is_empty(),
            "{:?}",
            compared.differences
        );
        assert_eq!(compared.boundary_notes.len(), 1);
    }

    // The whole instance remains compared on a tolerated single-instance flip in either order.
    let mut structurally_changed = non_live.clone();
    structurally_changed.instance_sha256 = "00".repeat(32);
    let compared = compare_verify(&wall, &structurally_changed);
    assert!(compared
        .differences
        .iter()
        .any(|d| d.contains("instance_sha256 differs")));
    let compared = compare_verify(&structurally_changed, &wall);
    assert!(compared
        .differences
        .iter()
        .any(|d| d.contains("instance_sha256 differs")));

    // A killed wall stop is minimal and does not acquire the single-instance structure rule.
    let mut killed = wall.clone();
    killed.result = "killed".into();
    killed.instance_sha256 = "11".repeat(32);
    let compared = compare_verify(&wall, &killed);
    assert!(compared.differences.is_empty());

    // A stored green flag on the UNSAT row is fail-closed even when its figures recompute red.
    non_live.green = true;
    for (rec, now) in [(&wall, &non_live), (&non_live, &wall)] {
        let compared = compare_verify(rec, now);
        assert!(compared
            .differences
            .iter()
            .any(|d| d.contains("result differs")));
        assert!(compared.boundary_notes.is_empty());
    }

    // Computed 8.3 green is live even if the persisted flag is false.
    let mut computed_live = live_unsat("B2");
    assert!(green(&computed_live));
    computed_live.green = false;
    let compared = compare_verify(&wall, &computed_live);
    assert!(compared
        .differences
        .iter()
        .any(|d| d.contains("result differs")));
    assert!(compared.boundary_notes.is_empty());
}

#[test]
fn b5_and_d5_use_route_green_for_unsat_liveness() {
    for experiment in ["B5", "D5"] {
        let wall = walled(experiment, 7);
        let mut route_live = live_unsat(experiment);
        // B5 needs its sweep total for route-green; both route predicates derive green from rows.
        if experiment == "B5" {
            route_live.metrics = vec![("sweep_ms".into(), 100.0)];
        }
        route_live.green = false;
        assert!(vos_capacity_probe::results::route_green(&route_live));
        let compared = compare_verify(&wall, &route_live);
        assert!(compared
            .differences
            .iter()
            .any(|d| d.contains("result differs")));
        assert!(compared.boundary_notes.is_empty());

        // 8.3 green is insufficient if the stricter route budget fails.
        let mut not_route_live = live_unsat(experiment);
        not_route_live.worst_step_conflicts = Some(60_000);
        not_route_live.green = green(&not_route_live);
        assert!(green(&not_route_live));
        assert!(!vos_capacity_probe::results::route_green(&not_route_live));
        let compared = compare_verify(&wall, &not_route_live);
        assert!(
            compared.differences.is_empty(),
            "{:?}",
            compared.differences
        );
        assert_eq!(compared.boundary_notes.len(), 1);
    }
}

#[test]
fn wall_against_killed_is_a_note_and_same_wall_stop_has_no_note() {
    let wall = walled("B2", 1);
    let mut killed = wall.clone();
    killed.result = "killed".into();
    assert!(compare_verify(&wall, &killed).differences.is_empty());
    assert_eq!(compare_verify(&wall, &killed).boundary_notes.len(), 1);
    assert!(compare_verify(&wall, &wall).boundary_notes.is_empty());
}

#[test]
fn non_solver_results_and_oom_crash_stays_findings_against_a_wall() {
    let wall = walled("B2", 1);
    for result in ["sat", "collapsed", "pass", "refused", "oom", "crashed"] {
        let mut other = wall.clone();
        other.result = result.into();
        other.cap = "none".into();
        let compared = compare_verify(&wall, &other);
        assert!(
            compared
                .differences
                .iter()
                .any(|d| d.contains("result differs")),
            "{result}: {:?}",
            compared.differences
        );
        assert!(
            compared.boundary_notes.is_empty(),
            "{result}: {:?}",
            compared.boundary_notes
        );
    }
}

#[test]
fn boundary_note_ceiling_is_strictly_more_than_five_percent() {
    use vos_capacity_probe::results::boundary_note_ceiling_exceeded;
    assert!(!boundary_note_ceiling_exceeded(1, 20));
    assert!(boundary_note_ceiling_exceeded(2, 20));
    assert!(boundary_note_ceiling_exceeded(1, 19));
    assert!(!boundary_note_ceiling_exceeded(0, 1));
}
