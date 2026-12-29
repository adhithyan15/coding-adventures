//! Every compile-time diagnostic, with its stable ID.

use safex_vm::ir::{
    AmbiguityPolicy, CapturesInRepetition, CaseMode, LazyRepetition, LineFamily, MatchPolicy,
    NotInM1, PositionKind, ScopePolicy, ValueModifier,
};
use safex_vm::{CheckedPattern, DiagnosticId, Extent, Ir, Limits, NodeId, NodeKind, Pattern};

fn pattern(f: impl FnOnce(&mut Ir) -> NodeId) -> Pattern {
    let mut ir = Ir::new();
    let root = f(&mut ir);
    ir.finish(root, Extent::Search)
}

fn literal() -> Pattern {
    pattern(|ir| ir.literal("a"))
}

fn id_with(p: &Pattern, limits: Limits) -> &'static str {
    CheckedPattern::compile(p, limits)
        .expect_err("must be rejected")
        .id
        .as_str()
}

fn id(p: &Pattern) -> &'static str {
    id_with(p, Limits::default())
}

fn node(kind: NodeKind) -> Pattern {
    pattern(|ir| ir.add(kind))
}

#[test]
fn malformed_ir_is_sfx_ir_001() {
    let cases: Vec<Pattern> = vec![
        pattern(|ir| ir.literal("")),
        pattern(|ir| ir.choice(&[])),
        node(NodeKind::Set { ranges: vec![] }),
        node(NodeKind::Set {
            ranges: vec![(5, 1)],
        }),
        node(NodeKind::Set {
            ranges: vec![(10, 20), (1, 2)],
        }),
        node(NodeKind::Set {
            ranges: vec![(1, 5), (6, 9)],
        }),
        node(NodeKind::Set {
            ranges: vec![(1, 5), (3, 9)],
        }),
        node(NodeKind::Set {
            ranges: vec![(0xD800, 0xD800)],
        }),
        node(NodeKind::Set {
            ranges: vec![(0xD000, 0xE000)],
        }),
        node(NodeKind::Set {
            ranges: vec![(0, 0x11_0000)],
        }),
        // tree shape: forward child, out of range, shared, orphan, bad root
        pattern(|ir| ir.seq(&[NodeId(0)])),
        pattern(|ir| ir.seq(&[NodeId(99)])),
        pattern(|ir| {
            let a = ir.literal("a");
            ir.seq(&[a, a])
        }),
        pattern(|ir| {
            ir.literal("orphan");
            ir.literal("a")
        }),
        Pattern {
            root: NodeId(7),
            ..literal()
        },
        pattern(|ir| {
            let a = ir.literal("a");
            ir.seq(&[a]);
            a
        }),
        pattern(|ir| {
            let a = ir.literal("a");
            ir.repeat(a, 3, Some(2))
        }),
        // capture names
        pattern(|ir| {
            let a = ir.literal("a");
            ir.capture("", a)
        }),
        pattern(|ir| {
            let a = ir.literal("a");
            ir.capture("A", a)
        }),
        pattern(|ir| {
            let a = ir.literal("a");
            ir.capture("a.b", a)
        }),
        pattern(|ir| {
            let a = ir.literal("a");
            ir.capture("1a", a)
        }),
        pattern(|ir| {
            let child = ir.literal("a");
            ir.add(NodeKind::Capture {
                name: vec![],
                child,
                modifier: ValueModifier::Raw,
            })
        }),
        pattern(|ir| {
            let a = ir.literal("a");
            let a = ir.capture("x", a);
            let b = ir.literal("b");
            let b = ir.capture("x", b);
            ir.choice(&[a, b])
        }),
    ];
    for (i, p) in cases.iter().enumerate() {
        assert_eq!(id(p), "SFX-IR-001", "case {i}: {p:?}");
    }
}

#[test]
fn unknown_version_is_sfx_ir_002() {
    let p = Pattern {
        ir_version: 2,
        ..literal()
    };
    assert_eq!(id(&p), "SFX-IR-002");
}

#[test]
fn captures_under_repetition_are_sfx_ir_004() {
    for (min, max) in [(0, None), (1, None), (0, Some(2)), (2, Some(2))] {
        let p = pattern(|ir| {
            let a = ir.literal("a");
            let c = ir.capture("x", a);
            let s = ir.seq(&[c]);
            ir.repeat(s, min, max)
        });
        assert_eq!(id(&p), "SFX-IR-004", "{min} {max:?}");
    }
    // At most once is fine.
    for (min, max) in [(0, Some(1)), (1, Some(1)), (0, Some(0))] {
        let p = pattern(|ir| {
            let a = ir.literal("a");
            let c = ir.capture("x", a);
            ir.repeat(c, min, max)
        });
        assert!(CheckedPattern::compile(&p, Limits::default()).is_ok());
    }
}

#[test]
fn inconsistent_policies_are_sfx_ir_007() {
    let lazy = pattern(|ir| {
        let child = ir.literal("a");
        ir.add(NodeKind::Repeat {
            child,
            min: 0,
            max: None,
            lazy: true,
        })
    });
    assert_eq!(id(&lazy), "SFX-IR-007");

    let mut report = pattern(|ir| {
        let a = ir.literal("a");
        ir.capture("x", a)
    });
    report.policies.ambiguity = AmbiguityPolicy::Report;
    assert_eq!(id(&report), "SFX-IR-007");

    // Leftmost-first answers by order; `reject` would have nothing to mean.
    let mut first = literal();
    first.policies.match_policy = MatchPolicy::LeftmostFirst;
    assert_eq!(id(&first), "SFX-IR-007");

    // Without captures, `report` and `api` scope are consistent.
    let mut fine = literal();
    fine.policies.ambiguity = AmbiguityPolicy::Report;
    fine.policies.scope = ScopePolicy::Api;
    assert!(CheckedPattern::compile(&fine, Limits::default()).is_ok());
}

/// One pattern for each node kind that has its payload in the IR but no
/// implementation yet. Their children are ordinary, valid nodes, so the only
/// thing left to refuse is the kind itself.
fn named_but_unbuilt() -> Vec<Pattern> {
    vec![
        pattern(|ir| {
            let a = ir.literal("a");
            let b = ir.literal("b");
            ir.intersect(&[a, b])
        }),
        // `except` is built for a list of literals only; a set is not one.
        pattern(|ir| {
            let child = ir.literal("a");
            let excluded = ir.set(&[('b', 'b')]);
            ir.except(child, excluded)
        }),
    ]
}

/// The new kinds have children, so they are part of the tree rules: every
/// child is validated first, and the arena must still be one tree. None of
/// that makes them acceptable.
#[test]
fn unbuilt_kinds_keep_their_refusal_and_join_the_tree_rules() {
    for p in named_but_unbuilt() {
        assert_eq!(id(&p), "SFX-M1-001", "{p:?}");
    }
    // A capture inside a block is in the wrong place (SAFEX21 §3.4).
    let captured = pattern(|ir| {
        let a = ir.literal("a");
        let held = ir.capture("x", a);
        let b = ir.literal("b");
        ir.except(held, b)
    });
    assert_eq!(id(&captured), "SFX-IR-003");
    // The same node as both operands is a shared subtree.
    let shared = pattern(|ir| {
        let a = ir.literal("a");
        ir.except(a, a)
    });
    assert_eq!(id(&shared), "SFX-IR-001");
    // A child that does not come first is malformed.
    let ahead = node(NodeKind::Intersect(vec![NodeId(7)]));
    assert_eq!(id(&ahead), "SFX-IR-001");
}

/// The determinization budget has its documented default, and only `except`
/// reads it: a zero refuses nothing without one (`tests/except.rs`).
#[test]
fn the_determinization_budget_does_not_touch_plain_patterns() {
    assert_eq!(Limits::default().max_determinization_states, 4_096);
    let none = Limits {
        max_determinization_states: 0,
        ..Limits::default()
    };
    assert!(CheckedPattern::compile(&literal(), none).is_ok());
}

#[test]
fn everything_outside_m1_is_refused() {
    let excluded = [
        NotInM1::Empty,
        NotInM1::SameChoice,
        NotInM1::SameCount,
        NotInM1::RunSame,
        NotInM1::Param,
    ];
    let mut cases: Vec<Pattern> = excluded
        .into_iter()
        .map(|k| node(NodeKind::NotInM1(k)))
        .collect();
    cases.extend(named_but_unbuilt());
    for case in [CaseMode::AsciiFold, CaseMode::UnicodeSimpleFold] {
        cases.push(node(NodeKind::Literal {
            text: "a".into(),
            case,
        }));
    }
    cases.push(pattern(|ir| {
        let child = ir.literal("a");
        ir.add(NodeKind::Capture {
            name: vec!["x".into()],
            child,
            modifier: ValueModifier::Trimmed,
        })
    }));
    for kind in [
        PositionKind::EndBeforeFinalNewline(LineFamily::Lf),
        PositionKind::StartOfLine(LineFamily::Lf),
        PositionKind::EndOfLine(LineFamily::Ecmascript),
        PositionKind::EndOfLine(LineFamily::SafexUnicode),
    ] {
        cases.push(node(NodeKind::Position(kind)));
    }
    cases.push(Pattern {
        extent: Extent::EachLine(LineFamily::SafexUnicode),
        ..literal()
    });
    let mut p = literal();
    p.policies.lazy_repetition = LazyRepetition::Allow;
    cases.push(p);
    for keep in [
        CapturesInRepetition::LastIteration,
        CapturesInRepetition::ResetPerIteration,
    ] {
        let mut p = literal();
        p.policies.captures_in_repetition = keep;
        cases.push(p);
    }
    for (i, p) in cases.iter().enumerate() {
        assert_eq!(id(p), "SFX-M1-001", "case {i}: {p:?}");
    }
}

#[test]
fn size_budgets_are_sfx_lim_002() {
    let base = Limits::default();
    let two = pattern(|ir| {
        let a = ir.set(&[('a', 'a'), ('c', 'c')]);
        ir.capture("name", a)
    });
    for limits in [
        Limits {
            max_ast_nodes: 1,
            ..base
        },
        Limits {
            max_nesting_depth: 1,
            ..base
        },
        Limits {
            max_class_ranges: 1,
            ..base
        },
        Limits {
            max_name_bytes: 3,
            ..base
        },
    ] {
        assert_eq!(id_with(&two, limits), "SFX-LIM-002", "{limits:?}");
    }
    assert!(CheckedPattern::compile(&two, base).is_ok());
}

/// A size limit of exactly what the pattern needs passes, and one less is
/// `SFX-LIM-002`.
fn size_limit_is_exactly(need: usize, p: &Pattern, held: impl Fn(usize) -> Limits) {
    let at = CheckedPattern::compile(p, held(need));
    assert!(at.is_ok(), "{need}: {:?}", at.err());
    assert_eq!(id_with(p, held(need - 1)), "SFX-LIM-002", "{need}");
}

/// The depth of a capture over a set is 2, and its name `name` is 4 bytes.
#[test]
fn the_depth_and_name_budgets_are_exact() {
    let base = Limits::default();
    let two = pattern(|ir| {
        let a = ir.set(&[('a', 'a')]);
        ir.capture("name", a)
    });
    size_limit_is_exactly(2, &two, |max_nesting_depth| Limits {
        max_nesting_depth,
        ..base
    });
    size_limit_is_exactly(4, &two, |max_name_bytes| Limits {
        max_name_bytes,
        ..base
    });
}

/// The content of a `nested` is a table of its own, without the delimiters:
/// the two ranges of the set, and the same two again under the `nested`.
#[test]
fn the_ranges_of_nested_content_are_budgeted_exactly() {
    let p = pattern(|ir| {
        let content = ir.set(&[('a', 'a'), ('c', 'c')]);
        ir.nested('(', ')', 2, content)
    });
    size_limit_is_exactly(4, &p, |max_class_ranges| Limits {
        max_class_ranges,
        ..Limits::default()
    });
}

#[test]
fn wide_repetition_is_sfx_lim_003() {
    for (min, max) in [(11, None), (0, Some(11))] {
        let p = pattern(|ir| {
            let a = ir.literal("a");
            ir.repeat(a, min, max)
        });
        let limits = Limits {
            max_repeat: 10,
            ..Limits::default()
        };
        assert_eq!(id_with(&p, limits), "SFX-LIM-003");
    }
}

#[test]
fn expansion_budgets_are_sfx_lim_004() {
    let base = Limits::default();
    // a{1000}{1000}{1000}: refused from arithmetic, nothing is expanded.
    let blow_up = pattern(|ir| {
        let mut n = ir.literal("a");
        for _ in 0..3 {
            n = ir.repeat(n, 1000, Some(1000));
        }
        n
    });
    assert_eq!(id(&blow_up), "SFX-LIM-004");
    // Emits nothing, but would loop 10^10 times.
    let empty_loops = pattern(|ir| {
        let mut n = ir.seq(&[]);
        for _ in 0..2 {
            n = ir.repeat(n, 100_000, Some(100_000));
        }
        n
    });
    assert_eq!(id(&empty_loops), "SFX-LIM-004");
    let capture = pattern(|ir| {
        let a = ir.literal("aaaa");
        ir.capture("x", a)
    });
    for limits in [
        Limits {
            max_compile_steps: 4,
            ..base
        },
        Limits {
            max_instructions: 8,
            ..base
        },
        Limits {
            max_program_bytes: 32,
            ..base
        },
        Limits {
            max_capture_slots: 1,
            ..base
        },
    ] {
        assert_eq!(id_with(&capture, limits), "SFX-LIM-004", "{limits:?}");
    }
}

#[test]
fn diagnostics_carry_path_and_span() {
    let mut p = pattern(|ir| {
        let a = ir.literal("a");
        let bad = ir.literal("");
        let s = ir.seq(&[a, bad]);
        let z = ir.literal("z");
        ir.choice(&[z, s])
    });
    p.nodes[1].span.start = 4;
    p.nodes[1].span.end = 6;
    let e = CheckedPattern::compile(&p, Limits::default()).unwrap_err();
    assert_eq!(e.id, DiagnosticId::MalformedIr);
    assert_eq!(e.path, [1, 1]);
    assert_eq!(e.span.map(|s| (s.start, s.end)), Some((4, 6)));
    assert_eq!(e.to_string(), "SFX-IR-001: a literal must not be empty");
}

/// A million levels of nesting, compiled and dropped on a 64 KiB stack: any
/// recursion over IR depth would overflow it.
#[test]
fn deep_trees_need_no_stack() {
    let worker = std::thread::Builder::new()
        .stack_size(64 * 1024)
        .spawn(|| {
            let p = pattern(|ir| {
                let mut n = ir.literal("a");
                for level in 0..1_000_000 {
                    n = match level % 3 {
                        0 => ir.seq(&[n]),
                        1 => ir.choice(&[n]),
                        _ => ir.repeat(n, 1, Some(1)),
                    };
                }
                n
            });
            assert_eq!(id(&p), "SFX-LIM-002");
            let limits = Limits {
                max_ast_nodes: 2_000_000,
                max_nesting_depth: 2_000_000,
                max_compile_steps: 10_000_000,
                ..Limits::default()
            };
            let checked = CheckedPattern::compile(&p, limits).expect("valid, only deep");
            assert_eq!(checked.is_match("a"), Ok(true));
        })
        .expect("spawn");
    worker.join().expect("no stack overflow");
}

/// 32 captures and 60,000 instructions lower fine, but every `find` would
/// stop on `WorkspaceBytes`: each thread may own a slot vector. That is a
/// compile error, not a pattern that can never match.
#[test]
fn a_pattern_no_call_could_run_is_refused_at_compile_time() {
    let mut ir = safex_vm::Ir::new();
    let mut steps = Vec::new();
    for i in 0..32 {
        let a = ir.literal("a");
        steps.push(ir.capture(&format!("c{i}"), a));
    }
    let word = ir.literal(&"b".repeat(100));
    steps.push(ir.repeat(word, 600, Some(600)));
    let root = ir.seq(&steps);
    let pattern = ir.finish(root, safex_vm::Extent::Search);
    let refused = safex_vm::CheckedPattern::compile(&pattern, safex_vm::Limits::default())
        .expect_err("no call could run it");
    assert_eq!(refused.id.as_str(), "SFX-LIM-006", "{refused}");
    assert!(refused.explanation.contains("max_vm_workspace_bytes"));
}

/// **A size past `u64::MAX` is over a limit of `u64::MAX`.** The sizes used to
/// saturate, and a saturated size is not *greater* than a maximal limit, so
/// lowering was attempted and the refusal blamed the compiler (`SFX-INT-001`).
///
/// The pattern is `"a"` under nested exact repetitions. Three or five
/// `{u32::MAX}` overflow the instruction count itself; two overflow only the
/// step count; `{u32::MAX}` then `{2^30}` overflows only the byte price.
#[test]
fn sizes_past_u64_max_are_over_maximal_limits() {
    let limits = Limits {
        max_repeat: u32::MAX,
        max_compile_steps: u64::MAX,
        max_instructions: u64::MAX,
        max_program_bytes: u64::MAX,
        ..Limits::default()
    };
    let most = u32::MAX;
    for counts in [&[most; 3][..], &[most; 5], &[most; 2], &[most, 1 << 30]] {
        let p = pattern(|ir| {
            let mut n = ir.literal("a");
            for &count in counts {
                n = ir.repeat(n, count, Some(count));
            }
            n
        });
        assert_eq!(id_with(&p, limits), "SFX-LIM-004", "{counts:?}");
    }
}

/// Compiles under a step budget of exactly `total`, and is refused by the
/// **total** check (which names no node) under one less.
fn compile_steps_are_exactly(total: u64, p: &Pattern) {
    let held = |max_compile_steps| Limits {
        max_compile_steps,
        ..Limits::default()
    };
    let at = CheckedPattern::compile(p, held(total));
    assert!(at.is_ok(), "{total}: {:?}", at.err());
    let e = CheckedPattern::compile(p, held(total - 1)).expect_err("one step short");
    assert_eq!(e.id.as_str(), "SFX-LIM-004");
    assert!(
        e.path.is_empty(),
        "a node was refused, not the total: {e:?}"
    );
}

/// The total of the compile steps is the root's lowering work plus what the
/// keyword tries and stop automata cost to build. Only a pattern with one of
/// those has a total above every node's own count, so only such a pattern
/// reaches the total check.
///
/// - `"ab" | "cd" | "ef"`: lowering is 3 for each branch (two characters and
///   the node) and 1 for the choice, 10. The trie is 6 bytes and `1 + 2` for
///   each of 3 words, 15. Total 25.
/// - `text up to "-->"`, then `"a"{20}`: lowering is 1 for the scan, 61 for
///   the repetition (20 copies of `2 + 1`, and the node) and 1 for the
///   sequence, 63. The automaton has `(3 + 1)` states of `(2 + 1)` columns,
///   12. Total 75. With the stop included it is also consumed, 3 more
///   lowering steps: 78. (The repetition keeps the total above what
///   validating the finished program costs, which has the same limit.)
#[test]
fn the_total_of_the_compile_steps_is_exact() {
    let keywords = pattern(|ir| {
        let words = ["ab", "cd", "ef"].map(|w| ir.literal(w));
        ir.choice(&words)
    });
    compile_steps_are_exactly(25, &keywords);
    for (include, total) in [(false, 75), (true, 78)] {
        let scan = pattern(|ir| {
            let stop = ir.scan_up_to(&["-->"], include);
            let a = ir.literal("a");
            let many = ir.repeat(a, 20, Some(20));
            ir.seq(&[stop, many])
        });
        compile_steps_are_exactly(total, &scan);
    }
}
