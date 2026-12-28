//! Properties with fixed seeds, over trees built from random edits, and a tree
//! at its limits.

use coding_adventures_test_bootstrap::counting_alloc::measure;
use coding_adventures_test_bootstrap::fuzz::{fuzz_target, FuzzOptions, FuzzOutcome};
use coding_adventures_test_bootstrap::pbt::{check_property, gen_bytes_slice, PbtOptions};
use coding_adventures_test_bootstrap::Verdict;
use mosaic_a11y_check::{check, expected_focus_order, lines, transcript, visible, Problem};
use mosaic_semantics::{
    authored_name, authored_shown, ContainerRole, HeadingLevel, Limits, Name, Node, NodeId, Role,
    SemanticTree, States,
};

coding_adventures_test_bootstrap::install_counting_allocator!();

/// Build a tree from bytes: containers, buttons, labels, labelled buttons,
/// state changes and removals.
fn build(program: &[u8], limits: Limits) -> SemanticTree {
    let mut tree = SemanticTree::new(1, limits);
    let mut ids: Vec<NodeId> = Vec::new();
    if let Ok(root) = tree.insert(None, Node::container(ContainerRole::Group)) {
        ids.push(root);
    }
    for step in program.as_chunks::<3>().0 {
        let at = |b: u8| ids.get(usize::from(b) % ids.len().max(1)).copied();
        let parent = at(step[1]);
        let made = match step[0] % 9 {
            8 => tree.insert(parent, Node::group(authored_name!("G"))).ok(),
            0 => tree
                .insert(parent, Node::container(ContainerRole::Group))
                .ok(),
            1 => tree.insert(parent, Node::button(authored_name!("B"))).ok(),
            2 => tree
                .insert(parent, Node::named(Role::Text, authored_name!("T")))
                .ok(),
            3 => at(step[2]).and_then(|label| {
                tree.insert(parent, Node::button(Name::labelled_by(label)))
                    .ok()
            }),
            4 => {
                if let Some(id) = parent {
                    let states = States {
                        disabled: step[2] & 1 != 0,
                        hidden: step[2] & 2 != 0,
                        ..States::default()
                    };
                    let _ = tree.set_states(id, states);
                }
                None
            }
            6 => tree.insert(parent, Node::text(authored_shown!("T"))).ok(),
            7 => {
                let level = HeadingLevel::ALL[usize::from(step[2]) % 3];
                tree.insert(parent, Node::heading(authored_shown!("H"), level))
                    .ok()
            }
            _ => {
                if let Some(id) = at(step[2]) {
                    let _ = tree.remove(id);
                }
                None
            }
        };
        ids.extend(made);
    }
    tree
}

fn small() -> Limits {
    Limits {
        max_nodes: 24,
        max_depth: 5,
        ..Limits::default()
    }
}

/// The invariants that hold for any tree at all.
fn invariants(tree: &SemanticTree) -> bool {
    let order = expected_focus_order(tree);
    let seen = visible(tree);
    let findings = check(tree, &order);
    let spoken = transcript(tree);
    // The order the checker expects is one it accepts.
    findings.iter().all(|f| {
        matches!(
            f.problem,
            Problem::Unnamed
                | Problem::RoleActionMismatch
                | Problem::NotInvokable
                | Problem::SkippedHeadingLevel
                | Problem::EmptyContainer
                | Problem::EmptyGroupName
        )
    }) && order.iter().all(|id| seen.contains(id))
        && spoken.iter().all(|u| seen.contains(&u.id))
        && spoken.len() == lines(tree).len()
        // A disabled or hidden element is never a tab stop.
        && order
            .iter()
            .all(|&id| tree.get(id).is_ok_and(|n| !n.states().disabled && !n.states().hidden))
}

#[test]
fn any_tree_holds_the_invariants() {
    let options = PbtOptions {
        num_tests: 1000,
        is_ci: true,
        ..PbtOptions::default()
    };
    let verdict = check_property(
        0xa11c_0001,
        &options,
        |rng| Ok(gen_bytes_slice(rng, 0, 240)),
        |program| invariants(&build(program, small())),
        |value, _| (value, 0),
    );
    assert_eq!(verdict, Verdict::Pass);
}

/// Dropping any one tab stop from the right order is always reported.
#[test]
fn a_dropped_tab_stop_is_always_found() {
    let options = PbtOptions {
        num_tests: 1000,
        is_ci: true,
        ..PbtOptions::default()
    };
    let verdict = check_property(
        0xa11c_0002,
        &options,
        |rng| Ok(gen_bytes_slice(rng, 0, 240)),
        |program| {
            let tree = build(program, small());
            let order = expected_focus_order(&tree);
            (0..order.len()).all(|skip| {
                let mut short = order.clone();
                let gone = short.remove(skip);
                check(&tree, &short)
                    .iter()
                    .any(|f| f.id == Some(gone) && f.problem == Problem::MissingFromFocusOrder)
            })
        },
        |value, _| (value, 0),
    );
    assert_eq!(verdict, Verdict::Pass);
}

#[test]
fn fuzz_checker_and_reader_are_total() {
    const ITERATIONS: usize = 5_000;
    let corpus = vec![vec![1u8, 0, 0, 2, 0, 0, 3, 0, 2, 5, 0, 2]];
    let options = FuzzOptions {
        max_iterations: ITERATIONS,
        seed: 0xa11c_1001,
        max_input_len: 600,
        ..FuzzOptions::default()
    };
    let report = fuzz_target(&corpus, &options, |input, coverage| {
        coverage.record_edge(input.len());
        match std::panic::catch_unwind(|| invariants(&build(input, small()))) {
            Ok(true) => FuzzOutcome::Pass,
            Ok(false) => FuzzOutcome::Crash {
                kind: "property".into(),
                frames: vec![],
            },
            Err(_) => FuzzOutcome::Crash {
                kind: "panic".into(),
                frames: vec![],
            },
        }
    });
    assert_eq!(report.iterations, ITERATIONS);
    assert!(report.is_clean(), "{} crashes", report.crashes.len());
}

/// A tree at its default node and depth limits: no recursion, on a small
/// stack, and memory linear in the tree.
#[test]
fn a_tree_at_its_limits_is_checked_and_read() {
    let limits = Limits::default();
    let mut tree = SemanticTree::new(1, limits);
    let mut parent = tree
        .insert(None, Node::container(ContainerRole::Group))
        .unwrap();
    for _ in 2..limits.max_depth {
        parent = tree
            .insert(Some(parent), Node::container(ContainerRole::Group))
            .unwrap();
    }
    while tree.len() < limits.max_nodes as usize {
        tree.insert(Some(parent), Node::button(authored_name!("Save")))
            .unwrap();
    }
    let buttons = expected_focus_order(&tree).len();
    assert!(buttons > 9_000);
    let worker = std::thread::Builder::new()
        .stack_size(128 * 1024)
        .spawn(move || {
            let (result, stats) = measure(|| {
                let order = expected_focus_order(&tree);
                (check(&tree, &order).len(), lines(&tree).len())
            });
            (result, stats.expect("allocator installed").bytes_allocated)
        })
        .unwrap();
    let ((findings, spoken), bytes) = worker.join().unwrap();
    assert_eq!((findings, spoken), (0, buttons));
    assert!(bytes < 16 * 1024 * 1024, "{bytes} bytes");
}
