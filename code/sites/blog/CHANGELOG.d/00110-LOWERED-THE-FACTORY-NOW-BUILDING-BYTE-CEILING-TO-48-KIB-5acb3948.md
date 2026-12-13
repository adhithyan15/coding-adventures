- Lowered the `factory-now-building` byte ceiling in `products-quality-targets.ts`
  from 80 KiB (#21266) to 48 KiB. The products site now bounds the page by construction
  (`code/sites/products/now-building-budget.ts`): 32 KiB of list rows plus at
  most 12 KiB of chrome gives a 44 KiB document bound, proved on hostile input
  by the products test `now-building-size.test.ts`; the ceiling adds under
  1 KiB of response headers and 3 KiB for shell and CSS edits. The comment above
  the entry carries the arithmetic, and a new test in
  `products-quality-targets.test.ts` keeps the ceiling between the bound plus
  1 KiB and the bound plus 8 KiB, so the two cannot drift apart unreviewed.
