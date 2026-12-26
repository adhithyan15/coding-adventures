## 0.1.0 - 2026-12-26

### Added

- BR05 slice 2, tree and document: `createDomEnvironment({ window, budget })`,
  returning a `Document` with `head` and `body`, and the frozen node classes.
- Tree links and changes, live `childNodes`, `textContent`, `nodeValue`.
- `createElement`, `createElementNS` (HTML and SVG only), `createTextNode`,
  `getElementById`, attributes, `id`, `className`, `classList`.
- `DomEnvBudget` limits: depth, nodes per tree, attributes per element, name,
  value, text and `textContent` bytes.
- `script` is refused at creation; `innerHTML` and `outerHTML` throw until
  slice 6.
- CWE emulation tests for CWE-20, 79/94, 400, 407, 674, 770, 843, 918, 1284,
  1321 and 178.
