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

use std::collections::HashSet;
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

/// One component of a generated package.
///
/// ```text
/// forward  nest  layout of Ci
/// ───────  ────  ─────────────────────────────────────────────────────
/// None     n≥1   Column^n { Text×width  C(m)… slot: children }
/// Some(t)  n≥1   C(t) { Column^n { Text×width  C(m)… slot: children } }
/// Some(t)  0     C(t)                     (an alias: no layout of its own)
/// ```
///
/// A forwarding component passes its own content to `C(t)` as children, so
/// `C(t)`'s mount receives it, and with it whatever children `Ci` was given:
/// the shape of a `Card` built on a `Surface`. A chain of them nests every
/// link's content inside the next one's, all at the single output node the
/// chain's root replaces (#22272 review, finding 1).
#[derive(Clone, Debug)]
struct Spec {
    nest: usize,
    mounts: Vec<usize>,
    width: usize,
    forward: Option<usize>,
}

impl Spec {
    /// `Column^nest { Text  C(m)…  slot: children }`.
    fn plain(nest: usize, mounts: Vec<usize>) -> Self {
        Self {
            nest,
            mounts,
            width: 1,
            forward: None,
        }
    }

    /// An alias has no content and therefore no child mount.
    fn is_alias(&self) -> bool {
        self.forward.is_some() && self.nest == 0
    }
}

fn name(i: usize) -> String {
    format!("C{i}")
}

/// The `.mll` source for component `i`.
fn layout_source(i: usize, spec: &Spec) -> String {
    if let (Some(target), true) = (spec.forward, spec.is_alias()) {
        return format!("layout {} {{ {} }}", name(i), name(target));
    }
    let mut inner = "Text ( content: \"leaf\" ) ".repeat(spec.width.max(1));
    for m in &spec.mounts {
        inner.push_str(&name(*m));
        inner.push(' ');
    }
    inner.push_str("slot: children ");
    let nest = spec.nest.max(1);
    let content = format!("{}{inner}{}", "Column { ".repeat(nest), "} ".repeat(nest));
    match spec.forward {
        Some(target) => format!("layout {} {{ {} {{ {content}}} }}", name(i), name(target)),
        None => format!("layout {} {{ {content}}}", name(i)),
    }
}

/// The `.mil` source for component `i`: a child-mount slot unless it is an
/// alias, which mounts nothing.
fn interface_source(i: usize, spec: &Spec) -> String {
    if spec.is_alias() {
        format!("component {} {{ }}", name(i))
    } else {
        format!("component {} {{ slot children : list<node> ; }}", name(i))
    }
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
            interface_source(i, spec),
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
        ..ResolveBudget::DEFAULT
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
        .map(|i| Spec::plain(nest, if i + 1 < n { vec![i + 1] } else { vec![] }))
        .collect()
}

/// `C0 … C(n-1)`, each mounting the next twice.
fn diamond(n: usize) -> Vec<Spec> {
    (0..n)
        .map(|i| {
            Spec::plain(
                1,
                if i + 1 < n {
                    vec![i + 1, i + 1]
                } else {
                    vec![]
                },
            )
        })
        .collect()
}

// =====================================================================
// An independent model of composition
// =====================================================================

/// What composing `C0` of `specs` produces, computed from the specs alone,
/// never by running the resolver.
#[derive(Debug, PartialEq)]
struct Model {
    /// Depth of the output tree; the root is 1.
    depth: usize,
    nodes: u128,
    /// Components reachable from `C0` through mounts and forwards.
    components: usize,
    /// The longest chain of components inlined one inside another: how
    /// many are in flight at the deepest point of the expansion. A chain of
    /// aliases is long while adding no depth at all.
    chain: usize,
}

/// Why the model built no tree.
#[derive(Debug, PartialEq)]
enum Unbuilt {
    /// The mount graph reachable from `C0` has a cycle.
    Cycle,
    /// No cycle in the graph, but a component is expanded inside its own
    /// expansion: content forwarded into `C(t)` mounts `C(t)` again. That
    /// is finite, yet the resolver refuses it as a cycle (#22348); the
    /// property test holds it to "refused, never a crash" until then.
    Reentered,
    /// Larger than [`MODEL_CAP`] nodes: certainly past every test budget.
    Huge,
}

/// The model stops expanding here. Every budget the tests use is far below.
const MODEL_CAP: u128 = 1_000_000;

/// The model's own tree: it shares nothing with `LayoutNode`.
#[derive(Clone, Debug)]
enum M {
    Column(Vec<M>),
    Text,
    /// `slot: children`
    Mount,
    /// `C(i) { children }`
    Call(usize, Vec<M>),
}

/// The tree [`layout_source`] writes for `spec`.
fn model_tree(spec: &Spec) -> M {
    if let (Some(target), true) = (spec.forward, spec.is_alias()) {
        return M::Call(target, Vec::new());
    }
    let mut inner: Vec<M> = (0..spec.width.max(1)).map(|_| M::Text).collect();
    inner.extend(spec.mounts.iter().map(|m| M::Call(*m, Vec::new())));
    inner.push(M::Mount);
    let mut tree = M::Column(inner);
    for _ in 1..spec.nest.max(1) {
        tree = M::Column(vec![tree]);
    }
    match spec.forward {
        Some(target) => M::Call(target, vec![tree]),
        None => tree,
    }
}

/// Replace the first `Mount` in pre-order among `children` (and below)
/// with `with`. Returns whether there was one.
fn model_splice(children: &mut Vec<M>, with: &mut Option<Vec<M>>) -> bool {
    let mut index = 0;
    while index < children.len() {
        if matches!(children[index], M::Mount) {
            let replacement = with.take().unwrap_or_default();
            children.splice(index..=index, replacement);
            return true;
        }
        if let M::Column(inner) | M::Call(_, inner) = &mut children[index] {
            if model_splice(inner, with) {
                return true;
            }
        }
        index += 1;
    }
    false
}

/// Expand `node`, returning the height of what it becomes. `in_flight`
/// holds the components being expanded around it, outermost first.
fn model_expand(
    node: M,
    specs: &[Spec],
    in_flight: &mut Vec<usize>,
    totals: &mut Model,
) -> Result<usize, Unbuilt> {
    match node {
        M::Text => {
            totals.nodes += 1;
            Ok(1)
        }
        M::Column(children) => {
            totals.nodes += 1;
            if totals.nodes > MODEL_CAP {
                return Err(Unbuilt::Huge);
            }
            let mut tallest = 0;
            for child in children {
                tallest = tallest.max(model_expand(child, specs, in_flight, totals)?);
            }
            Ok(1 + tallest)
        }
        M::Mount => unreachable!("every mount is spliced or removed when its component is"),
        M::Call(i, children) => {
            if in_flight.contains(&i) {
                return Err(Unbuilt::Reentered);
            }
            in_flight.push(i);
            totals.chain = totals.chain.max(in_flight.len());
            let mut body = model_tree(&specs[i]);
            let mut with = Some(children);
            if let M::Column(inner) | M::Call(_, inner) = &mut body {
                model_splice(inner, &mut with);
            }
            assert!(
                with.is_none_or(|w| w.is_empty()),
                "the generator never gives children to a component without a mount"
            );
            let height = model_expand(body, specs, in_flight, totals)?;
            in_flight.pop();
            Ok(height)
        }
    }
}

/// The components reachable from `C0`, or `None` when they include a cycle.
fn reachable(specs: &[Spec]) -> Option<usize> {
    fn edges(spec: &Spec) -> impl Iterator<Item = usize> + '_ {
        spec.mounts.iter().copied().chain(spec.forward)
    }
    fn walk(
        i: usize,
        specs: &[Spec],
        on_path: &mut HashSet<usize>,
        done: &mut HashSet<usize>,
    ) -> bool {
        if done.contains(&i) {
            return true;
        }
        if !on_path.insert(i) {
            return false;
        }
        for next in edges(&specs[i]) {
            if !walk(next, specs, on_path, done) {
                return false;
            }
        }
        on_path.remove(&i);
        done.insert(i);
        true
    }
    let mut done = HashSet::new();
    walk(0, specs, &mut HashSet::new(), &mut done).then_some(done.len())
}

/// The model: the graph first (a cycle builds nothing), then the tree, by
/// literally expanding it. Slow, obviously right, and independent of the
/// resolver's code.
fn model(specs: &[Spec]) -> Result<Model, Unbuilt> {
    let components = reachable(specs).ok_or(Unbuilt::Cycle)?;
    let mut totals = Model {
        depth: 0,
        nodes: 0,
        components,
        chain: 0,
    };
    totals.depth = model_expand(M::Call(0, Vec::new()), specs, &mut Vec::new(), &mut totals)?;
    Ok(totals)
}

/// `C0 → … → C(n-1)`, each forwarding its own `nest` columns to the next,
/// the last a plain component: the content of link k ends up inside the
/// content of every later link, all under the node `C0` replaces.
fn forwarding_chain(n: usize, nest: usize, width: usize) -> Vec<Spec> {
    (0..n)
        .map(|i| Spec {
            nest,
            mounts: Vec::new(),
            width,
            forward: (i + 1 < n).then_some(i + 1),
        })
        .collect()
}

/// `C0 → … → C(n-1)`, each an alias of the next, the last a plain
/// `Column { Text }`: n components in flight at one output node.
fn alias_chain(n: usize) -> Vec<Spec> {
    (0..n)
        .map(|i| {
            if i + 1 < n {
                Spec {
                    nest: 0,
                    mounts: Vec::new(),
                    width: 1,
                    forward: Some(i + 1),
                }
            } else {
                Spec::plain(1, Vec::new())
            }
        })
        .collect()
}

#[test]
fn the_model_agrees_with_the_resolver_on_small_known_shapes() {
    // The model is the oracle of the property test, so check it first
    // against shapes whose answers are known by hand.
    let known = [
        // Column { Text }
        (chain(1, 1), 2, 2, 1, 1),
        // 2 + 2 × (2 + 2 × 2) nodes: each level doubles the one below.
        (diamond(3), 4, 2 + 2 * (2 + 2 * 2), 3, 3),
        // C1 { Column { Text } } → Column { Text  Column { Text } }
        (forwarding_chain(2, 1, 1), 3, 4, 2, 2),
        // Three links of two columns: 3 × 2 levels, then each link's
        // `Text` beside the next link's columns: depth 7, 3 × (2 + 1) nodes.
        (forwarding_chain(3, 2, 1), 7, 9, 3, 3),
        // Width adds siblings, never depth.
        (forwarding_chain(3, 1, 4), 4, 3 * 5, 3, 3),
        // C0 → C1 → C2 = Column { Text }: no depth for the aliases.
        (alias_chain(3), 2, 2, 3, 3),
    ];
    for (specs, depth, nodes, components, chain) in known {
        let expected = Model {
            depth,
            nodes,
            components,
            chain,
        };
        assert_eq!(model(&specs), Ok(expected), "{specs:?}");
        assert_eq!(
            resolve(&specs, ResolveBudget::DEFAULT).unwrap(),
            (depth, nodes as usize),
            "{specs:?}"
        );
    }
    assert_eq!(
        model(&[Spec::plain(1, vec![0])]),
        Err(Unbuilt::Cycle),
        "self-mount"
    );
    // C0 forwards to C1 and also mounts C1 in what it forwards: no cycle in
    // the graph, but C1 is expanded inside C1.
    let reentry = [
        Spec {
            nest: 1,
            mounts: vec![1],
            width: 1,
            forward: Some(1),
        },
        Spec::plain(1, Vec::new()),
    ];
    assert_eq!(model(&reentry), Err(Unbuilt::Reentered));
    // Pinned as it stands: refused as a cycle (#22348).
    assert!(
        matches!(
            resolve(&reentry, ResolveBudget::DEFAULT),
            Err(LayoutResolveError::CircularPackageReference { .. })
        ),
        "the resolver's treatment of re-entry changed: update #22348"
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

/// A cycle is reported with the same bounded chain printer: the cycle can
/// be up to `max_depth` components long.
#[test]
fn the_cycle_diagnostic_is_bounded_too() {
    let mut specs = chain(40, 1);
    specs[39].mounts = vec![0];
    let error = resolve(&specs, ResolveBudget::DEFAULT).unwrap_err();
    let LayoutResolveError::CircularPackageReference { cycle } = &error else {
        panic!("expected CircularPackageReference, got {error:?}");
    };
    assert_eq!(cycle.len(), 41);
    let text = error.to_string();
    assert!(
        text.starts_with("circular package reference: pkg::mosaic-pkg-deep::C0 > "),
        "{text}"
    );
    assert!(text.contains("… 25 more …"), "{text}");
    assert!(
        text.ends_with("pkg::mosaic-pkg-deep::C39 > pkg::mosaic-pkg-deep::C0"),
        "{text}"
    );
    assert!(text.len() < 1_000, "{} bytes", text.len());
}

// =====================================================================
// Children forwarding and long mount chains (#22272 security review)
// =====================================================================

fn chain_names(error: &BudgetExceeded) -> Vec<String> {
    error
        .mount_chain
        .iter()
        .map(|(pkg, comp)| {
            assert_eq!(pkg, PKG);
            comp.clone()
        })
        .collect()
}

/// Finding 1 (CWE-674). A forwarding chain hands each link's content to
/// the next as children, so the children carried along grow by `nest`
/// levels per link, all at the one output node the chain replaces. The
/// walk charged that node once, so 60 links of 40 columns carried 2,400
/// levels and overflowed a 1 MB stack in this build. Now each link's result
/// is measured before it is built: C0's 41 levels fit under depth 1, C1
/// would add 40 more.
///
/// 40, not more: this build's layout *parser* overflows 1 MB at about 63
/// levels in one file (#22349), which would hide what this tests.
#[test]
fn a_forwarding_chain_is_refused_before_its_children_outgrow_the_depth_limit() {
    let error = exceeded(resolve(
        &forwarding_chain(60, 40, 1),
        ResolveBudget::DEFAULT,
    ));
    assert_eq!(error.limit, BudgetLimit::Depth);
    assert_eq!(chain_names(&error), ["C0", "C1"]);
}

/// Finding 1, wide (CWE-400). Each link adds a column of 2,000 leaves
/// beside the children it carries: 60 links make 120,060 nodes, which were
/// all built before the walk counted them. Now the link that would pass
/// the node budget is refused: 1 + 2,001 × 50 > 100,000, so C49.
#[test]
fn a_wide_forwarding_chain_is_refused_at_the_link_that_passes_the_node_budget() {
    let error = exceeded(resolve(
        &forwarding_chain(60, 1, 2_000),
        ResolveBudget::DEFAULT,
    ));
    assert_eq!(error.limit, BudgetLimit::Nodes);
    let expected: Vec<String> = (0..50).map(name).collect();
    assert_eq!(chain_names(&error), expected);
}

/// The forwarding boundaries are exact, both limits, both directions.
#[test]
fn forwarding_is_allowed_up_to_each_limit_and_refused_one_past_it() {
    for specs in [
        forwarding_chain(4, 3, 1),
        forwarding_chain(3, 1, 5),
        forwarding_chain(5, 2, 2),
    ] {
        let m = model(&specs).unwrap();
        let (depth, nodes) = (m.depth, m.nodes as usize);
        assert_eq!(
            resolve(&specs, budget(depth, nodes, 64)),
            Ok((depth, nodes))
        );
        let error = exceeded(resolve(&specs, budget(depth - 1, nodes, 64)));
        assert_eq!((error.limit, error.max), (BudgetLimit::Depth, depth - 1));
        let error = exceeded(resolve(&specs, budget(depth, nodes - 1, 64)));
        assert_eq!((error.limit, error.max), (BudgetLimit::Nodes, nodes - 1));
    }
}

/// Finding 2 (CWE-674). An alias adds no depth, so a chain of them was
/// bounded only by `max_components`, and the binding check recursed once
/// per link: 700 aliases overflowed a 1 MB stack in this build. The mount
/// chain is now held to `max_depth` too.
#[test]
fn an_alias_chain_is_held_to_the_depth_limit() {
    let max = ResolveBudget::DEFAULT.max_depth;
    let error = exceeded(resolve(&alias_chain(1_000), ResolveBudget::DEFAULT));
    assert_eq!(error.limit, BudgetLimit::Depth);
    let expected: Vec<String> = (0..=max).map(name).collect();
    assert_eq!(chain_names(&error), expected);
}

#[test]
fn the_mount_chain_is_allowed_up_to_the_depth_limit_and_refused_one_past_it() {
    for n in [3, 9, 20] {
        let m = model(&alias_chain(n)).unwrap();
        assert_eq!((m.depth, m.chain), (2, n));
        assert_eq!(resolve(&alias_chain(n), budget(n, 100, 64)), Ok((2, 2)));
        let error = exceeded(resolve(&alias_chain(n), budget(n - 1, 100, 64)));
        assert_eq!((error.limit, error.max), (BudgetLimit::Depth, n - 1));
        assert_eq!(error.mount_chain.len(), n);
    }
}

/// The inlining walk holds the chain to the limit on its own, not only by
/// relying on the binding check. They see different chains: children a call
/// site forwards are checked in the caller's scope, but inlined inside the
/// callee, one link deeper. Here C0 forwards its content to C1, and that
/// content mounts the alias chain C2 → C3 → C4:
///
/// ```text
/// binding check:  C0 > C1          C0 > C2 > C3 > C4    (longest 4)
/// inlining:       C0 > C1 > C2 > C3 > C4                (5)
/// ```
///
/// The tree is 4 deep, so a budget of 4 passes the depth and the binding
/// check, and only the inlining walk's own check refuses it.
#[test]
fn the_inlining_walk_holds_its_own_longer_chain_to_the_limit() {
    let alias = |target| Spec {
        nest: 0,
        mounts: Vec::new(),
        width: 1,
        forward: Some(target),
    };
    let specs = vec![
        Spec {
            nest: 1,
            mounts: vec![2],
            width: 1,
            forward: Some(1),
        },
        Spec::plain(1, Vec::new()),
        alias(3),
        alias(4),
        Spec::plain(1, Vec::new()),
    ];
    let m = model(&specs).unwrap();
    assert_eq!((m.depth, m.chain), (4, 5));
    assert_eq!(
        resolve(&specs, budget(5, 100, 64)),
        Ok((4, m.nodes as usize))
    );
    let error = exceeded(resolve(&specs, budget(4, 100, 64)));
    assert_eq!((error.limit, error.max), (BudgetLimit::Depth, 4));
    assert_eq!(chain_names(&error), ["C0", "C1", "C2", "C3", "C4"]);
}

/// Finding 4 (CWE-770). Loading a component loads the interface of every
/// component its layout mounts, uncounted: 4,000 distinct mounts took
/// 17 s. A layout mounting more distinct components than the budget now
/// fails as it is loaded, naming that layout, before any mount is loaded.
#[test]
fn a_layout_mounting_more_components_than_the_budget_is_refused_as_it_loads() {
    let wide = |mounts: usize| -> Vec<Spec> {
        let mut specs = vec![Spec::plain(1, (1..=mounts).collect())];
        specs.extend((0..mounts).map(|_| Spec::plain(1, Vec::new())));
        specs
    };
    // Five distinct mounts under a budget of five: the layout itself may
    // load, but with C0 the resolution needs six components, counted as
    // soon as C0 has loaded.
    let error = exceeded(resolve(&wide(5), budget(64, 1_000, 5)));
    assert_eq!((error.limit, error.max), (BudgetLimit::Components, 5));
    assert_eq!(chain_names(&error), ["C0"]);
    // Six distinct mounts: refused while loading C0.
    let error = exceeded(resolve(&wide(6), budget(64, 1_000, 5)));
    assert_eq!((error.limit, error.max), (BudgetLimit::Components, 5));
    assert_eq!(chain_names(&error), ["C0"]);
    // Within budget, everything resolves.
    assert_eq!(resolve(&wide(4), budget(64, 1_000, 5)), Ok((3, 2 + 4 * 2)));
    // One level down, the refusal names the whole chain to the layout, not
    // only the layout (its load knows only itself).
    let mut deeper = vec![Spec::plain(1, vec![1])];
    deeper.push(Spec::plain(1, (2..=7).collect()));
    deeper.extend((0..6).map(|_| Spec::plain(1, Vec::new())));
    let error = exceeded(resolve(&deeper, budget(64, 1_000, 5)));
    assert_eq!(chain_names(&error), ["C0", "C1"]);
}

/// Loading a component loads the interfaces of all it mounts, so those are
/// counted as soon as it loads, not when the walk reaches them: otherwise
/// each of `max_components` loads could cost `max_components` more. Here
/// C0 mounts C1–C3 and C1 mounts C4–C6. Counting at load refuses while
/// loading C1 (C0, C1–C3, C4, C5: six). Counting on arrival would first
/// walk all of C1's subtree, then refuse at C2.
#[test]
fn a_components_mounts_are_counted_when_it_loads() {
    let mut specs = vec![Spec::plain(1, vec![1, 2, 3]), Spec::plain(1, vec![4, 5, 6])];
    specs.extend((0..5).map(|_| Spec::plain(1, Vec::new())));
    let error = exceeded(resolve(&specs, budget(64, 1_000, 5)));
    assert_eq!((error.limit, error.max), (BudgetLimit::Components, 5));
    assert_eq!(chain_names(&error), ["C0", "C1"]);
    assert!(resolve(&specs, budget(64, 1_000, 7)).is_ok());
    let error = exceeded(resolve(&specs, budget(64, 1_000, 6)));
    assert_eq!(chain_names(&error), ["C0", "C1"]);
}

/// A component is counted when it is asked for, not once it has loaded:
/// otherwise a layout naming thousands of components that do not exist
/// buys a package lookup for each, and the budget never notices.
#[test]
fn components_that_fail_to_load_still_count() {
    let tmp = TempDir::new().unwrap();
    write_package(tmp.path(), &chain(1, 1));
    let mounts: String = (1..=8)
        .map(|i| format!("pkg::{PKG}::Missing{i} "))
        .collect();
    let ast = moslayout_compiler::parse_layout(&format!("layout Demo {{ Column {{ {mounts}}} }}"))
        .unwrap();
    let mut layout = moslayout_compiler::analyze(&ast).unwrap();
    let error = LayoutPackageResolver::new(vec![tmp.path().to_path_buf()])
        .with_budget(budget(64, 1_000, 5))
        .resolve(&mut layout)
        .unwrap_err();
    let LayoutResolveError::BudgetExceeded(error) = error else {
        panic!("expected BudgetExceeded, got {error:?}");
    };
    assert_eq!((error.limit, error.max), (BudgetLimit::Components, 5));
    assert_eq!(chain_names(&error), ["Missing6"]);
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

/// A random component graph: 1–10 components, 1–6 columns and 1–3 leaves
/// each, up to 3 mounts each, a third of them forwarding to another.
/// Mostly forward edges (a DAG), sometimes backward (a cycle).
fn random_specs(rng: &mut Rng) -> Vec<Spec> {
    let n = 1 + rng.below(10);
    let pick = |rng: &mut Rng, i: usize| {
        if rng.below(10) == 0 {
            Some(rng.below(n)) // anywhere: may close a cycle
        } else if i + 1 < n {
            Some(i + 1 + rng.below(n - i - 1))
        } else {
            None
        }
    };
    (0..n)
        .map(|i| {
            let mounts = (0..rng.below(4)).filter_map(|_| pick(rng, i)).collect();
            let forward = if rng.below(3) == 0 {
                pick(rng, i)
            } else {
                None
            };
            Spec {
                nest: 1 + rng.below(6),
                mounts,
                width: 1 + rng.below(3),
                forward,
            }
        })
        .collect()
}

/// Limits drawn per seed, so every limit binds in some cases and not in
/// others, the mount-chain rule included.
fn random_budget(rng: &mut Rng) -> ResolveBudget {
    budget(3 + rng.below(18), 10 + rng.below(300), 2 + rng.below(9))
}

#[test]
fn the_resolver_agrees_with_the_model_on_random_graphs() {
    let (mut ok, mut over, mut cycles, mut reentered, mut huge) = (0, 0, 0, 0, 0);
    let (mut forwarded_ok, mut forwarded_over) = (0, 0);
    let mut limits_named = HashSet::new();
    for seed in 1..=400u64 {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let specs = random_specs(&mut rng);
        let limits = random_budget(&mut rng);
        let forwards = specs.iter().any(|s| s.forward.is_some());
        let result = resolve(&specs, limits);
        let refused = |result: &Result<(usize, usize), LayoutResolveError>| {
            matches!(
                result,
                Err(LayoutResolveError::CircularPackageReference { .. })
                    | Err(LayoutResolveError::BudgetExceeded(_))
            )
        };
        match model(&specs) {
            Err(Unbuilt::Cycle) => {
                // A cycle: either the cycle is found or a limit is reached
                // first. Never success, never a crash.
                cycles += 1;
                assert!(refused(&result), "seed {seed}: {specs:?} -> {result:?}");
            }
            Err(Unbuilt::Reentered) => {
                reentered += 1;
                assert!(refused(&result), "seed {seed}: {specs:?} -> {result:?}");
            }
            Err(Unbuilt::Huge) => {
                huge += 1;
                exceeded(result);
            }
            Ok(m) => {
                let fits = m.depth <= limits.max_depth
                    && m.chain <= limits.max_depth
                    && m.nodes <= limits.max_nodes as u128
                    && m.components <= limits.max_components;
                if fits {
                    ok += 1;
                    forwarded_ok += usize::from(forwards);
                    assert_eq!(
                        result.as_ref().ok(),
                        Some(&(m.depth, m.nodes as usize)),
                        "seed {seed}: {limits:?} {specs:?}"
                    );
                } else {
                    over += 1;
                    forwarded_over += usize::from(forwards);
                    let error = exceeded(result);
                    // The limit named must really be exceeded by the model.
                    let really = match error.limit {
                        BudgetLimit::Depth => {
                            m.depth > limits.max_depth || m.chain > limits.max_depth
                        }
                        BudgetLimit::Nodes => m.nodes > limits.max_nodes as u128,
                        BudgetLimit::Components => m.components > limits.max_components,
                        // These graphs carry a few KB of text, far below the
                        // default byte limit (`tests/bytes.rs` tests that).
                        BudgetLimit::Bytes => false,
                        // Nor near the default read limit (`tests/reads.rs`).
                        BudgetLimit::Reads => false,
                    };
                    assert!(
                        really,
                        "seed {seed}: {:?} named but model is {m:?} under {limits:?}",
                        error.limit
                    );
                    limits_named.insert(format!("{:?}", error.limit));
                }
            }
        }
    }
    // The generator must exercise every outcome, or the test proves little.
    eprintln!(
        "property outcomes: ok {ok} ({forwarded_ok} forwarding), over {over} \
         ({forwarded_over} forwarding), cycles {cycles}, reentered {reentered}, \
         huge {huge}, limits named {limits_named:?}"
    );
    assert!(
        ok >= 40 && over >= 40 && cycles >= 10 && reentered >= 5,
        "ok {ok}, over {over}, cycles {cycles}, reentered {reentered}"
    );
    assert!(forwarded_ok >= 20 && forwarded_over >= 20);
    assert_eq!(limits_named.len(), 3, "{limits_named:?}");
}
