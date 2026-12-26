//! Allocation budgets, measured on the real heap.

use coding_adventures_test_bootstrap::counting_alloc::measure;
use mosaic_semantics::{
    authored_name, ActionKind, ContainerRole, Limits, NameSlot, Node, NodeId, Origin, Role,
    SemanticTree, Text, TextClasses, NAME_MAX_BYTES, TEXT_MAX_BYTES,
};

coding_adventures_test_bootstrap::install_counting_allocator!();

fn allocated<R>(work: impl FnOnce() -> R) -> u64 {
    let (value, stats) = measure(work);
    drop(std::hint::black_box(value));
    stats
        .expect("the counting allocator is installed")
        .bytes_allocated
}

#[test]
fn refusals_cost_nothing() {
    let huge_name = "a".repeat(NAME_MAX_BYTES * 1000);
    let huge_text = "a".repeat(TEXT_MAX_BYTES + 1);
    let mut tree = SemanticTree::new(1, Limits::default());
    tree.insert(None, Node::container(ContainerRole::Group))
        .unwrap();
    let cost = allocated(|| {
        assert!(NameSlot::declare("s")
            .name(&huge_name, Origin::Remote)
            .is_err());
        assert!(NameSlot::declare("s").name("\n", Origin::Remote).is_err());
        assert!(Text::untrusted(&huge_text, Origin::Remote).is_err());
        assert!(Role::parse(&huge_text).is_err());
        assert!(ActionKind::parse(&huge_text).is_err());
        assert!(tree
            .get(NodeId::from_parts(u32::MAX, u32::MAX, u32::MAX))
            .is_err());
        assert!(tree.remove(NodeId::from_parts(1, 9, 9)).is_err());
    });
    assert_eq!(cost, 0);
}

#[test]
fn a_hundred_button_screen_stays_within_budget() {
    const BUDGET: u64 = 256 * 1024;
    let cost = allocated(|| {
        let mut tree = SemanticTree::new(1, Limits::default());
        let root = tree
            .insert(None, Node::container(ContainerRole::Group))
            .unwrap();
        for _ in 0..100 {
            tree.insert(Some(root), Node::button(authored_name!("Save")))
                .unwrap();
        }
        for id in tree.preorder() {
            tree.agent_view(id, TextClasses::default()).unwrap();
        }
        tree
    });
    assert!(cost > 0 && cost < BUDGET, "allocated {cost} bytes");
}
