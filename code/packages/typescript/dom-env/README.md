# @coding-adventures/dom-env

A repo-owned DOM for testing React apps, specified in
[BR05](../../../specs/BR05-react-testing-dom.md). It is meant to replace
`jsdom` under React DOM and Testing Library. It executes nothing, fetches
nothing and persists nothing.

**Status: slice 2 of BR05 §9, the node tree and `Document`.** React cannot
render into it yet: events (slice 3), forms (4), selectors (5), style and
markup (6), mutation observation (7) and the `test-bootstrap --dom` runner
option (8) are not built.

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

## What is here

| Family (BR05 §4) | Members |
|---|---|
| Tree | `appendChild`, `insertBefore`, `removeChild`, `firstChild`, `lastChild`, `nextSibling`, `previousSibling`, `Text.data`, `childNodes`, `parentNode`, `parentElement`, `contains`, `getRootNode`, `isConnected`, `textContent`, `nodeValue`, `createElement`, `createTextNode` |
| Document and identity | `ownerDocument`, `defaultView`, `nodeType`, `nodeName`, `localName`, `tagName`, `documentElement`, `head`, `body`, `getElementById`, `firstElementChild` |
| Attributes and class | `getAttribute`, `setAttribute`, `removeAttribute`, `hasAttribute`, `getAttributeNode`, `attributes`, `id`, `className`, `classList` |
| Namespaces | `createElementNS`, `namespaceURI` |

A member that BR05 §4 gives to a later slice (`value`, `checked`, `onclick`,
`focus`, `querySelector`, `style`, `innerHTML`, and so on) throws
`DomNotImplementedError`, naming that slice, for reading and for writing:
assigning to an absent property would silently do nothing. Any other name is
absent, and nodes stay extensible, so React's `__reactFiber$…` expandos work.

## Errors and limits

`DomBudgetError` names the limit passed; nothing is truncated and a refused
change leaves the tree as it was. `DomRefusedError` is for `script`.
`DomError` carries a browser's `DOMException` name (`HierarchyRequestError`,
and so on) without being one. The defaults are in
[`src/budget.ts`](src/budget.ts).

## Where it differs from a browser

No comparison with jsdom has been run: that harness is slice 8. These are the
differences known by design.

| Difference | Reason |
|---|---|
| `script` elements cannot be created | BR05 §2.1 |
| `createElementNS` takes HTML and SVG only, and no prefixed names | BR05 §6.3; a prefix is a second spelling to check |
| Element and attribute names containing quotes, `<`, `=`, backticks or controls are refused | a name can never look like markup (CWE-20) |
| Nodes cannot be adopted from another environment (`WrongDocumentError`) | each tree has one budget |
| Refusals are `DomError`, not `DOMException` | the library reads no host global |
| Members of later slices throw | until those slices |
| `maxNodes` and `maxTreeBytes` are per tree, not per document lifetime | live nodes cannot be counted |

The reservations guard against mistakes, not intent: `Object.defineProperty`
on an instance can shadow a reserved member (React does this to `value`), though
no limit reads a shadowable member.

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
