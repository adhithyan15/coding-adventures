//! The bounds of `Column`, `Row` and `Group` (UI97 brick 5), at each cap and
//! one over it. A refusal is a typed error and keeps nothing.

use mosaic_kit::{
    Children, ContainerError, Extent, Nested, CONTAINER_MAX_CHILDREN, NODE_MAX_LEVELS,
    NODE_MAX_NODES,
};

/// A kit node reduced to what the bounds look at, and a mark to follow order.
#[derive(Clone, Debug, PartialEq)]
struct Node(Extent, u32);

impl Nested for Node {
    fn extent(&self) -> Extent {
        self.0
    }
}

fn leaf(mark: u32) -> Node {
    Node(Extent::LEAF, mark)
}

fn holding(items: impl IntoIterator<Item = Node>) -> Result<Node, ContainerError> {
    Children::new(items).map(|children| Node(children.extent(), 0))
}

#[test]
fn the_order_given_is_the_order_kept() {
    let children = Children::new((0..10).map(leaf)).unwrap();
    let marks: Vec<u32> = children.as_slice().iter().map(|n| n.1).collect();
    assert_eq!(marks, (0..10).collect::<Vec<_>>());
    assert_eq!(children.clone().into_vec(), children.as_slice());
    assert_eq!(
        (children.extent().levels(), children.extent().nodes()),
        (2, 11)
    );
}

/// An empty container is one level and one node, like a leaf. It is allowed
/// here; the checker is what reports it.
#[test]
fn an_empty_list_is_taken() {
    let children = Children::<Node>::new([]).unwrap();
    assert_eq!(children.extent(), Extent::LEAF);
}

#[test]
fn the_child_cap_is_exact_and_an_endless_source_stops() {
    let at = Children::new((0..CONTAINER_MAX_CHILDREN as u32).map(leaf)).unwrap();
    assert_eq!(at.as_slice().len(), CONTAINER_MAX_CHILDREN);
    let over = ContainerError::TooManyChildren {
        limit: CONTAINER_MAX_CHILDREN,
    };
    let one_over = (0..=CONTAINER_MAX_CHILDREN as u32).map(leaf);
    assert_eq!(Children::new(one_over), Err(over));
    let mut taken = 0;
    let endless = std::iter::repeat_with(|| {
        taken += 1;
        leaf(0)
    });
    assert_eq!(Children::new(endless), Err(over));
    assert_eq!(taken, CONTAINER_MAX_CHILDREN + 1);
}

#[test]
fn the_deepest_node_is_built_and_one_level_more_is_refused() {
    let mut node = leaf(0);
    for _ in 1..NODE_MAX_LEVELS {
        node = holding([node]).unwrap();
    }
    assert_eq!(node.0.levels(), NODE_MAX_LEVELS);
    // Depth is that of the deepest child, wherever it stands.
    let refused = holding([leaf(1), node, leaf(2)]);
    assert_eq!(
        refused,
        Err(ContainerError::TooDeep {
            limit: NODE_MAX_LEVELS
        })
    );
}

/// Cloning a subtree many times over is how a small program makes a huge
/// value. The node cap stops it.
#[test]
fn the_node_cap_is_exact() {
    // 1,000 nodes: a container of 999 leaves.
    let block = holding((0..999).map(leaf)).unwrap();
    assert_eq!(block.0.nodes(), 1_000);
    // Nine blocks and 998 leaves, and the container itself: 9,999.
    let fill =
        |leaves: u32| holding(std::iter::repeat_n(block.clone(), 9).chain((0..leaves).map(leaf)));
    assert_eq!(fill(998).unwrap().0.nodes(), NODE_MAX_NODES);
    assert_eq!(
        fill(999),
        Err(ContainerError::TooManyNodes {
            limit: NODE_MAX_NODES
        })
    );
}

#[test]
fn every_error_says_its_limit() {
    let said = [
        ContainerError::TooManyChildren { limit: 7 },
        ContainerError::TooDeep { limit: 8 },
        ContainerError::TooManyNodes { limit: 9 },
    ]
    .map(|e| e.to_string());
    assert_eq!(
        said,
        [
            "more than 7 children",
            "nested deeper than 8 levels",
            "more than 9 nodes"
        ]
    );
}
