# FM10 — Forme Interactive Demos

> **Status:** Draft, 2026-12-26. Nothing in this file is implemented. The design
> decisions D1–D9 are recorded in §12 (decision record D-FORME-FM10).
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

v2 is a superset of v1. A v1 document MUST keep its bytes and meaning. A v2
document declares `"version": 2`. All FM05 §2 rules still apply: closed unions,
unknown fields rejected, frozen validated snapshots, canonical serialization.

The **first-milestone subset** is: `region`, the `text` control, `event-value`,
`derived`, and the surface nodes `text`, `control`, `repeat`, `when` and
`drawing`, plus the v1 state, predicates, `input` trigger and `set-state`
effect. A validator MUST reject everything else in a v2 document until the slice
that adds it.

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
that for derived results **the latest sequence wins**: a result older than one
already applied is dropped, and keystrokes that arrive while a call is in flight
are coalesced into one following call.

**Limits on dynamic data are run-time checks.** A validator sees the surface, not
what the model will return. Both evaluators MUST check, on every evaluation, the
item count against `repeat.max` and the total expanded node count, and MUST show
the reader that a list was truncated.

A state that feeds a derived value, or is bound to a control, MUST have
`persist: "none"`.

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
There is no markup, selector, style string or URL in a surface.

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

The ABI is deliberately tiny. The module exports `memory`, a function that
returns a fixed input buffer, and `model(input_length)` returning the location
and length of the output. Input and output are JSON:

```text
{ "ok": true, "value": Json } | { "ok": false, "code": string, "message": string }
```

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

### 6.3 Vectors and traces

A demo crate MUST ship canonical vectors (input bytes, expected output bytes),
including every error code, run against the built module. The two evaluators
MUST pass one shared **trace suite**: initial state and events, with expected
state, derived results and rendered surface.

## 7. Drawing

A drawing is a `PaintScene` (P2D00) returned by the model. No second vector
format is introduced and no demo touches a canvas.

**Scene profile v0** MUST be a closed subset with a canonical JSON form:

- instructions: `rect`, `text`, `group` (translation only). `path`, `ellipse`,
  `clip`, `line`, `image`, layers, filters and gradients are rejected;
- coordinates and sizes: integers within 0 to 100,000;
- colours: `^#[0-9a-f]{6}([0-9a-f]{2})?$`, or the two roles `foreground` and
  `background`, which the backend resolves from the theme so dark mode works;
- fonts: `font_ref` is `role:body` or `role:code`, nothing else;
- text: bounded length, no control characters;
- at most **2,000 instructions** per evaluation, nesting at most 8.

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

**Build time.** The build instantiates the module with an empty import object,
evaluates the initial state, and writes semantic HTML and inline SVG into the
region, replacing the authored children. Controls that need script are rendered
disabled with a visible note.

**Run time.** A small TypeScript evaluator, shipped only on pages with surfaces,
attaches to that HTML. Its DOM, module loader and worker, digest function and
timers are **narrow injected ports**; one entry file wires the browser ones. It
writes with `textContent` and DOM construction, never markup strings built from
state, and never `eval`. Compute runs off the document thread so a deadline can
terminate it.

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

A **webview** is allowed only as a labelled interim preview. It keeps a browser
engine and is never native proof.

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
| `code39/` page total | ~201 KB | 50 KB |
| `crypto/`, `nib-web/` | ~187 KB, ~168 KB | set by their slices |

These are targets, set before any measurement of new code. No page without a
surface may gain any JavaScript.

### 10.3 Security requirements

Each is a MUST with a test that fails when the control is removed (rules 17–19).

| ID | Requirement | Test |
|---|---|---|
| SEC-1 | Build-time compute MUST run only as the import-free WASM, or inside the FM02 sandbox; never with the build's filesystem, network or deploy authority. | A module with an import, and a build step that loads the model any other way, are both rejected. |
| SEC-2 | Natively linked compute is **not in v1**. If ever allowed it MUST use `forbid(unsafe_code)`, no build scripts or proc macros, an audited dependency closure, and panic containment. | v1: the native manifest links no demo crate. Later: a negative control crate with `unsafe` or a build script is rejected. |
| SEC-3 | The digest MUST NOT be circular: the build uses the pinned toolchain (`rust = 1.100.0`), is reproducible, and CI compares it with a checked-in digest; if it cannot be made reproducible, the artifact is committed and reviewed. Web and native MUST verify the bytes before instantiating. | A one-byte change fails CI and both loaders. |
| SEC-4 | `'wasm-unsafe-eval'` is a per-route CSP widening that MUST be granted explicitly. The build MUST validate that the import section is empty. | A route without the grant ships no module; pages without surfaces keep the strict policy; a module with an import fails the build. |
| SEC-5 | A module MUST declare a maximum linear memory; one without is rejected. | Such a module fails validation in build and native. |
| SEC-6 | The web evaluator's DOM, loader or worker, and timers MUST be narrow injected ports, and the loader MUST load only allowlisted digests. | Unit tests with fakes; an unlisted URL or digest is refused. |
| SEC-7 | Demos MUST declare no snapshot or storage effect. Clipboard, when added, is write-text only. | The generated native manifest contains nothing beyond what §8.2 needs; an added storage effect fails the check. |
| SEC-8 | State that feeds a derived value MUST NOT be persisted in v2. | The validator rejects `persist: "session"` or `"local"` on it. |
| SEC-9 | Scene colours, fonts and text MUST match the closed grammar of §7 before reaching SVG, with the instruction cap and coalescing enforced. | Hostile strings, a 2,001st instruction and a burst of keystrokes are each tested. |

Two limits are worth stating plainly. A static host that cannot set response
headers delivers CSP only by `<meta>`, which may not govern a worker loaded from
a URL; the web slice MUST show in a real browser what policy its worker has and
record it. And the deadline exists only where a call can be terminated.

## 11. Delivery plan

Each slice is one mergeable change with tests first, a changelog shard and a
security review.

**S0, ahead of FM10.** Compile Lattice at build time in `code39-visualizer` and
`cryptography-visualizer`. No Forme dependency; removes about 90 KB from each.

**Milestone 1: `code39`, web and non-web together.**

| Slice | Content | Acceptance |
|---|---|---|
| M1.1 | **first** the dependency and engine proof of §11.1, then the `code39-demo` crate: one `model` export, integer-only output, vectors, import-free build | §11.1; SEC-3, SEC-4, SEC-5; size gate measured; vectors run on the recorded engines |
| M1.2 | `region` in TypeScript and Rust `document-ast` | shared fixture; consumers render children or fail loudly |
| M1.3 | IR v2 subset and shared trace suite | v1 bytes unchanged; hostile-key, limit and persistence tests (SEC-8) |
| M1.4 | scene profile v0 and SVG | golden scenes; SEC-9 |
| M1.5 | web: build-time evaluation, TypeScript evaluator, one route | SEC-1, SEC-6; trace suite; no-script output; PF02 from 320 px; budgets |
| M1.6 | Rust evaluator crate implementing `MosaicApp`, headless | trace suite, rendering through `paint-vm-ascii` or SVG to golden output |
| M1.7 | prose spike, lowering, rect-list leaf, Qt application | launches in CI; typing updates the drawing; strict profile rejects other content; SEC-2, SEC-7; no hand-written host code; prose is shown, or `prose-unsupported` is reported (§8.2) |
| M1.8 | cutover | only after M1.5 **and** M1.7 pass: publish at `code39/`, delete the React app |

### 11.1 The first task of M1.1

Nothing else in milestone 1 starts until this is done and recorded.

1. **Cut the text dependency.** `code39` depends on `barcode-layout-1d`, which
   imports `text-interfaces` and `text-native`. Either:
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
`range`, `textarea`, `button`, persistence of control-bound state, scene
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
