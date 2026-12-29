# FM10 — Forme Interactive Demos

> **Status:** Draft, 2026-12-26. No part of milestone 1 is implemented; only the
> preparatory slice S0 has landed. The design decisions D1–D9 are recorded in §12
> (decision record D-FORME-FM10).
> **Scope:** What Forme needs so that an interactive demo (today a React app) can
> be authored once as Forme content and rendered on the web and in a native
> desktop application, with recorded degradation elsewhere. §11 limits the first
> milestone to `code39`.
> **Builds on:** [FM04](FM04-forme-style-ir.md) (Style IR),
> [FM05](FM05-forme-interactivity-ir.md) (Interactivity IR v1),
> [P2D00](P2D00-paint-instructions.md) (paint IR),
> [UI38](UI38-mosaic-native-application-runtime.md) (native runtime),
> [PF02](PF02-every-page-responsive-acceptance.md) (mobile acceptance).
> **Adjacent:** issue #21128 migrates one learning page with Interactivity IR v1.

## Implementation status

| Surface | Status | Evidence / next step |
|---|---|---|
| S0: build-time Lattice in `code39-visualizer` and `cryptography-visualizer` | Implemented | Landed on `main` in #24065, after this draft was written. |
| M1.1: dependency and engine proof, `code39-demo` crate | Not implemented | §11.1 is the first task. |
| M1.2: `region` in TypeScript and Rust `document-ast` | Not implemented | §5.1. |
| M1.3: IR v2 subset and shared trace suite | Not implemented | §5. |
| M1.4: scene profile v0 and SVG | Not implemented | §7. |
| M1.5: web build-time evaluation, TypeScript evaluator, one route | Not implemented | §8.1. |
| M1.6: headless Rust evaluator implementing `MosaicApp` | Not implemented | §11. |
| M1.7: prose spike, lowering, Qt application | Not implemented | §8.2. |
| M1.8: cutover and removal of the React app | Not implemented | Requires M1.5 and M1.7. |

## 1. The goal, and one picture

The owner's goal is that Forme produces these interactive demos without React,
and that the same Forme content renders well in every format, including native
desktop applications, with very little or no additional effort.

A demo is almost always the same small machine:

```text
   reader types or clicks
            │
            ▼
        ┌───────┐     pure function      ┌─────────┐     ┌──────────┐
        │ state │ ─────────────────────▶ │ derived │ ──▶ │ surface  │
        └───────┘  (encode, encrypt,     └─────────┘     │ text,    │
            ▲       compile, step)                       │ lists,   │
            └──────────────── events ────────────────────│ drawings │
                                                         └──────────┘
```

Only the middle box is specific to a demo. Everything else can be **data**. This
specification makes it so: the pure function is one reviewed WebAssembly module,
and the rest is declared in the IR, so that a backend which has never heard of
barcodes can still run the barcode demo.

## 2. What exists today

These statements were checked against `main` while drafting.

| Claim | Finding |
|---|---|
| FM05 v1 has state, predicates, bindings, triggers and effects | True as a **schema**, validator and canonical serializer (`forme-interactivity-ir`). |
| The web backend runs that declarative behaviour | **False.** `forme-render-static` checks element references and selects island modules. No backend evaluates `state`, `bindings` or `handlers`; the terminal backend records them as dropped. |
| Islands are web only, with page-origin authority | True (FM05 §12). |
| Content IR can express a form control or a drawing | False. |
| Forme already has a block container or a block ID that a surface could anchor to | **No.** FM01's `ContentNode` carries a `LogicalId` and revision for a whole document (and sources may read frontmatter `id:`). `document-ast` has no block ID; its containers (document, blockquote, list and item, table) all carry meaning of their own. |
| The FM09 authoring shell renders content natively | False. It is a Tauri product that hosts web content. |
| Mosaic has native and web machinery | True: SwiftUI, XAML, Qt, Compose and Flutter emitters; `mosaic-emit-html` and `mosaic-emit-webcomponent`; a Rust engine contract (UI38) with a WASM transport, `mosaic-app-wasm`; `Host*` controls. It shares no code path with Forme today. |
| The kernel has a select control | **No.** There is no `HostSelect` primitive; UI29-3 surveys it as not yet in the toolkit. UI64 is the browser engine's controls, not a Mosaic primitive. |
| The kernel has multi-line input | **Yes**, `HostInput` with `multiline: true` (UI29 §2.1); Qt lowers it to `TextArea`. |
| Rust versions of the demos' logic exist | The **core** logic does (`code39`, `caesar-cipher`, `atbash-cipher`, `intel4004-simulator`, `nib-compiler`). The **demo-model glue** in `App.tsx` does not. Parity with TypeScript is unverified. |
| The Rust `code39` crate is self-contained | No. It depends on `barcode-layout-1d`, which depends on `text-interfaces` and `text-native` (platform text libraries). Whether that closure builds for `wasm32-unknown-unknown` with no imports is unverified, and M1.1 settles it first (§11.1). |
| A paint stack exists | P2D00 types in TypeScript and Rust; SVG and Canvas backends; `paint-vm-ascii`; native Rust backends. |

So Forme has the *vocabulary* of interactivity and not yet a *runtime*.

## 3. The demos

### 3.1 The three to replace first

Line counts are TypeScript and TSX under `src`, excluding tests.

**`code39-visualizer`** (393 lines; React: 2 `useState`, 1 `useEffect`, 1 `useRef`)

- *State:* `value: string`, `renderer: "svg" | "canvas"`.
- *Computes:* `normalizeCode39`, `encodeCode39`, `expandCode39Runs`,
  `layoutCode39` (returns a `PaintScene`), symbol legend positions, bar and
  space counts, or a validation error.
- *Draws:* the scene as injected SVG or on a `<canvas>`; an absolutely
  positioned DOM legend; token cards and run chips (lists).
- *Host APIs:* canvas 2D context, `window.devicePixelRatio`.

**`cryptography-visualizer`** (759 lines; 4 `useState`, 1 `useEffect`)

- *State:* `plaintext`, `selectedCipher`, `shift` (range 1–25), `copyStatus`.
- *Computes:* Caesar and Atbash encryption, the A–Z mapping, per-character
  steps, letter frequencies, frequency-analysis guess, 25 brute-force rows.
- *Draws:* DOM only: a select, a range slider, a 26-cell table, step cards, a
  bar chart made of sized `div`s, a list.
- *Host APIs:* `navigator.clipboard.writeText`; `setTimeout` to clear the status.

**`nib-web`** (1,237 lines, of which 509 TSX; 4 `useState`, 3 `useRef`, 1 `useMemo`, `startTransition`)

- *State:* selected example, `source`, last compile result, machine snapshot,
  trace ring of 40 rows. The simulator object is **mutable and held in a ref**.
- *Computes:* lex, parse, type check, IR, optimize, assemble, Intel HEX;
  Intel 4004 step, run 25, run to halt (at most 10,000 steps).
- *Draws:* DOM only: textarea, select, buttons, preformatted artifacts,
  register and stack grids, trace list.
- *Host APIs:* none.

### 3.2 Every other React program

"Lines" is total TS/TSX under `src`; "TSX" is the React surface.

| Program (`code/programs/typescript/`) | Lines | TSX | Kind |
|---|---:|---:|---|
| `ml-learning-visualizer` | 19,742 | 10,076 | demo, large |
| `busicom-calculator` | 3,374 | 1,858 | demo, animated |
| `logic-gates-visualizer` | 2,623 | 2,623 | demo, SVG |
| `arm1-web` | 2,449 | 1,702 | demo, simulator |
| `transistor-visualizer` | 2,293 | 1,740 | demo, SVG |
| `arithmetic-visualizer` | 1,950 | 1,806 | demo |
| `eniac-visualizer` | 640 | 640 | demo |
| `electronics-visualizers` | 444 | 444 | demo |
| `asciidoc-demo` | 279 | 279 | demo |
| `commonmark-demo` | 262 | 262 | demo |
| `macsyma-browser-repl` | 182 | 182 | demo, REPL |
| `lattice-docs` | 1,562 | 1,361 | docs site with playground |
| `engram-docs` | 614 | 614 | docs site |
| `todo-app` | 5,395 | 2,037 | application |
| `engram-app` | 2,761 | 1,098 | application |
| `journal-app` | 1,021 | 582 | application |
| `forme-shell-desktop` | 910 | 22 | FM09 product |
| `visicalc` | 127 | 127 | host for Mosaic output |

React also appears in `code/programs/mosaic/{journal,task}-app/host/web` and in
the packages `ui-components`, `store`, `mosaic-flux-react`,
`forme-authoring-editor` and `forme-authoring-shell`.

**Non-goals.** Applications (storage, accounts, routing) are Mosaic's job (UI38),
not this specification's. Retiring React from Mosaic's React emitter is out of
scope. The other demos in the table are not promised by §11; each is assessed
after the pilot. **Free-form pointer interaction** (drag, hover hit-testing) is
out of scope until a pilot needs it.

### 3.3 What the reader downloads today

No app was built or installed for these figures; treat them as upper bounds.
React figures were measured by gzipping the production files of the exact
locked versions (`react` and `react-dom` 19.2.7, `scheduler` 0.27.0), which npm
publishes **unminified**. Other figures gzip the `src` files of each app's
transitive `file:` dependencies with comments removed, with no tree shaking or
minification.

| Part | gzip |
|---|---:|
| React, ReactDOM, scheduler (comments stripped; 102 KB as published) | ~91 KB |
| Lattice transpiler and its lexer/parser chain, **run in the browser** | ~90 KB |
| `code39-visualizer` own code plus barcode and paint packages | ~20 KB |
| `cryptography-visualizer` own code plus cipher packages | ~6 KB |
| `nib-web` compiler, simulator and grammars | ~77 KB |

The second row matters as much as the first. `code39-visualizer` and
`cryptography-visualizer` compile their stylesheet **at run time** in the
reader's browser (`nib-web` already compiles it at build time). Removing React without also compiling Lattice at build time
would remove only about half of the overhead. The weight is not the CSS, which is
a few kilobytes: it is the compiler (lexer, parser, grammar tools and
transpiler) shipped so the browser can produce that CSS. Slice S0 removes it
ahead of everything else.

*Since drafting:* S0 has landed (#24065), so both apps now compile Lattice at
build time. The second row above and this paragraph describe the earlier state.

## 4. Gap analysis

"v1" below means the first milestone (§11). "Later" is a named later slice.

| The demos need | FM05 v1 | FM10 adds | When |
|---|---|---|---|
| A place in the document with a fallback | nothing | `region` node (§5.1) | v1 |
| Read what the reader typed | `ValueExpr` is `literal` or `state` | `event-value` (§5.2) | v1 |
| A text input | none | `control` kind `text` (§5.4) | v1 |
| Compute from state | deliberately no functions | `derived` over one WASM model (§6) | v1 |
| Variable-length lists | none | `repeat` | v1 |
| Show a validation error | `visible`, `text` | `when` on the result envelope | v1 |
| Draw a barcode | none | `drawing` (§7) | v1 |
| Run on the web at all | no evaluator | TypeScript evaluator (§8.1) | v1 |
| Run natively | islands cannot | Rust evaluator (§8.2) | v1 |
| Select, range, textarea, button | none | more control kinds | later |
| Highlight a cell or best row | none | `variant` | later |
| Step a simulator | none | `update` effect (§5.5) | later |
| Copy to clipboard | no host effects | `request` effect (§9) | later |

## 5. Interactivity IR v2

v2 extends v1. A v1 document MUST keep its bytes and meaning. A v2 document
declares `"version": 2`; it is not a strict superset, because v2 forbids state
persistence (§5.3). All FM05 §2 rules still apply: closed unions, unknown fields
rejected, frozen validated snapshots, canonical serialization.

The **first-milestone subset** is: `region`, the `text` control, `event-value`,
`derived`, and the surface nodes `text`, `control`, `repeat`, `when` and
`drawing`, plus the v1 state, predicates, `input` trigger and `set-state`
effect. A validator MUST reject everything else in a v2 document until the slice
that adds it; in particular `bindings` and `islands` MUST be empty in milestone 1.

### 5.0 Document shape and module binding

```ts
interface InteractivityDocumentV2 {
  readonly kind: "Interactivity";
  readonly version: 2;
  readonly state: readonly StateDeclaration[];        // FM05 §5, persist: "none"
  readonly bindings: readonly Binding[];
  readonly handlers: readonly Handler[];
  readonly islands: readonly IslandDeclaration[];
  readonly derived: readonly DerivedDeclaration[];    // §5.3
  readonly surfaces: readonly Surface[];              // §5.4
}
```

There is one such document per route. **The module manifest is not in the
document.** It lives in product configuration:

```ts
interface ModuleManifestEntry {
  readonly name: string;      // FM05 §4 identifier grammar
  readonly artifact: ...;     // the exact bytes, as FM05 §9 binds island assets
  readonly sha256: string;    // the checked-in digest (§10.3, SEC-3)
}
```

The following MUST hold, and the build MUST fail otherwise:

- `call.module` is a **name only**, in the FM05 §4 grammar. Only the product
  configuration maps a name to exact bytes and a SHA-256.
- Interactivity IR and content MUST NOT carry a path, URL, digest or bytes.
- No manifest entry is unknown (a referenced name with no entry), duplicate
  (two entries with one name) or unused (an entry no document references).
- State names, derived names, handler IDs and control IDs are unique within a
  document.
- A region has at most one surface. Duplicate region IDs in a content document,
  or a surface whose region does not exist, are errors. A region without a
  surface renders its children.

**Test:** one hostile document or configuration per bullet, each failing the
build with a distinct error.

### 5.1 Regions

Content IR gains one block node, in the **TypeScript and Rust** `document-ast`
packages, with a shared conformance fixture:

```ts
interface RegionNode {
  readonly type: "region";
  readonly id: string;                        // FM05 §4 identifier grammar
  readonly children: readonly BlockNode[];    // the authored fallback
}
```

The authored children are the fallback **only for a backend that cannot
evaluate the surface**. A build that can evaluate it MUST always replace the
children with its own result; no judgement about which is "better" is made.

For a surface route, any load, validation or evaluation failure, or `ok: false`
at the initial state, MUST fail the build. The fallback is used only by backends
**declared** unable to evaluate, never as error recovery. **Test:** each failure
kind fails the build and writes no page.

A renderer that does not know the surface MUST render the children, and one that
does not know the node MUST fail loudly, never skip it. Other language
implementations add the node when a consumer needs it.

FM01 offers no reusable mechanism (§2), which is why a node is added.

### 5.2 Values

```ts
type ValueExpr =
  | LiteralValue | StateValue                       // v1
  | { kind: "event-value" }                         // only inside a handler
  | { kind: "derived"; name: string; path: readonly (string | number)[] }
  | { kind: "item"; path: readonly (string | number)[] };  // only inside repeat
```

`event-value` is the control's current value converted to the target state's
declared type; a value that does not convert, or exceeds the control's
`maxBytes`, leaves state unchanged and the reader is told.

`path` is a list of literal keys and indices, at most 16 long. It is **not** a
JavaScript property path. Lookup reads own data properties only. The keys
`__proto__`, `prototype` and `constructor` MUST be rejected at validation and
again at lookup (CWE-1321). A missing key yields `null`.

`text` shows one value and there are no string operators, so the model returns
display strings already formed.

### 5.3 Derived values

```ts
interface DerivedDeclaration {
  readonly name: string;
  readonly call: {
    readonly module: string;                                  // manifest entry
    readonly input: Readonly<Record<string, ValueExpr>>;      // state or literal
  };
}
```

A derived value is **a binding, not an effect**: a function of state and nothing
else. The build evaluates it at the initial state and writes the real result
into the page, so the no-script page is generated and cannot drift. Its value is
the whole result envelope of §6.1, so a surface reads `["ok"]`, `["value", …]`
or `["message"]`. Derived values MUST NOT depend on other derived values.

**Ordering.** Every evaluation gets a sequence number, numbered as UI38 §4.1
numbers events. UI38 applies events serially and does not discard any; FM10 adds
**latest-wins** for derived results. A result MUST be applied only if its
sequence is the newest issued, and keystrokes that arrive while a call is in
flight are coalesced into one following call. After any burst, the displayed
result MUST match the latest state. **Test:** a fake compute port that completes
out of order, and a burst of keystrokes; the final display equals the evaluation
of the final state.

**Limits on dynamic data are run-time checks** (§5.6). A validator sees the
surface, not what the model will return. Both evaluators MUST check them on
every evaluation and MUST show the reader that a list was truncated.

**No persistence.** In v2 every state MUST be `persist: "none"`. The evaluator's
`snapshot()` MUST return `None` and `restore()` MUST refuse. This counters
Mosaic's default, in which generated applications persist the runtime snapshot
after every dispatch (UI38 §7; `mosaic-app-bindings` README). Demos therefore
are not evidence for UI38's persistence bar. **Test:** the validator rejects any
other `persist`; in the native application, type a marker, quit, and assert that
no file the application can write contains it.

### 5.4 Surfaces

```ts
interface Surface { readonly region: string; readonly children: readonly SurfaceNode[]; }

type SurfaceNode =
  | { kind: "text"; value: ValueExpr; as: "body" | "heading" | "code" | "status" }
  | { kind: "control"; control:
      { kind: "text"; id: string; label: string; state: string; maxBytes: number } }
  | { kind: "repeat"; over: ValueExpr; max: number; child: SurfaceNode }
  | { kind: "when"; predicate: Predicate; child: SurfaceNode }
  | { kind: "drawing"; scene: ValueExpr; description: ValueExpr };
```

A surface's children stack vertically. A handler may target a control by its ID.
Every control MUST have a visible label. `repeat.max` is at most 1,000 in v1.
There is no markup, selector, style string or URL in a surface. A demo input MUST
be rendered with `autocomplete="off"`, so the browser does not keep what the
reader typed. **Test:** the built page's inputs carry it.

Later slices add `group` (`role: "stack" | "row" | "grid" | "table" | "list"`),
`variant` (a named visual state), and the `select`, `range`, `textarea` and
`button` controls. `select` also needs a new Mosaic primitive (§2).

### 5.5 `update` (later, with the nib slice)

Stepping the 4004 simulator needs "steps = steps + 25", which a derived value
cannot express. The nib slice adds one effect,
`{ kind: "update"; state; call }`, with the same call contract as §6. It MUST NOT
be reachable from a `timer` or `visible` trigger, so that computation advances
only when the reader acts. The simulator becomes `simulate({hex, steps})`, a
replay from reset bounded at 10,000 steps.

### 5.6 Numeric limits

Product caps for v1. A document or configuration may set lower values, never
higher. Each MUST be enforced, and **tested** at the limit and one past it. One
of those tests MUST pass a scene with a `rect` at nesting 8 through the host
parse, so the JSON depth limit cannot reject a legal scene.

| Quantity | Limit | Checked |
|---|---:|---|
| Total expanded surface nodes per evaluation | 5,000 | run time |
| `repeat.max`, one level | 1,000 | validator |
| Product of `max` across nested `repeat`s | 5,000 | validator |
| Surface depth | 8 | validator |
| Surfaces per document | 8 | validator |
| Controls per document | 16 | validator |
| `derived` per document | 8 | validator |
| Module manifest entries, product-wide | 64 | build |
| `maxBytes` ceiling for a control | 4,096 | validator |
| Model input, encoded JSON | 65,536 bytes | host, before the call |
| Model output | 262,144 bytes | host, after the call |
| Output JSON depth, and nodes | 32, 20,000 | host parse |
| Web compute deadline | 1,000 ms | web evaluator |
| Scene instructions, nesting | 2,000, 8 | scene validator (§7) |

## 6. The compute contract

### 6.1 One module

Each demo's logic is a small **demo-model crate** in Rust. It holds the
view-model glue that lives in `App.tsx` today (symbol layouts, bar and space
counts; later per-character steps and frequencies) and calls the existing core
crates. It compiles to **one import-free `wasm32-unknown-unknown` module** with
a declared maximum linear memory.

That module, bound by digest, is **the reviewed artifact**. The build, the web
and the native application all run those same bytes. There is no TypeScript copy
of the logic: a single implementation is the point.

The ABI is deliberately tiny. The module exports exactly this set:

| Export | Meaning |
|---|---|
| `memory` | the one linear memory |
| `input_buffer() -> i32` | start of a fixed input buffer |
| `input_capacity() -> i32` | its size |
| `model(length: i32) -> i64` | output pointer (low 32 bits) and length (high 32 bits) |

Input and output are JSON:

```text
{ "ok": true, "value": Json } | { "ok": false, "code": string, "message": string }
```

The web loader MUST parse the module's sections itself before instantiating: the
browser API does not expose the start section or memory limits, and a digest
check is not a substitute. That parser fits inside the 10 KB evaluator budget
(§10.2), or the budget is revised. **Test:** the §6.1 hostile modules, run
against the web loader's own parser.

**Module validation.** Every loader (build, web, native) MUST reject a module
with any of:

- any import;
- a start section;
- more than one memory;
- a shared or 64-bit memory;
- a missing memory maximum, or one above 256 pages (16 MiB);
- exports other than the ABI set.

The native host instantiates with no host interface, and no WASI host is ever
wired. **Test:** one hostile module per bullet, rejected by all three loaders.
`rustc` may export linker globals by default; M1.1 configures the link so that
only the ABI set is exported, and records how.

**Host checks.** Before reading anything, the host MUST check:

- the input length against the buffer's capacity (and that the buffer lies in
  memory);
- that output pointer plus length, computed with overflow checking, lies within
  current memory;
- that the output is at most 262,144 bytes;
- that it is valid UTF-8;
- a depth- and node-bounded parse (§5.6), then the envelope shape.

Each call uses a **fresh instance**. After a trap, a deadline or a failed check,
the instance and its worker are discarded. **Test:** a hostile module for each
case above, and a test that no state survives from one call to the next.

**Rules for a demo crate**, each MUST:

1. deterministic: no clock, randomness, locale, environment or host call, and no
   output that depends on hash-map iteration order;
2. **bounded by its own contract**: a declared maximum input size in bytes and
   explicit caps on every loop or step count that input can drive. v1 has no
   engine fuel;
3. **no floating-point numbers in output**: integers, strings, booleans, arrays
   and objects. Return counts and totals and let the surface size bars;
4. no `serde_json`; use a small bounded JSON codec with depth and size limits;
5. bad input returns `ok: false`, never a trap.

For `code39`: input at most 64 bytes; `repeat` lists and scene sizes follow.
(Today's app has no cap, so this is a recorded behaviour change.)

**Size gate.** If the optimised `code39` module is over about 40 KB gzipped, the
fallback is an embedded JavaScript engine running one TypeScript implementation.
It is never two implementations.

**Native linking** of a demo crate is a later optimisation. It MUST pass the
same vectors and the hardening list in §10.3 (SEC-2).

**Alternatives rejected.**

- Embedded JS engine as the default: a new third-party dependency in every native
  host.
- TypeScript through the repository's own compilers: they cover a small numeric
  subset today.
- A purpose-built bytecode: a second virtual machine to design, verify and audit,
  when WASM already is one.
- A Forme expression language: it grows into a programming language inside the IR.

### 6.2 Threat model

| Risk | CWE | Control | What it does not cover |
|---|---|---|---|
| Huge input or output | CWE-400 | contract caps, checked by host before and after | cost within the caps |
| Infinite loop | CWE-835 | explicit step caps; deadline where the call can be terminated | native has no kill switch until engine fuel exists; record `fuel-unmetered` |
| Deep recursion | CWE-674 | codec and parser depth limits; a trap discards the instance | |
| Memory exhaustion | CWE-770 | required declared maximum | |
| Prototype pollution | CWE-1321 | §5.2 rules; screened parse into prototype-free objects | |
| Ambient authority | CWE-250 | empty import section | the loader around the module is ordinary code |
| Unreviewed bytes | CWE-829 | digest check before instantiation | a reviewed function that is wrong |
| Output becoming markup | CWE-79 | text nodes; closed scene grammar (§7) | |

Engine fuel in `wasm-execution` (which has none today) comes later as defence in
depth, not as the bound.

On the web, compute MUST run in a worker with the §5.6 deadline. Unless M1.6
records that the runtime contract has no channel for delivering a background
result, the native evaluator MUST run compute off the UI thread, with
latest-wins. Otherwise it runs in line, records `fuel-unmetered`, and a test
times each demo's worst-case input on `wasm-runtime` against a bound of **50 ms
per call** on the CI runner. The step caps apply in both cases.

### 6.3 Vectors and traces

A demo crate MUST ship canonical vectors (input bytes, expected output bytes),
including every error code, run against the built module. The two evaluators
MUST pass one shared **trace suite**: initial state and events, with expected
state, derived results and rendered surface.

## 7. Drawing

A drawing is a `PaintScene` (P2D00) returned by the model. No second vector
format is introduced and no demo touches a canvas.

**Scene profile v0** MUST be a closed subset with a canonical JSON form. These
are all the permitted fields; every one is required unless marked, and any other
field or `kind` (`path`, `ellipse`, `clip`, `line`, `image`, layers, filters,
gradients, `id`, `metadata`) MUST be rejected.

| Object | Fields |
|---|---|
| scene | `width`, `height`, `background`, `instructions` |
| `rect` | `kind`, `x`, `y`, `width`, `height`, `fill` |
| `text` | `kind`, `x`, `y`, `text`, `font_ref`, `font_size`, `fill` |
| `group` | `kind`, `children`, `transform` (optional, exactly `[1,0,0,1,tx,ty]`) |

| Value | Bound |
|---|---|
| `width`, `height`, `x`, `y` | integer, 0 to 100,000 |
| `tx`, `ty` | integer, -100,000 to 100,000; every translated position stays within 0 to 100,000 |
| `font_size` | integer, 1 to 256 |
| `text` | 1 to 256 UTF-8 bytes, no control characters or unpaired surrogates |
| `background`, `fill` | `^#[0-9a-f]{6}([0-9a-f]{2})?$`, or `foreground` or `background` |
| `font_ref` | `role:body` or `role:code` |
| instructions | at most 2,000, counting nested ones; nesting at most 8 |

The two colour roles are resolved by the backend from the theme, so dark mode
works. Each evaluator MUST validate the scene **before any backend** sees it
(SVG, ASCII or native leaf). **Test:** each unknown field and out-of-bound value
is rejected with a fake backend that records zero calls.

`drawing.description` is required and MUST carry the same information (for the
barcode, the encoded text and symbol widths), because a scene has no
accessibility tree.

| Backend | v1 rendering | Degradation record |
|---|---|---|
| Web | inline SVG with `viewBox`, `<title>` and `<desc>` | none |
| Native, the chosen toolkit | a bounded rect-list leaf (§8.2) | scene text there: `drawing-unsupported` |
| Other toolkits | the description | `drawing-unsupported` |
| Terminal | `paint-vm-ascii` where it preserves meaning, else the description | `drawing-described` |
| PDF | out of v1 | `drawing-described` |

The `code39` model emits rectangles only; human-readable text is surface text.

## 8. Backends

### 8.1 Web

**Build time.** The build validates and instantiates the module (§6.1) with an
empty import object, evaluates the initial state, and writes semantic HTML and
inline SVG into the region, replacing the authored children. Controls that need
script are rendered disabled with a visible note.

Model output, initial state, labels and `description` MUST be escaped for their
HTML or SVG context at build time. Embedded IR JSON MUST be escaped so that it
cannot close its element. **Test:** `</title><script>`, both quote characters and
`</script>` in each of those inputs appear only as text.

**Run time.** A small TypeScript evaluator, shipped only on pages with surfaces,
attaches to that HTML. Its DOM, module loader and worker, digest function and
timers are **narrow injected ports**; one entry file wires the browser ones. It
writes with `textContent` and DOM construction, never markup strings built from
state, and never `eval`.

**Loader.** It MUST:

- hash and instantiate the **same `ArrayBuffer`**;
- if hashing is unavailable or fails, not instantiate: keep the static page and
  show a note;
- use a digest allowlist compiled into the shipped script, never one read from
  the DOM or the URL.

After a run-time failure the evaluator MUST NOT leave an older derived result
looking current: it marks or removes it and shows a note. **Test:** fakes for
each case, including a buffer mutated by the fake after hashing.

**Policy and exfiltration.** Surface routes MUST use
`default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; worker-src 'self'; connect-src 'self'; form-action 'none'; base-uri 'none'; object-src 'none'`,
and never `unsafe-eval` or `unsafe-inline`. Surface pages therefore carry no
inline script, style element or style attribute. The evaluator and worker MUST make no
request except GETs for allowlisted same-origin assets. Reader input MUST NOT
enter a URL, request, log or storage. If the worker cannot be shown to be
governed by this policy, the slice **fails** unless the owner explicitly accepts
it. A static host that cannot set response headers delivers CSP only by
`<meta>`, which may not govern a worker loaded from a URL, so this is a real
risk for M1.5. **Test:** in a real browser, a network attempt from inside the
worker is refused; type a marker and assert it appears in no request, URL, log
or storage.

The web does not use `mosaic-emit-html` or `-webcomponent` in v1; the surface is
rendered by Forme's own renderer.

### 8.2 Native: lower Forme to Mosaic

The real risk is **rich prose**, not drawing. v1 lowers the surface plus
headings, paragraphs and code blocks, with inline text and line breaks only. A
**strict profile MUST reject everything else** at build time.

One **Rust evaluator crate** implements `MosaicApp`, interprets Interactivity IR
and runs the same WASM bytes with the repository's `wasm-runtime`. There is no
per-demo host code: a demo that needs hand-written toolkit code fails this
specification. Whether `wasm-runtime` executes what `rustc` 1.100.0 emits for
the model is unverified and is checked first.

**One toolkit in v1: Qt.** It was chosen because `ci.yml`'s
`mosaic-linux-runtime` job already installs Qt, builds, installs and launches
generated applications with `QT_QPA_PLATFORM=offscreen`. An offscreen launch is
not keyboard or screen-reader evidence; that is gathered separately and, until
it is, reported as not run.

The lowered application uses `HostInput`, `Text`, `For`, `If` (for `when`) and
`Column`, plus **one new bounded rect-list drawing leaf**. UI39 `Path` draws
circle, line, curve and arc only, and a pile of `Box`es imitating bars is not
acceptable. Other toolkits report `drawing-unsupported`.

**Prose spike.** Before the lowering is built out, a spike MUST show Qt prose
that is selectable and navigable by screen reader. **If it cannot, milestone 1
stops at the native-controls proof:** surface, controls and drawing. Prose then
stays out of the native profile, the route reports a `prose-unsupported`
degradation, and the prose route is re-planned with the owner. This is the one
case where the strict profile omits content with a record instead of failing.
There is no paint-rendered prose fallback, and no new paint renderer.

A **webview** is allowed only as a labelled interim preview. It MUST have no host
bridge, no IPC, no network and no packaging. It keeps a browser engine, is never
native proof, and cannot satisfy M1.7. **Test:** the preview's configuration
grants none of the four.

### 8.3 Style

Web styling is Lattice compiled to CSS **at build time** (S0). Native styling
does not translate that CSS. It maps surface meaning to a **small fixed token
set**, to be agreed with the `.msl` authors as `.msl` parts:

| Surface | Token (part name) |
|---|---|
| `text` `as` body / heading / code / status | `demo-text-body`, `demo-text-heading`, `demo-text-code`, `demo-text-status` |
| `control` text, and its label | `demo-field`, `demo-field-label` |
| `drawing` frame | `demo-drawing` |
| `repeat` container | `demo-list` |
| surface root | `demo-surface` |
| `group.role` (later) | `demo-stack`, `demo-row`, `demo-grid`, `demo-table` (`list` uses `demo-list`) |
| `variant` (later) | `demo-active`, `demo-emphasis` |
| colour roles | `demo-foreground`, `demo-background` |

A `variant` name outside this list MUST be rejected by the strict profile.

## 9. Host services (later, with the crypto slice)

v1 has **no** host effects. When clipboard arrives, a surface asks:
`{ kind: "request"; capability: "clipboard.write-text"; value; outcome }`. Write
text only; never read. The application boundary grants it per route or per
application (CLAUDE.md rules 16–18), natively through UI38 §6 and UI47. It MUST
follow a direct user activation and never run from load, a timer or a derived
value. Without a grant the outcome is `unavailable` and the text stays
selectable.

## 10. Acceptance

### 10.1 Mobile and accessibility (PF02)

Every demo page MUST pass PF02, starting at 320 CSS pixels, then 360, 390, 768
and 1280, both orientations and themes, 200% text and 400% reflow. Unrun checks
are `INCOMPLETE`. Wide content (the barcode) reflows or uses the labelled,
keyboard-focusable local scroll region of MD03. Inputs keep focus across
updates, errors are announced once, and with JavaScript disabled the page shows
the explanation and the real initial result.

### 10.2 JavaScript and WASM budgets

Gzip bytes of everything executable downloaded for the page, measured on built
output by a gate that fails closed.

| Item | Today (upper bound, §3.3) | Budget |
|---|---:|---:|
| Evaluator and loader | — | 10 KB |
| `code39` model module | — | 40 KB (the §6.1 gate) |
| `code39/` page total | ~201 KB | 60 KB |
| `crypto/`, `nib-web/` | ~187 KB, ~168 KB | set by their slices |

The page total leaves 10 KB beyond the two parts for page scripts and measurement
slack. These are targets, set before any measurement of new code. No page without a
surface may gain any JavaScript.

### 10.3 Security requirements

Each is a MUST with a test that fails when the control is removed (rules 17–19).
"Where" names the slice whose tests must exist (§11).

| ID | Requirement | Test | Where |
|---|---|---|---|
| SEC-1 | Build-time compute MUST run only as the import-free WASM, never with the build's filesystem, network or deploy authority. The `wasm32` build closure of a demo crate MUST contain only in-repository crates, with no build scripts or proc macros, built with `--locked`, in a job with no secrets, deploy credentials or write token. The site build and deploy consume the verified bytes and do not compile them. | A negative-control crate with a `build.rs` is rejected; so are a proc macro and an outside crate. A workflow check asserts the compile job's permissions and that site and deploy jobs compile no demo crate. | M1.1 (closure, job); M1.5 (site build, loader) |
| SEC-2 | Natively linked compute is **not in v1**. If ever allowed it MUST use `forbid(unsafe_code)`, no build scripts or proc macros, an audited dependency closure, and panic containment. | v1: the native manifest links no demo crate. Later: a negative control crate with `unsafe` or a build script is rejected. | M1.7 |
| SEC-3 | The digest MUST NOT be circular. Loader allowlists are generated **only** from the checked-in digest; no build step may write or update it, and a mismatch fails. The build uses the pinned toolchain (`rust = 1.100.0`), and CI rebuilds from a clean checkout in a different directory and compares. Using a committed artifact instead requires an owner decision plus recorded provenance. Web and native MUST verify the bytes before instantiating. | A one-byte change fails CI and both loaders; a build step that writes the digest is rejected. | M1.1 (digest, CI); M1.5 (web); M1.6 (native) |
| SEC-4 | `'wasm-unsafe-eval'` is a per-route CSP widening that MUST be granted explicitly, within the policy of §8.1. The build MUST validate that the import section is empty. | A route without the grant ships no module; pages without surfaces keep the strict policy; the §8.1 policy and request tests. | M1.1 (imports); M1.5 (CSP, web) |
| SEC-5 | A module MUST pass §6.1 validation, including a declared maximum memory. | The §6.1 hostile modules are refused by each loader. | M1.1 (validator); M1.5 (web); M1.6 (native) |
| SEC-6 | The web evaluator's DOM, loader or worker, and timers MUST be narrow injected ports; the loader follows §8.1. | Unit tests with fakes; an unlisted URL or digest is refused. | M1.5 |
| SEC-7 | Demos MUST declare no snapshot or storage effect. Clipboard, when added, is write-text only. | The generated native manifest contains nothing beyond what §8.2 needs; an added storage effect fails the check. | M1.7 |
| SEC-8 | No persistence (§5.3): every state `persist: "none"`, `snapshot()` returns `None`, `restore()` refuses. | §5.3 tests. | M1.3 (validator); M1.6 (snapshot); M1.7 (marker) |
| SEC-9 | Scenes MUST match the closed grammar of §7 before any backend, with the instruction cap and coalescing enforced. | Hostile strings, unknown fields, a 2,001st instruction and a burst of keystrokes. | M1.4 (grammar); M1.5 (web, coalescing); M1.6 (native) |
| SEC-10 | Hosts MUST perform the §6.1 checks and discard the instance and worker after any failure, with a fresh instance per call. | A hostile module for each check, per host. | M1.1 (test harness host); M1.5 (build, web); M1.6 (native) |
| SEC-11 | Module binding MUST follow §5.0. | §5.0 tests. | M1.3 (document); M1.5 (manifest) |
| SEC-12 | Build-time output MUST be escaped (§8.1). | §8.1 hostile values. | M1.5 |
| SEC-13 | The demo crate and the evaluator cores MUST have an empty `required_capabilities.json` and pass the rule 19 analysis. Any new third-party dependency in the evaluator crates, the TypeScript evaluator or the engine needs a recorded decision. | A negative control that reaches a host API, and one that adds an unrecorded dependency, both fail. | M1.1 (demo crate); M1.5 (web core); M1.6 (native core) |
| SEC-14 | Surface-route failures MUST fail the build; fallbacks are never error recovery (§5.1). | §5.1 test. | M1.5 |

The deadline exists only where a call can be terminated.

## 11. Delivery plan

Each slice is one mergeable change with tests first, a changelog shard and a
security review.

**S0, ahead of FM10.** Compile Lattice at build time in `code39-visualizer` and
`cryptography-visualizer`. No Forme dependency; removes about 90 KB from each.

**Milestone 1: `code39`, web and non-web together.**

| Slice | Content | Acceptance |
|---|---|---|
| M1.1 | **first** the dependency and engine proof of §11.1, then the `code39-demo` crate: one `model` export, integer-only output, vectors, import-free build | §11.1; the M1.1 parts of SEC-1, 3, 4, 5, 10, 13; size gate measured; vectors run on the recorded engines |
| M1.2 | `region` in TypeScript and Rust `document-ast` | shared fixture; consumers render children or fail loudly |
| M1.3 | IR v2 subset and shared trace suite | v1 bytes unchanged; hostile-key and §5.6 limit tests; SEC-8, SEC-11 (document parts) |
| M1.4 | scene profile v0 and SVG | golden scenes; SEC-9 grammar |
| M1.5 | web: build-time evaluation, TypeScript evaluator, one route | web halves of SEC-3, SEC-4, SEC-9 (coalescing included); SEC-1, 5, 6, 10, 11, 12, 13, 14; every §5.6 run-time row that applies to the web (5,000 expanded nodes, input bytes, output bytes, depth and nodes, deadline); trace suite; no-script output; PF02 from 320 px; budgets |
| M1.6 | Rust evaluator crate implementing `MosaicApp`, headless | trace suite, rendering through `paint-vm-ascii` or SVG to golden output; native halves of SEC-3, SEC-5, SEC-9; SEC-8, 10, 13 native parts; every §5.6 run-time row that applies natively (5,000 expanded nodes, input bytes, output bytes, depth and nodes); the §6.2 threading or 50 ms test |
| M1.7 | prose spike, lowering, rect-list leaf, Qt application | launches in CI; typing updates the drawing; strict profile rejects other content; SEC-2, SEC-7, SEC-8 marker test; CI trigger test (below); no hand-written host code; prose is shown, or `prose-unsupported` is reported (§8.2) |
| M1.8 | cutover | only after M1.5 **and** M1.7 pass. **Every test this specification names** exists and passes, not only the SEC tests (including `autocomplete`, §5.4, and the webview, §8.2); a missing one is `INCOMPLETE` and blocks cutover. Publish at `code39/`, delete the React app |

**Native CI trigger.** Changes to the evaluator, the demo crate or the lowering
MUST trigger the `mosaic-linux-runtime` job
(`code/scripts/mosaic_qt_runtime_ci_acceptance.py` decides it), with a detector
test for each path. A skipped job is not a pass.

### 11.1 The first task of M1.1

Nothing else in milestone 1 starts until this is done and recorded.

1. **Cut the text dependency.** `code39` depends on `barcode-layout-1d`, which
   imports `text-interfaces` and `text-native`; `text-native` MUST leave the WASM
   build closure. Either:
   - put text measurement behind a Cargo feature that is **off** for the WASM
     build, with fixed metrics for the demo (`barcode-layout-1d` uses
     `text-native` for human-readable text, which `code39` leaves off); or
   - have the demo model compute its geometry without text measurement.
2. **Prove a zero-import build.** Parse the built module with the repository's
   `wasm-module-parser` and assert that the import section is empty. This is a
   test, not a manual inspection.
3. **Check the engine.** Run the module built by `rustc` 1.100.0 on the
   repository's `wasm-runtime`. Record which engine the build-time path uses and
   which the native path uses. If `wasm-runtime` cannot run it, record that and
   what both paths use instead; a new third-party engine is a new dependency and
   needs a decision before it is added.

**Text in the demo model.** The barcode caption is the only text path in
`barcode-layout-1d`, and `code39` leaves it off. The `code39` demo model MUST
render no text through `text-native`: its `text` scene instructions, if any,
carry strings only, and any measurement uses fixed metrics. The OS backends
(CoreText, DirectWrite, Cairo) are never used by demo models. **Test:** the
`wasm32` closure and import checks above, plus an assertion that `text-native`
is not in the demo crate's build closure.

*Follow-up, not in milestone 1:* a device-independent text stack made of TXT01
metrics over `font-parser`, the TXT02 naive shaper and a bundled font (FNT05 or
an OFL font).

The React app stays until M1.8, so the non-web proof lands before anything is
deleted. The pilot is **one route in an existing Forme site**, published at the
existing URL. Parity is behaviour and information, not pixels; the SVG/Canvas
toggle is dropped and recorded. Selecting and reading lists (token cards, run
chips) are rendered as repeated text.

**After milestone 1**, each its own slice and none started by it: crypto
(`select`, `range`, `button`, `variant`, `group`, `request`, and `HostSelect` in
Mosaic); nib (`textarea`, `button`, `update`); more toolkits; engine fuel;
native linking; one demos site, which is the end state; then assess the larger
demos of §3.2.

**Not in v1:** `update`, `request` and clipboard, `variant`, `group`, `select`,
`range`, `textarea`, `button`, any state persistence, scene
`path`/`ellipse`/`clip`, more than two colour roles, PDF scenes, engine fuel,
natively linked compute, prose beyond headings, paragraphs and code, more than
one toolkit, the single demos site, the crypto and nib migrations, `region`
beyond TypeScript and Rust, and the larger demos.

## 12. Decision record (D-FORME-FM10)

| # | Decision |
|---|---|
| D1 | One Rust demo-model crate per demo, one import-free WASM module, run everywhere (§6). Fallback on size: embedded JS engine, never two implementations. |
| D2 | Lower Forme to Mosaic; one toolkit (Qt); strict prose subset; no new paint renderer. If Qt prose fails its spike, milestone 1 proves controls and drawing only, reports `prose-unsupported`, and prose is re-planned with the owner (§8.2). |
| D3 | `derived` now; `update` with nib, never from `timer` or `visible` (§5.3, §5.5). |
| D4 | `region` node in TypeScript and Rust `document-ast` (§5.1). |
| D5 | No islands for these demos. |
| D6 | Behaviour and information parity; no floats in compute output. |
| D7 | Lattice at build time as slice S0; fixed native token set (§8.3). |
| D8 | Keep `code39/`, `crypto/`, `nib-web/`. |
| D9 | One demos site eventually; v1 is one route in an existing Forme site. |

**Still to be settled by evidence,** not yet decided: whether the model's
dependency closure builds import-free and whether `wasm-runtime` runs it
(§11.1); its size;
whether Qt prose passes the spike; and the token names in §8.3, pending
agreement with `.msl`.
