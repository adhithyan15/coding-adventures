# mosaic-kit

The contract generated Mosaic code is written against
([UI96](../../../specs/UI96-fake-platforms-and-host-ports.md) sections 7.3 and
8, brick 7). Generated code is a function of props and a kit; it names no
toolkit.

## Where it fits

```text
 generated code ──► Kit ◄── mosaic-kit-fake (tests)  ◄── mosaic-a11y-check
                     ▲  ◄── mosaic-kit-<toolkit> (later, per backend)
   mosaic-semantics ─┘
```

**Why this is its own crate.** A shipped app links the contract. The recorder,
the test driver and the checker are separate crates, so they cannot end up in
an app, and this crate needs nothing but the semantic tree. It declares no
capabilities.

## What is in it

| Item | What it is |
|---|---|
| `Kit` | one method per kernel primitive: `button`, `text`, `heading`, `column`, `row`, `group` |
| `Column`, `Row`, `Group` | containers; a group may be named |
| `Children`, `Nested`, `ContainerError` | children in reading order, within the bounds |
| `Text`, `Heading` | the drawn text, which is the accessible name; a heading adds a level, 1 to 3 |
| `authored_shown!`, `shown_from_host` | static content, and bound content from run-time text |
| `Button` | a `Name` (required by type), `disabled`, `on_click` |
| `EventName` | a checked identifier, at most 64 bytes |
| `DispatchSink<A>` | where a press or an agent's invoke goes, with its `Actor<A>`; supplied by the composition root |
| `Actor<A>`, `NoAgent` | who caused an event. `A` is the agent's stamp, a type only `mosaic-agent` can construct; `NoAgent` for a host with no agent. `PersonAtAgentFocus` is any key activation after an agent placed focus, until the person places it absolutely: an app needing real confirmation must refuse it |
| `eligibility`, `Eligibility`, `is_presented` | the one rule for whether an element may be operated (hidden, disabled, lost label, behind a modal), asked by a press and by the agent surface |
| `name_from_host`, `name_slot!` | the sanctioned way to name an element from run-time text |

```rust
use mosaic_kit::{name_from_host, name_slot, Button, EventName, Kit, Origin};

fn render<K: Kit>(kit: &K, label: &str) -> Option<K::Node> {
    Some(kit.button(Button {
        name: name_from_host(name_slot!("label"), label, Origin::Remote).ok()?,
        disabled: false,
        on_click: EventName::new("onSave").ok()?,
    }))
}
```

### Text and headings (UI97 brick 4)

Contract:
[`mosaic-kernel-text.warrant`](../../../specs/contracts/mosaic-kernel-text/README.md).
There is one content field, so what is drawn and what is announced cannot
differ. `shown_from_host` cleans exactly as `name_from_host` does, through
`mosaic-text-ingest` (a line break or zero-width space becomes a space), and
caps the result at 4,096 characters. Empty content is
refused, so a host with nothing to show builds no node. It allocates nothing
for input over 64 KiB.

### Containers (UI97 brick 5)

Contract:
[`mosaic-kernel-containers.warrant`](../../../specs/contracts/mosaic-kernel-containers/README.md).
The order given is the reading order, and a kit must keep it. `Children::new`
is the only way to make the list, so the bounds hold by construction: at most
1,024 children, 63 levels (a leaf is one) and 9,999 nodes. Those are one inside
the semantic tree's default caps, which leaves room for a host's root. A column
and a row take no name.

```rust
use mosaic_kit::{authored_name, authored_shown, Children, Group, Kit, Text};

fn render<K: Kit>(kit: &K) -> Result<K::Node, mosaic_kit::ContainerError> {
    let street = kit.text(Text { content: authored_shown!("Street") });
    Ok(kit.group(Group {
        name: Some(authored_name!("Delivery address")),
        children: Children::new([street])?,
    }))
}
```

### Host text

`name_from_host` runs the text through
[`mosaic-text-ingest`](../mosaic-text-ingest/README.md) in its label shape and
then applies the semantic tree's name rule. Soft hyphen, LRM, RLM, MVS and tag
characters are removed; a zero-width space becomes a space (it separates
words); each run of white space (newlines and tabs included) becomes one space,
and the ends are trimmed. It never invents a name. It keeps ZWNJ and ZWJ. It
refuses input over 64 KiB before allocating.

It also refuses (`Forbidden`) when a removed character is directly followed by
a combining mark, variation selector or joiner, or when removing it would form
a flag, emoji, Korean syllable or conjunct. Plain letters of any script may
join (`ин<soft hyphen>фор` is `инфор`), so run any deny-list on the result. `Forbidden { at }` is a byte offset into the cleaned string, not
the input. `TooLong` carries one of two limits: 64 KiB for the input, or the
1024-byte name limit for what is left after cleaning. A limit of 0 means out of
memory (until `TextError` has a variant): do not retry by truncating.

`name_slot!` is a convention: `NameSlot::declare` itself is public.

Two costs of stripping, both accepted by UI96: removing LRM or RLM can change
how mixed-direction text is ordered, and removing tag characters turns a
subdivision flag into a plain black flag.

**Catalog strings.** There is no `Bundled` provenance yet. A translated string
loaded from a file enters as `Origin::Remote`, which an agent does not read by
default. Do not pass it off as authored.

## Weakness matrix (UI96 F13)

Each negative control was run: the check was removed and the named test failed.

| CWE | Where it could bite | Test | Negative control |
|---|---|---|---|
| 20, 451 deceptive names | host text | `host_name.rs`: `nothing_else_is_removed`, `output_always_passes_the_name_rule` | strip the override too |
| 20 lost or invented text | cleaning | `nothing_is_added_and_nothing_else_is_lost`, `a_name_is_never_invented`, `each_promised_character_is_removed` | do not strip soft hyphen; fall back to a placeholder |
| 176, 180 cleaning changes a word | a mark moving, or neighbours joining, after a removal | `a_removal_that_would_reattach_is_refused`, `a_removal_that_would_fuse_is_refused`, `a_zero_width_space_becomes_a_space`, `nothing_is_reattached` | remove the check |
| 400, 770 huge input | host text, event names | `both_caps_are_typed_errors`; `event::tests` | remove either cap |
| 117, 150 forged log lines | event names | `event::tests::event_names_are_spelled_or_refused` | allow any byte |
| 248, 129 panics | the helper | `fuzz_the_helper_is_total` | none of its own: no indexing |
| 345 forged provenance | `name_from_host` | `Origin` has no `Authored` member (enforced by the type) | |
| 862 operating what must not be operated | `eligibility` | `eligibility.rs` | drop any of its four checks |
| 532 data in logs | slot identifiers | `name_slot!` takes a literal (compile-fail test) | accept an expression |

Not applicable: 22 and 59 (no paths); 79 and 94 (nothing is emitted as markup
or code); 250, 269 and 732 (no capabilities; the only authority is the sink the
caller passes); 362 (no shared state).

## Fault plan (UI96 F14)

| Fault | Outcome |
|---|---|
| host text empty, hostile or huge | typed `TextError` |
| event name from data is bad | `EventNameError` |
| the sink refuses | `SinkRefused`, which each kit reports and never retries (tested in `mosaic-kit-fake`) |

## Development

```sh
cargo test -p mosaic-kit --locked
cargo clippy -p mosaic-kit --locked --all-targets -- -D warnings
```
