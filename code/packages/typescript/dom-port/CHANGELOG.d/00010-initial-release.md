## 0.1.0

- Initial package for BR04 brick B1 (#22461): the `DomPort` contract as
  seven sub-ports (tree, attributes, forms, focus, events, geometry,
  components) with opaque, port-scoped node handles.
- `createDomBudget` and `attenuateBudget`: frozen limits on depth, nodes,
  attributes, name/value/text bytes, listeners, dispatch depth and selector
  size. Attenuation refuses to widen any limit.
- `createRecordingDom`: an in-memory DOM that enforces every budget, refuses
  script-running elements, `on*` attributes and script URLs, retires removed
  handles, fixes the event path before listeners run, records listener
  errors instead of propagating them, and exposes a `control` for tests
  (call log, user clicks and typing, scripted geometry, outline).
- `createHostileDom`: wraps any port and throws on a chosen call, rewrites
  string reads, or lies about geometry.
- A bounded, non-backtracking selector subset (type, `*`, `#id`, `.class`,
  `[attr]`, `[attr=value]`, descendant combinator, lists).
- Tests: 136 `node:test` cases including a CWE-labelled corpus (20, 79, 116,
  176, 400, 674, 770, 835, 1321, 1333) and a no-ambient-globals source check
  with a negative control. 26 hand mutants, all killed.
