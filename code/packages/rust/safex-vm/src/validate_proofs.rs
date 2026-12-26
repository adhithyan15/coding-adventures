//! # Bounded proofs about the IR validator's foundations (`cargo kani`)
//!
//! Kani runs each harness for **every** value of its `kani::any()` inputs, up
//! to the sizes written here. It says nothing about larger ones.

use super::*;

/// **Bound: arenas of 1 to 4 nodes, up to 2 children each, any child indices
/// and any root.** The check the validator runs never panics, and an arena it
/// accepts is one tree: every child index is below its parent's (so there is no
/// cycle), and every node but the root has exactly one parent.
#[kani::proof]
#[kani::unwind(6)]
fn an_accepted_arena_is_one_tree() {
    let count: usize = kani::any();
    kani::assume(count >= 1 && count <= 4);
    let mut kids = [[NodeId(0); 2]; 4];
    let mut lengths = [0_usize; 4];
    for index in 0..4 {
        kids[index] = [NodeId(kani::any()), NodeId(kani::any())];
        lengths[index] = kani::any();
        kani::assume(lengths[index] <= 2);
    }
    let root: usize = kani::any();
    let mut slots = [None; 4];
    let parent = &mut slots[..count];
    if check_tree(parent, root, |i| &kids[i][..lengths[i]]).is_err() {
        return;
    }

    assert!(root < count && parent[root].is_none());
    let mut uses = [0_u8; 4];
    for index in 0..count {
        for child in &kids[index][..lengths[index]] {
            assert!(child.0 < index);
            uses[child.0] += 1;
        }
    }
    for index in 0..count {
        assert_eq!(uses[index], u8::from(index != root));
        assert_eq!(parent[index].is_some(), index != root);
    }
}

fn holds_scalar(ranges: &[(u32, u32)], scalar: u32) -> bool {
    ranges
        .iter()
        .any(|&(low, high)| low <= scalar && scalar <= high)
}

/// **Bound: up to 2 ranges, any `u32` ends.** No overflow or panic, and an
/// accepted table holds only scalar values, in order, apart.
#[kani::proof]
#[kani::unwind(4)]
fn canonical_ranges_are_scalars_in_order() {
    let count: usize = kani::any();
    kani::assume(count <= 2);
    let both: [(u32, u32); 2] = [(kani::any(), kani::any()), (kani::any(), kani::any())];
    let ranges = &both[..count];
    if !canonical_ranges(ranges) {
        return;
    }
    assert!(!ranges.is_empty());
    let scalar: u32 = kani::any();
    if holds_scalar(ranges, scalar) {
        assert!(char::from_u32(scalar).is_some());
    }
    if ranges.len() == 2 {
        assert!(ranges[0].1 < u32::MAX && ranges[0].1 + 1 < ranges[1].0);
    }
}

/// **Bound: none beyond the types (every `u32` range and delimiter in it).**
/// Splitting a range at a `nested` delimiter drops exactly that value. The
/// vector handling around it (`content_ranges`) is not covered.
#[kani::proof]
fn a_delimiter_leaves_a_range_and_nothing_else_does() {
    let (low, high, delimiter): (u32, u32, u32) = (kani::any(), kani::any(), kani::any());
    kani::assume(low <= delimiter && delimiter <= high);
    let (below, above) = without((low, high), delimiter);
    let value: u32 = kani::any();
    let inside = [below, above]
        .into_iter()
        .flatten()
        .any(|(a, b)| a <= value && value <= b);
    assert_eq!(inside, low <= value && value <= high && value != delimiter);
    assert!([below, above].into_iter().flatten().all(|(a, b)| a <= b));
}
