#![allow(clippy::result_large_err)] // The public `LayoutResolveError` is what these tests examine.
//! # Composition budget (#22272, UI34 §5.1.1)
//!
//! The parser caps one file's nesting; these tests attack what inlining
//! *composes* from many legal files, through the public API only.
//!
//! | CWE      | attack                                        | test                         |
//! |----------|-----------------------------------------------|------------------------------|
//! | CWE-674  | unbounded recursion: a chain nests 8,040 deep | `the_issue_chain_*`, `depth_*` |
//! | CWE-400  | exponential expansion: each mounts next twice | `the_issue_diamond_*`, `nodes_*` |
//! | CWE-770  | allocation without limits: many components    | `components_*`               |
//! | CWE-1050 | excessive work per input byte                 | the property test's bounds   |
//!
//! Every limit is tested at its exact boundary (the limit passes, one more
//! fails), so an off-by-one in either direction fails a test. The property
//! test compares the resolver against an independent model of composition
//! over pseudo-random component graphs, cycles included.
//!
//! Deep cases run on a thread with a 1 MB stack, the Windows main-thread
//! default, in this unoptimised test build where frames are largest. A
//! stack overflow aborts the whole test binary, so these tests fail loudly
//! if the depth limit stops protecting the stack.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use mosaic_package_resolver::{
    BudgetExceeded, BudgetLimit, LayoutPackageResolver, LayoutResolveError, ResolveBudget,
};
use moslayout_compiler::{LayoutDef, LayoutNode};
use tempfile::TempDir;

const PKG: &str = "mosaic-pkg-deep";
const ONE_MEGABYTE: usize = 1 << 20;

// =====================================================================
// Building packages
// =====================================================================

/// One component of a generated package: `nest` nested `Column`s, the
/// innermost holding a `Text` leaf followed by one mount per entry of
/// `mounts` (indices of other components).
#[derive(Clone, Debug)]
struct Spec {
    nest: usize,
    mounts: Vec<usize>,
}

fn name(i: usize) -> String {
    format!("C{i}")
}

/// The `.mll` source for component `i`.
fn layout_source(i: usize, spec: &Spec) -> String {
    let mut inner = String::from("Text ( content: \"leaf\" ) ");
    for m in &spec.mounts {
        inner.push_str(&name(*m));
        inner.push(' ');
    }
    let nest = spec.nest.max(1);
    format!(
        "layout {} {{ {}{inner}{} }}",
        name(i),
        "Column { ".repeat(nest),
        "} ".repeat(nest)
    )
}

/// Write package `PKG` holding `specs` into `root`.
fn write_package(root: &Path, specs: &[Spec]) {
    let pkg = root.join(PKG);
    fs::create_dir_all(pkg.join("src")).unwrap();
    let exports = (0..specs.len())
        .map(|i| format!("\"{}\"", name(i)))
        .collect::<Vec<_>>()
        .join(", ");
    fs::write(
        pkg.join("mosaic-package.toml"),
        format!(
            "[package]\nname = \"{PKG}\"\nversion = \"0.1.0\"\ndescription = \"t\"\n\
             license = \"MIT\"\n\n[components]\nexports = [{exports}]\n\n\
             [dependencies]\n\n[kernel]\nversion = \"1\"\n"
        ),
    )
    .unwrap();
    for (i, spec) in specs.iter().enumerate() {
        let src = pkg.join("src");
        fs::write(
            src.join(format!("{}.mil", name(i))),
            format!("component {} {{ }}", name(i)),
        )
        .unwrap();
        fs::write(src.join(format!("{}.mll", name(i))), layout_source(i, spec)).unwrap();
    }
}

/// A consumer layout that mounts `C0`.
fn consumer() -> LayoutDef {
    let ast = moslayout_compiler::parse_layout(&format!("layout Demo {{ pkg::{PKG}::C0 {{ }} }}"))
        .expect("consumer parses");
    moslayout_compiler::analyze(&ast).expect("consumer analyzes")
}

/// Resolve `C0` of `specs` under `budget`, on a 1 MB stack. Returns the
/// result and, on success, the output tree's depth and node count.
fn resolve(specs: &[Spec], budget: ResolveBudget) -> Result<(usize, usize), LayoutResolveError> {
    let tmp = TempDir::new().unwrap();
    write_package(tmp.path(), specs);
    let root = tmp.path().to_path_buf();
    std::thread::Builder::new()
        .stack_size(ONE_MEGABYTE)
        .spawn(move || {
            let mut layout = consumer();
            LayoutPackageResolver::new(vec![root])
                .with_budget(budget)
                .resolve(&mut layout)
                .map(|()| (depth(&layout.root), count(&layout.root)))
        })
        .unwrap()
        .join()
        .expect("resolution must not panic")
}

/// Depth of a tree; the root is 1. Iterative, so measuring a deep tree
/// cannot itself overflow the stack.
fn depth(root: &LayoutNode) -> usize {
    let mut deepest = 0;
    let mut stack = vec![(root, 1)];
    while let Some((node, d)) = stack.pop() {
        deepest = deepest.max(d);
        stack.extend(node.children.iter().map(|c| (c, d + 1)));
    }
    deepest
}

fn count(root: &LayoutNode) -> usize {
    let mut n = 0;
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        n += 1;
        stack.extend(node.children.iter());
    }
    n
}

fn budget(max_depth: usize, max_nodes: usize, max_components: usize) -> ResolveBudget {
    ResolveBudget {
        max_depth,
        max_nodes,
        max_components,
    }
}

fn exceeded(result: Result<(usize, usize), LayoutResolveError>) -> BudgetExceeded {
    match result {
        Err(LayoutResolveError::BudgetExceeded(e)) => *e,
        other => panic!("expected BudgetExceeded, got {other:?}"),
    }
}

/// A chain `C0 → C1 → … → C(n-1)`, each nesting `nest` columns.
fn chain(n: usize, nest: usize) -> Vec<Spec> {
    (0..n)
        .map(|i| Spec {
            nest,
            mounts: if i + 1 < n { vec![i + 1] } else { vec![] },
        })
        .collect()
}

/// `C0 … C(n-1)`, each mounting the next twice.
fn diamond(n: usize) -> Vec<Spec> {
    (0..n)
        .map(|i| Spec {
            nest: 1,
            mounts: if i + 1 < n {
                vec![i + 1, i + 1]
            } else {
                vec![]
            },
        })
        .collect()
}

// =====================================================================
// An independent model of composition
// =====================================================================

/// What composing `C0` of `specs` produces, computed from the specs alone,
/// never by running the resolver. `None` when the mount graph reachable from
/// C0 has a cycle.
#[derive(Debug, PartialEq)]
struct Model {
    depth: usize,
    nodes: u128,
    components: usize,
}

/// Height and node count of component `i` (memoised), or `None` on a cycle.
///
/// Component `i` lowers to `nest` columns, the innermost holding a `Text`
/// leaf and its mounts; a mount is replaced by the mounted component's root.
///
/// ```text
/// height(i) = nest + max(1, height(m) for m in mounts)
/// nodes(i)  = nest + 1 + Σ nodes(m)
/// ```
fn model(specs: &[Spec]) -> Option<Model> {
    fn walk(
        i: usize,
        specs: &[Spec],
        on_path: &mut HashSet<usize>,
        memo: &mut HashMap<usize, (usize, u128)>,
    ) -> Option<(usize, u128)> {
        if let Some(done) = memo.get(&i) {
            return Some(*done);
        }
        if !on_path.insert(i) {
            return None;
        }
        let nest = specs[i].nest.max(1);
        let mut tallest = 1;
        let mut nodes = nest as u128 + 1;
        for m in &specs[i].mounts {
            let (h, n) = walk(*m, specs, on_path, memo)?;
            tallest = tallest.max(h);
            nodes = nodes.saturating_add(n);
        }
        on_path.remove(&i);
        memo.insert(i, (nest + tallest, nodes));
        Some((nest + tallest, nodes))
    }
    let mut memo = HashMap::new();
    let (depth, nodes) = walk(0, specs, &mut HashSet::new(), &mut memo)?;
    Some(Model {
        depth,
        nodes,
        components: memo.len(),
    })
}

#[test]
fn the_model_agrees_with_the_resolver_on_small_known_shapes() {
    // The model is the oracle of the property test, so check it first
    // against shapes whose answers are known by hand.
    assert_eq!(
        model(&chain(1, 1)),
        Some(Model {
            depth: 2,
            nodes: 2,
            components: 1
        }),
        "Column {{ Text }}"
    );
    assert_eq!(
        model(&diamond(3)),
        Some(Model {
            depth: 4,
            nodes: 2 + 2 * (2 + 2 * 2),
            components: 3
        })
    );
    assert_eq!(
        model(&[Spec {
            nest: 1,
            mounts: vec![0]
        }]),
        None,
        "self-mount"
    );
    for specs in [chain(5, 3), diamond(6), chain(1, 7)] {
        let m = model(&specs).unwrap();
        assert_eq!(
            resolve(&specs, ResolveBudget::DEFAULT).unwrap(),
            (m.depth, m.nodes as usize),
            "{specs:?}"
        );
    }
}

// =====================================================================
// The issue's shapes
// =====================================================================

/// 201 components × 40 nested columns composed to ~8,040 levels and
/// aborted the compiler with a stack overflow.
#[test]
fn the_issue_chain_is_refused_instead_of_overflowing_the_stack() {
    let max = ResolveBudget::DEFAULT.max_depth;
    let error = exceeded(resolve(&chain(201, 40), ResolveBudget::DEFAULT));
    assert_eq!(error.limit, BudgetLimit::Depth);
    assert_eq!(error.max, max);
    // Component k spans depths 40k+1 ..= 40k+40, so depth `max + 1` falls
    // inside component `max / 40`: the chain is C0 ..= C(max / 40).
    let chain_names: Vec<String> = error.mount_chain.iter().map(|(_, c)| c.clone()).collect();
    let expected: Vec<String> = (0..=max / 40).map(name).collect();
    assert_eq!(chain_names, expected);
    assert!(error.mount_chain.iter().all(|(p, _)| p == PKG));
}

/// Each component mounting the next twice doubles the output per level:
/// 2^(n+1) − 1 nodes, which exhausted memory at n ≈ 30.
#[test]
fn the_issue_diamond_is_refused_after_the_node_budget() {
    let small = budget(64, 2_000, 1_024);
    let error = exceeded(resolve(&diamond(30), small));
    assert_eq!(error.limit, BudgetLimit::Nodes);
    assert_eq!(error.max, 2_000);
}

// =====================================================================
// Each limit at its exact boundary
// =====================================================================

#[test]
fn depth_is_allowed_up_to_the_limit_and_refused_one_past_it() {
    for (n, nest) in [(4, 1), (3, 5), (2, 9)] {
        let specs = chain(n, nest);
        let exact = model(&specs).unwrap().depth;
        assert_eq!(
            resolve(&specs, budget(exact, 100_000, 1_024)).unwrap().0,
            exact
        );
        let error = exceeded(resolve(&specs, budget(exact - 1, 100_000, 1_024)));
        assert_eq!((error.limit, error.max), (BudgetLimit::Depth, exact - 1));
    }
}

#[test]
fn nodes_are_allowed_up_to_the_limit_and_refused_one_past_it() {
    for specs in [diamond(6), chain(4, 3)] {
        let exact = model(&specs).unwrap().nodes as usize;
        assert_eq!(resolve(&specs, budget(128, exact, 1_024)).unwrap().1, exact);
        let error = exceeded(resolve(&specs, budget(128, exact - 1, 1_024)));
        assert_eq!((error.limit, error.max), (BudgetLimit::Nodes, exact - 1));
    }
}

/// One counter shared by both walks: if the binding check and the inlining
/// walk each counted the same component, a budget of exactly `n` would fail.
#[test]
fn components_are_counted_once_across_both_walks() {
    for n in [1, 2, 7] {
        assert!(
            resolve(&chain(n, 1), budget(128, 100_000, n)).is_ok(),
            "n = {n}"
        );
        let error = exceeded(resolve(&chain(n + 1, 1), budget(128, 100_000, n)));
        assert_eq!((error.limit, error.max), (BudgetLimit::Components, n));
    }
    // A component mounted many times is still one component.
    assert!(resolve(&diamond(5), budget(128, 100_000, 5)).is_ok());
}

/// The defaults sit far above every real app (TaskApp: depth 20, 435 nodes)
/// and the deepest legal composition fits a 1 MB stack.
#[test]
fn default_depth_fits_a_one_megabyte_stack() {
    let max = ResolveBudget::DEFAULT.max_depth;
    // `chain(n, 1)` has depth n + 1.
    assert_eq!(
        resolve(&chain(max - 1, 1), ResolveBudget::DEFAULT)
            .unwrap()
            .0,
        max
    );
    let error = exceeded(resolve(&chain(max, 1), ResolveBudget::DEFAULT));
    assert_eq!(error.limit, BudgetLimit::Depth);
}

/// A too-deep consumer layout with no package references at all is refused
/// too, and the diagnostic says the consumer's own layout is at fault.
#[test]
fn the_consumers_own_layout_is_held_to_the_depth_limit() {
    let mut root = LayoutNode {
        tag: "Text".to_string(),
        part_name: None,
        props: Vec::new(),
        children: Vec::new(),
    };
    for _ in 0..9 {
        root = LayoutNode {
            tag: "Column".to_string(),
            part_name: None,
            props: Vec::new(),
            children: vec![root],
        };
    }
    let mut layout = LayoutDef {
        component_name: "Demo".to_string(),
        root,
    };
    let resolver = LayoutPackageResolver::new(Vec::new()).with_budget(budget(9, 100, 1));
    let error = match resolver.resolve(&mut layout) {
        Err(LayoutResolveError::BudgetExceeded(e)) => e,
        other => panic!("expected BudgetExceeded, got {other:?}"),
    };
    assert_eq!(error.limit, BudgetLimit::Depth);
    assert!(error.mount_chain.is_empty());
    assert!(
        error.to_string().contains("consumer's own layout"),
        "{error}"
    );
}

/// A budget failure is fatal and wins over the binding errors the check
/// would otherwise collect: continuing would mean the work the budget
/// exists to prevent.
#[test]
fn a_budget_failure_is_reported_bare_not_inside_multiple() {
    let error = resolve(&chain(201, 40), ResolveBudget::DEFAULT).unwrap_err();
    assert!(
        matches!(error, LayoutResolveError::BudgetExceeded(_)),
        "{error:?}"
    );
}

#[test]
fn the_diagnostic_is_bounded_however_long_the_chain() {
    let error = exceeded(resolve(&chain(200, 1), budget(150, 100_000, 1_024)));
    assert!(error.mount_chain.len() > 100, "{}", error.mount_chain.len());
    let text = error.to_string();
    assert!(text.contains("more …"), "{text}");
    assert!(text.len() < 1_000, "{} bytes", text.len());
    assert!(!text.contains('\n'));
    assert!(text.contains("pkg::mosaic-pkg-deep::C0 > "), "{text}");
}

// =====================================================================
// Property test: the resolver agrees with the model on random graphs
// =====================================================================

/// xorshift64*: deterministic, so a failure reproduces from its seed, and
/// no ambient randomness is needed.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

/// A random component graph: 1–10 components, 1–6 columns each, up to 3
/// mounts each. Mostly forward mounts (a DAG), sometimes backward (a cycle).
fn random_specs(rng: &mut Rng) -> Vec<Spec> {
    let n = 1 + rng.below(10);
    (0..n)
        .map(|i| {
            let mounts = (0..rng.below(4))
                .filter_map(|_| {
                    if rng.below(10) == 0 {
                        Some(rng.below(n)) // anywhere: may close a cycle
                    } else if i + 1 < n {
                        Some(i + 1 + rng.below(n - i - 1))
                    } else {
                        None
                    }
                })
                .collect();
            Spec {
                nest: 1 + rng.below(6),
                mounts,
            }
        })
        .collect()
}

#[test]
fn the_resolver_agrees_with_the_model_on_random_graphs() {
    let limits = budget(16, 120, 5);
    eprintln!("property limits {limits:?}");
    let (mut ok, mut over, mut cycles) = (0, 0, 0);
    for seed in 1..=200u64 {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let specs = random_specs(&mut rng);
        let result = resolve(&specs, limits);
        match model(&specs) {
            None => {
                // A cycle: either the cycle is found or a limit is reached
                // first. Never success, never a crash.
                cycles += 1;
                assert!(
                    matches!(
                        result,
                        Err(LayoutResolveError::CircularPackageReference { .. })
                            | Err(LayoutResolveError::BudgetExceeded(_))
                    ),
                    "seed {seed}: {specs:?} -> {result:?}"
                );
            }
            Some(m) => {
                let fits = m.depth <= limits.max_depth
                    && m.nodes <= limits.max_nodes as u128
                    && m.components <= limits.max_components;
                if fits {
                    ok += 1;
                    assert_eq!(
                        result.as_ref().ok(),
                        Some(&(m.depth, m.nodes as usize)),
                        "seed {seed}: {specs:?}"
                    );
                } else {
                    over += 1;
                    let error = exceeded(result);
                    // The limit named must really be exceeded by the model.
                    let really = match error.limit {
                        BudgetLimit::Depth => m.depth > limits.max_depth,
                        BudgetLimit::Nodes => m.nodes > limits.max_nodes as u128,
                        BudgetLimit::Components => m.components > limits.max_components,
                    };
                    assert!(
                        really,
                        "seed {seed}: {:?} named but model is {m:?}",
                        error.limit
                    );
                }
            }
        }
    }
    // The generator must exercise every outcome, or the test proves little.
    eprintln!("property outcomes: ok {ok}, over {over}, cycles {cycles}");
    assert!(
        ok >= 20 && over >= 20 && cycles >= 5,
        "ok {ok}, over {over}, cycles {cycles}"
    );
}
