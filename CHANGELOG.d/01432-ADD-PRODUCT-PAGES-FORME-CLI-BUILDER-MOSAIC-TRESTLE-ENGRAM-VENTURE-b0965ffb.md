### Add product pages for Forme, CLI Builder, Mosaic, Trestle, Engram and Venture

- Six new `code/sites/products/data/*.product` records (PF01) with their stable
  logical ids: `forme`, `cli-builder`, `mosaic`, `trestle`, `engram`, `venture`.
- Statuses: Trestle and Engram are Live (deployed web apps); Forme, CLI Builder
  and Mosaic are Ready; Venture is Prototype. Every page lists its limitations.
- `claims.ts` adds `/task-app/` and `/mosaic/` to the deployed routes, which are
  the real Pages paths of Trestle and the Mosaic docs.
