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
3. "We should always inject. Please do not write any spying tests. You make
   the apps/components take in an interface to deal with that and then inject
   it. This is the only way we are going to be able to also inject faults into
   it and then drive that work to completion as well." (§10)
4. CI-S16 is amended for the runner: a test runner may define its own realm's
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
DOM and Testing Library need, and nothing in `dom-env` executes, fetches or
persists. That is not isolation of the test process (§3).

- Package: `@coding-adventures/dom-env`, at
  `code/packages/typescript/dom-env`. The name says what it is, an
  *environment* (the word Vitest uses for this role), and keeps it apart from
  `dom-core` (the Rust tree) and `dom-port` (the capability contract).
- Zero runtime dependencies. `required_capabilities.json` declares none.
- Importing it has no side effects and defines no global. It returns objects.
  Only the runner preload (§7) installs them.

`react`, `react-dom`, `@testing-library/react`, `@testing-library/dom` and
`@testing-library/jest-dom` stay. The final cleanup removes `jsdom` only.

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

`script` is the one exception, because nothing measured needs it.
`createElement` (the name compared ASCII case-insensitively) and
`createElementNS` in both namespaces (on the local name) throw
`DomRefusedError` for it, and the `innerHTML` parser refuses it.

## 3. Non-goals, stated as security properties

Each is a property the package must keep, with a test (§8).

| Property | What it means | CWE |
|---|---|---|
| No script execution | No `<script>` runs. No `eval`, `Function`, `vm` or dynamic `import` of anything derived from page content. `on*` attribute strings are inert data. Only a function assigned to `onclick` (React does this with a no-op) is called. | 94, 95 |
| No network, no resource loading | `dom-env` adds no network API and loads no resource. `src`, `href` and `action` are strings. No navigation on anchor activation or form submission. Node's own `fetch` and `WebSocket` remain reachable, including as `window.*`; this is not network isolation. | 918 |
| No cookies, no storage, no origin state | `dom-env` adds no `document.cookie`, cookie jar, storage API or cross-run state. Any Web Storage a newer Node provides remains reachable, including as `window.*`. | 668 |
| No general HTML parser | Only the strict-subset fragment parser of §6.4 for `innerHTML`. It refuses `<script>`, `on*` attributes and `javascript:` URLs. | 79, 83, 116, 20 |
| No layout, no CSS engine | No geometry, cascade or stylesheet parsing, so there is no CSS parser to attack. Geometry reads return zeros. | 400 |
| Bounded everything | A frozen `DomEnvBudget`: depth, node count (the nodes in any one tree, attached or detached), attributes per element, attribute and text bytes (per item, and a total for any one tree), name bytes and one `textContent` result, markup bytes, listeners per target, dispatch nesting, selector length and matching steps, queued mutation records and what may be made while they wait, the nodes one observer holds. Exceeding one throws `DomBudgetError` naming the limit. Nothing is truncated silently. No recursion on tree depth, no regex on input. | 400, 674, 770, 835, 1333 |
| No prototype pollution | Stores keyed by untrusted names are `Map`s or null-prototype objects. Exported classes, prototypes and tables are frozen. | 1321 |

Element and attribute names that could read as markup are refused (quotes,
`<`, `=`, `>`, `/`, backtick, controls, space and lone surrogates), which is
stricter than the DOM standard.

`setAttribute` accepts any string value, including `javascript:` URLs, and
stores it as data. This is required: React 19 replaces a script URL in `href`
with its own `javascript:throw ...` string and sets it through `setAttribute`.
The refusal is in the **parser**, where a string would become structure.

`createDomEnvironment` also takes an optional `meter`, `{ step(n) }`, that
hears the work done inside one environment (sibling links followed, subtree
nodes measured, `class` characters split). The default does nothing. It is how
tests hold a cost linear without timing it, and a meter that throws stops the
operation before the tree changes. A meter cannot change anything, and this
is enforced: while it runs, every change to a tree, a text or an attribute of
its environment throws.

The limits are about `dom-env` only. Test code runs in Node with Node's full
authority. `dom-env` is not a sandbox. Components must take `fetch` and
storage as injected interfaces anyway (§10.1), so a component test never needs
the ambient ones.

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
| Tree | `appendChild`, `insertBefore`, `removeChild`, `firstChild`, `lastChild`, `nextSibling`, `previousSibling`, `Text.data`, `childNodes`, `parentNode`, `parentElement`, `contains`, `getRootNode`, `isConnected`, `textContent`, `nodeValue`, `createElement`, `createTextNode` | R: appendChild 39,206; firstChild 16,248; textContent set 16,373; createTextNode 6,772; removeChild 1,113; insertBefore 268. T: childNodes 49,880; textContent get 56,635; parentElement 3,115. J: getRootNode 238 | 2 |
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
| Window extras | `requestAnimationFrame`, `cancelAnimationFrame`, `devicePixelRatio`, `matchMedia`, `navigator.userAgent`, `navigator.clipboard`, canvas `getContext`, `clientWidth` | R: userAgent 90. X: canvas width and height 53 each; rAF 3; clientWidth 26 | 7 |
| jest-dom reads | `toBeInTheDocument` 263, `toHaveTextContent` 35, `toHaveAttribute` 22, `toHaveFocus` 8, `toHaveClass` 6, `toHaveValue` 4 (matcher calls) | J | 8 (§7.5) |

Not measured but likely, and therefore **not** promised: text selection
(`selectionStart`, `setSelectionRange`), `setAttributeNS` (`xlink:href`),
portals into `document.body` with focus traps, `localStorage`. A later slice
adds one only with a test that needs it. A member that no slice owns must be
absent, not a silent stub.

A member that this table assigns to a later slice is **reserved** until that
slice builds it: on the class where a browser has it, an accessor throws
"not implemented in dom-env slice N" on read and on write. Node instances are
extensible, so without this `input.value = "x"` would succeed and do nothing.
Other names stay ordinary expandos (React's `__reactFiber$...` and
`__reactProps$...`), and nodes are never sealed or frozen. A member of
`window` (§7.3) that is not built is simply missing from the environment, so
using it fails on its own.

`nextSibling`, `previousSibling` and `Text.data` were not in the measured run;
they are standard, cheap and part of slice 2.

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

Hierarchy, name and namespace errors are `dom-env`'s own `DomError`, whose
`name` is the `DOMException` name (`HierarchyRequestError` and so on); it is
not an instance of Node's `DOMException`, so the library reads no global.
There is no adoption: a node from another environment is refused with
`WrongDocumentError`.

Nothing in slice 2 creates a comment or a fragment. `Comment` arrives in slice
6, with the parser, which is the first thing that makes one.
`DocumentFragment` arrives with the first test that needs it.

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

HTML and SVG only; `createElementNS` with any other URI throws, and so does a
qualified name containing `:` (no prefixes). HTML
`tagName` is upper case, SVG keeps case. An `iframe` is an ordinary element:
`src` is a string, `srcdoc` is a string that is never
parsed, `contentDocument` and `contentWindow` are `null`, and no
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
  `link`, `meta`, `style`; any `on*` attribute; `srcdoc`; `javascript:`,
  `vbscript:` or `data:` in a URL attribute (CWE-79, CWE-83); doctypes, CDATA, processing instructions, unbalanced or
  mismatched tags, unknown entities, NUL; anything over budget.

Element, attribute and scheme names compare ASCII case-insensitively. The
scheme check runs on the **entity-decoded** value, after removing ASCII
whitespace and controls. The URL attributes are `href`, `xlink:href`, `src`,
`action`, `formaction`, `data` and `poster`. `srcdoc` set through
`setAttribute` is a plain string.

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
2. reads the working directory's `package.json` and throws unless it declares
   `@coding-adventures/dom-env` as a `file:` dependency that points at the
   sibling `code/packages/typescript/dom-env`; then imports that sibling by a
   URL relative to the preload itself,
   `new URL("../../dom-env/dist/index.js", import.meta.url)` (from the built
   `test-bootstrap/dist/`). **No bare specifier is resolved.** Node's search
   would walk every parent `node_modules`, `NODE_PATH` and `~/.node_modules`,
   and a registry range under this name invites dependency confusion. A fixed
   relative URL has no search to hijack, which is why it is preferred here to
   resolving first and checking the realpath afterwards. Node resolves the
   package's `file:` link to the same real path, so tests that import
   `dom-env` get the same module instance;
3. calls `createDomEnvironment({ window: globalThis })`, which only reads and
   holds what it is given;
4. picks exactly the names in its own frozen list, throwing on a missing or an
   extra one, or if a source property is an accessor (`window` and `self` are
   `globalThis`, supplied by the preload);
5. **builds every descriptor itself**, as a fresh data descriptor
   `{ value, writable: false, enumerable: true, configurable: false }`, never
   forwarding one from `dom-env`, and installs them with a single statement,
   `Object.defineProperties(globalThis, realmDescriptors)`.

test-bootstrap gains no dependency, and only packages that use `--dom` install
`dom-env`. The preload imports only `node:` built-ins, `dom-env` and its own
checks, `dom-realm.ts`.

`check-realm` pins the preload and `dom-realm.ts`. The checks only throw to
refuse; the preload builds what it installs from its own list of names. **The values come from `dom-env`'s built output, which is not pinned**:
ordinary review and the build are what cover it. The preload reads
`package.json` only if it is a regular file, not a link, of at most 64 KiB.

Step 5 is the run-time half of "once": any later assignment or redefinition
throws `TypeError`, whether it comes from a test, a library or the preload
again. CI-S16 R7 is the static half, and it holds only where the CI-S16 check
runs: the repository-wide check is currently disabled in CI (#21974), so the
preload does not land until the narrower `check-realm` step is blocking
([CI-S16](CI-S16-no-monkey-patching.md#the-runner-realm-exception)).

Non-writable globals protect the binding, not the object behind it. So
`dom-env` also freezes the `navigator` and `location` objects and every
exported constructor and prototype; `document` stays extensible, because React
stores properties on it. One exception: under `--dom`, `FormData.prototype` is
Node's own, the host's, and is not frozen. A write through an object, such as
`window.navigator.clipboard = x`, or `Object.assign(window, ...)` over a listed
name, is stopped at run time by these, not by JS2. Neither stops code from
adding a **new** global name.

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
`EventTarget`, `Event`, `UIEvent`, `MouseEvent`,
`KeyboardEvent`, `FocusEvent`, `InputEvent`, `SubmitEvent`, `CustomEvent`,
`MutationObserver`, `FormData`. `DocumentFragment` joins the list only when
it is first needed (§6.1).

`Event`, `EventTarget`, `CustomEvent`, `FormData` and `navigator` replace
values Node already provides, in the test process only. `setTimeout`, `Date`,
`fetch`, `DOMException`, `AbortSignal` and everything else stay Node's.
Adding a name means editing the preload, which fails the CI-S16 content pin
until the gate is edited in the same reviewed change. That no library needs to
assign one of these names afterwards is an assumption that slice 8 verifies.
On Node 22.23.5 `navigator`, `Event`, `EventTarget`, `FormData` and
`CustomEvent` are configurable, so the redefinition is possible; slice 8 must
test that it does not break Node or undici internals.

### 7.4 Isolation

- **Between files:** `node --test` runs each file in its own process, so each
  gets a fresh realm, document and module graph. The preload itself throws if
  `process.execArgv` contains `--experimental-test-isolation=none` or
  `--test-isolation=none` (in either the `=` or the two-argument form), so this
  does not depend on the CLI.
- **Within a file:** there is one `Document` for the life of the process,
  because `screen` holds its `body`. Tests call `afterEach(cleanup)`
  explicitly (test-bootstrap defines no global hooks, so Testing Library
  cannot register its own), and may call `resetDocument(document)`, a
  `dom-env` function (slice 3) that empties `head` and `body` and clears focus. It keeps
  listeners on `document` and `window`, because React registers some once.
  Leaked listeners and timers can therefore cross tests in one file. That is a
  stated limit; a test that needs isolation from them goes in its own file.

### 7.5 Window extras are inert defaults; behaviour is injected

No test patches, spies on or reconfigures a window member. Components take
host behaviour as injected interfaces (§10.1), so the environment's own
extras exist only so that third-party code finds them. They are fixed and the
preload has **no options**:

| Extra | Value in `dom-env` |
|---|---|
| `matchMedia` | no query matches; listeners accepted, never called |
| `navigator.clipboard` | absent |
| canvas `getContext` | `null`, as jsdom without its canvas package |
| `requestAnimationFrame` | `setTimeout` of 16 ms; `createDomEnvironment` takes a `scheduler` parameter for `dom-env`'s own tests |
| `devicePixelRatio` | 1 |

An earlier draft had a `--dom-canvas=recording` preload option. It is removed.
It made canvas behaviour a mode of the environment, so a test could neither
choose it per case nor inject a fault into it, and recording would have
happened inside an object standing for the host. A canvas is now an injected
interface like any other (§10.1), which also keeps a canvas implementation out
of `dom-env`.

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

An added matcher must not be able to weaken an assertion. So:

- `createExpect` throws on any name that already exists on
  `Expectation.prototype` or `expect` (inherited names included), and on `not`,
  `resolves`, `rejects`, `then`, `constructor` and `__proto__`;
- added matchers go through the same private assert path as built-in ones,
  including never-pass sabotage and assertion counting;
- a result that is a thenable, or whose `pass` is not a boolean, throws (an
  async matcher would otherwise give an `undefined` that `.not` accepts);
- `.not`, `.resolves` and `.rejects` keep the added set;
- it uses a new frozen subclass or own properties, and never mutates
  `Expectation.prototype` or `expect`.

test-bootstrap's `frozen.test.ts` covers each of these.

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
  control state, focus). A golden trace per scenario is generated from jsdom,
  in the holding package's existing Vitest jsdom environment with scripts off,
  and `dom-env` must reproduce it in its own `node` process started with
  `--import @coding-adventures/test-bootstrap/dom`. That preload is built
  earlier in the same slice (§9). New manifests may not
  declare `jsdom` or `@testing-library/*`
  ([B06b ratchet](B06b-vitest-exit-and-host-ports.md#the-per-manifest-ratchet)),
  so the React and Testing Library scenarios live in an existing package that
  already declares them and migrates last (candidate: `store`), not in
  `dom-env`. The goldens stay after jsdom goes, and then are regression tests,
  not proof against jsdom.
- **Accepted deviations** (stricter parser, refused `script`, unimplemented
  members) are a checked-in list, each with a reason. Anything else that
  differs is a failure.
- **CWE emulation is the base layer** for every `dom-env` module (§8.1).
- **No-capability check:** a test requires that `src/` imports only relative
  modules, so no `node:` or third-party capability can arrive by import.
  `eval`, `Function`, dynamic `import(`, `fetch`, `WebSocket` and `process`
  need no import, so a second token check rejects them; that check is lexical
  and incomplete.
- **Negative controls:** each oracle is shown to fail on a known-bad input (a
  reversed capture order, a planted `eval`, a golden with one changed field,
  a throwing handler).
- **Mutation checks:** at least one hand-made mutant per claim in this spec,
  shown to fail a test, with survivors listed.
- **Fault suites** for every injected interface of every migrated component
  (§10.2).
- **Coverage** at least 95% line **and** branch, with the command reported.

### 8.1 CWE emulation

The owner: "Faults should be on top of our attempts to emulate CWE classes of
issues and prove to the best of our abilities that our components do not
suffer from that." So testing is layered. **The base layer emulates CWE
classes against the component. Fault-injecting fakes (§10.2) come on top.**

This applies to every component: each `dom-env` module, and each migrated app
component. For each one, the package's tests:

1. identify the CWE classes that apply to it;
2. emulate each class with hostile input and show the component resists it;
3. label each test with its CWE;
4. record each class judged **not applicable**, with the reason, next to the
   tests. A class that is silently absent counts as not done.

Generated hostile inputs use the repository's own `pbt` and `fuzz` (in
test-bootstrap) where a component takes structured or textual input, with the
seed reported so a failure replays.

Starting classes for `dom-env`, to be completed per module in its slice:

| Module | Classes to emulate |
|---|---|
| tree, document | 20, 400, 674, 770, 1321 |
| events | 248 (a throwing listener), 400, 674, 835 |
| forms | 20, 400, 1321 |
| selectors | 20, 400, 674, 1333 |
| style | 20, 400, 1321 |
| parser, serializer | 20, 79, 83, 116, 400, 674, 770 |
| mutation observation, window extras | 400, 770, 835 |

The cases include script and handler injection through `innerHTML` and
`setAttribute`, obfuscated script URLs, deep and wide trees at and past budget,
re-entrant dispatch, hostile selectors, huge and lone-surrogate text, and
`__proto__` names.

**What this cannot prove.** Tests show resistance to the inputs and classes we
thought of and generated. They do not show that a class is absent, that the
list of applicable classes is complete, or that a "not applicable" judgement is
right. This is to the best of our abilities and is reported that way, never as
"free of CWE-n".

## 9. Slices

1. This spec and the CI-S16 amendment.
2. Tree and document.
3. Events, and `resetDocument` (§7.4).
4. Forms.
5. Selectors.
6. Style, fragment parser and serializer, and `Comment`.
7. MutationObserver, window extras, and focus behaviour that slice 3 does not
   need.
8. In this order: the runner `--dom` option with its blocking `check-realm` CI
   step; React/Testing Library conformance tests run against both this DOM and
   jsdom; then a pilot on `code39-visualizer`, `cryptography-visualizer` and
   `nib-web`, with their host collaborators injected and their CWE and fault
   suites (§10).

Every slice ships its CWE emulation tests (§8.1) with its code.

9. `ui-components`, `logic-gates-visualizer`, `arithmetic-visualizer`,
   `eniac-visualizer`.
10. forme, store, journal, todo and the rest; then remove jsdom (Testing
    Library and jest-dom stay).

**Gate: pilot first.** Slices 9 and 10 do not start until the owner has seen
the pilot's result: tests before and after, coverage, lines written, every
deviation needed, and what did not work. Stopping there is an allowed outcome.

Estimate, from the sizing research: about 4,300 lines of source and 8,000 of
tests (tree 900, events 700, forms 600, selectors 500, style 350, parser and
serializer 600, MutationObserver and window extras 350, runner 300).

## 10. Migration: always inject, never spy

### 10.1 The hard rule

These bind every test a BR05 slice touches.

1. **No spies on real objects or prototypes.** No `vi.spyOn`, `jest.spyOn`,
   test-bootstrap `spyOn`, wrapping of an existing method, or recording of
   calls on a real host object, `dom-env`'s objects included.
2. **Every host-facing collaborator is an interface the component takes as a
   parameter**: clipboard, `matchMedia`, scheduler and timers, canvas context,
   device pixel ratio, size observation, storage, fetch, random, clock and
   anything else the component asks of the browser beyond rendering elements
   and handling their events. Each interface holds only the operations the
   consumer uses. The parameter is **required**: a component has no fallback
   to the ambient global.
3. **Production wiring is at the app's entry** (`main.tsx` or the equivalent),
   which passes the real implementation. A published component such as one in
   `ui-components` requires it from its consumer.
4. **Tests pass a fake implementation of the interface.** There are three
   kinds:
   - a **well-behaved** fake;
   - a **fault-injecting** fake, driven by a fault plan in the style of
     [D21a §6](D21a-typescript-capability-lane.md#6-fault-plans-for-typescript):
     versioned data, never code, naming the operation, which call (`nth`), how
     often, and a fault from a closed list;
   - where order or content matters, a **recording** fake, whose records are
     the fake's own state.

   A fake is an implementation of the interface. It is not a spy on a real
   object. A plain function passed as an ordinary callback prop (`onChange`)
   is not a host collaborator and is unaffected.
5. **Fake timers are replaced by an injected `Scheduler`** with a deterministic
   fake that the test steps explicitly.

### 10.2 CWE suites, then fault suites, are deliverables

A component is not migrated until it has both layers. First its CWE emulation
suite (§8.1): the classes that apply to what the component itself does with
input (for example 79 where it builds markup, as code39 and journal-app do; 20
and 400 for text a user types; 1333 where it uses a regex), each test labelled,
and the inapplicable classes recorded with reasons. On top of that, fault tests
for **every** interface it takes: the collaborator throws, rejects, is delayed,
returns an oversized or malformed result, or the API is unavailable. The test states what the user sees and that
nothing is left running or half-done. The minimum per interface:

| Interface | Faults |
|---|---|
| clipboard | unavailable; write rejects (permission denied); write delayed past unmount or a second click; write never settles |
| `matchMedia` | unavailable or throws; value changes after mount; listener registration throws |
| scheduler, clock | callback delayed, never run, or run after unmount (cancellation checked); clock jumps backward and forward |
| canvas context | no context; a drawing call throws part way |
| size observation | unavailable; zero, negative or non-finite sizes |
| storage | read or write throws; quota exceeded; corrupt value |
| fetch | rejects; non-success status; truncated or malformed body; delayed or never settles |
| random | constant output; throws |

A fault that the component mishandles is a bug to fix in that slice. The test
is not weakened to match it.

### 10.3 Tests that must change

In every migrated test file: imports move from `vitest` to test-bootstrap,
`@testing-library/jest-dom/vitest` becomes `createExpect` (§7.5),
`afterEach(cleanup)` becomes explicit, and the legacy-tooling shard is
rewritten to drop `vitest` and `jsdom`.

The four spy and patch cases and the 24 fake-timer tests are **rewritten by
injection**:

| Test today | Change |
|---|---|
| `code39-visualizer`: defines `window.devicePixelRatio` and writes `HTMLCanvasElement.prototype.getContext` | `App` takes a canvas surface and a pixel ratio; `main.tsx` passes the real ones; tests pass a recording canvas and a faulting one |
| `useReducedMotion.test.ts`: assigns `window.matchMedia` | the hook takes a `matchMedia` interface; tests pass fakes |
| `cryptography-visualizer`: redefines `navigator.clipboard` | `App` takes a clipboard and a scheduler (it sets a timeout); tests pass well-behaved, unavailable and rejecting fakes |
| `Table` and `CanvasTable`: `vi.spyOn(HTMLCanvasElement.prototype, "getContext")` | the component takes a canvas surface (`CanvasTable` also a pixel ratio, size observer and style reader); tests assert on a recording fake's records |
| 24 tests using fake timers (among them `CalendarView`, `useAnimatedNumber`, `SequentialLogic`, todo-app) | the component takes a `Scheduler` or `Clock`; the test steps a fake |

These change production signatures, and every consumer is updated in the same
change. Behaviour with the real implementations does not change. No test is
deleted, skipped or weakened.

## 11. What this does NOT prove

- **Absence of any CWE class.** See §8.1.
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

## Amendments from slice 2

Building the tree and document changed this spec as follows.

- §3: `maxNodes` counts one tree, not live nodes, which a garbage-collected
  library cannot count. A total of text and attribute bytes per tree was added
  to the per-item limits. Names that could read as markup are refused.
- §4: members of later slices are reserved and throw; `nextSibling`,
  `previousSibling` and `Text.data` joined slice 2.
- §6.1 and §6.3: `DomError` in place of `DOMException`, no adoption, no
  prefixed names; `Comment` moved to slice 6 and `DocumentFragment` to first
  need (§7.3).
- §7.4 and §9: `resetDocument` belongs to slice 3.
- §3: an injected, per-environment `meter` counts work.


## Amendments from slice 3

Building events changed or settled this spec as follows.

**Scope moved between slices.**

- §4 and §5.4: `checked` and `defaultChecked` moved from slice 4 to slice 3.
  The default action of a checkbox or radio cannot be observed without them.
  `value`, `type`, `name`, `disabled`, `form`, `labels` and `click()` stay in
  slice 4; the default actions read the attributes directly.
- §5.4: `form.reset()` is built, and restores checkedness. Slice 4 adds values
  and selectedness to the same reset.
- §5.4: the `form="id"` attribute is slice 4. Where it would matter (a submit
  or reset button, a radio group) the click throws `DomNotImplementedError`
  instead of ignoring it.
- §5.4: a form's owner is its nearest `form` ancestor. Constraint validation
  does not exist, so a `required` field does not block `submit`. A radio group
  is kept to one checked button when `checked` is set or a button is clicked,
  not when a node is inserted or the `checked` attribute changes (slice 4).

**Settled behaviour.**

- §5.1: listeners are snapshotted per node and per pass, as §5.1 and the DOM
  standard say. Only an addition to the node being visited waits for the next
  event; a listener added to a node the event has not reached yet does run.
  `load` does not travel from the document to the window.
- §5.1: a listener's error is passed to an injected `reportError`, whose
  default rethrows it as an unhandled promise rejection.
- §5.1 and §3: events and nodes are shared classes, so an event that was never
  dispatched belongs to no environment. It is bound by its first dispatch, and
  `relatedTarget` and `submitter` are checked then; a second environment gets
  `WrongDocumentError`. An injected `window` of another environment is a plain
  object and cannot be recognised.
- §5.3: init dictionaries and listener options are read as **own** properties
  only, which is stricter than a browser. `timeStamp` is not a time: there is
  no clock, so it numbers each event's first dispatch in its environment.
- The `window` is injected and never written to, so `createDomEnvironment`
  returns its `addEventListener`, `removeEventListener` and `dispatchEvent`
  beside the classes, for the runner to install.
- §5.4: a control's action is read after its click listeners (a checkbox is
  still toggled before them). A label's control is a `button`, `input`,
  `select` or `textarea`, so labels cannot send a click round in a circle.
  `submit` and `reset` do not re-enter while being delivered. A disabled
  control's click listeners run; only the default action is withheld.
- Focus: a focusable element is one with a valid `tabindex`, a form control,
  an `a[href]`, an `iframe` or a `contenteditable` element, and it must be
  connected and enabled. Removing or moving it drops focus without events. A
  dispatched `click` does not move focus.
- §7.4: `resetDocument` also keeps the listeners on `head` and `body`
  themselves, which are the same elements afterwards.

**Budget (§3).** `maxListenersPerTarget` 1,024, `maxListeners` 200,000,
`maxDispatchDepth` 64 and `maxDispatchesPerTask` 10,000.

- `maxListeners` counts **one tree**, as `maxNodes` does since slice 2: a
  node's listeners move with it, and a move that would overfill a tree is
  refused. A dropped tree takes its count with it, so a long test run does not
  drift towards the limit. The window is in no tree and counts its own.
- A **task** is one outermost `dispatchEvent`, `focus()`, `blur()` or
  `form.reset()`, with everything inside it, nested dispatches and default
  actions included. `maxDispatchesPerTask` counts its dispatches: depth alone
  does not bound work, because a listener that dispatches twice at each of 64
  levels asks for 2^64 (CWE-400).
- `maxWorkPerTask`, 10,000,000, counts its steps of work, the ones the meter
  hears: paths, listeners, and the walks for a label's control, a radio group,
  a form and a disabled fieldset (CWE-400, CWE-407). A fieldset's first
  `legend` is remembered until its children change. Work outside a task is one
  operation and is not counted.
- A focus change takes room for all of its events before it moves anything, and
  a checkbox or radio click takes room for `input` and `change` before it
  toggles, so a budget refuses either one whole. Work a change already under way still has to do is
  counted but not refused. Only the injected meter can stop one part way.
- An aborted listener keeps its place until its type is added to or
  dispatched, or until its target or tree would otherwise be full, when the
  aborted ones are swept first. Nothing can be changed while a signal's
  `aborted` is read. A tree or target with no signalled listener is not swept;
  one with some is asked in full on each refused add, because dom-env does not
  subscribe to signals. The nodes and listeners asked count as work.
- `reportError` is called with no `this`. If it throws, every listener and
  default action is still delivered, and its first error is thrown when the
  outermost task has finished. A task that fails on its own account throws its
  own error, with the reporter's first one as its `cause`, unless that error
  already has a cause or cannot take one.

**Not recognised.** An event that was never dispatched, and the injected
`window` of another environment, cannot be told apart from one's own.

**To be verified by slice 8.** `new EventTarget()` is refused, because a
target belongs to an environment, and §7.3 has this class replace Node's. The
conformance run must show that no library constructs one.

## Amendments from slice 4

Building forms changed or settled this spec as follows.

**Not built.** Text selection (`selectionStart`, `selectionEnd`,
`setSelectionRange`) stays unpromised, as §4 has it, and is absent. So are
`selectedIndex`, `selectedOptions`, `select.length`, `form.elements`,
`valueAsNumber`, `requestSubmit` and constraint validation: §4 lists none.

**Controls and React's tracker (§6.2).**

- The accessors are on each control class's own prototype, which stays frozen,
  so they are not configurable there. React does not need them to be: it reads
  the descriptor and defines a configurable property on the instance.
- The conformance test reproduces React's `inputValueTracking` steps. React
  itself has not been run: `onChange` through React remains the slice 8 check.
- Internal reads (`FormData`, `select.value`) use private state, so a property
  defined on an instance does not change what they see (CWE-693).

**Settled behaviour.**

- Each input type has the standard's value mode, and `number`, `range`, the
  date and time types, `color`, `url`, `email` and the text types sanitize.
  A value kept across a `type` change is cleaned once, for the new type. A
  file input's value is always empty, and setting any other text is
  `InvalidStateError`.
- `form="id"` names the owner of a connected control, and only a `form`
  element counts. A radio group is re-checked when `checked`, `name`, `type`
  or `form` changes, when a radio is inserted and on reset (and see "Settled
  after review" below).
- A single-choice `select` keeps one selected option across insertion,
  removal and `selected` changes; a drop-down (`size` absent or 1) takes the
  first enabled one.
- `labels` is a list taken when asked, not a live one. `FormData` takes a form
  and a submitter, holds strings only, and has no entries for file inputs.
- `click()` exists on HTML elements only. It dispatches an untrusted,
  composed `MouseEvent`, does nothing on a disabled control and does not
  re-enter on one element.

**Settled after review.**

- A setter coerces its argument before it reads the value it replaces
  (CWE-367).
- Checked radios are indexed by tree, name and form, so settling a group does
  not walk the tree. Radios with a `form` attribute are resolved when compared,
  which needs one walk: many of those under **one name** still cost the tree
  each.
- Checked radios that name a form by id are settled again when a form's id
  changes and when a form is inserted or removed. A non-form element that takes
  or gives up such an id does not settle them.
- A meter error on the way out of a dispatch is never replaced by a second
  one, which becomes its `cause`.
- A cancelled radio click settles the group again, and gives the old radio
  back only if it is still of the group.
- A meter that throws while a change is being finished is heard after it.
- A new `type` is refused before the attribute is set, if moving or cleaning
  the value could not follow.
- Text joined for a textarea or option is bounded by `maxTextOutputBytes`, as
  are the names and values of one `FormData`, which also holds at most
  `maxFormDataEntries` (100,000, new). A list made with `new FormData()` has
  the default budget.

**Budget (§3).** A value set by script is bounded by `maxValueBytes` and
counted in its tree's `maxTreeBytes`. `maxOptionsPerSelect`, 10,000, is new.
Searches for a form, labels, a radio group or options are work for
`maxWorkPerTask`. Once a task has spent it, further changes and lookups that
need such a search are refused before anything changes.

## Amendments from slice 5

Building selectors changed or settled this spec as follows.

**Members.** `matches` and `closest` are on `Element`; `querySelector` and
`querySelectorAll` on `Element` and `Document`. `getElementsByTagName` and
`getElementsByClassName` are not built: §4 does not list them.
`querySelectorAll` returns a static `NodeList`. A query on an element returns
its descendants only, but reads the selector against the whole tree.

**The grammar of §6.5, made exact.**

- A compound is an optional type or `*`, then any of `#id`, `.class`,
  attribute tests and `:not(…)`.
- `:not(…)` takes one simple selector (a type, `*`, id, class or attribute
  test) and nothing that nests.
- Attribute operators are `=` and `~=` only, with no `i` or `s` flag.
- CSS escapes are read in names and strings. §6.5 did not mention them; React
  and Testing Library quote values, and ids from `useId` need escaping.
- Not read, and so a `SyntaxError`: comments, namespaces, `+`, `~`, other
  pseudo-classes and pseudo-elements, and the forgiving end of input that CSS
  allows for an unclosed string or bracket. A browser accepts some of these.

**Matching** follows the HTML rules for HTML elements: type and attribute names
ignore ASCII case, and so do the values of the attributes HTML lists under
"Case-sensitivity of selectors" (`type` among them). Ids and classes are
case-sensitive (there is no quirks mode). SVG names are case-sensitive.

**Errors.** §6.5's `DomSyntaxError` is a subclass of `DomError` whose `name`
is `SyntaxError`. Its message names the method, never the selector.

**Limits** added to the budget: `maxSelectorLength` 4,096,
`maxSelectorsPerList` 256, `maxCompoundsPerSelector` 64,
`maxSimplePerCompound` 32 and `maxSelectorSteps` 10,000,000 (per query).
Steps are also reported to the meter and counted in the task's
`maxWorkPerTask`, in pieces of 1,024.

**No backtracking.** The matcher reads ancestors top down and keeps two bits
per compound for each level, so the work is elements times compounds at most.

**Not measured.** Nothing is cached: each call parses its selector again. No
speed comparison has been run.

**Settled after review.**

- Moving or removing a form that radios may name is refused once the task has
  spent `maxWorkPerTask`, as other changes that settle controls are.
- Clearing a node settles those radios once, not once for each form removed.
- Changing **any** element's `id` re-checks the radios that name the old or new
  id. This replaces the slice 4 gap for non-form elements.
- **Known gap.** *Inserting or removing* a non-form element that holds a form's
  `id` still re-checks nothing, so two radios of one group can both stay
  checked until one of them changes. Finding such elements would mean searching
  every moved subtree.
- A selector method called with no argument throws `TypeError`, as WebIDL has
  it; `undefined` passed explicitly is the text `undefined`.

## Amendments from slice 6

Building style, the parser and the serializer changed or settled this spec as
follows.

**Style (§6.5).**

- The `style` attribute is the only store. `element.style` reads it and
  rewrites it in `name: value;` form. A declaration that is malformed, or names
  no known property, is skipped.
- Named accessors exist for a fixed list of CSS properties and for `--custom`
  names through `setProperty`. Another name is an ordinary expando, as in a
  browser. Only `setProperty` and `getPropertyValue` are built: no
  `removeProperty`, `cssText`, `length` or priority getter.
- Values are kept **as written**. There is no conversion (`#000` stays `#000`,
  `0` stays `0`), no value checking and no shorthand expansion (`margin` does
  not set `marginTop`). A value that could end its declaration (`;`, `!`,
  braces, an unclosed quote or bracket) is ignored.
- `getComputedStyle` is read-only and live. `visibility` **inherits** from the
  nearest ancestor that sets it, because Testing Library asks only the element
  itself. A pseudo-element answers `""` to everything.

**Parser (§6.4).**

- BR04's brick B2 parser was not found in `dom-port`, so the parser is
  `dom-env`'s own.
- `&nbsp;` is a sixth named entity, since the serializer writes it.
- The parser is an **allow-list**, replacing §6.4's list of refusals; the
  tables are in `src/markup-allow.ts`. A refusal is `DomRefusedError`;
  malformed input is `DomSyntaxError`.
- **Elements.** A fixed list of HTML elements, and inside `<svg>` only `svg g
  path rect circle ellipse line polyline polygon text tspan title desc defs use
  symbol linearGradient radialGradient stop clipPath mask a marker pattern
  filter` and the `fe*` filter primitives but `feImage` and `feDropShadow` (the
  HTML standard's parser lower-cases the latter), spelled exactly.
  `foreignObject` is refused; SVG `title` and `desc` hold text only; an SVG
  name outside SVG is refused. `script`, `style`, `iframe`, `math`, SVG
  animation and custom elements are therefore all refused.
- **Add on demand:** media elements, custom elements, `iframe`, `style`,
  `template`, `image` and `feImage` are left out until something needs them.
  An HTML element named `svg` takes no markup.
- **Attributes.** Global ones, `data-*`, `aria-*`, then a list per element, and
  presentation attributes for SVG. `use` takes an `href` only of the form
  `#id`; SVG `a` takes a link by the rule below; `pattern`, `filter` and the
  gradients take none.
- **URLs.** `href`, `xlink:href`, `src`, `action`, `formaction` and `cite` take
  relative URLs and `http`, `https`, `mailto` and `tel`, judged after entity
  decoding, ignoring spaces and controls. `url(…)` in a style or presentation
  attribute is not examined.
- **Nesting.** What a browser would rearrange is refused: a block inside `p`; a
  `form`, `a`, `button` or heading inside its own kind; `li`, `dd` and `dt`
  that would close an earlier one; table parts outside the table structure;
  `option` outside `select`, `optgroup` or `datalist`. `select` holds only
  `option`, `optgroup` and `hr`; `option` holds only text. No `tbody` is added.
- Also refused: `&#13;`, and a `pre` or `textarea` whose text would still begin
  with a newline after the first is dropped.
- Valueless attributes and `<br/>` are accepted, and `textarea` content is
  text. `innerHTML` other than `""` is refused on any target not on the element
  lists, and on void elements and `textarea`.
- Tests compare what is accepted with `parse5` (a development dependency only),
  including on generated strings. That is evidence, not a proof. One known
  difference: a `pre` or `textarea` whose text begins with a newline (set by
  script, or in a fragment on the element itself) loses it on being written out
  and read again, as in a browser.
- New limits: `maxMarkupBytes` 1 MiB; `maxStyleDeclarations` 1,024;
  `maxMarkupFormReferences` 1,000 elements with a `form` attribute per string,
  because radios naming a form are compared pair by pair (CWE-407).

**Style values, after review.** `display` and `visibility` keywords are stored
in lower case, and an unknown one is ignored so that an earlier declaration
stands. `display` may be written in parts (`inline flow-root`); a keyword
spelled with a CSS escape is always ignored. `inherit`, `initial`, `unset` and `revert` read as unset. An escaped
space at the end of a value is kept, and a value that would end in a lone
backslash is ignored (CWE-74).

**Options.** Options that arrive or leave together are settled once. Adding
disabled options **one at a time** to a select with nothing to choose still
reads them all each time: 10,000 take tens of seconds outside a task (inside
one, `maxWorkPerTask` stops it). An index of the first enabled option would
have to follow every `disabled` change, and was not built.

**Serializer.** `<` and `>` are escaped in attribute values, as the HTML
standard now does, and text inside `style` elements is escaped too, which a
browser does not do. Comment data that would end its comment early is escaped.
`outerHTML` has no setter.

**Tree.** `Comment` extends a new `CharacterData` class with `Text`. There is
no `createComment`: only the parser makes one.

**Radios.** Arriving together, they are settled together. Outside a document a
`form` attribute names nothing, so moving forms there settles nothing.

## Amendments from slice 7

Building mutation observation and the window extras changed or settled this
spec as follows.

**The scheduler (§7.5).** `createDomEnvironment` takes an optional
`scheduler`: `microtask(job)`, and `frame(job)` returning a function that
withdraws it. It serves `MutationObserver` and `requestAnimationFrame`. There
is **no default**, neither a host timer nor a promise job: without it `observe`
and `requestAnimationFrame` throw `DomRefusedError`. §7.5's `setTimeout` of
16 ms therefore belongs to slice 8's preload, which must pass a scheduler.
A job run inside the call that asked for it is refused, and one run twice does
nothing. A scheduler that throws from `microtask` is reported, the change
stands, and the next change asks again.

**Mutation observation.**

- `observe`, `disconnect` and `takeRecords`, with the standard's options.
  Records are frozen plain objects with static `NodeList`s; there is no
  `MutationRecord` class. The observer class belongs to the environment it
  first observes.
- **No transient observers.** A node removed from an observed subtree is not
  watched until the next delivery, as a browser would watch it.
- Each delivery is one task. A callback that throws is reported and the others
  still run.
- New limits. `maxMutationObservers`, 1,000 observed (observer, node) pairs
  **on one tree**, as `maxListeners` is counted, so a dropped tree takes its
  pairs with it. `maxMutationRecords`, 100,000: each waiting record, each node
  it lists, and every node below a removed one. `maxMutationRecordBytes`,
  16 MiB: old values, and the text and attributes of removed subtrees. The two
  queue limits refuse a change to a watched node **before** it is made, and one
  change may pass them by what it records itself. A removed subtree is measured
  when it is removed.
- **What waiting records keep alive** is more than they list: `target` and the
  siblings reach whole trees, which can be grown after they leave. So while any
  record waits, `maxNodesWhileRecordsWait`, 200,000, bounds the nodes made, and
  `maxBytesWhileRecordsWait`, 32 MiB, the text, attribute and value bytes added,
  anywhere in the environment. What records retain is therefore at most what
  existed when the first was queued plus those two. Both refuse before the
  change and are counted again from zero once no record waits. Expando
  properties and listeners are not counted, those on retained nodes included.
  Moving a value into an attribute when an input's `type` changes is not
  counted either, and is not refused once the change of `type` is admitted.
- `maxObservedTargets`, 1,000, is the most nodes one observer holds. It may be
  lowered, not raised.
- `maxMutationDeliveryChain`, 1,000 deliveries each caused by the one before
  (CWE-835). Past it, the records of observers whose callbacks fed the chain
  are dropped and a `DomBudgetError` is reported; the others are still told. At
  twice the limit, which takes a new observer at every turn, all are dropped.
  An observer is blamed for the rest of the chain once it has recorded a change
  from its callback, even if it has since stopped.
- **A committed change always has its record**, and no caller's code runs in
  the middle of one: a scheduler failure is reported after the change is whole,
  with the reporter unable to change anything. Recording throws no budget
  error, since every limit is checked before. A `reportError` or `meter` that
  itself throws still propagates to the caller.
- `reportError` defaults to a rejected promise nobody handles. That deferral is
  deliberate: it is the language's way to throw later, and `node:test` fails on
  it. It takes no host capability and is not the observer queue.
- **`resetDocument`** (§7.4) also forgets every observation and queued record,
  on detached trees too, and withdraws pending frames. `maxWorkPerTask` does
  not stop it half way. Observations from before a reset are not counted
  against `maxMutationObservers`. A reset called from a delivery callback does
  not restart the delivery chain or its blame.

**Window extras.**

- As §7.5, plus `location`, a frozen `http://localhost/` record (§7.3).
  `navigator` has `userAgent` only. `maxAnimationFrames` 1,000 may be pending.
- A canvas has `getContext` (`null`), and `width` and `height` over their
  attributes.
- Geometry is `clientWidth`, which is 0. `clientHeight`, `offsetWidth` and
  `getBoundingClientRect` are not in §4 and are absent.
- With the last reservations built, the reservation mechanism of §4 and
  `DomNotImplementedError` were removed. A later slice that needs to reserve a
  member brings them back.

**Not built.**

- §9 gives slice 7 "focus behaviour that slice 3 does not need" and §4 names
  none, so none was added.
- Text selection (`selectionStart`, `selectionEnd`, `setSelectionRange`) stays
  unpromised: no slice owns it, and no pilot package needs it. Two demo apps
  read it in a key handler; a test of those would be the reason to add it.

## Amendments from slice 8

Slice 8 built the preload, its CI gate and a measured pilot. It stops at the
owner's gate (§9).

- **§7.2.** The refusals are plain functions in `test-bootstrap/src/dom-realm.ts`
  so that each can be tried with a fake. The list of names, the descriptor shape
  and the one `defineProperties` stay in the pinned preload.
- The preload passes `dom-env` a scheduler built from the host's
  `queueMicrotask` and a 16 ms `setTimeout`. It is the only place that touches
  them.
- **§7.3.** `dom-env` also returns `CSSStyleDeclaration`; the preload names it
  as withheld and still refuses any other extra or missing name.
- The preload's capabilities are declared in `test-bootstrap`'s
  `required_capabilities.json` until it moves to the composition package.
- `dom-env` gained `ELEMENT_NODE` and its sibling constants, and `children`.
  Without the constants `dom-accessibility-api` computes an empty accessible
  name for everything.
- `test-bootstrap`'s BUILD now builds the sibling `dom-env` for the preload's
  own tests. `test-bootstrap` gains no dependency.

**Not built from §9 slice 8:** `createExpect` (§7.5), the conformance scenarios
against jsdom (§8), and the migration of the three pilot apps with injected
collaborators and their CWE and fault suites (§10).

**Pilot**, existing tests with only their import lines changed:

| App | jsdom (Vitest) | `dom-env` |
|---|---|---|
| `cryptography-visualizer` | 12 of 12 | 10 of 12 |
| `code39-visualizer` | 4 of 4 | 0 of 4 |
| `nib-web` | 3 of 3 | 3 of 3 |

All six failures are tests redefining host objects (`devicePixelRatio`,
`HTMLCanvasElement.prototype.getContext`, `navigator.clipboard`), which §10
replaces by injection. With its `beforeAll` patch removed, `code39-visualizer`
passed 4 of 4; its canvas test only checks that the element is there.

**Decisions after the pilot (D-BR05-s8).**

- `new EventTarget()` works, with the same brand and budgets as a node;
  `chai`, which Vitest uses, builds one at import. A Node `AbortSignal` is not
  `instanceof` this `EventTarget`; listeners accept it. That is accepted.
- **§7.3.** A DOM test process must not break Node's `fetch`. `FormData`'s
  objects are Node's: `createDomEnvironment` takes the class, the preload
  passes Node's, and `window.FormData` shares its prototype. The name itself
  still holds `dom-env`'s constructor, because Node's refuses a form argument,
  and `new FormData(form)` has to work.
- The apps are migrated by injection (clipboard, canvas, pixel ratio) in
  slices 9-10.
- Style values are normalised to CSSOM specified-value serialisation in slice
  9 (`rgb()`, `0px`, invalid values dropped, `cssText`). Until then they are
  stored as written.

Known gaps the pilot's tests did not need:

- No selection (`selectionStart`, `setSelectionRange`), constraint validation,
  `cloneNode`, `append`, `dataset` or element-sibling accessors.

## Amendments from slice 9

- **Targets.** `ui-components`, then `nib-web`. `code39-visualizer` and
  `cryptography-visualizer` are not migrated: FM10 replaces them.
- **`ui-components`** takes its host through `src/ports.ts` (canvas and pixel
  ratio, drag target, frames, media query, clock), all required. A library has
  no default. The three apps that use a changed component pass the browser's
  implementations; they are not yet migrated, so theirs are imported, not
  injected. What a port throws propagates to the caller: the library catches
  nothing, so it needs no error-reporting port.
- `getComputedStyle` and `ResizeObserver` become ports in slice 10.
- **`nib-web` coverage.** 84.15 lines, 83.17 branches, 100 functions; the gates
  are 84, 83 and 100.
- **`nib-web`** takes no host capability: it uses no clipboard, canvas or pixel
  ratio, so there was nothing to inject.
- **§7.6 for an app.** Workspace sources import types without saying `type`,
  which Node's type stripping refuses, so `nib-web` builds its tests with its
  own Vite and aliases, then runs the bundle. React, Testing Library and the
  harness stay outside it.
- **§7.5.** `createExpect` is built.
- **`dom-env`.** Neither target needed a change to it: no style normalisation,
  `cssText` or conformance work was done.

## Amendments from slice 10

- **`ui-components`** takes two more ports, required like the others:
  `computedStyle(element)`, read only for `direction` and six `--` theme
  properties, and `observeResize(element, onWidth)`, which returns its own
  stop. `CanvasHost` also takes `frames`: a resized canvas redraws at most once
  per animation frame, however many reports arrive. Before, a resize alone did
  not redraw it.
- **Consumers.** No app uses a table or `useCanvasTheme`, so no app boundary
  gained an implementation; `src/ports.ts` gives the browser lines.
- **`dom-env`** gained `getBoundingClientRect` (zeros), which made canvas
  header hit-testing testable. Nothing else was needed, since style reads are
  injected.
- **D-BR05-s8 is superseded on style values.** CSSOM specified-value
  normalisation and `cssText` are deferred until a consumer needs them.
- **§8 oracle.** jsdom is not a dependency of `dom-env`, since a manifest may
  not newly declare it. Its answers are a checked-in golden with the script
  that writes it, so the test is a regression test, not a live comparison.
