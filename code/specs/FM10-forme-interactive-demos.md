# FM10 — Forme Interactive Demos

> **Status:** Draft, 2026-12-26. Nothing in this file is implemented. Section 12
> lists the decisions the owner has not made; slices that depend on one MUST NOT
> start until it is made.
> **Scope:** What Forme needs so that an interactive demo (today a React app) can
> be authored once as Forme content and rendered on the web, in native desktop
> applications, and, with recorded degradation, in terminal and print.
> **Builds on:** [FM04](FM04-forme-style-ir.md) (Style IR),
> [FM05](FM05-forme-interactivity-ir.md) (Interactivity IR v1),
> [P2D00](P2D00-paint-instructions.md) (paint IR),
> [UI38](UI38-mosaic-native-application-runtime.md) (native runtime),
> [PF02](PF02-every-page-responsive-acceptance.md) (mobile acceptance).
> **Adjacent:** issue #21128 migrates one learning page with Interactivity IR v1.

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
specification makes it data: the pure function stays a reviewed package export,
and the rest is declared in the IR, so that a backend which has never heard of
barcodes can still run the barcode demo.

## 2. What exists today

These statements were checked against `main` while drafting.

| Claim | Finding |
|---|---|
| FM05 v1 has state, predicates, bindings, triggers and effects | True as a **schema**, validator and canonical serializer (`forme-interactivity-ir`). |
| The web backend runs that declarative behaviour | **False.** `forme-render-static` checks element references and selects island modules. No backend evaluates `state`, `bindings` or `handlers`; the terminal backend records them as dropped. |
| Islands are web only, with page-origin authority | True (FM05 §12). |
| Content IR can express a form control, a drawing, or a stable element ID | **False.** `document-ast` has none of the three. |
| The FM09 authoring shell renders content natively | False. It is a Tauri product that hosts web content. |
| A native UI stack exists | Mosaic: SwiftUI, XAML, Qt, Compose and Flutter emitters and a Rust engine (UI38). It shares no code path with Forme today. |
| A paint stack exists | P2D00 types in TypeScript and Rust; SVG and Canvas backends; native Rust backends (Metal, Direct2D, Cairo, Skia and others). |

So Forme has the *vocabulary* of interactivity and not yet a *runtime*. The first
declarative evaluator is work this specification must deliver, on the web as
well as natively.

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
scope. The other demos in the table are not promised by the slices in §11; each
is assessed after the pilot.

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
would remove only about half of the overhead.

## 4. Gap analysis

| The demos need | FM05 v1 | FM10 adds |
|---|---|---|
| Read what the reader typed or selected | `ValueExpr` is `literal` or `state`; there is no event value | `event-value` (§5.2) |
| Text inputs, textarea, select, range, buttons | none, and none in Content IR | `control` surface nodes (§5.4) |
| Compute from state | deliberately no functions | `derived` values and the `compute` call (§6) |
| Show a variable-length list (steps, traces, tokens) | none | `repeat` (§5.4) |
| Highlight an active cell or best row | none | `variant` (§5.4) |
| Draw a barcode or chart | none | `drawing` (§7) |
| Show a validation error | `visible` and `text` | derived result, then `when` |
| Copy to clipboard | no host effects | `request` effect (§9) |
| A place in the document with a stable ID and fallback | element IDs exist only in rendered HTML | `region` node (§5.1) |
| Run on a native backend | islands cannot | no island is needed for the three demos |
| Run at all on the web | no evaluator | web evaluator (§8.1) |

## 5. Interactivity IR v2

v2 is a superset of v1. A v1 document MUST keep its bytes and meaning. A v2
document declares `"version": 2`. All FM05 §2 rules still apply: closed unions,
unknown fields rejected, frozen validated snapshots, canonical serialization.

### 5.1 Regions

Content IR gains one block node:

```ts
interface RegionNode {
  readonly type: "region";
  readonly id: string;                 // FM05 §4 identifier grammar
  readonly children: readonly BlockNode[];   // the authored fallback
}
```

A region is a named box whose children are what the reader sees when nothing
runs. A renderer that does not know the surface MUST render the children. This
gives every backend the same anchor, which an HTML `id` cannot do.

`document-ast` is implemented in several languages. This is an additive node,
and each consumer MUST render its children or fail loudly, never skip it.
(Decision D4 in §12.)

### 5.2 Values

```ts
type ValueExpr =
  | LiteralValue | StateValue                      // v1
  | { kind: "event-value" }                        // only inside a handler
  | { kind: "derived"; name: string; path: readonly (string | number)[] }
  | { kind: "item"; path: readonly (string | number)[] };  // inside repeat
```

`event-value` is the control's current value, converted to the target state's
declared type; a value that does not convert leaves state unchanged.

`path` is a list of literal keys and indices, at most 16 long. It is **not** a
JavaScript property path. Lookup reads own data properties only. The keys
`__proto__`, `prototype` and `constructor` MUST be rejected at validation and
again at lookup (CWE-1321). A missing key yields `null`.

### 5.3 Derived values

```ts
interface ComputeCall {
  readonly packageName: string;
  readonly export: string;
  readonly input: Readonly<Record<string, ValueExpr>>;  // state or literal
}
interface DerivedDeclaration { readonly name: string; readonly call: ComputeCall; }
```

A derived value is **a binding, not an effect**: it is a function of state and
nothing else. When an input changes, the evaluator recomputes it. This choice
has a large consequence: the build can evaluate every derived value at the
initial state and write the real result into the page, so the zero-JavaScript
fallback is generated, not hand-written, and cannot drift.

Derived values MUST NOT depend on other derived values in v2. Compose inside the
function instead; this removes cycle detection and ordering questions.

"Compile on click" needs no effect: the handler copies `source` into a second
state `compiled-source`, and the derived compile reads that. Stepping the 4004
simulator needs one thing more, "steps = steps + 25", so v2 also allows:

```ts
| { kind: "update"; state: string; call: ComputeCall }   // new Effect
```

`update` replaces one state with the result of a call whose inputs may include
`event-value` and literals. It has the same contract and limits as §6.

The simulator's mutable object does not survive as state. The pure form is
`simulate({ hex, steps }) -> { machine, trace }`, which replays from reset.
Replay is deterministic and bounded by the same 10,000 steps.

### 5.4 Surfaces

A surface is the declarative tree shown inside a region when the backend can
run it.

```ts
interface Surface { readonly region: string; readonly root: SurfaceNode; }

type SurfaceNode =
  | { kind: "group"; role: "stack" | "row" | "grid" | "table" | "list";
      label?: string; children: readonly SurfaceNode[] }
  | { kind: "text"; value: ValueExpr; as: "body" | "heading" | "code" | "status" }
  | { kind: "control"; control: Control }
  | { kind: "repeat"; over: ValueExpr; max: number; child: SurfaceNode }
  | { kind: "when"; predicate: Predicate; child: SurfaceNode }
  | { kind: "variant"; name: string; when: Predicate; child: SurfaceNode }
  | { kind: "drawing"; scene: ValueExpr; description: ValueExpr };

type Control =
  | { kind: "text" | "textarea"; id: string; label: string; state: string; maxBytes: number }
  | { kind: "select"; id: string; label: string; state: string;
      options: readonly { value: string; label: string }[] }
  | { kind: "range"; id: string; label: string; state: string;
      min: number; max: number; step: number }
  | { kind: "button"; id: string; label: string; disabled?: Predicate };
```

Every control MUST have a visible text label. `repeat.max` is at most 10,000 and
the validator also bounds nodes after expansion; truncation MUST be visible to
the reader, never silent. There is no markup, selector, style string, or URL in
a surface. `variant.name` is an identifier that the theme styles.

## 6. The compute contract

### 6.1 Shape

A compute function is a package export listed in a reviewed manifest:

```text
(input: Json) -> { "ok": true, "value": Json } | { "ok": false, "code": string, "message": string }
```

It MUST:

1. declare `required_capabilities.json` with an empty list, and have no runtime
   dependency that declares more;
2. be deterministic: no clock, randomness, locale or time zone, environment,
   network, storage, shared mutable state, or transcendental floating-point
   results in output;
3. accept and return only JSON within declared byte, depth and node limits
   (defaults: 64 KiB in, 1 MiB out, depth 32);
4. declare a fuel budget and an input schema and output schema;
5. report bad input as `ok: false`, never by throwing.

The host validates input before the call and output after it, parses output
into objects without a prototype chain, and freezes the result. As FM05 §9
does for islands, product configuration MUST bind each `(packageName, export)`
to the exact SHA-256 of the reviewed artifact.

### 6.2 Threat model

| Risk | CWE | Control | What it does not cover |
|---|---|---|---|
| Huge input or output | CWE-400 | byte, depth, node limits on both sides | cost within the limits |
| Infinite loop | CWE-835 | fuel on metered backends; deadline that terminates the worker elsewhere | a deadline is not deterministic |
| Deep recursion (parsers) | CWE-674 | parser depth limit; isolate so overflow is caught | |
| Prototype pollution through keys or paths | CWE-1321 | rules in §5.2; key screening on parse | a buggy function polluting its own realm |
| Ambient authority | CWE-250 | empty capability list, static analysis, run off the document thread | a JS worker still has `fetch`; page CSP MUST set `connect-src 'none'` |
| Unreviewed code | CWE-829 | digest-bound allowlist | a reviewed function that is wrong |
| Output becoming markup | CWE-79 | surfaces accept text and validated scenes only | |

**Fuel, honestly.** A JavaScript engine in a browser offers no instruction
counter. A WebAssembly or interpreter backend can meter deterministically, but
the repository's `wasm-execution` has no fuel metering today. So: a metered
backend MUST stop at the declared fuel; a backend that cannot meter MUST run the
call where it can be terminated, enforce a deadline, and report the
degradation `fuel-unmetered`. It MUST NOT claim the fuel bound.

### 6.3 Determinism across backends

Each compute package MUST ship canonical conformance vectors (input bytes,
expected output bytes), including error cases. Every backend that runs it MUST
pass all of them. A backend that cannot run it shows the build-time result and
records `compute-unavailable`.

### 6.4 How backends run it (decision D1)

The web runs JavaScript or WebAssembly. Native backends have these options.

| Option | Author writes | For | Against |
|---|---|---|---|
| **A. Embedded JS engine** (QuickJS, JavaScriptCore, or a Rust engine) | TypeScript once | the demos' code is reused as is | new third-party dependency in every native host; engine differences; metering varies |
| **B. TypeScript to WASM** | TypeScript once | one sandbox everywhere | the repository has no TypeScript-to-WASM compiler; third-party tools either embed a JS engine or accept a different language |
| **C. Rust, compiled to WASM for web and linked natively** | Rust once | matches UI38's "operations live once in Rust"; `code39`, `caesar-cipher`, `atbash-cipher`, `intel4004-simulator` and `nib-compiler` already exist in Rust | web ships WASM plus a loader, size unmeasured; new demos are written in Rust; parity with the TypeScript versions is unverified |
| **D. The repository's own compilers** | TypeScript or JavaScript once | no dependency, fits the repository's purpose | `javascript-iir-compiler` covers a small numeric subset; this is a long project |
| **E. Two implementations** | twice | no new dependency | contradicts "very little additional effort"; drift held back only by vectors |

The contract in §6.1 is engine-neutral, so web slices do not wait for this
decision.

## 7. Drawing

### 7.1 Reuse P2D00

A drawing is a `PaintScene`, carried as a literal or returned by a compute call.
No second vector format is introduced, and no demo touches a canvas.

What P2D00 does not yet provide, and this specification requires:

- **A wire profile.** A canonical JSON form with a bounded validator, shared by
  TypeScript and Rust (the Rust crate has no serialization today). Profile v1
  admits `rect`, `ellipse`, `line`, `path`, `group`, `clip` and `text`.
- **No fetching.** `image`, filters, layers and `url(...)` paint values are
  rejected in v1 (CWE-918).
- **Finite numbers and counts.** Coordinates finite; at most 20,000
  instructions; nesting at most 32.
- **Theme colors.** P2D00 colors are concrete strings, so a scene cannot follow
  dark mode. Profile v1 allows the role names `foreground`, `background`,
  `muted`, `accent`, `error` besides hex colors, and the backend resolves roles
  from the Style IR theme.
- **Meaning.** A scene has no accessibility tree. `drawing.description` is
  required and MUST convey the same information (for the barcode: the encoded
  text and the bar widths).

### 7.2 Per backend

| Backend | Rendering | Degradation record |
|---|---|---|
| Web | inline SVG with `viewBox`, `<title>` and `<desc>`, generated at build time and updated in place | none |
| Native desktop | a paint primitive over the Rust paint backends (§8.2) | `drawing-unsupported` shows the description |
| Terminal | the description; a backend MAY use `paint-vm-ascii` if it preserves the meaning | `drawing-described` |
| PDF and print | the initial-state vector where a PDF paint backend exists (none in Forme today), otherwise the description | `drawing-static` or `drawing-described` |

## 8. Backends

### 8.1 Web

The build renders each surface at the initial state into static, semantic HTML
inside its region, replacing the authored fallback only when the result is at
least as informative. Controls that cannot work without script MUST be rendered
disabled with a visible note.

A small evaluator, shipped as one external module only on pages with surfaces,
attaches to that HTML. It uses `textContent` and DOM construction, never markup
strings from state, and never `eval`. Compute modules load per page, by digest.
Lattice is compiled to CSS **at build time**; no stylesheet compiler reaches the
reader.

### 8.2 Native desktop (decision D2)

| Route | What it takes | For | Against |
|---|---|---|---|
| **M. Lower Forme to Mosaic** | lower Content IR, surfaces and Style IR to Mosaic IR; one Rust `MosaicApp` that evaluates Interactivity IR; a paint-scene kernel primitive | real native controls and accessibility on five toolkits; UI38 bridge, effects and packaging exist | rich prose is new work; UI39 `Path` draws only circle, line, curve and arc, so a scene primitive is a kernel change (a `Box` imitation of bars is not acceptable) |
| **P. New renderer on the paint stack** | layout, text input, focus, selection, IME, scrolling, accessibility tree, windowing | exact control; scenes are trivial; `document-ast-to-layout`, `layout-to-paint` and Venture show a start | rebuilds what toolkits give free; accessibility alone is a large project |
| **W. Webview** (Tauri, as FM09 does) | almost nothing: load the web output | cheapest; identical behaviour; works for every demo | **it keeps a browser engine.** It drops React but is not a native render; UI38 already refuses Electron as native proof |

Under route M there is **no per-demo host code**: the generated application
contains the generic evaluator, the lowered views, and the compute modules. A
demo that needs hand-written Swift, XAML or Kotlin is a failure of this
specification.

The web evaluator and the Rust evaluator are two implementations of one
semantics. They MUST pass one shared suite of traces (initial state, events,
expected state, derived values and effect requests).

### 8.3 Terminal and print

These render the build-time surface as static content, omit controls, and record
one `interactivity-static` degradation per region naming what was dropped. This
extends FM05 §12.1.

## 9. Host services

A surface never calls a host. It **asks**:

```ts
| { kind: "request"; capability: "clipboard.write-text";
    value: ValueExpr; outcome: string }   // outcome: enum state
```

- The capability set is closed. v2 has `clipboard.write-text` only. Adding one
  is a specification change.
- The application boundary grants it (CLAUDE.md rules 16–18): web product
  configuration per route; native manifests through UI38 §6 and UI47's effect
  completion. The evaluator receives an injected port and has no default.
- A request MUST follow a direct user activation, and never runs at load, on a
  timer, or from a derived value.
- Without a grant the outcome is `unavailable`, and the reader sees it. The
  text stays selectable so it can be copied by hand.

`devicePixelRatio` and canvas disappear, because SVG and native paint scale
themselves.

## 10. Acceptance

### 10.1 Mobile and accessibility (PF02)

Every demo page MUST pass PF02 at 320, 360, 390, 768 and 1280 CSS pixels, both
orientations and themes, 200% text and 400% reflow. Unrun checks are
`INCOMPLETE`, never a pass. In particular:

- wide content (barcode, substitution table, traces) reflows, or uses the
  labelled, keyboard-focusable local scroll region of MD03;
- every control works by keyboard and touch, keeps focus across updates, and
  has a programmatic name;
- errors and copy outcomes are announced once through a live region;
- with JavaScript disabled, the page shows the explanation and the real
  initial-state result (input, encoding, drawing, lists).

### 10.2 JavaScript budgets

Gzip bytes of everything executable a reader downloads for the page, measured on
built output by a gate that fails closed.

| Page | Today (upper bound, §3.3) | Budget |
|---|---:|---:|
| Shared evaluator | — | 10 KB |
| `code39/` | ~201 KB | 35 KB |
| `crypto/` | ~187 KB | 20 KB |
| `nib-web/` | ~168 KB | 100 KB |

The budgets are targets chosen before any measurement of the new code. A slice
that misses one MUST report the number; raising a budget is the owner's choice.
No page without a surface may gain any JavaScript.

## 11. Delivery plan

Each slice is one mergeable change with tests first, a changelog shard, and a
security review. A React app is deleted only by the slice that replaces it.

| Slice | Content | Acceptance | Degradations recorded |
|---|---|---|---|
| S1 | `region` node; Content IR consumers render its children | fallback renders in HTML and terminal; unknown-node negative control | — |
| S2 | Interactivity IR v2 schema and validator | v1 bytes unchanged; hostile-key, limit and dangling-reference tests | — |
| S3 | compute contract: manifest, validator, limits, build-time evaluation; `code39` module | vectors pass; loop, oversize and pollution negative controls | `fuel-unmetered` |
| S4 | paint-scene wire profile and build-time SVG | golden scenes; rejected `image` and non-finite values | `drawing-described` |
| S5 | web renderer and evaluator | trace suite; no-JS output; zero bytes on static pages | `interactivity-static` |
| S6 | **pilot:** `code39-visualizer` as Forme content; delete the React app | same URL; parity cases from today's tests; PF02; budget | canvas renderer toggle removed |
| S7 | `cryptography-visualizer`, with `request` | copy success, refusal and no-grant paths; PF02; budget | clipboard `unavailable` |
| S8 | `nib-web`, with `update` | every example compiles; step and run match the old traces; budget | `fuel-unmetered` |
| S9 | Rust evaluator (needs D1, D2) | passes the S3 vectors and S5 traces | per unsupported node |
| S10 | Forme-to-Mosaic lowering for prose and surfaces | strict profile rejects what it cannot express | per unsupported style |
| S11 | paint-scene primitive in Mosaic | scenes and descriptions verified per backend | `drawing-unsupported` |
| S12 | the pilot as a native application | launches; keyboard and screen-reader evidence; no hand-written host code | as above |

S9 to S12 assume decision D2 is route M. After S8, assess the remaining demos of
§3.2 against v2 and record which fit and which stay islands or applications.

## 12. Open decisions

| # | Decision | Recommendation |
|---|---|---|
| D1 | How native backends run compute (§6.4) | **C, Rust** compiled for both targets, for demos that must run natively. It adds no engine and agrees with UI38. Measure the pilot's WASM size in S3 before fixing it; if it breaks the budget, keep TypeScript on the web under shared vectors. If writing demos in TypeScript matters more than avoiding a dependency, choose A. |
| D2 | Native route (§8.2) | **M, Mosaic.** Allow W only as a clearly labelled interim preview that does not count as native. Do not start P. |
| D3 | Derived binding or compute effect (§5.3) | **Both, one contract:** `derived` by default; `update` only where the next state depends on the previous one. |
| D4 | Add `region` to Content IR (§5.1) | **Yes.** The alternative, a specially named fenced block, shows as code in every renderer that does not know it. |
| D5 | Islands for these demos | **None.** Keep islands for what surfaces cannot express, and never add surface features to chase one demo. |
| D6 | Parity bar for the replacements | **Behaviour and information parity, not pixel parity.** Drop the SVG/Canvas toggle. |
| D7 | Demo styling | **Lattice compiled at build time** for the web; Style IR roles for native. Do not stretch Style IR to hold the full stylesheets. |
| D8 | Public URLs | **Keep** `code39/`, `crypto/` and `nib-web/`. |
| D9 | Where the content lives | **One Forme site of demos**, so the evaluator and theme are shared and cached. |
