//! Check both reasons for tracking choices inside windows. Sizing cannot
//! build a trie there, and emission cannot number a site the ambiguity
//! checker will never visit.

use super::*;
use crate::ir::{AmbiguityPolicy, Ir, NodeId};
use crate::validate::validate;
use crate::{CheckedPattern, DiagnosticId, Limits};

fn words(ir: &mut Ir) -> NodeId {
    let a = ir.literal("a");
    let b = ir.literal("b");
    ir.choice(&[a, b])
}

// The outer choice stays outside any window. The inner choice is buried
// beneath two ancestors so that marking only direct children is detectable.
fn mixed(behind: Option<bool>) -> Pattern {
    let mut ir = Ir::new();
    let inner = words(&mut ir);
    let seq = ir.seq(&[inner]);
    let repeated = ir.repeat(seq, 1, Some(2));
    let guard = behind.map_or(repeated, |back| ir.context(back, false, repeated));
    let outer = words(&mut ir);
    let root = ir.seq(&[guard, outer]);
    let mut pattern = ir.finish(root, Extent::WholeText);
    pattern.policies.ambiguity = AmbiguityPolicy::Report;
    pattern
}

#[test]
fn implicit_and_explicit_maps_give_the_same_sizes_program_and_sites() {
    let limits = Limits::default();
    for behind in [None, Some(false), Some(true)] {
        let mut pattern = mixed(behind);
        for policy in [MatchPolicy::LeftmostFirst, MatchPolicy::LeftmostLongest] {
            pattern.policies.match_policy = policy;
            let facts = validate(&pattern, &limits).unwrap();
            assert_eq!(facts.has_context, behind.is_some());
            let explicit = in_windows(&pattern);
            assert_eq!(
                explicit.iter().filter(|&&bit| bit).count(),
                if behind.is_some() { 5 } else { 0 }
            );
            assert_eq!(window_map(&pattern, &facts), behind.map(|_| explicit));

            // Force the old walk on a second, locally owned set of facts.
            // For Check + Off this also disables the sizing shortcut when
            // there are no windows, so the full walk checks that shortcut.
            let mut forced = validate(&pattern, &limits).unwrap();
            forced.has_context = true;
            for (form, sharing) in [
                (Form::Run, Sharing::Off),
                (Form::Run, Sharing::Trie),
                (Form::Check, Sharing::Off),
            ] {
                let sizes = |facts| {
                    shared_sizes(
                        &pattern,
                        facts,
                        sharing,
                        &[],
                        &Default::default(),
                        &[],
                        form,
                    )
                    .unwrap()
                    .0
                };
                let expected = sizes(&forced);
                assert_eq!(sizes(&facts), expected);
                let emit = |facts| lower_form(&pattern, facts, sharing, form, u64::MAX).unwrap();
                let (actual, layout) = emit(&facts);
                let (old, sites) = emit(&forced);
                assert_eq!(actual.insts.len() as u64, expected[pattern.root.0] + 3);
                assert_eq!(actual.insts, old.insts);
                assert_eq!(actual.tables, old.tables);
                assert_eq!(actual.looks, old.looks);
                assert_eq!(actual.validate(&limits), Ok(()));
                assert_eq!(actual.version, old.version);
                assert_eq!(actual.extent, old.extent);
                assert_eq!(actual.policies, old.policies);
                assert_eq!(actual.classes, old.classes);
                assert_eq!(actual.scans, old.scans);
                assert_eq!(actual.obliging, old.obliging);
                assert_eq!(actual.slot_count, old.slot_count);
                assert_eq!(actual.history, old.history);
                assert_eq!(layout.origin, sites.origin);
                assert_eq!(layout.sites.len(), sites.sites.len());
                for (left, right) in layout.sites.iter().zip(&sites.sites) {
                    assert_eq!(left.node, right.node);
                    assert_eq!(left.start, right.start);
                    assert_eq!(left.end, right.end);
                    assert_eq!(left.entries, right.entries);
                }
                if form == Form::Check {
                    let exact = expected[pattern.root.0] + 3;
                    for input in [&facts, &forced] {
                        assert!(lower_for_check(&pattern, input, exact).is_some());
                        assert!(lower_for_check(&pattern, input, exact - 1).is_none());
                    }
                }
            }
        }
    }
}

#[test]
fn hiding_a_real_window_breaks_both_choice_rules() {
    let pattern = mixed(Some(true));
    let mut facts = validate(&pattern, &Limits::default()).unwrap();
    let run = |facts: &Validated, sharing| lower(&pattern, facts, sharing).unwrap();
    let (good, _) = run(&facts, Sharing::Trie);
    let (_, layout) = run(&facts, Sharing::Off);
    assert_eq!(layout.sites.len(), 1);
    assert_eq!(good.tables.len(), 1);
    facts.has_context = false;
    let (bad, _) = run(&facts, Sharing::Trie);
    let (_, leaked) = run(&facts, Sharing::Off);
    assert!(bad.tables.len() > good.tables.len());
    assert!(leaked.sites.len() > layout.sites.len());
}

#[test]
fn compile_boundaries_and_nested_window_refusal_still_precede_execution() {
    for guarded in [false, true] {
        let mut ir = Ir::new();
        let choice = words(&mut ir);
        let root = if guarded {
            let guard = ir.context(false, false, choice);
            let tail = ir.literal("a");
            ir.seq(&[guard, tail])
        } else {
            choice
        };
        let pattern = ir.finish(root, Extent::WholeText);
        let facts = validate(&pattern, &Limits::default()).unwrap();
        // Two one-scalar leaves (4), choice (1), trie fee (8).
        // The guarded case adds a window, a one-scalar tail and a sequence.
        let mut explicit = validate(&pattern, &Limits::default()).unwrap();
        explicit.has_context = true;
        let old = lower(&pattern, &explicit, Sharing::Trie).unwrap().0;
        let unshared = lower(&pattern, &explicit, Sharing::Off).unwrap().0;
        let exact = Limits {
            max_program_bytes: old.bytes().max(unshared.bytes()),
            max_compile_steps: if guarded { 17 } else { 13 },
            max_instructions: facts.size[root.0] + 3,
            max_vm_workspace_bytes: crate::vm::workspace_bytes(&old).unwrap(),
            ..Limits::default()
        };
        CheckedPattern::compile(&pattern, exact).unwrap();
        for limits in [
            Limits {
                max_compile_steps: exact.max_compile_steps - 1,
                max_vm_workspace_bytes: 0,
                ..exact
            },
            Limits {
                max_instructions: exact.max_instructions - 1,
                max_vm_workspace_bytes: 0,
                ..exact
            },
            Limits {
                max_program_bytes: 0,
                max_vm_workspace_bytes: 0,
                ..exact
            },
        ] {
            let error = validate(&pattern, &limits).unwrap_err();
            assert_eq!(error.id, DiagnosticId::CompileLimit);
            assert_eq!(
                CheckedPattern::compile(&pattern, limits).unwrap_err(),
                error
            );
        }
        // The emitted program may need more than the IR estimate (a
        // switch table or Look metadata). Its byte check still runs first.
        let bytes = Limits {
            max_program_bytes: exact.max_program_bytes - 1,
            max_vm_workspace_bytes: 0,
            ..exact
        };
        assert_eq!(
            CheckedPattern::compile(&pattern, bytes).unwrap_err().id,
            DiagnosticId::CompileLimit
        );
        let below = Limits {
            max_vm_workspace_bytes: exact.max_vm_workspace_bytes - 1,
            ..exact
        };
        assert_eq!(
            CheckedPattern::compile(&pattern, below).unwrap_err().id,
            DiagnosticId::WorkspaceLimit
        );
    }

    let mut ir = Ir::new();
    let child = words(&mut ir);
    let inner = ir.context(false, false, child);
    let outer = ir.context(true, false, inner);
    let pattern = ir.finish(outer, Extent::Search);
    let error = CheckedPattern::compile(&pattern, Limits::default()).unwrap_err();
    assert_eq!(error.id, DiagnosticId::Placement);
    assert!(error.path.is_empty());
}
