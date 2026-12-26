## 0.1.0 - 2026-12-26

### Added

- Style (BR05 §9, slice 6): `element.style`, `getComputedStyle` and `hidden`.
- Markup: `innerHTML`, `outerHTML`, a strict fragment parser, a serializer and
  `Comment`.
- Budgets `maxMarkupBytes`, `maxStyleDeclarations` and
  `maxMarkupFormReferences`.

### Changed

- Radios that arrive together are settled together, and forms moved outside a
  document settle nothing.
