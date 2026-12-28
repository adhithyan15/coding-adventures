# mosaic-semantics

The one semantic tree behind Mosaic accessibility and agent control
([UI96](../../../specs/UI96-fake-platforms-and-host-ports.md) section 5.1,
brick 6). Drawing, platform accessibility and the agent surface read this
tree. It is a pure in-memory library: no host service, no global, no `unsafe`,
no run-time dependency.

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
return typed errors and cannot claim to be authored. Developer strings come
from `authored_name!`, `authored_text!` and `authored_number!`, which take
literals.

| Rule | Where |
|---|---|
| An undeclared action class reads as `Irreversible`; of two declarations the riskier stays | `Node::with_action` |
| Authored text only, unless the grant adds user or remote text | `TextClasses` |
| A sensitive value, and `checked`, `selected`, `expanded` and `invalid`, are absent from the agent view | `SemanticTree::agent_view` |
| Removing, replacing or renaming a node makes old ids stale. `rename` also stales everything that then reads differently, moves references along and returns the new ids | `SemanticTree` |
| Every roster entry carries a semantics table, or the build fails | `Primitive::semantics` |

`authored` means a constant of the program. The hidden functions behind the
macros take no run-time argument, only a type whose associated constant is the
value, so no string or number read while running can be passed to them.

**Names.** A name may not hold a control, a line separator, a noncharacter or
any format character (Unicode Cf) but ZWNJ and ZWJ, and those two only with a
visible character before them, marks and variation selectors aside (words may
end in one). That keeps
Persian and Indic words and emoji sequences. Some format characters are visible
signs (Arabic number signs U+0600 to U+0605, U+06DD, U+08E2, U+0890, U+0891,
Syriac U+070F, Kaithi U+110BD and U+110CD); they are refused with the rest, so
a name that uses one is refused. Flag emoji built from tag characters are
refused too.

Also refused: the unassigned default-ignorables (U+2065, U+FFF0 to U+FFF8,
U+E0080 to U+E00FF, U+E01F0 to U+E0FFF), U+034F, U+17B4, U+17B5 and U+16FE4;
every private-use character (an icon is named by its own label, never by a
font glyph); a
leading mark; a ninth mark in a row; a variation selector that is not the only
one, directly after a visible non-mark; a Hangul filler, blank braille cell or
blank note head next to another character that shows nothing, marks aside;
U+FFFC; white space or a blank letter at either end, marks aside; and two white
space characters in a row.

**What a name can still carry unseen.** A name is not proof that nothing is
hidden in it:

- each place a joiner is allowed has three states (none, ZWJ or ZWNJ), and
  where it stands within a run of marks is another choice;
- each visible character may carry one variation selector, up to eight bits,
  so a long name can still spell a long message;
- each base may carry up to eight marks, some of which draw next to nothing;
- one blank letter (Hangul filler, blank braille cell, blank note head),
  unassigned code points and the different widths of a single space are
  accepted only between visible characters.

Narrowing the joiners or selectors to particular scripts would refuse honest
names. A surface that shows names to an agent must treat them as untrusted
data whatever this rule accepts.

**Refused by design: strip these before naming.** Some honest strings are
refused, so a host that takes text from a platform or a file has to remove the
character or choose another label:

| In the source string | Refused because |
|---|---|
| subdivision flags (England, Scotland, Wales) | they are spelt with tag characters |
| Mongolian vowel separator (MVS, U+180E) | it is a format character |
| ZWSP as a line-break hint in Khmer, Thai or Japanese | it is a format character |
| soft hyphen | it is a format character |
| LRM and RLM around mixed-direction text | they are bidirectional marks |
| a space followed by a dependent vowel, to show the vowel alone, at the start or the end of the name | at the start the space leads; at the end the vowel belongs to the space, so the name ends in one |
| leading, trailing and doubled white space: trim and collapse it | it pads a name with something no one can see the extent of |

The sanctioned stripping helper, which also trims and collapses white space, is
`mosaic_kit::name_from_host` (brick 7). Do not write a looser check in
its place.

Strings from a bundled translation catalog are not literals. Brick 7 needs a
route of their own for them (for example a `Bundled` provenance); they must not
be laundered into `authored`.

## Text and headings

`Node::text` and `Node::heading` take a `ShownText`: the run of text that is
drawn, which is also the accessible name. It is static
(`authored_shown!("Title")`) or bound (`NameSlot::shown`), keeps its
provenance, follows the character rules of a name, and is at most 4,096
characters. A button cannot take it, so a button's name stays at 1,024 bytes.
A heading is at `HeadingLevel` 1, 2 or 3; `HeadingLevel::new` returns a typed
error for any other number. Neither element has a state or an action.

## Containers

`Column`, `Row` and `Group` are on the roster (UI97 brick 5). All three are
`Role::Group` in the tree. A column and a row are layout only and are unnamed
structure (`Node::container(ContainerRole::Group)`); `Role::Row` is a table's
row and is not used for them. A named group is `Node::group(name)`. None has a
state or an action. Children are kept in insertion order, which is the reading
order, and depth and node count are bounded by `Limits`.

## Weakness matrix (UI96 F13)

Each negative control was run: the check was removed and the named test failed.

| CWE | Where it could bite | Test | Negative control |
|---|---|---|---|
| 74, 117, 150, 451 injection and spoofing through names | controls and every format character (Unicode Cf) except the joiners; a joiner that leads, doubles or follows nothing visible | `faults::hostile_names_are_refused_without_being_echoed`; `format_characters_are_refused_in_names`; `joiners_are_allowed_only_inside_a_name`; `hidden_text_cannot_ride_in_a_name` | allow controls, isolates, marks, tags or zero-width space; skip the joiner check |
| 451, 506 data hidden in a name | selector and private-use byte alphabets, ignorables, blank runs, mark piles | `faults::a_variation_selector_byte_alphabet_is_refused` and the four tests after it | allow a second selector, a ninth mark, a leading mark, a blank run, an ignorable or private use |
| 451, 20 names nobody can hear | invisible, combining-only | `faults::unspeakable_names_are_refused` | count marks as visible; allow noncharacters |
| 862, 1021 operating the nameless | containers, decorative images | no nameless `Node` value exists outside the crate (compile-fail tests); `tree::tests::a_nameless_actionable_node_is_refused`; `faults::a_nameless_element_cannot_be_given_a_value` | drop the check on insert, replace or `set_value` |
| 345, 290 forged provenance | run-time text or numbers claiming `authored` | guaranteed by the type system: compile-fail doc tests in `lib.rs`, `text.rs`, `node.rs` | accept any expression in a macro |
| 770, 400 huge input | names, text, secrets | `hostile_names...`; `alloc_budget::refusals_cost_nothing`; `faults::a_secret_has_its_own_cap` | remove each size cap; copy before checking |
| 770, 400 unbounded tree | nodes, depth, text, relations | `faults::every_limit_refuses_and_leaves_the_tree_as_it_was` | remove each limit; let dead relations count |
| 674 recursion | deep tree | `faults::a_very_deep_tree_costs_no_stack` | recursive `preorder` overflows the stack |
| 835 cycles | `labelled-by`, also through `rename` | `faults::a_chain_or_cycle_of_labels_cannot_be_built`; `a_rename_that_would_break...` | accept an unnamed label; let a label take a label |
| 835 cycles | `controls`, `described-by`, `owner` | `faults::loops_of_relations_terminate_everywhere` | allow self reference |
| 672 stale reference | removed, replaced, renamed, reused slot | `faults::a_removed_or_replaced_node_is_refused_everywhere`; `a_rename_takes_its_references_with_it` | ignore the generation; rename without raising it |
| 639 another window's id | two trees | `faults::an_id_from_another_tree_is_refused` | ignore the tag |
| 190 generation overflow | slot reuse at `u32::MAX` | `tree::tests::a_generation_never_wraps` | wrap the counter |
| 125, 129, 248 forged ids | `NodeId::from_parts` | `faults::a_forged_id_is_unknown...`; `fuzz::fuzz_tree_edits_are_total` | none of its own: indexing goes through `slice::get` |
| 200 secret to an agent | value, states that follow from it, replacement | `properties::a_sensitive_value_never_shows`; `faults::a_replacement_of_a_secret...` | show any of them; drop stickiness |
| 203, 208 secret length by probing | the shared text budget | `faults::a_secrets_length_does_not_move_the_shared_budget` | count secrets in the budget |
| 532 text in logs | `Debug` of any type | `faults::debug_output_never_holds_text`; `a_sensitive_value_never_shows` | print the content |
| 200, 863 too much text by default | user and remote text | `properties::every_provenance_under_every_grant` | show user text by default |
| 269 lowering a risk class | actions | `properties::risk_never_goes_down`; `a_component_can_declare_its_button` | treat undeclared as safe; let a later declaration win |
| 20 invalid values | NaN, inverted range, zero step | `faults::impossible_numbers_are_refused` | remove the finite check |

Residuals: the name rule does not know which code points are unassigned, nor
every glyph a font may draw blank, so a name of only those is accepted. The
mark table (`src/marks.rs`) is a copy of `unicode-normalize`'s; a test compares
the two on every scalar value.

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

The kit (`mosaic-kit`), checker and reader transcript (`mosaic-a11y-check`)
are built on this crate (brick 7), and the agent surface with grants,
budgets and audit (`mosaic-agent`, brick 8). Not here: language mirrors (brick 9), platform
mappings, and the publish gate (brick 28). The roster holds `HostButton`,
`Text`, `Heading`, `Column`, `Row` and `Group`.

## Development

```sh
cargo test -p mosaic-semantics --locked
cargo clippy -p mosaic-semantics --locked --all-targets -- -D warnings
```

## For other crates

`check_accessible_name` applies the name rule, `check_spoken_line` applies its
characters under another length cap, and `attaches_to_previous` says whether a
character changes the one before it. `NameSlot::declare` is public; declaring
slots with literals is a convention.
