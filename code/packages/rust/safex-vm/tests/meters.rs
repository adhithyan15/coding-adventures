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

/// SafeX's own policies, which patterns with captures need.
fn checked(extent: Extent, limits: Limits, f: impl FnOnce(&mut Ir) -> NodeId) -> CheckedPattern {
    let mut ir = Ir::new();
    let root = f(&mut ir);
    CheckedPattern::compile(&ir.finish(root, extent), limits).expect("unambiguous")
}

/// `(a|a)*`, the second `a` as a set so that the two keep separate threads.
fn a_or_a_star(ir: &mut Ir) -> NodeId {
    let x = ir.literal("a");
    let y = ir.set(&[('a', 'a')]);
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

    // Workspace depends only on the program, so it is refused at compile time.
    let mut ir = Ir::new();
    let a = ir.literal("a");
    let refused = CheckedPattern::compile(
        &ir.finish(a, Extent::Search),
        Limits {
            max_vm_workspace_bytes: 10,
            ..base
        },
    )
    .expect_err("no call could run");
    assert_eq!(refused.id.as_str(), "SFX-LIM-006");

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

/// `a|a*b` on `aaaa…` reads to the end for every match. With the dead states
/// remembered that happens once; with no memory to remember them it is
/// quadratic, and the meter is what bounds it.
#[test]
fn iteration_is_linear_with_the_memo_and_metered_without() {
    let steps = |p: &CheckedPattern| -> Vec<u64> {
        [500, 1_000, 2_000]
            .into_iter()
            .map(|n| p.find_all_with_usage(&"a".repeat(n)).unwrap().1.steps)
            .collect()
    };
    let p = build(Extent::Search, Limits::default(), a_or_a_star_b);
    let linear = steps(&p);
    assert!(linear[2] < 3 * linear[1], "{linear:?}");

    // Exactly the workspace one search needs: nothing left for the memo.
    let room = p.find_with_usage("a").unwrap().1.workspace_bytes;
    let forgetful = Limits {
        max_vm_workspace_bytes: room,
        ..Limits::default()
    };
    let quadratic = steps(&build(Extent::Search, forgetful, a_or_a_star_b));
    assert!(
        quadratic[2] as f64 / quadratic[1] as f64 > 3.5,
        "{quadratic:?}"
    );

    let tight = build(
        Extent::Search,
        Limits {
            max_iteration_steps: 100_000,
            max_vm_workspace_bytes: room,
            ..Limits::default()
        },
        a_or_a_star_b,
    );
    assert_eq!(
        resource(tight.find_all(&"a".repeat(10_000))),
        MatchResource::IterationSteps
    );
}

/// `a | (256 captures)`: a one-character match still returns 256 slots. The
/// result list is memory too, and has its own budget.
#[test]
fn many_matches_with_many_captures_hit_the_result_budget() {
    let limits = Limits {
        max_result_bytes: 100_000,
        ..Limits::default()
    };
    let p = checked(Extent::Search, limits, |ir| {
        let a = ir.literal("a");
        let mut steps = vec![ir.literal("\u{1}")];
        for i in 0..256 {
            let x = ir.literal("x");
            steps.push(ir.capture(&format!("c{i}"), x));
        }
        let long = ir.seq(&steps);
        ir.choice(&[a, long])
    });
    // Each result costs over 6 KB, so a few fit and a thousand do not.
    assert_eq!(p.find_all("aaaa").unwrap().len(), 4);
    let text = "a".repeat(1_000);
    assert_eq!(resource(p.find_all(&text)), MatchResource::ResultBytes);
    // `replace` returns no list, so it is not held to this budget.
    assert!(p.replace(&text, &[]).is_ok());

    // `split` pieces are a list too.
    let limits = Limits {
        max_result_bytes: 64,
        ..Limits::default()
    };
    let p = build(Extent::Search, limits, |ir| ir.literal("a"));
    assert_eq!(resource(p.split(&text)), MatchResource::ResultBytes);
    assert_eq!(resource(p.find_all(&text)), MatchResource::ResultBytes);
}

/// What `find` returns costs one `Match` and one slot per capture. A result
/// budget of exactly that passes, and one byte less is a typed error.
#[test]
fn the_result_budget_of_find_is_exact() {
    use std::mem::size_of;
    for captures in [0, 2] {
        let slot = size_of::<Option<std::ops::Range<usize>>>();
        let need = size_of::<safex_vm::Match>() + captures * slot;
        let compile = |max_result_bytes| {
            let limits = Limits {
                max_result_bytes,
                ..Limits::default()
            };
            checked(Extent::Search, limits, |ir| {
                let mut steps = vec![ir.literal("a")];
                for i in 0..captures {
                    let x = ir.literal("x");
                    steps.push(ir.capture(&format!("c{i}"), x));
                }
                ir.seq(&steps)
            })
        };
        let text = format!("a{}", "x".repeat(captures));
        let found = compile(need).find(&text).unwrap().expect("a match");
        assert_eq!(found.captures.len(), captures);
        assert_eq!(
            compile(need - 1).find(&text),
            Err(MatchError::LimitExceeded {
                resource: MatchResource::ResultBytes,
                limit: need as u64 - 1,
            })
        );
    }
}

/// The states of `the same text as` are charged to the workspace as they are
/// met. A workspace of exactly the peak of a match passes, and one byte less
/// is a typed error.
#[test]
fn the_workspace_of_the_same_text_states_is_exact() {
    let compile = |max_vm_workspace_bytes| {
        let limits = Limits {
            max_vm_workspace_bytes,
            ..Limits::default()
        };
        checked(Extent::WholeText, limits, |ir| {
            let a = ir.literal("a");
            let run = ir.repeat(a, 1, Some(8));
            let x = ir.capture("x", run);
            let comma = ir.literal(",");
            let same = ir.same_text("x");
            ir.seq(&[x, comma, same])
        })
    };
    let text = "aaaaaaaa,aaaaaaaa";
    let (found, usage) = compile(Limits::default().max_vm_workspace_bytes)
        .is_match_with_usage(text)
        .unwrap();
    assert!(found);
    let need = usage.workspace_bytes;
    // The peak is above what is reserved at the start of a match, which is
    // all that a match of the empty text takes: the states made it.
    let (_, idle) = compile(need).is_match_with_usage("").unwrap();
    assert!(
        idle.workspace_bytes < need,
        "{} {need}",
        idle.workspace_bytes
    );

    assert_eq!(compile(need).is_match(text), Ok(true));
    assert_eq!(
        compile(need - 1).is_match(text),
        Err(MatchError::LimitExceeded {
            resource: MatchResource::WorkspaceBytes,
            limit: need - 1,
        })
    );
}

/// Template parts that write nothing must still cost iteration steps.
#[test]
fn empty_template_parts_are_charged_to_the_iteration_budget() {
    let limits = Limits {
        max_iteration_steps: 20_000,
        ..Limits::default()
    };
    let p = build(Extent::Search, limits, |ir| ir.literal("a"));
    let text = "a".repeat(100);
    let empty = |n| vec![TemplatePart::Literal(String::new()); n];
    assert_eq!(p.replace(&text, &empty(1)), Ok(String::new()));
    assert_eq!(
        resource(p.replace(&text, &empty(1_000))),
        MatchResource::IterationSteps
    );
    // Resolving the template is charged even when nothing matches.
    let tiny = Limits {
        max_iteration_steps: 500,
        ..Limits::default()
    };
    let p = build(Extent::Search, tiny, |ir| ir.literal("a"));
    assert_eq!(
        resource(p.replace("", &empty(1_000))),
        MatchResource::IterationSteps
    );
}

#[test]
fn a_template_has_a_part_limit_and_joined_literals_read_the_same() {
    let limits = Limits {
        max_template_parts: 3,
        ..Limits::default()
    };
    let p = checked(Extent::Search, limits, |ir| {
        let a = ir.literal("a");
        ir.capture("x", a)
    });
    let text = |s: &str| TemplatePart::Literal(s.to_owned());
    let x = TemplatePart::Capture(vec!["x".to_owned()]);
    let three = [text("<"), text(">"), x.clone()];
    assert_eq!(p.replace("a-a", &three), Ok("<>a-<>a".to_owned()));
    assert_eq!(
        resource(p.replace("a", &[x.clone(), x.clone(), x.clone(), x])),
        MatchResource::TemplateParts
    );
}
