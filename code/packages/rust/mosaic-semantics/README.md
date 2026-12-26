# mosaic-semantics

The one semantic tree behind Mosaic accessibility and agent control
([UI96](../../../specs/UI96-fake-platforms-and-host-ports.md) section 5.1,
brick 6). Drawing, platform accessibility and the agent surface read this
tree. It is a pure in-memory library: no host service, no global, no `unsafe`,
no dependency.

## Where it fits

```text
 generated code ──► Kit (brick 7) ──► mosaic-semantics ──► platform a11y (adapters)
                                             │
                                             └──► agent surface (brick 8)
```

## Use

```rust
use mosaic_semantics::{
    authored_name, ContainerRole, Limits, Node, SemanticTree, TextClasses,
};

// One tag per window; the caller keeps them distinct.
let mut tree = SemanticTree::new(1, Limits::default());
let root = tree.insert(None, Node::container(ContainerRole::Group))?;
let save = tree.insert(Some(root), Node::button(authored_name!("Save")))?;

let view = tree.agent_view(save, TextClasses::default())?; // authored text only
assert_eq!(view.role.as_str(), "button");

tree.remove(save)?;
assert!(tree.get(save).is_err()); // the old reference is stale
# Ok::<(), mosaic_semantics::TreeError>(())
```

A button with no name does not compile; neither does `authored_name!("")`.
Run-time strings enter through `NameSlot::name` and `Text::untrusted`, which
return typed errors and cannot claim to be authored.

| Rule | Where |
|---|---|
| An undeclared action class reads as `Irreversible`; of two declarations the riskier stays | `Node::with_action` |
| Authored text only, unless the grant adds user or remote text | `TextClasses` |
| A sensitive value and check mark are absent from the agent view | `SemanticTree::agent_view` |
| Removing or replacing a node makes old ids stale | `SemanticTree` |
| Every roster entry carries a semantics table, or the build fails | `Primitive::semantics` |

`authored` rests on the type `&'static str`. It stops run-time strings by
accident, not a program that leaks a `String` on purpose.

## Weakness matrix (UI96 F13)

Each negative control was run: the check was removed and the named test failed.

| CWE | Where it could bite | Test | Negative control |
|---|---|---|---|
| 74, 117, 150, 451 injection and spoofing through names | a name with a newline, escape or bidi override | `faults::hostile_names_are_refused_without_being_echoed` | allow controls; allow invisible-only |
| 770, 400 huge input | names, text | same test; `alloc_budget::refusals_cost_nothing` | remove each size cap; copy before checking |
| 770, 400 unbounded tree | nodes, depth, text, relations | `faults::every_limit_refuses_and_leaves_the_tree_as_it_was` | remove each limit; let dead relations count |
| 674 recursion | deep tree | `faults::a_very_deep_tree_costs_no_stack` | recursive `preorder` overflows the stack |
| 835 cycles | `labelled-by` | `faults::a_chain_or_cycle_of_labels_cannot_be_built` | accept an unnamed label |
| 835 cycles | `controls`, `described-by`, `owner` | `faults::loops_of_relations_terminate_everywhere` | allow self reference (`self_references_and_nameless_labels_are_refused`) |
| 672 stale reference | removed, replaced, reused slot | `faults::a_removed_or_replaced_node_is_refused_everywhere` | ignore the generation |
| 190 generation overflow | slot reuse at `u32::MAX` | `tree::tests::a_generation_never_wraps` | wrap the counter |
| 125, 129, 248 forged ids | `NodeId::from_parts` | `faults::a_forged_id_is_unknown...`; `fuzz::fuzz_tree_edits_are_total` | none of its own: indexing goes through `slice::get` |
| 200 secret to an agent | sensitive value, check mark, replacement | `properties::a_sensitive_value_never_shows`; `faults::a_replacement_of_a_secret...` | show either in the view; drop stickiness |
| 532 text in logs | `Debug` of any type | `faults::debug_output_never_holds_text`; `a_sensitive_value_never_shows` | print the content; print the tree's text total |
| 200, 863 too much text by default | user and remote text | `properties::every_provenance_under_every_grant` | show user text by default |
| 269 lowering a risk class | actions | `properties::risk_never_goes_down` | treat undeclared as safe; let a later declaration win; let "undeclared" block a declaration |
| 20 invalid values | NaN, inverted range, zero step | `faults::impossible_numbers_are_refused` | remove the finite check |

Not applicable: 22 and 59 (no path type and no filesystem use; the capability
manifest is empty); 79 and 94 (nothing is emitted as markup or code); 362 and
367 (every change takes `&mut self`, and there is no interior mutability or
`unsafe`).

## Fault plan (UI96 F14)

| Fault | Outcome | Test (in `tests/faults.rs`) |
|---|---|---|
| a relation or label points at a removed node | refused when made; later listed by `dangling()`, `Stale` or `ViewText::Dangling` | `loops_of_relations...`, `properties::a_lost_label_is_reported` |
| generation exhaustion | slot retired; `GenerationsExhausted` on replace | unit tests in `tree.rs` |
| a limit is reached | typed error, tree unchanged | `every_limit...`, `properties::edits_preserve_the_invariants` |
| hostile or oversized input | typed error, nothing copied | `hostile_names...`, `fuzz.rs` |
| forged id | `UnknownNode` or `Stale` | `a_forged_id...` |

Allocation failure aborts the process, as everywhere in safe Rust; the limits
are what keep a tree from reaching it.

## Not here yet

The kit, checker and reader transcript (brick 7), the agent surface with
grants, budgets and audit (brick 8), language mirrors (brick 9), platform
mappings, and the publish gate (brick 28). The roster holds `HostButton` only.

## Development

```sh
cargo test -p mosaic-semantics --locked
cargo clippy -p mosaic-semantics --locked --all-targets -- -D warnings
```
