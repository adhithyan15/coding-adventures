# @coding-adventures/dom-port

A narrow DOM capability, passed in as a parameter, plus two in-memory
implementations for tests: a bounded **recording DOM** and a **hostile DOM**
that fails on purpose. It is brick B1 (#22461) of
[BR04 — a repo-owned DOM](../../../specs/BR04-repo-owned-dom.md), the first
step in moving Mosaic's generated runtimes and the Venture web tests off
`jsdom`.

## Why it exists

Code that reaches for `document`, `window` or `customElements` cannot be
tested without a fake browser, and a fake browser such as `jsdom` is a large
third-party dependency with its own parser and its own advisories. Code that
takes a `DomPort` can be tested against a small model whose every limit is
known, and handed a real browser adapter only at the application boundary
(CLAUDE.md rules 16–18).

## Where it fits

```
application boundary ── links ──▶ browser adapter (B6)    real DOM
                       └─ links ──▶ createRecordingDom     tests
                                     createHostileDom      fault tests
generated runtime (B3/B4) ── takes ──▶ DomPort  (this package: contract only)
```

Later bricks put the same contract in front of a bounded Rust DOM compiled to
WebAssembly (C6).

## The contract

`DomPort` is seven sub-ports. Each method takes and returns opaque
`NodeHandle`s that only the port that made them accepts.

| sub-port | what it does |
|---|---|
| `tree` | create, append, remove, replace children, text, parent/children, a bounded selector subset |
| `attributes` | get/set/remove/has (names ignore ASCII case and are stored lower-cased), `data-*` reads by camelCase key, inline style text |
| `forms` | value, checked, disabled, readOnly, indeterminate, selection, scroll |
| `focus` | focus and the active element |
| `events` | listen (returns a disposer) and dispatch, with bubbling and shadow boundaries |
| `geometry` | element under a point, rectangles, pointer capture |
| `components` | define custom elements by a lifecycle record or class instance (no `HTMLElement`), attach open shadow roots |

Every limit lives in a `DomBudget`. `attenuateBudget` makes a lower budget
for a less trusted caller and refuses to raise any limit. A port takes its own
frozen copy of the budget it is given, and refuses one with a limit missing,
unknown, or not a positive integer (CWE-1284).

## Usage

```js
import { createDomBudget, createRecordingDom, createHostileDom } from "@coding-adventures/dom-port";

const { port, control } = createRecordingDom({ budget: createDomBudget({ maxDepth: 64 }) });
const button = port.tree.create("button");
port.attributes.set(button, "data-on-click", "save");
port.tree.append(port.tree.documentRoot(), button);

let saved = 0;
port.events.listen(button, "click", () => saved++);
control.click(button);            // dispatches a bubbling click
console.log(saved);               // 1

// The same code under a port that fails on the second append:
const hostile = createHostileDom(port, { throwOn: { operation: "tree.append", call: 2 } });
```

## What the recording DOM refuses

| input | result | CWE |
|---|---|---|
| `script`, `iframe`, `object`, `embed`, … | `DomInputError("refused-element")` | 79 |
| `on*` attributes in any case | `DomInputError("event-handler-attribute")` | 79 |
| `javascript:`, `vbscript:`, `data:` in URL attributes, even split by tabs or control characters | `DomInputError("script-url")` | 79 |
| the same in `to`, `from`, `by` or any entry of `values` on `set` and `animate*` elements | `DomInputError("script-url")` | 79 |
| handles from another port, forged objects, retired nodes | `DomHandleError` | 20 |
| `replaceChildren` or `observedAttributes` given anything but a plain array without holes; the array's own methods are never called | `DomInputError("children")`, `("observed-attributes")` | 20, 843 |
| cycles; removing or moving the document root; moving a shadow root | `DomInputError("hierarchy")` | 835 |
| trees deeper than `maxDepth`, more than `maxNodes`, oversize text/values | `DomBudgetError` | 674, 770, 400 |
| a `tree.text` or `control.outline` result over `maxTextOutputBytes` (16 MiB) of UTF-8, however many nodes share a stored string | `DomBudgetError` | 400, 770 |
| more than `maxCallbacksPerOperation` callbacks and listeners from one outermost operation (default 10,000). An append or upgrade that needs more `connected` calls than are left is refused unchanged; a dispatch stops calling and throws | `DomBudgetError` | 400, 834 |
| listeners and lifecycle callbacks nested past `maxDispatchDepth` (one shared count); the refused operation changes nothing | `DomBudgetError`, thrown inside the callback and recorded in `control.errors` | 674 |
| more than `maxComponents` definitions; a tag or event type past `maxNameBytes` | `DomBudgetError` | 770 |
| selectors longer or with more parts than the budget | `DomBudgetError` | 400, 1333 |
| one query needing more than `maxSelectorSteps` steps: a compound test is 1, and a `class` scan is 1 plus 1 per 64 characters | `DomBudgetError` | 400, 407 |
| `__proto__` and other non-camelCase `data` keys | `DomInputError("data-key")` | 1321 |

The logs behind `control.calls`, `control.errors` and `control.captures` each
keep `maxLog` entries and count the rest (`droppedCalls`, `droppedErrors`,
`droppedCaptures`).

A query over `n` elements with `p` selector parts makes O(n × p) compound
tests: the tree is walked once, top down. A `class` value is scanned in place
and charged by its length; nothing is split or cached.

Every argument that takes a caller's value is type-checked at run time, and a
wrong one is refused with a `Dom*Error`.

Numbers: nothing non-finite is stored and `-0` is stored as `0`.
`scrollTop` and `selection*` take safe integers of 0 or more; `pointerId` and
`button` safe integers; `clientX`, `clientY` and rect `x`, `y` finite numbers;
rect `width`, `height` finite numbers of 0 or more. `elementAt` finds nothing
at a non-finite point. A budget limit of `-0` is refused.

Text is stored verbatim and never parsed as markup. CSS text is not inspected
(see Known limits).

## Development

```sh
npm ci
npm run build
npm test     # node:test with coverage gates (lines and functions 95%, branches 90%)
```

The library has no runtime dependencies and needs no capabilities
(`required_capabilities.json` is empty). `tests/no-ambient.test.mjs` parses
every file under `src/` with the TypeScript compiler and allows only local
names and a short list of pure built-ins: no host globals, no `Math.random`, no
import from outside `src/`, no `import()`, no `.constructor`. It also refuses the
text of reflective names, every `Object` member but six, `.prototype` (except
compared, or frozen on a local class), writes to built-ins, built-ins passed
around as values, and namespaces.

## Options are own properties

Caller options (`maxLog`, `budget`, event inits, fault plans, rectangles,
budget overrides) are read only where they are own properties, so nothing
inherited from a prototype counts. Lifecycle hooks may come from a class, but
never from `Object.prototype`.
`createHostileDom` wraps only the sub-ports and methods the given port has as
its own properties, so a port written as a class, with its methods on a
prototype, is refused with `DomInputError("port")`; wrap an object literal.

## Known limits

These are not covered, and no test claims they are.

- **The port assumes JavaScript's built-ins are unmodified.** Its handle check
  is a `WeakMap.prototype.get` and its cycle and duplicate checks use `Set`,
  read when they are used. Code in the same realm that replaces them can obtain
  the private node records and get past those checks: the port is a boundary
  against holders of the port, not against code that can rewrite the engine
  under it. In this repository, CLAUDE.md rule 20 forbids that. To run
  untrusted code in the same realm, freeze the intrinsics first (SES
  `lockdown()`, or Node's experimental `--frozen-intrinsics`, under which the
  package runs unchanged).
- **A stack that runs out between a tree change and its callbacks** leaves the
  change made (whole, never half) and the `connected` or `attributeChanged`
  call not delivered; the `RangeError` reaches the caller.
- **Some strings are accepted as written, and a real-browser adapter must
  decide about them.** The URL check removes ASCII controls and spaces and
  compares the scheme, as a URL parser does. It does not decode or normalise:
  - `srcset` (on any element) and `srcdoc` on `<a>` and others are stored
    unchecked;
  - entity-encoded text (`&#106;avascript:`, `javascript&#58;`) is kept as
    those characters. An adapter must set attributes, never build markup from
    them;
  - a soft hyphen, zero-width space or byte-order mark inside or before the
    scheme, and a full-width colon, make a string that is not `javascript:`
    until something removes or normalises those characters. An adapter must
    not.
- **CSS text is not inspected.** `style` attributes and `setStyleText` are
  stored as written (only their size is bounded). A real-browser adapter must
  decide what CSS it accepts.
- **The no-ambient-globals check cannot follow a computed key.** `x[key]`, with
  `key` built at run time (`"constr" + "uctor"`), could reach a reflective
  property it does not see. Nor does it follow values: a write through a local
  that holds a prototype (`Object.assign(Object.getPrototypeOf(x), …)`) passes.
  It is a check on this package's own source against mistakes, not a sandbox
  against an author who means to get round it.

## Not yet

- No real-browser adapter (B6) and no Rust/WebAssembly back end (C6).
- No `setMarkup`: parsing markup into the port waits for the bounded fragment
  parser (B2), which waits for the html-tree-builder audit (A3).
- The selector subset has no pseudo-classes, no `>`/`+`/`~` combinators and no
  escapes. They are refused, not ignored.
