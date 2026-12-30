# UI95 — Mosaic component warrants: one contract file per component

**Status:** Accepted (2026-12-25). The owner approved every recommendation in
section 11, which records them as decisions.
Every command in Appendix A was run; everything else is design.

**Where the pilots live until brick W1.** The final home of a component
contract is `src/<Export>.warrant` inside its package (section 2). Until the
gate of brick W1 exists, the three pilots sit at
`code/specs/contracts/mosaic-pilot-<name>/mosaic-pilot-<name>.warrant`, where
the repository's Warrant sweep (`warrant-grammar` `tests/v0_compat.rs`)
parses and checks them on every CI run. Brick C1 moves them into their
packages. Their readable templates and the prototype gate are in
`code/specs/contracts/mosaic-component-pilots/`.

**Owner decisions this document carries out (2026-12-25):**

1. Every Mosaic component gets a Warrant file. It starts now. This resolves
   issue #22294, whose recommendation (UI92 D7, option b) was to wait.
2. Another effort makes Warrant files the source of generated tests. This
   document feeds that effort and builds no second generator.
3. Where Warrant lacks a feature it is extended generically, spec first.
4. UI94 ("Readable Mosaic") is binding. Its rule R1, **no typo can ever
   pass**, applies to the Warrant file.
5. No new third-party dependency, anywhere.
6. The packaging and sharing of component contracts must be worked out.

**Builds on:** [UI92](UI92-production-ui-readiness.md) §6.2, §7.3 and R4/R7;
UI94 (branch `claude/ui94-readable-mosaic-1798232125`, PR #22806);
[UI19](UI19-mosaicbook.md); [VER04](VER04-warrant-language.md) and its family;
[VER37](VER37-contract-packages-shattering-test-kits-and-action-rebuilds.md);
[VER29](VER29-layer-contract-linking.md);
[mosaic-package-publishing-v1](mosaic-package-publishing-v1.md);
[VER31a](VER31a-post-quantum-readiness-gate.md);
`VER-BACKLOG.d/portable-warrant.md`; the model contract
`code/specs/contracts/state-machine/state-machine.warrant`.

**Written with it:** `VER04aa-warrant-external-names.md` (the one language
extension this work needs) and the three pilot files (Appendix B).

---

## 1. The design on one page

```text
   Button.mil  Button.mll  Button.light.msl  Button.dark.msl      (what the component IS)
        \          |            |               /
         \         |            |              /   names, both ways (section 4)
          +--------+-----+------+-------------+
                         |
                  Button.warrant                                   (what it PROMISES)
                         |
      +------------------+--------------------+------------------+
      |                  |                    |                  |
  stories            examples              claims            inputs, bounds
  (story_* models)   (E1)                  (E3, E5)          (E4 fuzz, limits)
      |                  \                    |                  /
  Button.stories.json     +--- warrant corpus (VER04r) ---------+
  (generated,                          |
   drift-checked)          one node adapter per backend ("lane")
                                       |
              sim | html | webcomponent | react | cairo | skia | qt | swiftui | compose | flutter | xaml
```

A component is described as a set of **pure functions of its slots**. It owns
no state. The host holds the slot values and passes them back on every
render, exactly as `state-machine.warrant` passes the machine and the position
back on every call.

| Operation | Returns | Present when |
|---|---|---|
| `render(s)` | the primitive tree, one row per node, in pre-order | always |
| `activate(s, node)` | the event the host receives, or none | the component has an event |
| `focus_order(s)` | the node indices the keyboard reaches, in order | it has an interactive node |
| `states(s, node)` | the style states active on a node | a part has a `state` block |
| `paint(theme, s, node)` | the resolved colours of a node | it has a theme |

Behaviour over time is a **model**, `m_next(s, e)`: the slots the host is
expected to hold after it receives event `e`. The component never calls it.
Claims about it are model lemmas (VER04m §3.3) and are labelled as such, never
as evidence about a backend.

Why this shape and not a Warrant `machine`: `profile machine` works only over
`Bool` and `Bits<N>` today, and a Mosaic component keeps no state of its own
(UI92 R1: the host owns state). Where a component's whole state is finite, a
`machine` projection is an optional extra (section 6.5).

## 2. Where the file lives and what it is called

| Item | Rule |
|---|---|
| Path | `src/<Export>.warrant`, next to `<Export>.mil` |
| Module name | `<package with "-" as "_">_<Export>`, e.g. `mosaic_pkg_toolkit_Button` |
| Header | `v1` today; `v2` when VER04aa lands (section 8) |
| File roster | UI94 §3.9's roster gains `<Export>.warrant`. A stray or misnamed `.warrant` in `src/` is an error. |
| Manifest | `[contracts]` in `mosaic-package.toml` (section 7.1) |

Keeping the contract inside the package is a deliberate difference from VER37
D18, which keeps contract sources under `code/specs/contracts/`. The reason is
that a Mosaic package is published as an archive of its own directory, and the
contract must travel in it. It is owner question Q2.

## 3. What a component Warrant file must contain

The gate checks every row marked **G**. Rows marked **R** are for review.
The pilot files follow this order, so a reviewer can tick it off.

### 3.1 Header comment (R, with fixed section titles: G)

| # | Section | Content |
|---|---|---|
| 1 | The idea | the operations, and the layout in one line |
| 2 | Names | every roster, how a member is written, what declares it |
| 3 | States and what moves between them | closed axes and their size; the view table; what the host changes |
| 4 | Errors | the numbered codes, which one wins, what is *not* an error |
| 5 | Semantics the types cannot carry | text is data; ordering rules; keyboard; paint |
| 6 | Faults | the fault table (section 6.4) |
| 7 | CWE map | `cwe: <id> | <what addresses it> | <what is not covered>` |
| 8 | Not expressible today | every gap, named, with the spec that would close it |
| 9 | Findings | defects the contract exposed, each with its issue number |

### 3.2 Declarations

| # | Must contain | Gate |
|---|---|---|
| C1 | The **UI95 prelude**, byte-identical to the kernel's copy: `MosaicError`, `Role`, `Paint`, the three limits | G |
| C2 | One **roster** for every name kind the component declares: slots, events, each event's payload, each `one-of` slot's values, parts, tags, each part's states, themes | G (section 4) |
| C3 | `record Slots(...)`: one field per slot, in `.mil` order, with the type the slot's type maps to | G |
| C4 | `record Node(...)` in **node shape 1** (C1 fixes it) | G |
| C5 | `variant View`: the finite set of situations the component can be in, and `m_view(s)` | G: present |
| C6 | Models: `m_count`, `m_node(s, k)`, `m_fires`, `m_focus`, `m_states`, `m_paint` as the operations need; `m_next` | G: every op has a model the claims compare against |
| C7 | **Stories**: one `story_<name>() -> Slots` per MosaicBook story | G (section 5.2) |
| C8 | **Hostile fixtures**: `hostile_<name>() -> Slots`, at least the kernel list of section 3.4 that applies | G |
| C9 | The operations of section 1, each with `labels`, an `input` block and a `bound` block | G |
| C10 | Model examples (`model_*`): ground-evaluable, they pin the models | G: every one evaluates true |
| C11 | Subject examples: one per story and per hostile fixture, at least, per operation | G: count |
| C12 | Claims in every group of section 3.3 that applies | G: groups present |

### 3.3 Claim groups

A claim name starts with its group. The gate requires each group the
component's shape calls for; a component with no event has no `event_` group,
and says so in header section 3. The prototype gate requires `render_`,
`a11y_`, `event_`, `state_`, `hostile_` and `paint_`. `bound_` appears in two
pilots and `fault_` in one (Button has no list and keeps no state that a fault
could make stale); brick W1 decides the exact per-shape table.

| Group | Says | Example from the pilots |
|---|---|---|
| `render_` | the tree, for every state: node count, order, parts, text; purity | `render_matches_the_model`, `render_is_pure` |
| `a11y_` | role, accessible name, selected/disabled state, focus order | `a11y_role_and_name`, `a11y_at_most_one_option_is_selected` |
| `event_` | which node fires what, with what payload, and when nothing fires | `event_disabled_never_fires`, `event_payload_is_in_range` |
| `state_` | the view function is total; what `m_next` does; style states | `state_select_is_idempotent`, `state_stale_index_selects_nothing` |
| `bound_` | size and work stay within the declared limits (the edge and one-past cases are subject examples and `input … rejects` rows) | `bound_tree_size_is_linear` |
| `hostile_` | hostile text is data; errors carry nothing | `hostile_text_is_data` |
| `paint_` | relations between paints, never colour values | `paint_text_is_not_the_background` |
| `fault_` | what still holds under each fault of header section 6 | `fault_missing_body_is_empty_text` |

**Paint claims never state a colour.** A colour change must stay a patch
release (section 7.3), so the contract says "text and background differ in
every state and theme", not "the background is `#0d6efd`".

### 3.4 Hostile fixtures every text-carrying component has (G)

Empty text; text at the limit; one byte over; a bidirectional override
(U+202E); a zero-width joiner; NUL and control bytes; text that looks like
markup (`<script>`, `&amp;`, `{{x}}`, `javascript:`); a combining-mark stack.
For a list slot: empty; one item; the limit; one over; duplicates. For an
index slot: `-1`; the count; a very large value. For two lists read together:
unequal lengths.

Ill-formed UTF-8 is **not** in the list yet, because the slot type is `Bytes`
until VER04l's `Text` exists; that is recorded as a gap in every file.

### 3.5 The prelude (C1)

```text
error MosaicError = SLOT_LIMIT_EXCEEDED | LIST_LIMIT_EXCEEDED | NODE_LIMIT_EXCEEDED | UNKNOWN_NODE
variant Role = Role_none | Role_button | Role_text | Role_group          -- the kernel role roster
record Paint(background: U32, color: U32, border_color: U32, opacity_permille: Int)
model max_text_bytes() -> Nat = 16384
model max_list_items() -> Nat = 1024
model max_nodes() -> Nat = 4096
-- outside the markers, because Tag and Part are the component's own, but one fixed line:
record Node(depth: Int, tag: Tag, part: Option<Part>, role: Role, name: Bytes, text: Bytes,
            disabled: Bool, selected: Option<Bool>)
```

* The errors are `MOS-C001` to `MOS-C004`, in declaration order, append only,
  with no payload (CWE-209).
* The three limits are **illustrative**. Brick W0 measures and fixes them
  (owner question Q4).
* Warrant has no import (VER37 line 90 says so). The prelude is therefore a
  **byte copy** between two marker lines, and the gate compares it with the
  kernel's copy. A new prelude version is a new marker (`UI95 prelude 2`) and
  a migration, never an edit in place. An import feature would replace the
  copy; it is not proposed here (Q5).
* The `Role` roster grows with the kernel. Growing it is a prelude version.

Because the `Node` shape is fixed, **one adapter per backend serves every
component**: it turns that backend's rendered tree into `List<Node>`.

## 4. The two-way check (UI94 R1 applied to the contract)

### 4.1 The rule

> A name in a component's Warrant file that its `.mil`, `.mll` or `.msl` does
> not declare is an error. A name they declare that the Warrant file does not
> cover is an error. Both are compile errors of the package, with a file,
> line, column, a stable code and a suggestion.

### 4.2 Roster keys

| Key | Members, in UI94 spelling | Declared by | UI94 name kind |
|---|---|---|---|
| `mosaic.slot` | `selected-index` | `slot` in the `.mil` | N4 |
| `mosaic.event` | `onSelect` | `emit` in the `.mil` | N6 |
| `mosaic.payload(onSelect)` | `index` | the event's parameters | N7 |
| `mosaic.value(variant)` | `.primary` | the slot's `one-of` list | N5 |
| `mosaic.part` | `#accordion-header` | a part mark in the `.mll`; every theme must style the same set | N15 |
| `mosaic.tag` | `HostButton`, `Column` | a tag used in the `.mll` | N8/N9 |
| `mosaic.state(#button)` | `disabled` | a `state` block of that part in a `.msl` | N16 |
| `mosaic.theme` | `light` | a `<Export>.<theme>.msl` file, and `[themes]` | N31 |
| `mosaic.role` | `button` | the kernel (prelude) | — |

Further checks on the same data:

* **Slot types.** `text` is `Text` (today `Bytes`), `bool` is `Bool`, `number`
  is `Int`, `list<T>` is `List<T>`, `one-of` is that slot's roster variant.
  A slot retyped in the `.mil` is an error in the contract.
* **Order.** `Slots` fields are in `.mil` order, so a story reads the same in
  both files.
* **Uncovered roster.** A theme that adds a `state` to a part creates a roster
  the contract must cover. The gate reports the roster, not just a name.
* **Mounted components.** A tag that is another export is a member of
  `mosaic.tag` like any other. The contract of the mounting component may only
  rely on the mounted component's *contract* (section 6.6).

### 4.3 Until VER04aa exists

Warrant identifiers cannot spell `selected-index`, `#button` or `.primary`,
and a roster of one name has no v1 form. VER04aa closes this. Until then a
file carries **both** spellings and a tool holds them together:

```text
  --| [VER04aa] variant Part of mosaic.part = n"#segmented-root" | n"#segmented" | ...
  variant Part = Part_segmented_root | Part_segmented | ...
```

| Interim rule | Checked by |
|---|---|
| The `--| [VER04aa]` line is the roster. It is compared with the sources both ways. | the gate (C1 in Appendix A) |
| The v1 line under it is its mechanical image: `<Roster>_<name>`, `-` as `_`, sigil dropped. A one-name roster adds `<Roster>_v1_pad`, which no model returns. | the gate (C2) |
| Every use of a stand-in identifier is checked by the Warrant checker itself: a misspelt constructor is `W0202`, a misspelt field `W0301`. | `warrant-grammar` |
| Every `b"hex"` text literal has a `-- [VER04l] t"..."` twin on its line that decodes to the same bytes. | the gate (C3) |

The chain is closed: source name = proposed line (gate) = stand-in
declaration (gate) = every use (checker). Appendix A shows it catching a typo
at each link. When VER04aa and VER04l land, a mechanical rewrite turns the
stand-ins into `n"…"` and `t"…"`; the `--|` lines and the twins disappear.

### 4.4 What the check itself must prove (from UI94 §5)

| Requirement | Form |
|---|---|
| Independent extractor | the roster extractor is UI94 §4.1's, and does not share code with the Mosaic checker |
| Typo-mutation property test | every single edit of every name in every contract and every source is refused, or lands on another declared name of the same roster; survivors must be zero |
| Negative control per check | with any one check switched off, the mutation test fails |
| Fault simulation | missing, truncated, oversized or unreadable source or contract gives a fixed error and never "conforms" |
| Diagnostics | codes `MOS-C1xx` (below), each with a golden; a registry test matches the enum exhaustively |

| Code | Meaning |
|---|---|
| `MOS-C100` | a file is missing, unreadable, too large, not UTF-8 or does not parse; never "conforms" (added by brick W1) |
| `MOS-C101` | unknown name: in the contract, not in the component |
| `MOS-C102` | uncovered name: in the component, not in the contract |
| `MOS-C103` | uncovered roster |
| `MOS-C104` | slot type or order differs |
| `MOS-C105` | stand-in differs from its proposed line (interim) |
| `MOS-C106` | text twin differs (interim) |
| `MOS-C107` | prelude differs from the kernel's copy |
| `MOS-C108` | story set differs from the generated stories file |
| `MOS-C109` | a checklist row of section 3 is missing |
| `MOS-C110` | an exported component has no contract and is not in `missing` |
| `MOS-C111` | `missing` grew, or lists a component that has a contract |

After VER04aa, `MOS-C101` to `C104` become Warrant's own `W0902`, `W0903`,
`W0907`, `W0908`, raised by the generic engine with the Mosaic extractor as
its roster source. `C105` and `C106` cease to exist.

### 4.5 What brick W1 built, and where it differs from the text above

The tool is `code/packages/rust/mosaic-warrant-gate`. It takes names from
`mosmodel-compiler`, `moslayout-compiler`, `mosstyle-compiler` and
`warrant-grammar`. Four readings of this document were fixed by building it.

**Claim groups per shape** (section 3.3 left the table to W1):

| Group | Required when the component has |
|---|---|
| `render_`, `a11y_`, `hostile_` | always |
| `event_` | an event |
| `state_` | an event, or a part with a `state` block |
| `paint_` | a theme |
| `bound_` | a list slot |
| `fault_` | two or more list slots |

**Subject examples (C11).** The gate requires at least one per operation other
than `paint`, not one per story and fixture: the pilots do not meet the larger
count, and W2's generator produces it (section 5.2). `paint` is excused
because a contract never states a colour, so it has no expected value to
write; `paint_` claims cover it.

**Hostile fixtures (C8)** are judged by what they evaluate to, not by name.
Required, as the slot types allow: empty text, U+202E, markup-like text, a
control byte, scalar text at and over 16,384 bytes, an empty list, a list over
1,024, and with a list and a number slot an index below zero and one past the
end. The zero-width joiner and the combining-mark stack of section 3.4 are
**not yet required**, because no pilot has them; that is open.

**Stories** are checked from the JSON to the contract. A `story_*` model that
the JSON does not hold is allowed until W3 generates the JSON (finding A-F4).

**Known gap, truncation (W2 follow-up).** A contract cut off after its last
required claim group, or one whose `claim render_x` says nothing, satisfies the
checklist: the format has no end marker and claim bodies are not judged.
Proposed for W2: a required trailer line stating the number of claims, checked
against the parsed file. The format is unchanged until then.

**References in layouts.** `moslayout-compiler` does not check names inside an
expression (`( bodies[i] )`, `slot: lab.el`), so the gate checks them itself:
each must be a slot, an event or a `For` binding, and no expression may read a
member (`bodies[i].length`, or spelt as an index, `bodies[i]["length"]`), since
no admitted slot shape has one. Property names are not a
roster (section 4.2) and remain unchecked here.

## 5. How the file drives stories and tests on every backend

### 5.1 The other effort, and where this plugs in

| Existing or specified piece | What it gives | State on `main` |
|---|---|---|
| VER04e/f/h: `gen_evidence` from `evidence.bindings` | examples to vectors, claims to properties, fuzz from `input`, negative controls, a manifest | implemented for Rust packages; spec paths limited to `code/specs/` |
| VER04i: lane binding files, per-lane runners | the same corpus run in Python, TypeScript, Go, … | runners exist for the `ct-compare` v1 corpus |
| VER04r: corpus v2 (records, variants, lists) | the data shapes a component contract needs | specified; slices S6/S7/S11 not implemented |
| VER37: `*-contracts`, `*-test-kit`, `*-implementation`, `*-composition` | doubles, shattering, hostile vectors, a conformance suite, per language | draft r2, not implemented |
| UI92 §7.3: one recording `Kit` per platform, one scenario corpus | a simulated kit that tests can drive without a real window | not implemented |

UI95 adds **no generator**. It adds three inputs to the existing ones:

1. documents of a known shape (section 3), so that one binding template fits
   every component;
2. a **node adapter** per backend, the only hand-written per-backend code;
3. a Mosaic roster source for the name check.

Two changes to existing tools are needed and are small: `gen_evidence` and
`tests/v0_compat.rs` must also accept contracts under
`code/packages/mosaic/*/src/` (today `is_package_spec_path` admits only
`code/specs/<p>.warrant` and `code/specs/contracts/<p>/<p>.warrant`).

### 5.2 Stories

* A story is a nullary model `story_<snake>() -> Slots`. Its display name is
  the snake name with `_` as a space and a leading capital: `story_size_sm`
  is "Size sm". VER04aa does not change this; a declared display name would
  need a small `story` form and is not proposed (pilot gap G5).
* `<Export>.stories.json` becomes a **generated file**, written from the
  contract by ground evaluation of each `story_*` model, and drift-checked in
  `BUILD`. The contract is the single source; MosaicBook (UI19) keeps reading
  the same JSON. Until the generator exists the gate checks the opposite
  direction: every story in the committed JSON equals its model (Appendix A:
  24 stories across the three pilots).
* `hostile_*` fixtures are written to a second generated file,
  `<Export>.hostile.json`, which MosaicBook shows in a "Hostile" group, so a
  person can see what the fuzzers found worth keeping.
* Every story gets, free, one subject example per operation: the generated
  test renders the selected source/variant story and compares its tree with
  `m_node`. Exact node shape, count and order checks apply to that selected
  source and variant. They do not require two layout variants or platform
  profiles to produce identical trees.

### 5.3 Tests per backend

```text
 contract --(warrant-grammar)--> corpus: (operation, slots, expected result) rows, language neutral
                                       |
 lane runner (per language, shared) ---+--- node adapter (per backend, Mosaic's)
                                       |
                    render story on the backend's simulated Kit -> List<Node> -> compare
```

| Backend (UI19 tier) | Lane language | Node adapter reads | Live today |
|---|---|---|---|
| `sim` (new: the IR interpreted directly) | Rust | the Mosaic IR after UI92's lowering | no; **first to build** (W2) |
| html (1) | Rust or TypeScript | the emitted DOM tree, parsed by the in-house HTML reader | no |
| webcomponent (1), react (1) | TypeScript | the recording Kit's node log | no |
| cairo (2), skia (2) | Rust | the paint-vm display list plus the a11y tree | no |
| qt (3), swiftui, compose, flutter, xaml | C++, Swift, Kotlin, Dart, C# | the recording Kit's node log (UI92 §7.3) | no |

**Honest status:** no adapter and no component binding exists. Every backend
row of every component report reads `not-live` until its adapter and its lane
runner exist. `not-live` is never printed as a pass (UI92 R7, CLAUDE.md rule
19).

The `sim` lane goes first because it needs no window, no browser and no new
lane runner: it is a Rust function from slots to nodes, bound with the
existing `evidence.bindings` format. It tests the component's *source*. Each
further backend tests the selected source/variant through its own emitter and
native-pattern adapters against the required behavior contract. Backends run
the same-profile stories; exact action/role/state/reachability/outcome parity
is required within that profile. Different profiles may have different layout
tree shape and order where their selected variant declares it, while retaining
the component interface and required behavior.

### 5.4 The binding file

One per package and lane, generated from a template and checked in:

```text
package mosaic_pkg_toolkit
spec code/packages/mosaic/mosaic-pkg-toolkit/src/Button.warrant
lane sim
op render      export=button::render       faults=drop-last-node,swap-two-nodes,empty-name,echo-escaped
op activate    export=button::activate     faults=fire-when-disabled,wrong-payload,missing-error
op focus_order export=button::focus_order  faults=reverse,include-disabled
op states      export=button::states       faults=drop-state
op paint       export=button::paint        faults=same-as-background,ignore-theme
```

## 6. Evidence (VER00 levels)

### 6.1 What each part of the file yields

| Part of the file | Evidence | Level | Pilot numbers |
|---|---|---|---|
| `model_*` examples | the models agree with hand-computed values | checks the contract, not a backend | 11 / 14 / 13 evaluate true |
| subject examples and stories | fixed inputs, exact expected trees and events | **E1** unit | 16 / 13 / 12 need a binding |
| claims over open axes (text, lists) | generated cases with shrinking | **E3** property | 15 / 18 / 18 claims |
| `input … hostile` blocks, hostile fixtures | fuzzing: no crash, no hang, error or data | **E4** fuzz | 9 / 7 / 7 input blocks |
| claims over closed axes only | every point checked | **E5** by exhaustion | Button: 48 points, 96 with themes |
| `bound` rows | limits at the edge and one past | E1 at the edge; resource claims **declared, not proved** | 5 / 4 / 4 |
| fault plans, negative controls | each named fault is caught | sabotage (VER04h §6) | section 6.4 |

### 6.2 E5, said carefully

A claim is E5 only when **every** variable it quantifies over ranges over a
finite roster or `Bool`, and the generator enumerated all of it. Button's
`variant × size × disabled` is 48 points; `states` and `paint` claims over
those are exhaustive. A claim that also quantifies over `label` is E3, and the
report says E3. VER29 §6.2's rule for "complete" applies unchanged.

SAT or SMT (`profile machine`) applies only where a component's *whole* state
is finite and a `machine` projection is written (6.5). No pilot needs it.

### 6.3 What no row here is

Not E6: nothing observes pixels, a real screen reader or a real window. The
`paint` operation is the resolved style, not what a GPU drew. Contrast ratio
cannot be stated without floats (VER04p). These are in every file's section 8.

### 6.4 Faults: everything under a component is unreliable

Every component file has a fault table, and every row is a fault the binding
injects through the lane's injected collaborators (CLAUDE.md rule 20: a fake
through a parameter, never a patch).

| Fault injected | Where | What must still hold |
|---|---|---|
| the Kit refuses to build node *k* | adapter's Kit | `render` is an error or the whole tree, never part of it |
| `render` runs twice, or out of order | lane runner | `render_is_pure` |
| the host ignores an event | scenario | the next render equals the last; nothing goes stale |
| the host delivers an event twice, late, or for a stale tree | scenario | `activate` on an index outside the tree is `UNKNOWN_NODE`; no panic |
| the host's handler fails | scenario | the next render of the same slots is unchanged |
| a slot value changes between `render` and `activate` | scenario | `activate` answers for the slots it was given |
| a list shrinks under a selected index | fixture | the `View` is `stale`, nothing is selected, nothing crashes |
| two lists disagree in length | fixture | the documented choice (Accordion: finding A-F3) |
| a theme file is unreadable or lacks a part | build | a compile error (UI94 §4.6), never a default paint |
| the rosters or stories file is truncated | gate | a fixed error, never "conforms" |
| the corpus is truncated or a row is corrupt | lane runner | the lane reports `not-live`, not zero failures |

Negative controls follow VER04h §6: each `faults=` entry is a deliberate
defect in a wrapper around the export, and the generated suite must fail under
it. A fault no test catches is a hole in the contract and fails the build.

### 6.5 Optional machine projection

A component whose view-state is a small closed set (a two-state toggle, a
dialog that is open or closed) may add a `profile machine` companion that
VER04y can check for reachability and dead states. It is an extra, never a
replacement for section 3, and it is out of scope until `machine` covers more
than `Bool` and `Bits<N>`.

### 6.6 Components that mount components

The contract of `Sheet` does not restate `Grid`. It treats the mounted
subtree as one node whose tag is the mounted export and whose slots are given;
the generated test substitutes the mounted component's **model** (a double,
VER37's shattering) or the real one. VER29's discharge rule then says how
strong the upper claim is: no stronger than the lower contract's evidence.
An upper claim that depends on a lower component with no contract is reported
`limited_by` that component.

## 7. Packaging and sharing

### 7.1 In the package

```toml
[contracts]
warrant = "1"               # the UI95 checklist and prelude version
missing = [                 # exports with no contract yet: shrink-only
  "Tabs",
  "Toast",
]
```

* The contract of export `X` is `src/X.warrant`. There is no path key to
  misspell.
* `[contracts]` joins the closed manifest schema of UI94 §3.7 and the section
  list of publishing-v1 §5. `*.warrant`, the generated `*.stories.json` and
  `*.hostile.json`, and `evidence/manifest.json` join the `.mospkg` allowlist.
* One name per line in `missing`, so two PRs that each remove a different
  name do not conflict. A git-derived ratchet with no list was considered: it
  is harder to read and gives an outside package nothing to declare (Q8).

### 7.2 The CI gate

For every package with a `mosaic-package.toml`:

1. `present` = exports with a `src/<Export>.warrant`. `missing` = the list.
2. `present ∪ missing` = `exports`, and `present ∩ missing` = ∅
   (`MOS-C110`, `MOS-C111`).
3. `missing(HEAD) ⊆ missing(merge-base)`. A new package, and a new export in
   any package, starts with a contract.
4. Every present contract passes: parse and check, model examples true,
   section 4, section 3's checklist, stories, prelude.
5. A package published as `stable` (publishing-v1) has an empty `missing`.

It is a small tool with shrink-only data, and a negative control proves the
gate fails when a name is added to `missing`. The first adoption may list only
exports the package had at the merge base; a new package lists none; and
`[contracts]`, once adopted, may not be removed.

**The tool** is `mosaic-warrant-gate`:

```text
mosaic-warrant-gate --package . --base origin/main --require-base   # a package's own BUILD
mosaic-warrant-gate --pilots <repo-root>             # the pilots, until C3/C5/C6
mosaic-warrant-gate --reconcile <repo-root>          # the full build of main
```

A package adopts it by adding `mosaic-warrant-gate` as a dev-dependency (so the
build tool sees the edge) and the first line to its `BUILD`. No package has yet.
A package `BUILD` that adopts `[contracts]` (brick W2) **must** pass
`--require-base`, which makes a run without `--base` a usage error (exit 2):
with no merge base a removed `[contracts]` would go unseen.

**It is not a global check** (owner rule, 2026-12-25: global checks consume
runners and stall the queue). It runs as part of a Mosaic package's own build,
so the build tool's affected-package detection runs it only for packages a PR
changes, or whose dependencies it changes. It also runs when the Warrant
tooling or the prelude changes, through a path filter the tool derives from
its own inputs. A PR that touches no Mosaic package or Warrant tool pays
nothing. When it is skipped it says "not run", never "pass".

Whole-repository properties cannot be judged from one package: every export
in every package covered, no orphan contract, the prelude identical
everywhere, and no drift between two PRs that each passed alone. These are
checked by a **reconciliation pass on the full build of `main`**, not on each
PR. A reconciliation failure on `main` is fixed by the next PR touching the
packages it names.

**Wired** in `ci.yml` as the step "Reconcile component contracts", in the
existing build job after "Full build on main merge", with no new job:

```yaml
- name: Reconcile component contracts
  if: ${{ !cancelled() && needs.detect.outputs.full_build == 'true' && github.ref == 'refs/heads/main' && matrix.os == 'ubuntu-latest' && matrix.shard_index == 0 }}
  timeout-minutes: 20
  shell: bash
  run: |
    cargo run --locked --manifest-path code/packages/rust/Cargo.toml -p mosaic-warrant-gate -- --reconcile .
    cargo test --locked --release --manifest-path code/packages/rust/Cargo.toml -p mosaic-warrant-gate -- --ignored
```

The second line is the exhaustive typo walk (about 240,000 edits). The crate's
own `BUILD` runs only a bounded slice, so that a PR build stays short (about
one minute); the build tool gives a `BUILD` no signal that it is in a full
build, so it cannot choose by itself. From an empty target the step takes about
5 minutes on 4 cores. A failure fails the job. It runs even when an earlier
step of the job failed, so an unrelated red package does not silently skip it. A build-tool test pins
the step, its condition and both commands.

**Accepted limit: the step's pin test.** A test in `go/programs/build-tool`
pins this step, but `ci.yml` is not an input of that package: every PR touching
only `ci.yml` would then pay a full build-tool test run to guard one step. The
test runs whenever build-tool is rebuilt and on every forced full build, so a
weakened step is caught by the next full build of `main` at the latest, and the
change is visible in the `ci.yml` diff.

### 7.3 Versioning: when a contract change forces a major

The contract is part of the public interface. The rule is deliberately
conservative, because "is this change weaker or stronger?" is not decidable in
general and a wrong "minor" breaks a consumer silently.

| Change to `<Export>.warrant` | Bump |
|---|---|
| comment only; a new `model_*` example; a `paint` *value* in the `.msl` | patch |
| a new claim, example, story, hostile fixture or `input` row that existing behaviour already meets; a new optional slot with a default | minor |
| any existing claim, example, bound, error, roster member, slot type, node shape or story **removed or changed**; a new required slot; a new error case a consumer must handle; a new prelude version | **major** (minor before 1.0, as publishing-v1 §7.1) |

This extends the breaking-change table of publishing-v1 §7.3 and gives its
Phase 7 "interface diff" a precise input: a **contract diff** over declaration
names and canonical bodies. The tool reports the minimum bump; a release with
a smaller bump is refused. A maintainer who knows a changed claim is strictly
weaker may not override the tool; they add the new claim (minor), deprecate
the old, and remove it at the next major.

### 7.4 How a consumer checks a dependency

| Check | What it establishes | Cost | When |
|---|---|---|---|
| (a) **Names**: the dependency's contract conforms to the dependency's own sources (section 4) | the contract describes this component, by name | milliseconds | every resolve; always |
| (b) **Use**: every slot, event and value the consumer's `.mll` passes exists in the dependency's contract | the consumer uses the interface that is promised | milliseconds | every build; this is UI94's cross-package check with the contract as the interface file |
| (c) **Digest**: the contract, corpus and evidence manifest hash to what `mospkg.json` says, and the archive's attestation verifies | these are the bytes the publisher's CI built and tested | one hash pass | every install |
| (d) **Replay**: run the dependency's corpus on the consumer's own simulated kit and backend | the component satisfies its contract *here* | seconds per component | first-party: in CI; third-party: before first use and on every version change |

(c) tells a consumer what the publisher's CI claims. Only (d) tells them it is
true on their backend. For a first-party package built in the same repository
the claim and the replay are the same run. For a third-party package the
recommendation is that (d) is mandatory (Q6).

### 7.5 What is hashed, signed and stored

`mospkg.json` gains, per export:

```json
{ "export": "Button",
  "contract_sha256": "…",          "corpus_sha256": "…",
  "evidence_manifest_sha256": "…", "rosters_sha256": "…",
  "prelude": "UI95 prelude 1",     "warrant_grammar": "0.9.0", "grammar_sha256": "…",
  "lanes": { "sim": "E5 96/96, E3 15 claims", "html": "not-live" } }
```

* **Hashed:** every file in the archive (publishing-v1 already does this), so
  the contract is covered with no new mechanism. The extra digests make the
  contract and its evidence addressable without unpacking.
* **Signed:** nothing new. The archive's SLSA build provenance, verified with
  `gh attestation verify` as publishing-v1 §8 requires, covers `mospkg.json`
  and through it every digest above. Tier labels follow VER31a; a
  post-quantum signature is whatever VER31a's gate says at that time.
* **A registry stores:** the archive, its attestation, and a small **contract
  index** per version: export names, `contract_sha256`, the roster member
  lists, and the per-lane evidence labels. The index lets a resolver answer
  "does 2.3.0 still have slot `selected-index`?" and compute the contract
  diff between two versions without downloading either archive.
* **Never trusted from the archive:** the evidence labels. They are the
  publisher's claim until check (d) reproduces them.

### 7.6 An outside party

1. They write the component and its `.warrant` in their own repository, with
   the same checklist and prelude. `warrant = "1"` says which.
2. Their CI runs the gate and at least the `sim` lane, and publishes the
   archive with provenance under **their** repository identity.
3. A consumer names that identity in `[sources]`, pins the archive digest in
   the lockfile, and runs checks (a) to (d). Nothing of the publisher's is
   executed to do so: the contract is data, the corpus is data, and the
   runner and adapters are the consumer's.
4. Another publisher can ship a **different implementation of the same
   contract** (same `contract_sha256`). A consumer can then swap one for the
   other knowing which claims both meet. This is VER37's
   contract-and-implementation split, reached with no extra mechanism.

### 7.7 Relation to the portable Warrant plans

Nothing here is Mosaic-specific below the adapter. The corpus is
`warrant-corpus-v2` (VER04r); the runners are the lane runners of
`VER-BACKLOG.d/portable-warrant.md`; the conformance kit
(`warrant-corpus-conformance-v1`) proves a third party's runner reads the
corpus correctly before its results are believed. When Warrant itself is
published, a Mosaic package depends on a Warrant grammar *version and digest*,
which `mospkg.json` records. Until Warrant's v2 corpus and runners exist,
checks (a), (b) and (c) are available and (d) is `not-live` outside the `sim`
lane.

## 8. Extending Warrant

| Need | Covered by Warrant today? | Decision |
|---|---|---|
| records, variants, `match`, `forall`, lists, bounds, hostile inputs, numbered errors | yes (v1; verified by running the pilots) | use as is |
| the subject's own spellings; a one-name roster; two-way name conformance | **no** | **VER04aa** (new, with this document) |
| text type and literals | specified (VER04l), not implemented | wait; hex with checked twins meanwhile |
| `map`, `all`, `any`, `count` | specified (VER04k WX-D2), `W0202 NotYetImplemented` | wait; pointwise `m_node(s, k)` meanwhile; ask to prioritise (Q7) |
| recursive types (a real tree) | specified (VER04s), not implemented | not needed: pre-order rows with `depth` |
| floats (contrast ratio) | specified (VER04p), not implemented | gap G3, recorded |
| corpus encoding of records and variants | specified (VER04r S11), not implemented | needed for non-Rust lanes |
| import (a shared prelude) | no | not proposed; byte copy with a gate (Q5) |
| stateful objects | VER04m | not used: the host owns state |

Only one genuine gap needed a new specification.

## 9. Rollout bricks, leaf to root

Counted on the worktree at `6f9395c7c8d`: 61 exports in 24 packages under
`code/packages/mosaic`, and the application roots under
`code/programs/mosaic`. Each brick is one PR with its own changelog shard.
Sizes: **H** fits a Haiku agent given a template and a sibling example;
**S** fits a Sonnet agent; **S+** needs a Sonnet agent with a human review of
the design choices.

### 9.1 Tooling first

| Brick | Content | Size |
|---|---|---|
| W0 | Kernel: the prelude file, measured limits, the `Role` roster, and one contract per kernel primitive (`HostButton`, `Text`, `Column`, `Row`, …) stating focus, activation gestures, and hover/focus/pressed | S+ |
| W1 | The gate (section 7.2) and the name check (section 4) as a real tool on the Mosaic parsers and `warrant-grammar`; the mutation test and its negative controls. Replaces the prototype `check_pilots.py`. | S+ |
| W2 | `sim` lane: `gen_evidence` and `v0_compat` accept package contracts; the Rust node adapter; Button live end to end | S+ |
| W3 | Stories generator: `<Export>.stories.json` and `.hostile.json` from the contract, drift-checked | S |
| W4 | Contract diff tool and the version rule (section 7.3) | S |
| W5 | `mospkg.json` fields and consumer checks (a) to (c) | S |
| W6+ | One brick per further backend adapter, in UI19 tier order | S each |
| X0–X6 | VER04aa slices; X3 can precede the syntax | see VER04aa §12 |

W1 is the first brick: it makes the rule enforceable before the second
contract is written. W0 and W1 can run in parallel.

### 9.2 Components

A component brick is: write `src/<Export>.warrant` from the nearest pilot,
run the gate, file each finding as a GitHub issue, remove the name from
`missing`. Batches are sized so a reviewer reads at most about 2,000 lines.

| Brick | Package | Exports | Size |
|---|---|---|---|
| C1 | std-foundation | `BodyText`, `CaptionText`, `DisplayText`, `HeadingText`, `FoundationIcon` | H (Button without events) |
| C2 | std-foundation | `Surface` (takes child nodes: the first contract with a node slot) | S+ |
| C3 | toolkit, no list | `Button` (pilot), `Badge`, `Spinner`, `Tooltip`, `Radio` | H |
| C4 | toolkit, one event | `Alert`, `Toast`, `EmptyState`, `Modal`, `InputGroup`, `Field` | S |
| C5 | toolkit, one list | `SegmentedControl` (pilot), `ButtonGroup`, `Breadcrumb`, `Nav`, `Navbar`, `Tabs` | H to S |
| C6 | toolkit, two lists or two events | `Accordion` (pilot), `ListGroup`, `Select`, `DropdownMenu`, `Pagination` | S |
| C7 | toolkit, the rest | `RecordList`, `Checkbox`, `Input`, `NumberInput` | S |
| C8 | std-controls (depends on toolkit, std-foundation) | `Button`, `Checkbox`, `Input`, `NumberInput`, `Slider` | S (first contracts that mount another package) |
| C9 | grid | `Column`, `Cell`, then `Grid`, `RowHeaderGrid` | S, S+ |
| C10 | leaf single-export packages, small | `Card`, `Dialog`, `RatingControls`, `ReviewActions`, `SessionProgress`, `ProjectNav` | S, two or three per PR |
| C11 | leaf single-export packages, medium | `Calendar`, `ChecklistRun`, `DraftEditor`, `DeckStatsPanel`, `ReviewHistoryPanel` | S, one per PR |
| C12 | dependents | `ReviewCard` (rating-controls), `NoteEditor` and `Notes` (draft-editor, toolkit), `Sheet` (grid, toolkit), `CardBrowser` (toolkit) | S+, one per PR |
| C13 | very large | `CollectionActions` (24 slots), `NoteTypeEditor` (36), `DeckOptionsPanel` (50), `SpiceWorkbench` (130 slots, 47 events) | S+; split first (below) |
| C14 | application roots under `code/programs/mosaic` | one per app | S+ |

A contract for a 130-slot component is not reviewable. C13 therefore begins
with an issue per component asking whether it is split into sub-components
first; the contract follows the split. This is a finding of this design, not
a decision it takes.

Order: W1, W0 → C1, C3 → W2, W3 → C4 to C7 → C8, C9 → C10, C11 → C12 → C13 →
C14. Within a package the `missing` list shrinks one PR at a time.

## 10. What the pilots found

Writing three contracts found ten things in three components. They are filed
as #22909 (SegmentedControl), #22911 (Accordion) and #22913 (Button); the contract describes the
component **as it is** and marks the finding (Q3).

| Id | Component | Finding | Verified how |
|---|---|---|---|
| SC-F1 | SegmentedControl | `disabled` has no visible effect: neither theme has a `state` block | read both `.msl` files; the gate finds no state roster |
| SC-F2 | SegmentedControl | no group role or accessible name on the root | read the `.mll` |
| SC-F3 | SegmentedControl | every option is a tab stop; no roving focus | read; needs a kernel contract to state |
| SC-F4 | SegmentedControl | the `.mll` writes `selectedIndex`, the `.mil` `selected-index` | read; UI94's one-spelling rule removes it |
| A-F1 | Accordion | `open-index` is declared and never read by the layout; every body always renders | read the `.mll` |
| A-F2 | Accordion | no expanded/collapsed state is exposed | read |
| A-F3 | Accordion | behaviour when `bodies` is shorter than `headers` is unspecified | read; **not run on any backend** |
| A-F4 | Accordion | the one story has empty fixtures | the gate: 1 story in the JSON, 6 in the contract |
| B-F1, B-F2 | Button | recorded in the file's section 9 | read |

## 11. Decisions

The owner approved every recommendation below on 2026-12-25.

| # | Question | Decision |
|---|---|---|
| Q1 | Name the extension `VER04aa`, or use the unused `VER04q`? | `VER04aa`. `q` may be held; the rename is mechanical. |
| Q2 | Contract inside the package (`src/<Export>.warrant`), or under `code/specs/contracts/` as VER37 D18 says? | Inside the package: it must ship in the archive, and an outside publisher has no `code/specs`. Amend D18 to allow "the package that owns the subject". |
| Q3 | Does a contract describe the component as it is, with defects filed as issues, or as it should be? | As it is. A contract that fails on day one teaches people to ignore it. A fix changes the contract in the same PR. |
| Q4 | Limits 16,384 bytes, 1,024 items, 4,096 nodes? | Treat as placeholders; W0 measures on the slowest tier-1 backend and fixes them. |
| Q5 | Shared prelude by gated byte copy, or a Warrant import? | Byte copy now. Import is a larger language change with its own versioning questions; revisit when VER37 lands. |
| Q6 | Must a third-party package's corpus be replayed locally before use? | Yes. An attestation says who built it, not that it holds on your backend. |
| Q7 | Prioritise VER04l slice T1 (text literals) and VER04k WX-D2 (`map`/`all`)? | Yes, before brick C4. They remove the hex twins and the pointwise models, about a third of each pilot file. |
| Q8 | `missing` list in the manifest, or a git-derived ratchet? | The list: readable, mergeable line by line, and usable outside this repository. |
| Q9 | Version rule: any change to an existing claim is major? | Yes. The alternative needs a proof that the new claim is weaker, which nothing can give today. |
| Q10 | Split the four very large components before writing their contracts? | Yes; ask per component in C13. |
| Q11 | Is the literal prefix `n"…"` acceptable? | Yes: it matches `b"`, `t"`, `c"`. |

## Appendix A. What was run

Run against `main` at `bc991ac5fb1` (with the resolver's PR merged in), read
only. A.1 was rerun with the pilots in place, where the sweep sees them.

**A.1 The repository's own sweep (unchanged tree).**

```text
cd code/packages/rust && cargo test --locked --offline \
   -p coding_adventures_warrant_grammar --test v0_compat
test result: ok. 8 passed; 0 failed
```

With the pilots under `code/specs/contracts/`, the sweep parses and checks all
three on every CI run. It does not ground-evaluate examples; A.2 does.

**A.2 The pilots, through the repository's parser and checker.** A scratch
driver (a path dependency on the repository crate, no other dependency;
not committed, since it would be a new Cargo root) makes the same four calls as `check_document` in `v0_compat.rs`
(`SourceText::admit`, `capture_layout`, `parse_document`, `check_warrant`),
then ground-evaluates every example with `codegen::Evaluator`. On
`state-machine.warrant` it reports 312 declarations, 12 examples true and 74
needing a binding, the numbers in that contract's README.

```text
wcheck Button.warrant SegmentedControl.warrant Accordion.warrant
Button.warrant:           OK parse+check; 115 declarations; examples 11 true, 0 false, 16 need a binding; 15 claims classified
SegmentedControl.warrant: OK parse+check; 115 declarations; examples 14 true, 0 false, 13 need a binding; 18 claims classified
Accordion.warrant:        OK parse+check; 107 declarations; examples 13 true, 0 false, 12 need a binding; 18 claims classified
```

`compile_warrant_to_tfv` (VER04e example vectors) **refuses** all three
(`W0701` on a model call, `W0702` on a non-equality example). It refuses
`state-machine.warrant` and `lz77.warrant` the same way, so this is the
generator's present reach and is the work of brick W2, not a pilot defect.

Three deliberate typos in the v1 text were each caught:
`Part_buton` → `W0202 UnboundName`; `s.open_idx` → `W0301 NoSuchField`;
an expected count of 6 for 5 → the example evaluates false.

**A.3 The prototype gate.**

```text
python3 code/specs/contracts/mosaic-component-pilots/prototype/check_pilots.py . code/specs/contracts
Button.warrant: PASS            9 rosters, 36 names, 43 text pairs, 12 of 12 stories
SegmentedControl.warrant: PASS  7 rosters, 22 names, 50 text pairs, 11 of 11 stories
Accordion.warrant: PASS         7 rosters, 18 names, 35 text pairs,  1 of 1 story
prelude: byte-identical in all three files; node shape: identical
negative controls: 12/12, 7/7, 4/4 caught          exit 0
```

The 23 controls mutate one thing each, in the contract or in an in-memory copy
of a component source, and require the matching diagnostic: a misspelt part,
value, state or event; a dropped slot or tag; the camelCase spelling
`selectedIndex`; a component that adds a value, an event, a part, a tag, a
payload field or a style state; a retyped slot; a wrong hex digit; a stand-in
that drifts; a changed or added story; a theme that misspells a part.

The prototype is regular expressions over edition-1 syntax, about 330 lines.
The first version of it wrongly read the `layout Button {` header as a tag and
let two controls survive; both were caught by the controls themselves and
fixed. It is a demonstration that the checks are decidable and that they
fail when they should. It is not the tool; brick W1 is.

**A.4 Not run, and therefore not claimed.** No binding or node adapter
exists, so no claim and no subject example has run against any backend. The
`--| [VER04aa]` lines are read by the prototype only. Runtime facts stated in
the pilots from reading the sources (that a disabled `HostButton` suppresses
its event on every backend, that `onSelect` delivers the index, what a short
`bodies` list does) are inferred, and each is written as a claim so that the
first live lane will confirm or refute it.

## Appendix B. Files

| File | What it is |
|---|---|
| `code/specs/UI95-mosaic-component-warrants.md` | this document |
| `code/specs/VER04aa-warrant-external-names.md` | the Warrant extension |
| `code/specs/contracts/mosaic-pilot-button/mosaic-pilot-button.warrant` | pilot 1, Button (generated from its template) |
| `code/specs/contracts/mosaic-pilot-segmented-control/mosaic-pilot-segmented-control.warrant` | pilot 2, SegmentedControl |
| `code/specs/contracts/mosaic-pilot-accordion/mosaic-pilot-accordion.warrant` | pilot 3, Accordion |
| `code/specs/contracts/mosaic-component-pilots/prototype/templates/*.warrant.in` | the readable sources: text written as `<<…>>` |
| `code/specs/contracts/mosaic-component-pilots/prototype/build_pilots.py` | expands `<<text>>` to `b"hex"` plus its `t"…"` twin and writes the three pilots |
| `code/specs/contracts/mosaic-component-pilots/prototype/check_pilots.py` | the prototype gate and its 23 negative controls |
| `code/specs/contracts/mosaic-component-pilots/prototype/RESULTS.txt` | the full output of A.2 and A.3 |
