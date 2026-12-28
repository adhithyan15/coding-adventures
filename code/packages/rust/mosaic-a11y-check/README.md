# mosaic-a11y-check

The accessibility checker, version 0, and the reader transcript
([UI96](../../../specs/UI96-fake-platforms-and-host-ports.md) sections 5.3 and
5.7, brick 7).

## Where it fits

```text
 Kit ──builds──► mosaic-semantics ──read by──► mosaic-a11y-check
                                                 check()      findings
                                                 transcript() "Save, button"
```

**Why this is its own crate.** It needs only the tree, can change nothing, and
every backend's tests can use it without linking a kit, a parser or a driver.
It declares no capabilities.

## Use

```rust
use mosaic_a11y_check::{check, lines};
use mosaic_semantics::{authored_name, ContainerRole, Limits, Node, SemanticTree};

let mut tree = SemanticTree::new(1, Limits::default());
let root = tree.insert(None, Node::container(ContainerRole::Group))?;
let save = tree.insert(Some(root), Node::button(authored_name!("Save")))?;

assert_eq!(lines(&tree), ["Save, button"]);
assert!(check(&tree, &[save]).is_empty()); // the order the host walks
# Ok::<(), mosaic_semantics::TreeError>(())
```

`check` reports: unnamed, role and actions that disagree, a button or link
with no `invoke`, an operable element without `focus`, and a focus order that
misses, adds, repeats or misorders an element. Disabled and hidden elements are
not tab stops (UI81).

It also reports, for text and headings (UI97 brick 4): a text with nothing to
show (its label is gone), a heading with no text, a heading with no level, and
a skipped level (a heading two or more levels below the one before it). Only
presented headings count, and the first may be at any level, since a component
is often part of a larger page.

For containers (UI97 brick 5) it reports an empty group, column or row, a named
group whose name is gone, and an element nested past the default depth cap of
64. A kit and the tree already refuse such depth; the finding is for a host that
raised the tree's limit. The reader says a named group's start and end (`Name,
group` and `Name, end of group`) and is silent for layout.

An empty result means version 0 found nothing, not that
the screen is accessible.

**Why `check` takes the focus order.** The checker derives the expected order
itself; the host reports the order it walks. A checker that computed both would
be checking itself.

## Not in version 0

Keyboard traps and modal containment, live regions, contrast, 200% text,
reduced motion, per-platform role mapping tables (brick A4), values in the
transcript, and `labelled-by` pointing at a hidden element (the hidden label
still names, as on the web). The transcript is not a parsable format.

## Limits

- `transcript` and `lines` read every name, user and remote text included, so
  their output must never be served through the agent surface.
- The role and action pairing check covers `invoke` only in version 0.
- A transcript line is at most a name plus `MAX_SUFFIX_BYTES` (96) long. A text or heading name may
  be 4,096 characters.

## Weakness matrix (UI96 F13)

Each negative control was run: the check was removed and the named test failed.

| CWE | Where it could bite | Test (in `tests/`) | Negative control |
|---|---|---|---|
| 451 an element nobody can perceive or name | `check` | `checker.rs`: `a_button_that_loses_its_label...` | never report `Unnamed` |
| 862, 1021 reaching what is hidden or disabled | focus order | `hidden_and_disabled_elements_are_not_tab_stops` | keep disabled, or do not inherit hidden |
| 200 secret spoken | `transcript` | `reader.rs`: `a_secret_node_does_not_say...` | say states of a secret |
| 532 text in logs | `Utterance` | `debug_never_holds_the_line` | print the line |
| 345 a made-up name | lost label | `hidden_and_nameless_things_are_silent...` | speak a placeholder |
| 674 recursion | deep tree | `properties.rs`: `a_tree_at_its_limits...` (128 KiB stack) | none of its own: both walk `preorder`, which the tree's tests cover |
| 400, 770 exhaustion | a huge observed order | `every_way_a_focus_order_can_be_wrong_is_found` | remove the length bound |
| 248 panics on any tree | both | `fuzz_checker_and_reader_are_total` | none of its own: no indexing |

| 451 headings that mislead navigation | skipped or missing levels | `checker.rs`: `a_skipped_heading_level...`, `a_heading_with_no_level...`, `a_hidden_heading...` | none of its own: each has a failing fixture and a clean control |
| 451 text nobody hears | lost label on text or heading | `text_with_nothing_to_show...`, `a_heading_with_no_text...` | same |

Not applicable: 22, 59 (no paths); 20 and 502 (nothing is parsed; the input is
an already-validated tree); 74, 79, 94 (nothing is emitted as code; a name in a
line has already passed the name rule, so it holds no control characters); 250,
269, 732 (no capabilities); 362 (borrows the tree immutably).

## Fault plan (UI96 F14)

| Fault | Outcome |
|---|---|
| a label is removed while running | `Unnamed`; the reader says the role alone |
| the host reports a wrong, repeated, stale or huge focus order | a typed finding, bounded |
| a tree at its node and depth limits | checked and read within a measured budget on a small stack |

## Development

```sh
cargo test -p mosaic-a11y-check --locked
cargo clippy -p mosaic-a11y-check --locked --all-targets -- -D warnings
```
