//! Every runtime budget fails with its own typed error, budgets are shared by
//! the whole call, and measured work stays under the **modelled** bound.

use safex_vm::ir::{AmbiguityPolicy, LineFamily};
use safex_vm::{
    modelled_iteration_step_bound, modelled_step_bound, CheckedPattern, Extent, Ir, Limits,
    MatchError, MatchResource, NodeId, TemplatePart,
};

fn build(extent: Extent, limits: Limits, f: impl FnOnce(&mut Ir) -> NodeId) -> CheckedPattern {
    let mut ir = Ir::new();
    let root = f(&mut ir);
    // Several shapes here are deliberately ambiguous (`(a|a)*`); they have no
    // captures, so `ambiguity: report` is a consistent policy for them.
    let mut pattern = ir.finish(root, extent);
    pattern.policies.ambiguity = AmbiguityPolicy::Report;
    CheckedPattern::compile(&pattern, limits).expect("valid")
}

/// `(a|a)*`
fn a_or_a_star(ir: &mut Ir) -> NodeId {
    let x = ir.literal("a");
    let y = ir.literal("a");
    let c = ir.choice(&[x, y]);
    ir.repeat(c, 0, None)
}

/// `(a*)*b`
fn nested_star_b(ir: &mut Ir) -> NodeId {
    let a = ir.literal("a");
    let star = ir.repeat(a, 0, None);
    let stars = ir.repeat(star, 0, None);
    let b = ir.literal("b");
    ir.seq(&[stars, b])
}

/// `a|a*b`: the classic quadratic case for leftmost-longest iteration.
fn a_or_a_star_b(ir: &mut Ir) -> NodeId {
    let a = ir.literal("a");
    let x = ir.literal("a");
    let star = ir.repeat(x, 0, None);
    let b = ir.literal("b");
    let long = ir.seq(&[star, b]);
    ir.choice(&[a, long])
}

fn resource<T: std::fmt::Debug>(result: Result<T, MatchError>) -> MatchResource {
    match result {
        Err(MatchError::LimitExceeded { resource, .. }) => resource,
        other => panic!("expected a limit error, got {other:?}"),
    }
}

#[test]
fn every_budget_fails_with_its_own_error() {
    let base = Limits::default();
    let search = |limits| build(Extent::Search, limits, |ir| ir.literal("a"));
    let text = "aaaa";

    let p = search(Limits {
        max_input_bytes: 3,
        ..base
    });
    assert_eq!(resource(p.is_match(text)), MatchResource::InputBytes);
    assert_eq!(resource(p.find(text)), MatchResource::InputBytes);
    assert_eq!(resource(p.find_all(text)), MatchResource::InputBytes);

    let p = search(Limits {
        max_decode_steps: 2,
        ..base
    });
    assert_eq!(resource(p.find_all(text)), MatchResource::DecodeSteps);
    let lines = build(
        Extent::EachLine(LineFamily::Safex),
        Limits {
            max_decode_steps: 2,
            ..base
        },
        |ir| ir.literal("a"),
    );
    assert_eq!(resource(lines.is_match("zzzz")), MatchResource::DecodeSteps);

    let p = search(Limits {
        max_match_steps: 1,
        ..base
    });
    assert_eq!(resource(p.is_match(text)), MatchResource::MatchSteps);
    assert_eq!(resource(p.find(text)), MatchResource::MatchSteps);

    let p = build(
        Extent::Search,
        Limits {
            max_live_threads: 1,
            ..base
        },
        a_or_a_star,
    );
    assert_eq!(resource(p.find(text)), MatchResource::LiveThreads);

    let p = search(Limits {
        max_vm_workspace_bytes: 10,
        ..base
    });
    assert_eq!(resource(p.find(text)), MatchResource::WorkspaceBytes);

    let p = search(Limits {
        max_iteration_steps: 3,
        ..base
    });
    assert_eq!(resource(p.find_all(text)), MatchResource::IterationSteps);
    assert_eq!(resource(p.split(text)), MatchResource::IterationSteps);
    assert_eq!(
        resource(p.replace(text, &[])),
        MatchResource::IterationSteps
    );
    // find draws on the match budget, not the iteration budget.
    assert!(p.find(text).is_ok());

    let p = search(Limits {
        max_matches: 3,
        ..base
    });
    assert_eq!(resource(p.find_all(text)), MatchResource::Matches);
    assert_eq!(resource(p.split(text)), MatchResource::Matches);
    assert_eq!(resource(p.replace(text, &[])), MatchResource::Matches);

    let p = search(Limits {
        max_output_bytes: 5,
        ..base
    });
    let long = [TemplatePart::Literal("xx".into())];
    assert_eq!(resource(p.replace(text, &long)), MatchResource::OutputBytes);
    assert_eq!(resource(p.split("bbbbbba")), MatchResource::OutputBytes);
    assert_eq!(resource(p.split("abbbbbb")), MatchResource::OutputBytes);
    assert_eq!(
        resource(p.replace("abbbbbb", &[])),
        MatchResource::OutputBytes
    );
    assert_eq!(
        resource(p.replace("bbbbbba", &[])),
        MatchResource::OutputBytes
    );
}

#[test]
fn the_budget_is_not_reset_per_start_or_per_line() {
    let limits = Limits {
        max_match_steps: 100,
        ..Limits::default()
    };
    // One start, or one line, costs a few steps; a thousand do not fit.
    let p = build(Extent::Search, limits, |ir| ir.literal("ab"));
    assert_eq!(p.is_match("ab"), Ok(true));
    assert_eq!(
        resource(p.is_match(&"a".repeat(1000))),
        MatchResource::MatchSteps
    );
    let p = build(Extent::EachLine(LineFamily::Safex), limits, |ir| {
        ir.literal("ab")
    });
    assert_eq!(p.is_match("a"), Ok(false));
    assert_eq!(
        resource(p.is_match(&"a\n".repeat(1000))),
        MatchResource::MatchSteps
    );
}

#[test]
fn work_stays_under_the_modelled_bound_up_to_ten_thousand_scalars() {
    let shapes: [fn(&mut Ir) -> NodeId; 3] = [a_or_a_star, nested_star_b, a_or_a_star_b];
    let extents = [
        Extent::WholeText,
        Extent::AtStart,
        Extent::Search,
        Extent::EachLine(LineFamily::Safex),
    ];
    let mut checked_runs = 0;
    for shape in shapes {
        for extent in extents {
            let p = build(extent, Limits::default(), shape);
            for n in [0, 1, 2, 17, 100, 1_000, 10_000] {
                for text in ["a".repeat(n), "a\n".repeat(n / 2), "é".repeat(n)] {
                    let scalars = text.chars().count() as u64;
                    let bound = modelled_step_bound(p.weighted_size(), scalars).unwrap();
                    let (_, usage) = p.find_with_usage(&text).unwrap();
                    assert!(usage.steps <= bound, "{} > {bound}", usage.steps);
                    let (_, usage) = p.is_match_with_usage(&text).unwrap();
                    assert!(usage.steps <= bound);
                    checked_runs += 2;
                    // Iteration has its own, quadratic, model.
                    if extent == Extent::Search && n <= 1_000 {
                        let (_, usage) = p.find_all_with_usage(&text).unwrap();
                        let bound =
                            modelled_iteration_step_bound(p.weighted_size(), scalars).unwrap();
                        assert!(usage.steps <= bound);
                        checked_runs += 1;
                    }
                }
            }
        }
    }
    assert!(checked_runs > 500);
}

/// Doubling an adversarial input must double the work, not square or
/// exponentiate it.
#[test]
fn adversarial_inputs_stay_linear() {
    for (extent, shape) in [
        (Extent::WholeText, a_or_a_star as fn(&mut Ir) -> NodeId),
        (Extent::Search, nested_star_b as fn(&mut Ir) -> NodeId),
        (Extent::WholeText, nested_star_b as fn(&mut Ir) -> NodeId),
    ] {
        let p = build(extent, Limits::default(), shape);
        // `a_or_a_star` must fail on the final `c`, as must `(a*)*b`.
        let steps: Vec<u64> = [1_000, 2_000, 4_000, 8_000]
            .into_iter()
            .map(|n| {
                let text = "a".repeat(n) + "c";
                let (found, usage) = p.find_with_usage(&text).unwrap();
                assert!(found.is_none());
                usage.steps
            })
            .collect();
        for pair in steps.windows(2) {
            let ratio = pair[1] as f64 / pair[0] as f64;
            assert!((1.9..2.1).contains(&ratio), "{steps:?}");
        }
    }
}

/// Recorded honestly: `find_all` under leftmost-longest is quadratic here.
/// The meter is what bounds it.
#[test]
fn iteration_can_be_quadratic_and_the_meter_stops_it() {
    let p = build(Extent::Search, Limits::default(), a_or_a_star_b);
    let steps: Vec<u64> = [500, 1_000, 2_000]
        .into_iter()
        .map(|n| p.find_all_with_usage(&"a".repeat(n)).unwrap().1.steps)
        .collect();
    assert!(steps[2] as f64 / steps[1] as f64 > 3.5, "{steps:?}");

    let tight = build(
        Extent::Search,
        Limits {
            max_iteration_steps: 100_000,
            ..Limits::default()
        },
        a_or_a_star_b,
    );
    assert_eq!(
        resource(tight.find_all(&"a".repeat(10_000))),
        MatchResource::IterationSteps
    );
}
