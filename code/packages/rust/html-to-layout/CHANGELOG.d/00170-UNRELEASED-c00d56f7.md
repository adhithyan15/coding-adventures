## Unreleased

### Security

- Selector matching draws on one work budget per document; the root reports
  `styleBudgetExhausted` when it ran out.
- Image-map area records are capped per document, in number and in bytes;
  unusable areas are no longer revisited for every image.
- Inherited custom properties and the text `var()` copies are size limited.

### Fixed

- Numbering list items is linear in the length of the list.
- Below the nesting limit, elements hidden by CSS stay hidden and a closed
  `details` keeps its summary.
- `attr()`, `counter()` and `counters()` with no name are not content.
