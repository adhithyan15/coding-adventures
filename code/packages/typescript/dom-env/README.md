# @coding-adventures/dom-env

A repo-owned DOM for testing React apps, specified in
[BR05](../../../specs/BR05-react-testing-dom.md). It is meant to replace
`jsdom` under React DOM and Testing Library. It executes nothing, fetches
nothing and persists nothing.

**Status: slices 2 to 7 of BR05 §9: the node tree, `Document`, events, forms,
selectors, style, markup, mutation observation and the window extras.** The
`test-bootstrap --dom` runner option (8) is not built. React has not been run
against it: that is slice 8.

## Where it fits

`dom-port` is the contract for DOM code *we* write. `dom-env` is for code we do
not write, which reads a `document` (BR05 §2). Library code must not treat it
as a reason to use ambient globals.

## Usage

Importing has no effect and defines no global. The `window` is injected: it is
only returned as `document.defaultView`.

```ts
import { createDomEnvironment } from "@coding-adventures/dom-env";

const { document, HTMLElement } = createDomEnvironment({ window: {} });
const greeting = document.createElement("p");
greeting.className = "greeting";
greeting.textContent = "<b>stays text</b>";
document.body!.appendChild(greeting);
greeting instanceof HTMLElement; // true
```

Limits can be changed per environment:

```ts
createDomEnvironment({ window: {}, budget: { maxDepth: 64 } });
```

A meter can be injected to hear the work done inside: sibling links followed,
subtree nodes measured and `class` characters split. Each environment reports
only to its own, and by default nothing listens. A meter that throws stops the
operation before the tree changes, and a meter that tries to change the tree
gets `DomRefusedError`.

```ts
let steps = 0;
createDomEnvironment({ window: {}, meter: { step: (n) => (steps += n) } });
```

## Events

The `window` is never written to, so its three listener methods come back
from the factory:

```ts
import { createDomEnvironment, resetDocument } from "@coding-adventures/dom-env";

const collected: unknown[] = [];
const { document, MouseEvent } = createDomEnvironment({
  window: {},
  reportError: (error) => collected.push(error),
});
const box = document.body!.appendChild(document.createElement("input"));
box.setAttribute("type", "checkbox");
box.addEventListener("change", () => {});
box.dispatchEvent(new MouseEvent("click", { bubbles: true })); // toggles
resetDocument(document); // between tests in one file
```

`reportError` is told what a listener threw; if it throws itself, delivery
finishes first and then its first error is thrown, or, if the task fails on its
own account, attached to that error as its `cause`. Leave it out and the error is
rethrown as an unhandled rejection, which fails a `node:test` file. A string
is never a listener or a handler, an `on…` attribute is never compiled, and no
default action navigates or fetches.

## What is here

| Family (BR05 §4) | Members |
|---|---|
| Tree | `appendChild`, `insertBefore`, `removeChild`, `firstChild`, `lastChild`, `nextSibling`, `previousSibling`, `Text.data`, `childNodes`, `parentNode`, `parentElement`, `contains`, `getRootNode`, `isConnected`, `textContent`, `nodeValue`, `createElement`, `createTextNode` |
| Document and identity | `ownerDocument`, `defaultView`, `nodeType`, `nodeName`, `localName`, `tagName`, `documentElement`, `head`, `body`, `getElementById`, `firstElementChild` |
| Attributes and class | `getAttribute`, `setAttribute`, `removeAttribute`, `hasAttribute`, `getAttributeNode`, `attributes`, `id`, `className`, `classList` |
| Namespaces | `createElementNS`, `namespaceURI` |
| Event targets | `addEventListener` (`capture`, `once`, `passive`, `signal`), `removeEventListener`, `dispatchEvent`, `on…` handlers, the same three on `window` |
| Events | `Event`, `UIEvent`, `MouseEvent`, `KeyboardEvent`, `FocusEvent`, `InputEvent`, `SubmitEvent`, `CustomEvent`; `composedPath`, `preventDefault`, both `stop…` |
| Default actions | checkbox and radio (`checked`, `defaultChecked`), `label`, submit and reset buttons, `form.reset()` |
| Focus | `focus`, `blur`, `activeElement`, `tabIndex`, `resetDocument` |
| Form controls | `value`, `defaultValue`, `checked`, `defaultChecked`, `type`, `name`, `disabled`, `multiple`, `min`, `max`, `step`, `options`, `selected`, `defaultSelected`, `form`, `labels`, `click()`, `FormData` |
| Selectors | `matches`, `closest`, `querySelector`, `querySelectorAll` |
| Style | `style` (named properties, `setProperty`, `getPropertyValue`), `getComputedStyle`, `hidden` |
| Markup | `innerHTML` (get and set), `outerHTML`, `Comment` |
| Mutation observation | `MutationObserver` (`observe`, `disconnect`, `takeRecords`) |
| Window extras | `requestAnimationFrame`, `cancelAnimationFrame`, `devicePixelRatio`, `matchMedia`, `navigator.userAgent`, `location`, canvas `getContext`, `width`, `height`, `clientWidth`, `getBoundingClientRect` |

Any other name is absent, and nodes stay extensible, so React's
`__reactFiber$…` expandos work.

## Observers, frames and the window

"Later" comes from a scheduler you inject. There is no default: without one,
`observe` and `requestAnimationFrame` throw `DomRefusedError`, since an
observer that never fired could let a test pass for the wrong reason.

```ts
const queued: (() => void)[] = [];
const { document, MutationObserver } = createDomEnvironment({
  window: {},
  scheduler: {
    microtask: (job) => void queued.push(job),
    frame: (job) => {
      queued.push(() => job(0));
      return () => {}; // withdraws it; a withdrawn job does nothing anyway
    },
  },
});
new MutationObserver((records) => records.length).observe(document.body!, { childList: true });
document.body!.appendChild(document.createElement("p"));
for (const job of queued.splice(0)) job(); // the callback runs here
```

The rest is inert: no media query matches, a canvas has no context, geometry
is zero and `navigator` has no clipboard. A component that needs any of these
takes it as a parameter.

Observer queues are bounded, and so is what may be created while a record is
unread, because a record can keep whole trees alive. A test that observes and
never takes its records meets `maxNodesWhileRecordsWait`. Listeners and
expando properties, on retained nodes too, are not counted. When a caller
supplies its own `FormData` class (as `--dom` does with Node's),
`window.FormData.prototype` is that class's prototype: the host's, not frozen.
A
chain of callbacks that keep changing what they watch is cut at
`maxMutationDeliveryChain`, dropping the records of those that fed it.
`resetDocument` forgets observations, records and pending frames.

## Forms

`value` and `checked` are accessors on each control's own prototype, so
React's value tracker can define its own on the instance and call through
(BR05 §6.2). Nothing is ever submitted: `submit` fires and that is all, and
`FormData` is a list in memory.

```ts
const { document, FormData } = createDomEnvironment({ window: {} });
const form = document.body!.appendChild(document.createElement("form"));
const input = form.appendChild(document.createElement("input"));
input.setAttribute("name", "who");
(input as import("@coding-adventures/dom-env").HTMLInputElement).value = "Ada";
new FormData(form as import("@coding-adventures/dom-env").HTMLFormElement).get("who"); // "Ada"
```

## Selectors

A small part of CSS (BR05 §6.5): type, `*`, `#id`, `.class`, `[a]`, `[a=v]`,
`[a~=v]`, `:not(one simple selector)`, the descendant and child combinators,
and comma lists, with CSS escapes. Anything else throws `DomSyntaxError`
(`name` is `SyntaxError`), never "no match".

```ts
document.querySelectorAll('ul > li:not(.done) input[type="checkbox"]');
element.closest("label");
```

There is no regular expression, recursion or backtracking: one query costs at
most elements times compounds. Its length, its counts and its steps are
limited. Steps reach the meter and the task's work 1,024 at a time, so a query
stopped by `maxSelectorSteps` may leave up to 1,023 of them unreported. A
method called with no selector throws `TypeError`.

## Style and markup

There is no CSS engine. `style` is the `style` attribute seen as properties,
with values kept as written. `getComputedStyle` adds a default `display` per
tag and inherited `visibility`.

`innerHTML` reads a strict subset of HTML and SVG and repairs nothing. It is an
allow-list ([`src/markup-allow.ts`](src/markup-allow.ts)): listed elements and
attributes, `data-*` and `aria-*`, URLs that are relative or `http`, `https`,
`mailto` or `tel`, and only nesting a browser would keep as written. Anything
else throws and leaves the element as it was: `DomRefusedError` for what is not
allowed, `DomSyntaxError` for malformed input.

Not allowed, though apps may use them: `iframe`, `style`, `video`, `audio`,
`picture`, `source`, `ruby`, `template`, custom elements, `srcset`,
`crossorigin`, and in SVG `image`, `feImage`, `feDropShadow`, `textPath` and
`foreignObject`. This limits `innerHTML` (and so
`dangerouslySetInnerHTML`) only; `createElement` and `setAttribute` are
unaffected.

```ts
const { document, getComputedStyle } = createDomEnvironment({ window: {} });
const box = document.body!.appendChild(document.createElement("div"));
box.innerHTML = '<p class="note">hi<br></p>';
(box as any).style.color = "red";
getComputedStyle(box).getPropertyValue("display"); // "block"
box.outerHTML; // '<div style="color: red;"><p class="note">hi<br></p></div>'
```

The parser is defence for tests, not a sanitizer for real pages: `url(…)` in
styles is not examined, and agreement with a browser is tested (against
`parse5`), not proved.

## Errors and limits

`DomBudgetError` names the limit passed; nothing is truncated and a refused
change leaves the tree as it was. `DomRefusedError` is for `script`.
`DomError` carries a browser's `DOMException` name (`HierarchyRequestError`,
and so on) without being one. The defaults are in
[`src/budget.ts`](src/budget.ts). Joined textarea and option text, and what one
`FormData` holds, are within `maxTextOutputBytes`. Dispatches are bounded in depth
(`maxDispatchDepth`). One task (an outermost `dispatchEvent`, `focus`,
`blur` or `reset`, and all it causes) is bounded in dispatches
(`maxDispatchesPerTask`) and in work (`maxWorkPerTask`). `maxListeners`, like `maxNodes`, counts one tree.

## Where it differs from a browser

Only `getBoundingClientRect` has been compared with jsdom. These are the
differences known by design.

| Difference | Reason |
|---|---|
| `script` elements cannot be created | BR05 §2.1 |
| `createElementNS` takes HTML and SVG only, and no prefixed names | BR05 §6.3; a prefix is a second spelling to check |
| Element and attribute names containing quotes, `<`, `=`, backticks or controls are refused | a name can never look like markup (CWE-20) |
| Nodes cannot be adopted from another environment (`WrongDocumentError`) | each tree has one budget |
| Refusals are `DomError`, not `DOMException` | the library reads no host global |
| No transient observers: a node removed from an observed subtree is no longer watched | not needed by Testing Library |
| Geometry is `clientWidth` (0) and `getBoundingClientRect` (a frozen record of zeros, without `toJSON`; jsdom returns a `DOMRect`) | no layout |
| Selectors outside the subset, and unclosed strings or brackets, throw | BR05 §6.5: an answer dom-env cannot give must not look like "no match" |
| No `getElementsByTagName` or `getElementsByClassName` | not in BR05 §4 |
| Style values are not converted or checked, and shorthands are not expanded | no CSS engine (BR05 §6.5) |
| `innerHTML` refuses what a browser would repair, and adds no `tbody` | BR05 §6.4 |
| Event init dictionaries and listener options are read as own properties only | CWE-1321 |
| `timeStamp` numbers the dispatch; it is not a time | no clock |
| No constraint validation, text selection, `selectedIndex` or `form.elements` | not in BR05 §4 |
| `labels` is not live; inserting or removing a non-form element that holds a form's `id` does not re-check radio groups | BR05 amendments, slice 4 |
| `new EventTarget()` is refused | a target belongs to an environment |
| `maxNodes`, `maxTreeBytes` and `maxListeners` are per tree, not per document lifetime | live nodes cannot be counted |

`Object.defineProperty` on an instance can shadow a member (React does this to
`value`), though no limit reads a shadowable member.

The limits apply to each name and each tree, not to the whole environment: any
number of detached nodes and trees can be held, so total memory is not bounded.

## What this does not prove

It is not a sandbox: test code still has Node's authority. The tests show
resistance to the inputs they try, not absence of any CWE class. The
no-capability test is lexical and incomplete.

## Development

```sh
bash BUILD
```

Coverage is gated at 95% of lines, branches and functions. No host capability
is required (`required_capabilities.json`).
