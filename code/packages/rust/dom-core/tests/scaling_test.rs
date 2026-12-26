//! # Cost grows linearly with size (CWE-400, CWE-407)
//!
//! A tree's size comes from its input, so an operation that is quadratic in
//! the number of nodes is a denial of service even though it never crashes.
//! These tests compare each operation's cost at size `n` and at `8n`:
//!
//! | growth | cost ratio for 8× the input |
//! |---|---|
//! | linear | about 8 |
//! | `n log n` | about 10 |
//! | quadratic | about 64 |
//!
//! The bound, [`BOUND`], is 32: four times the linear ratio, so cache misses
//! and a busy CI host have room, and half the quadratic one. It is a *ratio*,
//! not a time limit (the #21869 convention), so a slow machine does not fail.
//!
//! What it cannot see: a quadratic term small enough to stay under the linear
//! one at these sizes. This is `tested` evidence, not a proof of complexity.
//! The crate has no place to hang a step counter without instrumenting the
//! operations themselves (the costs in question are memory moves), so the
//! tests measure time.
//!
//! The tests live in their own file so that no other test runs beside them
//! (Cargo runs one test binary at a time), and [`ONE_AT_A_TIME`] keeps them
//! from running beside each other.

use std::hint::black_box;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use dom_core::Node;

/// The largest accepted `cost(8n) / cost(n)`.
const BOUND: f64 = 32.0;

/// The smallest time the eight small runs are taken to have cost. Below this,
/// timer jitter and interrupts dominate, and dividing by them would invent
/// growth.
const FLOOR: Duration = Duration::from_millis(2);

static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

fn alone() -> MutexGuard<'static, ()> {
    // A failed test poisons the lock; the next one can still run.
    ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `cost(8n) / cost(n)`, each cost the fastest of five rounds.
///
/// The small cost is not timed as one short run. It is timed as eight runs of
/// size `n` back to back, which handle as many items as one run of size `8n`,
/// and divided by eight. Both measurements then last about as long for linear
/// code. That matters on a busy host: a run shorter than a scheduler time
/// slice can finish uninterrupted while a run eight times longer cannot, which
/// inflates the ratio of perfectly linear code. The two also alternate, so a
/// slow spell hits both.
fn growth_ratio(n: usize, mut work: impl FnMut(usize)) -> f64 {
    let mut time = |size: usize, runs: usize| {
        let start = Instant::now();
        for _ in 0..runs {
            work(size);
        }
        start.elapsed()
    };
    let ratio = |eight_small: Duration, large: Duration| {
        8.0 * large.as_secs_f64() / eight_small.max(FLOOR).as_secs_f64()
    };
    let (mut eight_small, mut large) = (Duration::MAX, Duration::MAX);
    for round in 1..=5 {
        eight_small = eight_small.min(time(n, 8));
        large = large.min(time(8 * n, 1));
        // Far over the bound twice running: stop, so that badly quadratic
        // code fails with a number instead of looking like a hung test.
        if round == 2 && ratio(eight_small, large) > 4.0 * BOUND {
            break;
        }
    }
    ratio(eight_small, large)
}

/// Clone, compare and drop: the three whole-tree operations.
fn clone_compare_drop(tree: Node) {
    let copy = tree.clone();
    assert!(copy == tree);
    drop(black_box((tree, copy)));
}

/// `<div><div>…x…</div></div>`, `depth` elements deep.
fn chain(depth: usize) -> Node {
    let mut node = Node::text("x");
    for _ in 0..depth {
        let mut parent = Node::element("div", vec![]);
        parent.children_mut().unwrap().push(node);
        node = parent;
    }
    node
}

/// `<ul>` holding `n` of `<li>x</li>` and then `n` text nodes. Width is where
/// a worklist that inserts at the wrong end, or a copy that rescans its
/// siblings, turns quadratic.
fn wide(n: usize) -> Node {
    let mut list = Node::element("ul", vec![]);
    let children = list.children_mut().unwrap();
    for _ in 0..n {
        let mut item = Node::element("li", vec![]);
        item.children_mut().unwrap().push(Node::text("x"));
        children.push(item);
    }
    children.extend((0..n).map(|_| Node::text("y")));
    list
}

#[test]
fn work_grows_linearly_with_size() {
    let _alone = alone();
    // Depth. Building and dropping a chain needs no deep stack, because the
    // operations under test are iterative (see `deep_tree_test.rs`).
    let ratio = growth_ratio(4_000, |depth| clone_compare_drop(chain(depth)));
    assert!(ratio < BOUND, "8x the depth took {ratio:.1}x the time");
}

#[test]
fn wide_work_grows_linearly() {
    let _alone = alone();
    let ratio = growth_ratio(2_000, |n| clone_compare_drop(wide(n)));
    assert!(ratio < BOUND, "8x the width took {ratio:.1}x the time");
}

#[test]
fn growth_ratio_rejects_quadratic_work() {
    // Negative control for the two tests above: work that really is quadratic
    // must land over the bound. Inserting every item at the *front* of a
    // vector moves all the earlier ones each time, which is the shape of the
    // mistake a worklist can make. The cost is in the memory moves, so it is
    // much the same with and without optimisation.
    let _alone = alone();
    let ratio = growth_ratio(2_000, |n| {
        let mut items = Vec::new();
        for item in 0..n {
            items.insert(0, black_box(item));
        }
        black_box(items);
    });
    assert!(ratio >= BOUND, "quadratic work measured only {ratio:.1}x");
}
