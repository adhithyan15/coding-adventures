//! Fuzzing the ways untrusted bytes get in: the name and text constructors,
//! the role and action parsers, ids, and a small program of tree edits.
//! Inputs are never printed.

use coding_adventures_test_bootstrap::fuzz::{fuzz_target, FuzzOptions, FuzzOutcome};
use mosaic_semantics::{
    ActionKind, Limits, Name, NameSlot, Node, NodeId, Origin, Relation, Role, SemanticTree, Text,
    TextClasses, Value, NAME_MAX_BYTES,
};

const ITERATIONS: usize = 20_000;

fn campaign(seed: u64, corpus: &[&[u8]], target: impl Fn(&[u8])) {
    let corpus: Vec<Vec<u8>> = corpus.iter().map(|s| s.to_vec()).collect();
    let options = FuzzOptions {
        max_iterations: ITERATIONS,
        seed,
        max_input_len: 4096,
        ..FuzzOptions::default()
    };
    let report = fuzz_target(&corpus, &options, |input, coverage| {
        coverage.record_edge(input.len().min(2000));
        coverage.record_edge(2001 + usize::from(input.first().copied().unwrap_or(0)));
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| target(input))) {
            Ok(()) => FuzzOutcome::Pass,
            Err(_) => FuzzOutcome::Crash {
                kind: "panic".into(),
                frames: vec![],
            },
        }
    });
    assert_eq!(report.iterations, ITERATIONS);
    assert!(
        report.is_clean(),
        "{} crashes, {} timeouts",
        report.crashes.len(),
        report.timeouts
    );
}

#[test]
fn fuzz_constructors_and_parsers() {
    campaign(
        0x5e4a_1001,
        &[
            b"Save",
            b"button",
            b"set-value",
            b" \xe2\x80\x8b ",
            b"a\nb\xe2\x80\xae",
        ],
        |input| {
            let text = String::from_utf8_lossy(input);
            for origin in [Origin::User, Origin::Remote] {
                if let Ok(name) = NameSlot::declare("s").name(&text, origin) {
                    let held = name.text().map_or("", |t| t.as_str());
                    assert!(!held.trim().is_empty() && held.len() <= NAME_MAX_BYTES);
                    assert!(!held.chars().any(char::is_control));
                }
                assert!(Text::untrusted(&text, origin).is_ok_and(|t| t.as_str() == text));
            }
            assert!(Role::parse(&text).map_or(true, |r| r.as_str() == text));
            assert!(ActionKind::parse(&text).map_or(true, |a| a.as_str() == text));
        },
    );
}

#[test]
fn fuzz_tree_edits_are_total() {
    campaign(
        0x5e4a_1002,
        &[
            &[0, 0, 0, 0, 0, 0, 0, 1, 1, 6, 1, 0, 2, 1, 0, 3, 1, 1],
            &[0, 0, 0, 7, 0, 0, 4, 1, 2, 5, 2, 1, 1, 0, 0],
        ],
        |input| {
            let mut tree = SemanticTree::new(
                1,
                Limits {
                    max_nodes: 32,
                    max_depth: 5,
                    max_text_bytes: 256,
                    max_relations: 2,
                    max_secret_bytes: 16,
                },
            );
            for step in input.as_chunks::<3>().0 {
                // Ids are forged from the input, so most are wrong.
                let claim = |b: u8| {
                    NodeId::from_parts(
                        u32::from(!b.is_multiple_of(7)),
                        u32::from(b % 40),
                        u32::from(b / 40),
                    )
                };
                let (a, b) = (claim(step[1]), claim(step[2]));
                let name = if step[2] & 1 == 0 {
                    Name::labelled_by(b)
                } else {
                    mosaic_semantics::authored_name!("n")
                };
                let _ = match step[0] % 9 {
                    0 => {
                        let parent = tree.root().map(|_| a);
                        tree.insert(parent, Node::button(name)).map(|_| ())
                    }
                    1 => tree.remove(a),
                    2 => tree.replace(a, Node::button(name)).map(|_| ()),
                    3 => tree.relate(a, Relation::Controls, b),
                    4 => tree.relate(a, Relation::OwnedBy, b),
                    5 => tree.set_value(
                        a,
                        Text::untrusted(&"v".repeat(usize::from(step[2])), Origin::User)
                            .ok()
                            .map(Value::Text),
                    ),
                    6 => tree.resolve_name(a).map(|_| ()),
                    7 => tree.rename(a, name).map(|_| ()),
                    _ => tree.agent_view(a, TextClasses::default()).map(|_| ()),
                };
                assert!(tree.len() <= 32 && tree.text_bytes() <= 256);
            }
            assert_eq!(tree.preorder().len(), tree.len());
            let _ = tree.dangling();
        },
    );
}
