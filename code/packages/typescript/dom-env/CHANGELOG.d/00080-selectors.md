## 0.1.0 - 2026-12-26

### Added

- Selectors (BR05 §9, slice 5): `matches` and `closest` on elements,
  `querySelector` and `querySelectorAll` on elements and the document, for the
  subset of BR05 §6.5 plus CSS escapes.
- `DomSyntaxError`, a `DomError` named `SyntaxError`, with fixed text.
- A hand-written parser with no regular expression or recursion, and a
  matcher that reads ancestors top down and never backtracks.
- Budgets `maxSelectorLength`, `maxSelectorsPerList`,
  `maxCompoundsPerSelector`, `maxSimplePerCompound` and `maxSelectorSteps`.
