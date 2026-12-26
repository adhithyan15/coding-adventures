# BR04 — A DOM the repository owns, reached only through an injected port

**Status:** Draft, 2026-12-22; status revised 2026-12-25. Of §5 to §9, only
brick B1 of §12 is implemented: the `DomPort` contract with its recording and
hostile fakes, in
[`typescript/dom-port`](../packages/typescript/dom-port/README.md) (PR #22540,
which also carries `dom-core` hardening). There is no `setMarkup` (§5.3), no
browser adapter, no wasm binding and no migrated consumer yet.

**Canonical (owner decision, 2026-12-25: "BR04 DomPort").** `DomPort` is the
one contract that replaces `jsdom`, `happy-dom` and Testing Library DOM tests.
Where [D21a](D21a-typescript-capability-lane.md), [TF00](TF00-portable-test-framework.md),
[B06](B06-zero-dependency-migration.md), [B06b](B06b-vitest-exit-and-host-ports.md)
or [VER00](VER00-verified-shipping-program.md) describe the DOM contract or its
fakes, this spec governs. `ui` stays the capability category that
`required_capabilities.json` declares ([D21](D21-capability-cage.md)).
**Tracked by:** [#22450](https://github.com/adhithyan15/coding-adventures/issues/22450)
and the issues listed in §12.
**Builds on:** [BR02](BR02-venture-completion-roadmap.md) (P4: a real DOM),
[BR03](BR03-html-tree-builder.md) (tree construction),
[F01](F01-state-machine.md), [F07](F07-state-machine-markup-language.md),
[F08](F08-declarative-tokenizer-state-machines.md),
[F09](F09-state-machine-source-compiler.md) (serializable state machines and
the code generated from them), [UI92](UI92-mosaic-verified-building-blocks.md)
§7 (the `DomPort` and the recording `Kit`),
[VER00](VER00-verified-shipping-program.md) §8 (security audit, capabilities
as arguments), [VER15](VER15-weakness-registry.md) (weakness registry) and
[spec 13](13-capability-security.md) (capability security).
**Rules applied:** `CLAUDE.md` rules 14 (literate code), 16 to 20 (injected
narrow interfaces, capabilities, smallest authority, defence in depth, no
monkey patching).

---

## 1. Why this exists

Venture's HTML and Web Component interaction gate
(`code/programs/mosaic/venture-browser/host/web/VentureChromeInteraction.test.js`)
runs the JavaScript that `mosaic-emit-html` and `mosaic-emit-webcomponent`
generate. It runs it inside `jsdom` in Node. Three problems follow.

1. **A third-party parser sits on the test path.** `jsdom` 25 depends on
   `parse5` 7.x, and GHSA-wp8c-jm64-5g84 (high: denial of service through
   incorrect low-surrogate pairing) failed the Venture Windows matrix
   (#22437). PR #22356 upgrades Venture to `jsdom` 31.3.0. That fixes the
   advisory, not the dependency. The 27 other `package.json` files that use
   `jsdom` all lock `parse5` 7.3.0 today (§9.3), inside the advisory's range.
2. **The generated code relies on ambient globals.** The generated runtimes
   read `document`, `window` and `customElements` directly, subclass a global
   `HTMLElement`, and find their host through `window.mosaicHost`. The test
   makes that work by copying nine `jsdom` globals onto `globalThis`, which is
   the monkey patching that `CLAUDE.md` rule 20 forbids, and the ambient
   authority that rules 16 and 17 forbid. The owner's words: "None of the code
   should be relying on real things being present."
3. **The repository already owns most of an HTML stack**, but none of it is
   verified to the standard VER00 now sets. `dom-core`, `html-lexer`,
   `html-tree-builder`, `html-parser` and the `state-machine` family were
   written before that standard. The owner, 2026-12-22: "most of the code was
   written before we decided to drastically up the requirements for
   validation. So, we probably need to take a deeper look at these state
   machines and make sure that they actually do what they claim."

The owner's goals, in order:

- **G1. A narrow DOM port.** Generated runtimes and every library take a small
  DOM capability as a parameter and never touch ambient globals. Fakes can
  inject hostile input. The existing tests run against a fake, without
  `jsdom`.
- **G2. A DOM the repository owns, in Rust**, small, well tested and bounded
  in every dimension, as one implementation of that port.
- **G3. Serializable state machines and generated code.** The HTML parsing
  logic, and DOM operations where they fit, are expressed as serializable
  state machines, so every language's code is generated rather than written
  by hand, and every language is checked against the same verification goals.
- **G4. A pure JavaScript/TypeScript HTML parser and DOM**, generated from the
  same definitions, that replaces `jsdom` and `parse5` in the browser and in
  Node.
- **G0, added by the owner before any of the above: audit first.** Treat every
  existing component as unverified. Check each claim it makes before building
  on it. Generation (G3) and the TypeScript stack (G4) start only after the
  audits of what they depend on are done.

## 2. What exists today

Measured against `origin/main` at `7970fbd0eb` on 2026-12-22.

| Component | Size | What it claims | Evidence today |
|---|---|---|---|
| `rust/dom-core` | 177 lines | "Small DOM tree model": document type, element, text, comment and processing-instruction nodes | One test. No bounds. Derived `Clone`, `PartialEq`, `Debug` and the compiler's `Drop` all recurse once per tree level, so a deep enough tree overflows the stack (§4.2). |
| `rust/html-lexer` | 1,162 hand-written lines plus a 16,973-line module generated from `html1.lexer.states.toml` (8,314 lines) | WHATWG tokenizer states, generated through `state-machine-source-compiler` | 22 test files, html5lib tokenizer conformance. `tests/generated_source_test.rs` checks `generated_html1.rs` against its TOML. `generated_html_skeleton.rs` is "kept by hand in rustfmt's shape" and nothing checks it against `html-skeleton.lexer.states.toml`. |
| `rust/html-tree-builder` | 5,086 lines | WHATWG §13.2.4 to §13.2.6 and §13.4, one type per specification concept (BR03) | 2,645 of 2,655 corpus cases. Output depth capped at 512, the open-element stack at 512, active formatting at 64 after a marker. No cap on node count, attribute count, attribute size or text size. Parse errors by code not written (BR03 §5 step 5, #22240). |
| `rust/html-parser` | about 63,000 lines | Venture's production parser | html5lib conformance; post-parse repair passes shaped to corpus cases (BR03 §1). |
| `state-machine` runtimes | 16 language directories: C#, Dart, Elixir, F#, Go, Haskell, Java, Kotlin, Lua, OCaml, Perl, Python, Ruby, Rust, Swift, TypeScript | DFA, NFA, PDA, modal machines with tracing (F01) | Per-language unit tests. No shared corpus and no cross-language comparison. Only Rust has the transducer that the lexer runs on; the TypeScript package has `dfa`, `nfa`, `pda`, `modal` and `minimize`, and no transducer. |
| `rust/state-machine-source-compiler`, `-tokenizer`, `-markup-(json-)(de)serializer` | — | F07 and F09: canonical `.states.toml`/`.states.json`, generated Rust source | Per-crate tests. Not audited against hostile definitions. |

**The DOM surface the generated runtimes use.** Counted from the runtime
templates in `mosaic-emit-html/src/pipeline.rs` (`HTML_RUNTIME_TEMPLATE`, 890
lines) and `mosaic-emit-webcomponent/src/{pipeline,lib}.rs`:

| Group | Operations |
|---|---|
| Tree reads | `querySelector`, `querySelectorAll`, `closest`, `contains`, `getElementsByTagName`, `localName`, `tagName`, `textContent` (read), `dataset` (32 reads in the HTML runtime) |
| Tree writes | `innerHTML` (read once, then written on every render), `textContent` (write), `appendChild`, `replaceChildren`, `remove`, `createElement`, `document.body` |
| Attributes | `getAttribute`, `setAttribute`, `removeAttribute`, `hasAttribute`, `style.cssText` |
| Form state | `value`, `valueAsNumber`, `checked`, `indeterminate`, `disabled`, `readOnly`, `selectionStart`, `selectionEnd`, `selectionDirection`, `setSelectionRange`, `scrollTop` |
| Focus | `focus`, `document.activeElement` |
| Events | `addEventListener` on an element and on `window`, `dispatchEvent`, `new CustomEvent`, `preventDefault`, event `target`, `key`, `ctrlKey`, `metaKey`, `isComposing`, `button`, `pointerId`, `clientX`, `clientY`, `setPointerCapture` |
| Geometry | `document.elementFromPoint`, `getBoundingClientRect` |
| Components | `class … extends HTMLElement`, `customElements.define`, `attachShadow`, `shadowRoot`, `observedAttributes`, `connectedCallback`, `attributeChangedCallback` |
| Host | `window.mosaicHost.getProps`, `window.mosaicHost.handleEvent`, `window.opener` |

That is about 60 members, not the 25 first estimated, because form state,
pointer events and geometry are counted. The port of §5 groups them into seven
narrow sub-ports so that no consumer receives more than it uses.

## 3. Principles

1. **No ambient DOM.** No reusable code names `document`, `window`,
   `customElements`, `HTMLElement` or `globalThis`. The application boundary
   (the generated `index.html` bootstrap, a test, a host shell) builds the port
   and passes it in. There is no default implementation (UI92 §7.2).
2. **Audit before trust.** A component is a dependency of new work only after
   its audit brick (§4) is closed. An audit that finds a false claim files the
   gap as its own issue and fixes it as its own brick.
3. **Bounded everywhere.** Every operation over untrusted input has a stated
   limit on depth, node count, attribute count, attribute and text size, and
   steps. Hitting a limit returns a typed error or a documented, diagnosed
   truncation. It never crashes, recurses without bound, or runs in
   super-linear time.
4. **No recursion on input depth.** Tree walks, `Drop`, `Clone`, equality,
   serialization and selector matching use explicit stacks, so the native
   stack depth is independent of the input.
5. **One definition, every language.** Where logic is a state machine, it is
   written once as data (F07/F08) and compiled into each language (F09). Each
   language passes the same corpus and produces the same trace. Hand-written
   code is limited to small primitives that each language implements once and
   verifies against the shared corpus.
6. **Sealed handles.** A node handle is opaque. It cannot be forged,
   serialized, or used to reach the port's internals or the real DOM (VER00
   §8.6.4).

## 4. Layer 0 — audit what exists

### 4.1 Method, the same for every audit brick

1. **List the claims.** Every claim in the component's README, its spec (F01,
   F07, F08, F09, BR03) and its doc comments, each with a file and line.
2. **Check each claim with a failing-first test.** For a true claim, the test
   passes, and a deliberate mutation of the code makes it fail. For a false
   claim, the test fails, the gap is filed, and the test lands with the fix.
3. **Conformance.** html5lib tokenizer and tree-construction suites for the
   lexer and tree builder, in both scripting modes, against WHATWG text, with
   the expected-failure list allowed only to shrink.
4. **Hostile corpus, mapped to CWE** (§10). At least: 20, 79, 116, 400, 674,
   770, 835, 1050, plus 787 in spirit (an index past a length, a slice past
   its end) and 190 for length arithmetic.
5. **Oracles with negative controls.** Every oracle is shown to reject a
   known-bad output before its passes count.
6. **Mutation checks.** At least one hand-made mutant per claim, and
   `cargo-mutants` (or the language's equivalent) where it runs, with
   surviving mutants listed in the brick's evidence.
7. **Cross-language agreement** for the `state-machine` runtimes: one shared
   corpus of machine definitions and inputs, run in every language, with
   traces and outputs diffed against the Rust reference (§4.3).

### 4.2 First finding: `dom-core` recursion

`dom_core::Node` and `Element` own their children in a `Vec<Node>`. The
compiler's drop glue, and the derived `Clone`, `PartialEq` and `Debug`, each
recurse once per level. A tree 100,000 levels deep (a few megabytes of
`<div>`s, or any caller that builds one) overflows the native stack and
aborts the process, which no caller can catch (CWE-674). `html-tree-builder`
never emits such a tree, because it caps output depth at 512, but `dom-core`'s
fields are public and its other producers are not capped. The fix is
iterative `Drop`, `Clone` and `PartialEq`, and a `Debug` that stops at a
stated depth. This is brick A1, #22451 (§12).

### 4.3 The cross-language corpus

`code/specs/data/state-machine-corpus/` will hold machine definitions in the
canonical `.states.json` form (F07) and, for each, input sequences with the
expected accept or reject result and the expected trace. Every runtime gets a
small runner that reads the corpus through an injected file capability and
prints traces in one canonical line format. CI diffs every language against
the Rust reference. A language that lacks a machine kind (TypeScript has no
transducer) records it as a declared gap, not a pass.

## 5. Layer 1 — the `DomPort` contract

UI92 §7.2 names a `DomPort` as the substrate of the web `Kit`. This spec
defines it. It is written first in TypeScript (the runtimes are JavaScript)
and later generated from the contract tables of §8.3.

### 5.1 Shape

```text
 generated runtime (main.js, VentureChrome.js)
   mount({ dom, host, root })            ← no top-level side effects
        │ calls only
        ▼
   DomPort = { tree, attributes, forms, focus, events, geometry, components }
        │ implemented by
   ┌────┴──────────────┬───────────────────────────┬──────────────────────┐
   ▼                   ▼                           ▼                      ▼
 browser adapter    recording fake (TS)      hostile fake (TS)      Rust DOM via wasm
 (thin, real DOM;   records calls, builds    replays fault plans     (§7, later)
  application       an in-memory tree        (§6)
  boundary only)
```

- **`tree`**: `query(root, selector)`, `queryAll(root, selector)`,
  `closest(node, selector)`, `contains(ancestor, node)`,
  `byTagName(root, name)`, `localName(node)`, `text(node)`,
  `setText(node, text)`, `create(name)`, `append(parent, child)`,
  `replaceChildren(parent, ...children)`, `remove(node)`, and a
  transitional `setMarkup(node, markup)` (§5.3).
- **`attributes`**: `get`, `set`, `remove`, `has`, `data(node, key)` (the
  `dataset` read), `setStyleText`.
- **`forms`**: value, number value, checked, indeterminate, disabled,
  read-only, selection start, end and direction, `setSelectionRange`, scroll
  position.
- **`focus`**: `focus(node)`, `active()`.
- **`events`**: `listen(target, type, handler)` returning a disposer, and
  `dispatch(target, event)`. The port's event object is a frozen plain record
  with only the fields of §2. `listenHost(type, handler)` replaces
  `window.addEventListener`.
- **`geometry`**: `elementAt(x, y)`, `rect(node)`, `capturePointer(node, id)`.
- **`components`**: `define(tag, lifecycle)` where `lifecycle` is a plain
  object of callbacks or a class instance (hooks are read once, from the object
  and its class chain, never from `Object.prototype`), and `attachShadow(host)`. The generated code no longer
  writes `class … extends HTMLElement`; the browser adapter writes that one
  class itself.

The Mosaic host (`getProps`, `handleEvent`, the opener) is **not** part of the
DOM port. It is its own injected port, which closes #22286's
`window.mosaicHost` service locator for these two backends.

### 5.2 Handles and budgets

- A node is an opaque handle, branded with a private symbol held by the port
  that made it. Every operation checks the brand and rejects a handle from
  another port or a forged one (VER00 §8.6.4: "construction is sealed").
- Each port is constructed with a frozen `DomBudget`: maximum depth, node
  count, attributes per element, attribute name and value bytes, text bytes,
  bytes of one text result (`tree.text`, `outline`),
  markup bytes, component definitions, listeners per node, nested dispatch and lifecycle-callback depth, callbacks per operation, and selector length,
  complexity and matching steps (a compound test is one step; a scan of a
  `class` value is one, plus one per 64 characters). A budget can only be lowered when it
  is passed on.
- A tree change happens whole or not at all, also when the caller's stack is
  nearly exhausted, and its `connected` calls are reserved before it is made.
  `replaceChildren` may be given nodes nested in each other: each becomes a
  direct child, so depth is measured on, and `connected` sent once for, the
  tree the move makes.
- Exceeding a budget throws `DomBudgetError` with the limit's name. The fake
  never truncates silently.

### 5.3 The `innerHTML` problem

The HTML runtime renders by building a string from a template and assigning
`root.innerHTML`. Every render therefore parses markup, so a fake must contain
an HTML fragment parser. It is also the injection sink of #22266. Two steps:

1. **Transitional.** `tree.setMarkup(node, markup)` exists so the runtime can
   move onto the port without an emitter rewrite. The fake implements it with
   a small bounded fragment parser (#22462) for the markup the emitters produce, and
   rejects everything else (scripts, event-handler attributes, `javascript:`
   URLs, unknown raw-text elements). It is marked as a sink in the contract
   and counted by a shrink-only ratchet.
2. **Final.** The emitter compiles each template into a structured node
   program (create, set attribute, set text, append), and `render()` runs it
   through `tree` operations. `setMarkup` is then deleted. That removes the
   CWE-79 sink class from the runtime rather than escaping it more carefully (#22467).

### 5.4 Fakes

- **Recording fake**: an in-memory tree that implements the whole port and
  records every call. Tests assert on the tree and on the dispatched events.
- **Hostile fake**: wraps the recording fake with a fault plan (§6) chosen by
  the test.

Both live in one TypeScript package, `@coding-adventures/dom-port`, with zero
runtime dependencies and `required_capabilities.json` declaring none.

## 6. Fault plans for the hostile fake

| Fault | What it injects | CWE |
|---|---|---|
| hostile text | `<`, `&`, quotes, `{{`/`}}`, NUL, lone surrogates (the parse5 advisory class), bidi controls, 1 MB strings | 79, 116, 20, 176 |
| hostile attributes | `on*` names, `javascript:` and `data:` URLs, duplicate names, names that are not valid XML names, values over budget | 79, 20, 770 |
| deep or wide trees | depth and node count at and past budget | 674, 400, 770 |
| throwing port | every operation throws on its n-th call | 703, 754 |
| detached targets | events for removed nodes, handles from another port, forged handles | 416 in spirit, 639 |
| re-entrant dispatch | a handler that dispatches again, up to and past the nesting budget | 674, 835 |
| event storms | thousands of events in one tick | 400, 1050 |
| hostile selectors | very long or deeply nested selectors, selector syntax the subset does not support | 400, 1333 (no regex is used, but the class is checked), 20 |
| geometry lies | NaN, infinities, negative sizes, a point outside every node | 20, 369 |

## 7. Layer 2 — the Rust DOM

`dom-core` grows into the real DOM of BR02 P4, one bounded brick at a time.

| Capability | Design | Bound |
|---|---|---|
| Node identity | an arena of nodes with `NodeId`, parent, first child, next sibling. `html-tree-builder`'s arena is the starting point; the two converge into one. | node count |
| Mutation | append, insert before, remove, replace children, set attribute, set text; each checks hierarchy rules (no cycles) | depth, node count, attribute count and bytes, text bytes |
| Traversal | explicit-stack iterators, never recursion | none needed: O(nodes) time, O(depth) heap |
| Selectors | the subset in §2 only: type, `#id`, `.class`, `[attr]`, `[attr=value]`, compound and comma lists, descendant combinator. A hand-written matcher with no regex. | selector length and parts; matching is O(nodes × parts) |
| Serialization | WHATWG §13.3, with escaping of text and attribute values | output bytes |
| Fragment parsing | `html-tree-builder::parse_fragment` with added node, attribute and text budgets | all of the above, plus steps |
| Events | capture, target and bubble phases as a three-state machine with a dispatch path computed once | nesting depth, listeners per node |

The JavaScript binding is a wasm build that implements `DomPort`. Its first
use is a differential test: the TypeScript fake and the Rust DOM run the same
scenario corpus and must produce the same trees and dispatches.

## 8. Layer 3 — serializable state machines

### 8.1 Already generated

`html-lexer`'s tokenizer is written as `html1.lexer.states.toml` (F08) and
compiled to Rust by `state-machine-source-compiler` (F09). Before anything
else is generated from it, the audit bricks for the lexer, the source
compiler, the markup (de)serializers and the runtimes must close (§4).

### 8.2 Tree construction as a machine

Tree construction is a pushdown machine. Its states are the 21 insertion modes
(BR03 §3), its input is the token stream, and its auxiliary memory is the
stack of open elements, the list of active formatting elements, the template
mode stack and two element pointers. Most of WHATWG §13.2.6 is a table:
"in mode M, on a token of kind K with tag name in set S, do actions A". So:

- **Rule tables, as data.** A new F-series format (an extension of F07,
  written as its own spec before any code) holds, per mode, an ordered list of
  `(token kind, tag-name set, guard) → actions`. Tag-name sets and scope
  definitions (default, list item, button, table, select) are data.
- **A closed action vocabulary**: insert an element, insert a character or
  comment, push, pop until, switch mode, switch the tokenizer state,
  reprocess, acknowledge self-closing, set `frameset_ok`, parse error with a
  code.
- **Where a table cannot express it**: the adoption agency algorithm
  (§13.2.6.4.7), reconstructing the active formatting elements, foster
  parenting and the Noah's Ark clause are loops over the auxiliary structures,
  not state transitions. They become **named primitive actions** that each
  language implements once, about 300 lines in all, and that are verified by
  the shared html5lib corpus in every language. They are not hidden: the table
  names them, and the trace records each call.
- **Proof of the idea first**: one mode (`InHead`) generated and run
  differentially against the hand-written Rust builder on the whole corpus,
  before any other mode moves.

### 8.3 DOM operations

DOM operations are mostly not state machines. They are a contract. The
contract (§5) is written once as data (operation, parameters, budget checks,
errors), and the port interface and the recording fake are generated per
language from it. Event dispatch phases are a real state machine and use F07.

## 9. Layer 4 — the JavaScript and TypeScript stack

### 9.1 What it is

A TypeScript lexer, tree builder and DOM, generated from the same definitions
as the Rust ones, running on the TypeScript `state-machine` runtime. It
replaces `jsdom` and `parse5` in tests and serves as the in-browser parser
where one is needed. It starts only after the audits of §4 and the generators
of §8 are done.

### 9.2 Prerequisites found by this spec

- The TypeScript `state-machine` package has no transducer, which the lexer
  runs on. It needs one, verified against the shared corpus (§4.3).
- The source compiler emits only Rust today. A TypeScript back end is a
  separate brick.

### 9.3 The other `jsdom` consumers

All 27 lock `parse5` 7.3.0, inside the range of GHSA-wp8c-jm64-5g84 (checked
from each `package-lock.json`, 2026-12-22). Most use `jsdom` only as a vitest
environment, which supplies ambient globals to code under test. Moving them
off `jsdom` means the code under test takes a `DomPort`, not that the
environment is swapped.

| Wave | Packages | `jsdom` use |
|---|---|---|
| Mosaic hosts | `programs/mosaic/{task-app,journal-app}/host/web` | vitest environment |
| Mosaic libraries | `typescript/{mosaic-flux-html,mosaic-flux-webcomponent}` | vitest environment |
| Forme and UI | `typescript/{forme-authoring-editor,forme-authoring-shell,ui-components,store,script-ductus,paint-vm-canvas}` | vitest environment |
| Visualizers | `programs/typescript/{arithmetic,code39,cryptography,eniac,logic-gates,ml-learning}-visualizer`, `electronics-visualizers` | vitest environment |
| Apps | `programs/typescript/{bookmarks-extension,engram-app,language-ladder,macsyma-browser-repl,nib-web,unix-history-simulator,visicalc}` | vitest environment, or none detected (`engram-app`) |
| Direct imports | `programs/typescript/{forme-doc-demo,journal-app,todo-app}` and `visicalc` | `import { JSDOM } from "jsdom"` |

Until each wave moves, an interim brick upgrades their `jsdom` to a version on
a fixed `parse5`.

**Amended 2026-12-25 for React packages.** The paragraph above holds for code
we write. React DOM and Testing Library read ambient globals and cannot take a
port, so for their tests the environment *is* swapped: see the note below.

### 9.4 Relationship to the React-testing DOM

[BR05](BR05-react-testing-dom.md) specifies `dom-env`, a repo-owned
environment for testing React apps. `DomPort` remains the contract for our own
code. `dom-env` neither implements `DomPort` nor shares a tree with its fakes,
whose refusals it could not keep, and it does not replace the generated
TypeScript stack of §9.1.

## 10. Threat model

**Assets.** The integrity of what a user sees and does in a Mosaic UI and in
Venture; the process that runs a test or a host; the host's authority behind
`handleEvent`.

**Who controls input.**
- A component author, through component source in a dependency package.
- Application data in props, possibly user input (#22266).
- Page content loaded by Venture: arbitrary bytes from the network.
- Test fixtures, which must be able to model all of the above.

**Entry points.** Markup into a fragment parser; text and attribute values
into the tree; selectors; events (from the user, the host and re-entrant
handlers); geometry from the platform; state-machine definitions into the
source compiler (build time).

| CWE | Class | Where it is discharged |
|---|---|---|
| 79 | cross-site scripting | §5.3: no markup sink in the final runtime; the transitional fragment parser rejects scripts, handlers and script URLs; hostile-text corpus |
| 116 | improper encoding or escaping | serializer escaping (§7); emitter escaping (#22266) |
| 20 | improper input validation | budget checks on every port operation; handle brand checks |
| 400 | uncontrolled resource consumption | `DomBudget`; tree-builder limits; event-storm faults |
| 674 | uncontrolled recursion | §3 rule 4; iterative `Drop`/`Clone`/`PartialEq` in `dom-core` (§4.2); dispatch nesting budget |
| 770 | allocation without limits | node, attribute and text budgets; not yet in the weakness registry (§12) |
| 787 / 125 in spirit | an index past a length | safe Rust plus explicit checks in arena and slice code; mutation tests on index arithmetic |
| 190 | integer overflow in a length | checked arithmetic for budget sums |
| 835 | infinite loop | step budgets on every loop over input-controlled structures; not yet in the registry |
| 1050 | excessive consumption in a loop | per-operation step budget; not yet in the registry |
| 1333, 407 | super-linear matching | no regex in the selector matcher; linear-time proofs by test on growing inputs |
| 176 | improper Unicode handling | lone surrogates and non-characters in the hostile-text corpus |
| 1321 | prototype pollution | the port's records are frozen and null-prototype; `data(node, key)` rejects `__proto__`, `constructor`, `prototype` |

**Out of scope.** Script execution inside the DOM (BR02 P9), CSS, layout, and
network fetching. The browser adapter is verified on a real browser (UI92 §7.1,
E6) in a later brick.

## 11. Definition of done for every brick

1. The spec it implements is committed first.
2. Failing-first tests, committed with or before the fix.
3. A hostile corpus with each case labelled by CWE, covering every class in
   §10 that applies.
4. Every oracle has a negative control.
5. Mutation checks: at least one hand-made mutant per claim, run and shown to
   fail a test; tool-driven mutation where the language has a tool.
6. Line coverage above 95% for libraries, measured and reported with the
   command that produced it.
7. Literate comments (rule 14), a README, a sharded `CHANGELOG.d/` (rule 12)
   and a BUILD file.
8. `required_capabilities.json` matches the code.
9. A security review by a separate agent before any push.
10. Anything not run is listed as not run.

## 12. Order of work

The backlog is in GitHub Issues under the tracking issue. Audits come first;
layer 3 and layer 4 bricks list the audits they wait for.

| Brick | Issue | What | Waits for |
|---|---|---|---|
| A1 | [#22451](https://github.com/adhithyan15/coding-adventures/issues/22451) | audit: dom-core claims, and stack overflow on deep trees (CWE-674) | — |
| A2 | [#22452](https://github.com/adhithyan15/coding-adventures/issues/22452) | audit: html-lexer claims against html1.lexer.states.toml and WHATWG | — |
| A3 | [#22453](https://github.com/adhithyan15/coding-adventures/issues/22453) | audit: html-tree-builder claims (BR03), limits and fragment parsing | A2 (#22452) |
| A4 | [#22454](https://github.com/adhithyan15/coding-adventures/issues/22454) | audit: html-parser claims, repair passes and resource limits | A3 (#22453) |
| A5 | [#22455](https://github.com/adhithyan15/coding-adventures/issues/22455) | audit: one shared state-machine corpus and trace format, with the Rust reference runner | — |
| A6 | [#22456](https://github.com/adhithyan15/coding-adventures/issues/22456) | audit: run the shared state-machine corpus in all 16 languages and diff against Rust | A5 (#22455) |
| A7 | [#22457](https://github.com/adhithyan15/coding-adventures/issues/22457) | audit: state-machine-source-compiler and the markup (de)serializers (F07, F09) | — |
| A8 | [#22458](https://github.com/adhithyan15/coding-adventures/issues/22458) | audit: state-machine-tokenizer runtime (buffers, positions, diagnostics) | — |
| A9 | [#22459](https://github.com/adhithyan15/coding-adventures/issues/22459) | VER15 weakness registry lacks CWE-770, CWE-835 and CWE-1050 | — |
| A10 | [#22460](https://github.com/adhithyan15/coding-adventures/issues/22460) | Interim: 27 packages lock parse5 7.3.0 through jsdom (GHSA-wp8c-jm64-5g84) | — |
| B1 | [#22461](https://github.com/adhithyan15/coding-adventures/issues/22461) | DomPort: TypeScript contract, sealed handles, budgets, recording and hostile fakes | A1 (#22451) |
| B2 | [#22462](https://github.com/adhithyan15/coding-adventures/issues/22462) | DomPort: bounded fragment parser for the transitional setMarkup | B1 (#22461), A3 (#22453) |
| B3 | [#22463](https://github.com/adhithyan15/coding-adventures/issues/22463) | mosaic-emit-html: generated runtime takes the DomPort and host; no ambient globals | B1 (#22461), B2 (#22462) |
| B4 | [#22464](https://github.com/adhithyan15/coding-adventures/issues/22464) | mosaic-emit-webcomponent: generated runtime takes the DomPort, host and component registry | B1 (#22461), B2 (#22462) |
| B5 | [#22465](https://github.com/adhithyan15/coding-adventures/issues/22465) | Venture: run the HTML and Web Component interaction gate on the DomPort fake; remove jsdom | B3 (#22463), B4 (#22464) |
| B6 | [#22466](https://github.com/adhithyan15/coding-adventures/issues/22466) | DomPort: thin browser adapter at the application boundary, verified on a real browser | B1 (#22461) |
| B7 | [#22467](https://github.com/adhithyan15/coding-adventures/issues/22467) | emitters: compile templates to node programs and delete setMarkup | B3 (#22463), B4 (#22464) |
| C1 | [#22468](https://github.com/adhithyan15/coding-adventures/issues/22468) | Rust DOM: dom-core arena with node identity, parent links and budgeted mutation | A1 (#22451), A3 (#22453) |
| C2 | [#22469](https://github.com/adhithyan15/coding-adventures/issues/22469) | Rust DOM: bounded selector matcher (no regex) | C1 (#22468) |
| C3 | [#22470](https://github.com/adhithyan15/coding-adventures/issues/22470) | Rust DOM: WHATWG §13.3 serializer with escaping and round-trip properties | C1 (#22468) |
| C4 | [#22471](https://github.com/adhithyan15/coding-adventures/issues/22471) | html-tree-builder: node, attribute and text budgets for documents and fragments | A3 (#22453) |
| C5 | [#22472](https://github.com/adhithyan15/coding-adventures/issues/22472) | Rust DOM: event dispatch as a capture/target/bubble state machine | C1 (#22468), A5 (#22455) |
| C6 | [#22473](https://github.com/adhithyan15/coding-adventures/issues/22473) | Rust DOM: wasm binding as a DomPort, differential against the TypeScript fake | C1 (#22468), C2 (#22469), C3 (#22470), C5 (#22472), B1 (#22461) |
| D1 | [#22474](https://github.com/adhithyan15/coding-adventures/issues/22474) | spec: a serializable rule-table format for HTML tree construction | A2 (#22452), A3 (#22453), A5 (#22455), A7 (#22457) |
| D2 | [#22475](https://github.com/adhithyan15/coding-adventures/issues/22475) | proof of idea: generate the InHead insertion mode and run it against the hand-written builder | D1 (#22474) |
| D3 | [#22476](https://github.com/adhithyan15/coding-adventures/issues/22476) | BR04: generate the remaining insertion modes; primitives implemented once per language | D2 (#22475), A6 (#22456) |
| D4 | [#22477](https://github.com/adhithyan15/coding-adventures/issues/22477) | BR04: DomPort contract as data; generated port interfaces and fakes per language | B1 (#22461), A7 (#22457) |
| D5 | [#22479](https://github.com/adhithyan15/coding-adventures/issues/22479) | BR04: TypeScript back end for state-machine-source-compiler | A7 (#22457), E1 (#22478) |
| E1 | [#22478](https://github.com/adhithyan15/coding-adventures/issues/22478) | BR04: transducer for the TypeScript state-machine runtime | A6 (#22456) |
| E2 | [#22480](https://github.com/adhithyan15/coding-adventures/issues/22480) | BR04: TypeScript HTML lexer generated from html1.lexer.states.toml | D5 (#22479), E1 (#22478), A2 (#22452) |
| E3 | [#22481](https://github.com/adhithyan15/coding-adventures/issues/22481) | BR04: TypeScript HTML tree builder generated from the rule tables | D3 (#22476), E2 (#22480) |
| E4 | [#22482](https://github.com/adhithyan15/coding-adventures/issues/22482) | BR04: TypeScript DOM implementing DomPort, differential against the Rust DOM | E3 (#22481), C6 (#22473) |
| E5 | [#22483](https://github.com/adhithyan15/coding-adventures/issues/22483) | migration wave 1: Mosaic hosts and libraries off jsdom | B1 (#22461), B2 (#22462) |
| E6 | [#22484](https://github.com/adhithyan15/coding-adventures/issues/22484) | migration wave 2: Forme and UI packages off jsdom | E5 (#22483) |
| E7 | [#22485](https://github.com/adhithyan15/coding-adventures/issues/22485) | migration wave 3: visualizer programs off jsdom | E5 (#22483) |
| E8 | [#22486](https://github.com/adhithyan15/coding-adventures/issues/22486) | migration wave 4: remaining apps and direct JSDOM imports | E5 (#22483) |

## 13. Decisions for the owner

The owner took every recommendation on 2026-12-22. Each row's
recommendation is now its decision.

| # | Decision | Options | Decision taken |
|---|---|---|---|
| R1 | Where `DomPort` lives | (a) a standalone TypeScript package `dom-port`; (b) inside a Mosaic package | (a): it is not Mosaic-specific, and the 27 other consumers need it |
| R2 | The transitional `setMarkup` | (a) keep it until §5.3 step 2 lands, counted by a ratchet; (b) rewrite the emitters first and never add it | (a): it moves the Venture gate off `jsdom` sooner, and the ratchet keeps it from spreading |
| R3 | The JavaScript implementation of the Rust DOM | (a) wasm build of the Rust crate; (b) generated TypeScript only (§9) | both, in that order: wasm gives a differential oracle early, generated TypeScript is the long-term answer |
| R4 | `cargo-mutants` and `llvm-cov` in CI | (a) add both to the Rust lane for these crates; (b) local evidence only | (a) for the crates in this spec |

## 14. What this does not claim

- It does not claim any listed component is verified. §4 exists because none
  is yet.
- It does not claim the DOM surface list of §2 is complete for code outside
  the two Mosaic web emitters.
- It does not claim the state-machine format can express every WHATWG rule;
  §8.2 names what it cannot, and the proof of idea comes before the rest.
- It does not remove `jsdom` from any package by itself. Each wave is its own
  brick.
