# BR05 — `dom-env`: a repo-owned DOM for testing React apps

**Status:** Draft, 2026-12-25. Nothing here is implemented.
**Builds on:** [BR04](BR04-repo-owned-dom.md) (`DomPort`),
[CI-S16](CI-S16-no-monkey-patching.md) (the runner-realm exception, R7),
[TF01a](TF01a-typescript-test-bootstrap.md) (test-bootstrap),
[B06b](B06b-vitest-exit-and-host-ports.md) (leaving Vitest).
**Rules applied:** `CLAUDE.md` rules 14 and 16 to 20.

**Owner decisions, 2026-12-25:**

1. "Keep React. Build our own jsdom equivalent without its security issues, as
   a drop-in for testing React apps."
2. "Build it, pilot first."
3. CI-S16 is amended for the runner: a test runner may define its own realm's
   globals once, before any tested module loads (`test-bootstrap --dom`). Test
   code still may not touch globals.

"Drop-in" means drop-in for **React DOM and Testing Library**: they run
unmodified. It does not mean every jsdom feature, and it does not mean that no
test file changes (§10).

---

## 1. Purpose

The React packages test components with `@testing-library/react` inside
`jsdom`. `jsdom` 31.3.0 brings a subtree of 29 packages (an HTTP client, a
cookie jar, URL, HTML and XML parsers, and about 57,000 lines of DOM
implementation), and Vitest's jsdom environment defaults to
`runScripts: "dangerously"`. Component tests need none of that.

`dom-env` is a test environment that provides the browser-shaped globals React
DOM and Testing Library need, and nothing that can execute, fetch or persist.

- Package: `@coding-adventures/dom-env`, at
  `code/packages/typescript/dom-env`. The name says what it is, an
  *environment* (the word Vitest uses for this role), and keeps it apart from
  `dom-core` (the Rust tree) and `dom-port` (the capability contract).
- Zero runtime dependencies. `required_capabilities.json` declares none.
- Importing it has no side effects and defines no global. It returns objects.
  Only the runner preload (§7) installs them.

`react`, `react-dom`, `@testing-library/react`, `@testing-library/dom` and
`@testing-library/jest-dom` stay.

## 2. Relation to BR04 and `DomPort`

`DomPort` stays the contract for code **we** write. `dom-env` exists for code
we do not write (React DOM, Testing Library) that reads ambient `document` and
`window`. A package may not use `dom-env` as a reason to reach for ambient
globals in its own library code.

Three layerings were considered.

| Option | Verdict |
|---|---|
| `dom-env` also implements `DomPort` | Not now. It would be a second port implementation to verify, and no pilot needs it. |
| One shared tree under `dom-port`'s fakes and `dom-env` | **Rejected.** The recording DOM uses opaque handles and refuses elements and namespaces as a security property. A shared tree would have to permit what React needs, and every relaxation would loosen the fake. |
| **Separate trees, same design discipline (recommended)** | `dom-env` copies the discipline, not the code: budgets, bounded regex-free selector matching, frozen exports, typed errors. |

If a `DomPort` over `dom-env` is wanted later, BR04's thin browser adapter
(brick B6, #22466), given `dom-env`'s `document`, is that implementation. It
adds no second code path, and the adapter enforces the contract's refusals
itself, as it must on a real browser. This does not count as the real-browser
verification B6 requires.

`dom-env` does not replace BR04's generated TypeScript stack (G4, brick E4),
which is about parsing and DOM for our own code.

### 2.1 Why `REFUSED_ELEMENTS` cannot be reused unchanged

`dom-port` refuses `iframe`, `style`, `template`, `link`, `meta` and others,
and creates only HTML elements. React creates `style` (141 calls measured) and
`iframe` (45), `forme-authoring-shell` renders a preview `iframe`, and four
packages render SVG (`createElementNS`, 2,222 calls). A port contract can
refuse a dangerous element because our code is written to the contract.
`dom-env` cannot, because the code under test is written to a browser. So in
`dom-env` safety comes from **inertness**, not refusal: an `iframe` has no
browsing context and loads nothing, a `style` holds text that is never parsed.

`script` is the one exception. `createElement("script")` throws
`DomRefusedError`, because nothing measured needs it.

## 3. Non-goals, stated as security properties

Each is a property the package must keep, with a test (§8).

| Property | What it means | CWE |
|---|---|---|
| No script execution | No `<script>` runs. No `eval`, `Function`, `vm` or dynamic `import` of anything derived from page content. `on*` attribute strings are inert data. Only a function assigned to `onclick` (React does this with a no-op) is called. | 94, 95 |
| No network, no resource loading | No `fetch`, XHR or WebSocket is added. `src`, `href` and `action` are strings. No navigation on anchor activation or form submission. | 918 |
| No cookies, no storage, no origin state | No `document.cookie`, cookie jar, `localStorage` or cross-run state. | 200 |
| No general HTML parser | Only the strict-subset fragment parser of §6.4 for `innerHTML`. It refuses `<script>`, `on*` attributes and `javascript:` URLs. | 79, 116, 20 |
| No layout, no CSS engine | No geometry, cascade or stylesheet parsing, so there is no CSS parser to attack. Geometry reads return zeros. | 400 |
| Bounded everything | A frozen `DomEnvBudget`: depth, node count, attributes per element, attribute and text bytes, markup bytes, listeners per target, dispatch nesting, selector length and matching steps, queued mutation records. Exceeding one throws `DomBudgetError` naming the limit. Nothing is truncated silently. No recursion on tree depth, no regex on input. | 400, 674, 770, 835, 1333 |
| No prototype pollution | Stores keyed by untrusted names are `Map`s or null-prototype objects. Exported classes, prototypes and tables are frozen. | 1321 |

`setAttribute` accepts any string value, including `javascript:` URLs, and
stores it as data. This is required: React 19 replaces a script URL in `href`
with its own `javascript:throw ...` string and sets it through `setAttribute`.
The refusal is in the **parser**, where a string would become structure.

The limits are about `dom-env` only. Test code runs in Node with Node's full
authority. `dom-env` is not a sandbox.

## 4. API surface

Measured by running the real tests under jsdom 31.3.0 with every DOM prototype
member wrapped and each access attributed to its caller (react 19.2.7,
`@testing-library/react` 16.3.2, `@testing-library/dom` 10.4.1, jest-dom
6.9.1). 530 of 557 tests passed under that harness (24 fake-timer, 2 timeout
and 1 clipboard failures), so the surface can be slightly incomplete. 170
distinct DOM members: react-dom 101, `@testing-library/dom` 46,
`dom-accessibility-api` 16, jest-dom 10, app and test code 58 (callers
overlap).

Sources: **R** react-dom, **T** Testing Library (`dom` and `react`), **A**
`dom-accessibility-api`, **J** jest-dom, **X** app and test code. Counts are
accesses in that run, not call sites. **Slice** is the slice of §9 that
delivers it. Slices 2 to 7 are needed by the pilot; later slices are not built
until the pilot gate passes.

| Family | Members | Source and counts | Slice |
|---|---|---|---|
| Tree | `appendChild`, `insertBefore`, `removeChild`, `firstChild`, `lastChild`, `childNodes`, `parentNode`, `parentElement`, `contains`, `getRootNode`, `isConnected`, `textContent`, `nodeValue`, `createElement`, `createTextNode` | R: appendChild 39,206; firstChild 16,248; textContent set 16,373; createTextNode 6,772; removeChild 1,113; insertBefore 268. T: childNodes 49,880; textContent get 56,635; parentElement 3,115. J: getRootNode 238 | 2 |
| Document and node identity | `ownerDocument`, `defaultView`, `nodeType`, `nodeName`, `localName`, `tagName`, `documentElement`, `head`, `body`, `getElementById`, `firstElementChild` | R: ownerDocument 50,003; nodeType 46,705; defaultView 6,592. T: nodeType 161,922. A: nodeType 58,654; localName 22,377 | 2 |
| Attributes and class | `getAttribute`, `setAttribute`, `removeAttribute`, `hasAttribute`, `getAttributeNode`, `attributes` (`name`, `value`, `length`), `id`, `className`, `classList` | R: setAttribute 43,303; removeAttribute 2,338. T: attributes 17,582; hasAttribute 17,073. A: getAttribute 9,976. J: getAttribute 29 | 2 |
| Namespaces | `createElementNS`, `namespaceURI` | R: 2,222 and 1,695, four packages | 2 |
| Event targets and dispatch | `addEventListener` (with `capture`, `passive`, `once`, `signal`), `removeEventListener`, `dispatchEvent`, `onclick` | R: about 150 listeners per root, 535 roots; onclick set 4,137. T: dispatchEvent click 270, change 78, keydown 11, submit 2. X: mousemove and mouseup | 3 |
| Event objects | `type`, `target`, `currentTarget`, `eventPhase`, `bubbles`, `cancelable`, `defaultPrevented`, `preventDefault`, `stopPropagation`, `timeStamp`, `detail`, `view`, mouse, key, focus and submitter fields | R: target 2,196; defaultPrevented 1,146; mouse fields 220 each; key fields 11 to 33; submitter 49 | 3 |
| Focus | `focus`, `blur`, `activeElement`, `tabIndex` | R: activeElement 3,307. J: 4. X: focus 49 | 3 |
| Form controls | `value`, `defaultValue`, `checked`, `defaultChecked`, `type`, `name`, `disabled`, `multiple`, `options`, `selected`, `defaultSelected`, `labels`, `min`, `max`, `step`, `form.reset`, `click` | R: value get 1,402, set 417; defaultValue get 845; checked set 742; option selected 545. T: labels about 5,000; type 2,882. X: `FormData.get` 85 | 4 |
| Selectors | `matches`, `querySelector`, `querySelectorAll`, `closest` | T: `matches`, with `script, style` 49,512 and `input[type=submit], ...` 40,390; `querySelectorAll` of role lists. X: about 40 simple selectors | 5 |
| Style | `style` (named setters, `setProperty`, `getPropertyValue`), `getComputedStyle`, `hidden` | A: getPropertyValue 3,704. T: getComputedStyle 2,894; hidden 2,431. R: style 2,386. X: getComputedStyle 82 | 6 |
| Markup | `innerHTML` get and set, `outerHTML` | R: innerHTML set 16, two packages. T: outerHTML 172. X: innerHTML get 1 | 6 |
| Mutation observation | `MutationObserver.observe`, `disconnect`, `takeRecords` | T: 205 observe and 205 disconnect (`waitFor`, `findBy*`) | 7 |
| Window extras | `requestAnimationFrame`, `cancelAnimationFrame`, `devicePixelRatio`, `matchMedia`, `navigator.userAgent`, `navigator.clipboard`, canvas `getContext`, `clientWidth` | R: userAgent 90. X: canvas width and height 53 each; rAF 3; clientWidth 26 | 7 (canvas recording used from 9) |
| jest-dom reads | `toBeInTheDocument` 263, `toHaveTextContent` 35, `toHaveAttribute` 22, `toHaveFocus` 8, `toHaveClass` 6, `toHaveValue` 4 (matcher calls) | J | 8 (§7.5) |

Not measured but likely, and therefore **not** promised: text selection
(`selectionStart`, `setSelectionRange`), `setAttributeNS` (`xlink:href`),
portals into `document.body` with focus traps, `localStorage`. A later slice
adds one only with a test that needs it. An unimplemented member must be
absent, not a silent stub.

Query engines are not ours. `getByRole` (382 calls, plus 89 `All`/`find`/
`query` variants), `getByLabelText` (298) and `getByText` (331) run in Testing
Library and `dom-accessibility-api`.

## 5. Events

### 5.1 Dispatch

The path is computed once, before any listener runs: target, its ancestors,
the document, then `window`. Then:

1. **Capture**, from `window` down to the parent of the target.
2. **Target**: capture listeners, then bubble listeners.
3. **Bubble**, from the parent up to `window`, only if `bubbles`.

The listener list of a node is snapshotted when dispatch reaches it, so one
added to the current node does not run; a removed one never runs.
`stopPropagation`, `stopImmediatePropagation`, `cancelBubble`,
`preventDefault` (ignored in a passive listener), `composedPath` and `once`
follow the DOM standard. Dispatching an event that is already in flight
throws. Nesting is budgeted. `isTrusted` is always false.

A listener that throws does not stop the dispatch, and the error must not be
lost: it is rethrown asynchronously, so `node:test` fails the file. A negative
control proves that a throwing handler turns the run red.

### 5.2 React's root delegation

React attaches capture and bubble listeners for most events to the root
container, not the document, attaches a few (`load`, `invalid`, ...) to the
element, listens for `selectionchange` on the document, and probes for passive
support by registering a `test` listener with an options object that has a
`passive` getter. `dom-env` needs nothing React-specific: correct capture,
target and bubble order over real `parentNode` links is the requirement.

### 5.3 Event classes

`Event`, `UIEvent`, `MouseEvent`, `KeyboardEvent`, `FocusEvent`, `InputEvent`,
`SubmitEvent` and `CustomEvent`, constructible from `window`, with init
dictionaries. They replace Node's `Event` and `CustomEvent`, which cannot be
dispatched through a `dom-env` tree. Testing Library's `fireEvent` looks up
`window[EventType]` and falls back to `window.Event`, so an event class not
listed arrives as a plain `Event`.

### 5.4 Default actions

| Trigger | Action |
|---|---|
| `click` on a checkbox or radio | toggle before dispatch (radio: uncheck its group); revert if `preventDefault`; otherwise fire `input` then `change` |
| `click` on a `label` or inside one | synthetic `click` on its control |
| `click` on a submit button in a form | `submit` (bubbles, cancelable, `submitter`). Nothing navigates. |
| `click` on a reset button, or `form.reset()` | `reset`, then restore defaults if not prevented |
| `click` on a disabled control | no activation |
| `focus()` / `blur()` | update `activeElement`; `blur`, `focusout`, `focus`, `focusin` with `relatedTarget` |
| anything on an anchor | nothing |

No default action for keys: a dispatched `keydown` does not submit a form in a
browser either, because it is untrusted.

## 6. Tree, forms, namespaces, markup

### 6.1 Nodes

Nodes are real objects with real prototype chains
(`HTMLInputElement → HTMLElement → Element → Node → EventTarget`), because
libraries use `instanceof`, expando properties and prototype descriptors.
Prototypes are frozen (CI-S16 R5). Instances are extensible: React stores
`__reactFiber$...` on them.

### 6.2 Forms and React's value tracker

React installs its change tracker by reading
`Object.getOwnPropertyDescriptor(node.constructor.prototype, "value")` (or
`"checked"`) and redefining that property **on the instance**. Testing
Library's `fireEvent.change` calls the setter found on
`Object.getPrototypeOf(node)` so that it goes around that tracker. Therefore:

- `value` and `checked` are accessor properties on the **immediate** prototype
  of each control class, not inherited from a shared base and not instance
  fields;
- state is held where an instance-level redefinition can still call the
  prototype accessor (no construction-time own properties);
- `value`/`defaultValue` and `checked`/`defaultChecked` keep separate dirty
  state; `select.value`, `option.selected` and `multiple` follow the standard;
- `FormData(form)` is `dom-env`'s own class (Node's cannot read a form).

A test that shows `onChange` firing through React is the acceptance check, with
a mutant that moves `value` to a base prototype and must fail it.

### 6.3 Namespaces and iframes

HTML and SVG only; `createElementNS` with any other URI throws. HTML
`tagName` is upper case, SVG keeps case. An `iframe` is an ordinary element:
`src` is a string, `contentDocument` and `contentWindow` are `null`, and no
`load` fires unless a test dispatches it. `window.HTMLIFrameElement` exists
because React tests `activeElement` against it.

### 6.4 Fragment parser and serializer

`innerHTML` is used by `code39-visualizer` (SVG), `journal-app` (rendered
entries) and `ml-learning-visualizer` (SVG). The setter accepts a strict
subset and refuses the rest with a typed error, leaving the tree unchanged:

- elements with matching end tags, HTML void elements, and self-closing tags
  in SVG content; quoted attributes; text; comments; the five named entities
  and numeric references;
- **refused:** `script`, `iframe`, `object`, `embed`, `template`, `base`,
  `link`, `meta`, `style`; any `on*` attribute; `javascript:`, `vbscript:` or
  `data:` in a URL attribute (after removing ASCII whitespace and controls,
  case-insensitively); doctypes, CDATA, processing instructions, unbalanced or
  mismatched tags, unknown entities, NUL; anything over budget.

It does no error recovery, so it is stricter than a browser. A pilot input it
refuses is a finding to discuss, not a reason to add recovery. If BR04's
bounded fragment parser (brick B2, #22462) exists by slice 6, its tokenizer is
reused under this policy instead of writing a second one. The getter and
`outerHTML` escape text and attribute values (CWE-116).

### 6.5 Selectors and style

Selectors: type, `*`, `#id`, `.class`, `[a]`, `[a=v]` (quoted or not),
`[a~=v]`, `:not(simple)`, descendant and child combinators, comma lists. No
regex; step budget. Anything else throws `DomSyntaxError`, never "no match".

Style: an inline declaration store per element. `getComputedStyle` returns the
inline values plus a small default table for `display` and `visibility`
(`[hidden]` and non-rendered elements are `display: none`). No stylesheets and
no cascade.

## 7. The runner option: `test-bootstrap --dom`

### 7.1 Why it must be a preload

A container object alone fails: React DOM throws `window is not defined`.
Globals set **after** `react-dom` is imported fail silently: it computes
`canUseDOM` at import time and `onChange` then never fires. Testing Library's
`screen` binds `document.body` at import. So the globals must exist before the
first tested module is evaluated.

### 7.2 Mechanism

test-bootstrap owns one module,
`code/packages/typescript/test-bootstrap/src/dom-preload.host.ts`, exported as
`@coding-adventures/test-bootstrap/dom`. It is loaded only by `--import`:

```sh
node --import @coding-adventures/test-bootstrap/dom --test dist-test/*.test.js
test-bootstrap --dom dist-test/*.test.js        # the CLI adds that --import
```

It:

1. throws if `window` or `document` is already defined;
2. resolves `@coding-adventures/dom-env` from the working directory's package
   (`createRequire` on its `package.json`), so test-bootstrap gains no
   dependency and only packages that use `--dom` install it (`dom-env`'s
   `exports` therefore need a `default` condition);
3. calls `createDomEnvironment(options)`;
4. picks exactly the names in its own frozen list, throwing on a missing or an
   extra one;
5. installs them with a single statement,
   `Object.defineProperties(globalThis, realmDescriptors)`, every descriptor
   `writable: false, configurable: false`.

Step 5 is the run-time half of "once": any later assignment or redefinition
throws `TypeError`, whether it comes from a test, a library or the preload
again. CI-S16 R7 is the static half.

### 7.3 Which globals, exactly

`window`, `self` (both are `globalThis`, as in a browser), `document`,
`navigator`, `location` (a frozen `http://localhost/` record),
`addEventListener`, `removeEventListener`, `dispatchEvent`,
`getComputedStyle`, `requestAnimationFrame`, `cancelAnimationFrame`,
`matchMedia`, `devicePixelRatio`, `Node`, `Element`, `HTMLElement`,
`HTMLAnchorElement`, `HTMLButtonElement`, `HTMLCanvasElement`,
`HTMLFormElement`, `HTMLIFrameElement`, `HTMLInputElement`,
`HTMLLabelElement`, `HTMLOptionElement`, `HTMLSelectElement`,
`HTMLStyleElement`, `HTMLTextAreaElement`, `SVGElement`, `Text`, `Comment`,
`DocumentFragment`, `EventTarget`, `Event`, `UIEvent`, `MouseEvent`,
`KeyboardEvent`, `FocusEvent`, `InputEvent`, `SubmitEvent`, `CustomEvent`,
`MutationObserver`, `FormData`.

`Event`, `EventTarget`, `CustomEvent`, `FormData` and `navigator` replace
values Node already provides, in the test process only. `setTimeout`, `Date`,
`fetch`, `DOMException`, `AbortSignal` and everything else stay Node's.
Adding a name means editing the preload, which fails the CI-S16 content pin
until the gate is edited in the same reviewed change. That no library needs to
assign one of these names afterwards is an assumption that slice 8 verifies.

### 7.4 Isolation

- **Between files:** `node --test` runs each file in its own process, so each
  gets a fresh realm, document and module graph. `--dom` rejects
  `--experimental-test-isolation=none`.
- **Within a file:** there is one `Document` for the life of the process,
  because `screen` holds its `body`. Tests call `afterEach(cleanup)`
  explicitly (test-bootstrap defines no global hooks, so Testing Library
  cannot register its own), and may call `resetDocument(document)`, a
  `dom-env` function that empties `head` and `body` and clears focus. It keeps
  listeners on `document` and `window`, because React registers some once.
  Leaked listeners and timers can therefore cross tests in one file. That is a
  stated limit; a test that needs isolation from them goes in its own file.

### 7.5 Window extras are options, and timers are injected

No test patches a window member. Two seams, in this order:

1. **The component takes it** (CI-S16 R2): a `clipboard`, `matchMedia` or
   `scheduler` prop or parameter whose production default is the real one.
   This is how a single test varies behaviour.
2. **The environment has a neutral default**, fixed at start-up:

| Extra | Default | Option |
|---|---|---|
| `matchMedia` | no query matches; listeners accepted, never called | none |
| `navigator.clipboard` | absent | none |
| canvas `getContext` | `null`, as jsdom without its canvas package | `canvas: "recording"`: each canvas returns a context that records its calls; `readCanvasLog(context)` reads them |
| `requestAnimationFrame` | the injected scheduler; default is `setTimeout` of 16 ms | `scheduler` on `createDomEnvironment` |
| `devicePixelRatio` | 1 | none |

The options of the preload are a closed vocabulary, not a config module that
could run code before the globals exist. In the first version there is one:
`--dom-canvas=recording`, passed as a query on the preload's file URL.

`dom-env` adds no fake timers and never replaces `setTimeout` or `Date`. Code
that needs controllable time takes a `Scheduler`
([B06b, the host-port rule](B06b-vitest-exit-and-host-ports.md#the-host-port-rule)).

Matchers: `expect` is frozen, so jest-dom cannot be added to it. test-bootstrap
gains `createExpect(matchers)`, which returns a **new** frozen `expect` with
the extra matchers (additive, R6), given the small matcher context jest-dom
reads (`isNot`, `equals`, `utils`):

```ts
import * as dom from "@testing-library/jest-dom/matchers";
const expect = createExpect(dom);
```

### 7.6 TSX

Node's type stripping rejects `.tsx`, and Vitest has been compiling it. The
pilot compiles tests and sources with the package's existing `tsc`
(`tsconfig.test.json`, emit to an ignored directory) and runs the JavaScript.
No new dependency and no loader that rewrites modules. Workspace dependencies
that publish `.ts` sources keep using the existing `tests/resolve-ts.mjs`.
Imports only Vite understands (`?raw`, `.lattice`) are in the apps' `main.tsx`,
which the pilot tests do not import. None of this has been run yet; slice 8
proves it, including coverage through source maps.

## 8. Conformance and verification

- **Differential tests against jsdom, while jsdom exists.** Scenarios are
  functions of a `window`: they act through React and Testing Library and
  return a trace (tree serialization, listener call order, event fields,
  control state, focus). A golden trace per scenario is generated from jsdom
  with scripts off, and `dom-env` must reproduce it. New manifests may not
  declare `jsdom` or `@testing-library/*`
  ([B06b ratchet](B06b-vitest-exit-and-host-ports.md#the-per-manifest-ratchet)),
  so the React and Testing Library scenarios live in an existing package that
  already declares them and migrates last (candidate: `store`), not in
  `dom-env`. The goldens stay after jsdom goes, and then are regression tests,
  not proof against jsdom.
- **Accepted deviations** (stricter parser, refused `script`, unimplemented
  members) are a checked-in list, each with a reason. Anything else that
  differs is a failure.
- **Hostile corpus**, each case labelled with its CWE from §3: script and
  handler injection through `innerHTML` and `setAttribute`, obfuscated script
  URLs, deep and wide trees at and past budget, re-entrant dispatch, hostile
  selectors, huge and lone-surrogate text, `__proto__` names.
- **No-capability check:** a test over `src/` rejects `eval`, `Function(`,
  `node:vm`, `node:net`, `node:http`, `node:fs`, `fetch(` and dynamic
  `import(`.
- **Negative controls:** each oracle is shown to fail on a known-bad input (a
  reversed capture order, a planted `eval`, a golden with one changed field,
  a throwing handler).
- **Mutation checks:** at least one hand-made mutant per claim in this spec,
  shown to fail a test, with survivors listed.
- **Coverage** at least 95% line **and** branch, with the command reported.

## 9. Slices

1. This spec and the CI-S16 amendment.
2. Tree and document.
3. Events.
4. Forms.
5. Selectors.
6. Style, fragment parser and serializer.
7. MutationObserver, focus, and React/Testing Library conformance tests run
   against both this DOM and jsdom. (Window extras land here too, and focus
   behaviour that slice 3 does not need.)
8. Runner `--dom` option and a pilot on `code39-visualizer`,
   `cryptography-visualizer` and `nib-web`.
9. `ui-components`, `logic-gates-visualizer`, `arithmetic-visualizer`,
   `eniac-visualizer`.
10. forme, store, journal, todo and the rest; then remove jsdom.

**Gate: pilot first.** Slices 9 and 10 do not start until the owner has seen
the pilot's result: tests before and after, coverage, lines written, every
deviation needed, and what did not work. Stopping there is an allowed outcome.

Estimate, from the sizing research: about 4,300 lines of source and 8,000 of
tests (tree 900, events 700, forms 600, selectors 500, style 350, parser and
serializer 600, MutationObserver and window extras 350, runner 300).

## 10. Migration notes

In every migrated test file: imports move from `vitest` to test-bootstrap,
`@testing-library/jest-dom/vitest` becomes `createExpect` (§7.5),
`afterEach(cleanup)` becomes explicit, and the legacy-tooling shard is
rewritten to drop `vitest` and `jsdom`.

| Test today | Change |
|---|---|
| `code39-visualizer`: defines `window.devicePixelRatio` and writes `HTMLCanvasElement.prototype.getContext` | delete both; the defaults are 1 and `null`, and the app returns early on `null`. Add a recording-canvas test if the canvas path should stay exercised. |
| `useReducedMotion.test.ts`: assigns `window.matchMedia` | the hook takes `matchMedia` as a parameter with a production default; the test passes a fake |
| `cryptography-visualizer`: redefines `navigator.clipboard` | `App` takes a `clipboard` prop defaulting to `navigator.clipboard`; the tests pass a fake, or nothing for the unavailable case |
| `Table` and `CanvasTable`: `vi.spyOn(HTMLCanvasElement.prototype, "getContext")` | `--dom-canvas=recording` and assert on `readCanvasLog` |
| 24 tests using fake timers (among them `CalendarView`, `useAnimatedNumber`, `SequentialLogic`, todo-app) | the component takes a `Scheduler` or `Clock`; the test steps a fake |

These are changes to production signatures with unchanged defaults. No test is
deleted, skipped or weakened.

## 11. What this does NOT prove

- **Browser behaviour.** It is a model. Agreement with jsdom on the scenarios
  is agreement with another model, only where a scenario exists.
- **Accessibility.** Roles and names are computed by
  `dom-accessibility-api` over a tree with no CSS. A passing `getByRole` does
  not show that a screen reader or a browser exposes the same thing.
- **Layout, visibility, responsiveness, painting.** Nothing is measured or
  drawn. PF02's mobile acceptance needs separate evidence.
- **Real input.** Events are synthetic: no IME, pointer capture, hit testing,
  tab order or key default actions.
- **Network, storage, navigation, script behaviour.** Absent by design.
- **Safety of the code under test.** Refusals here protect the test
  environment; they say nothing about what a component does in a browser.
- **Removal of third-party test code.** React, Testing Library and jest-dom,
  with their own dependencies, remain.
