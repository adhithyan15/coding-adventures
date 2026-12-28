- **Rows that cited a page or sentence about something else** (#15311, #15173, #15135, #13931). No
  `trust` value changed. Each sentence was checked against a fetched copy of its page.
  - `biology/major-organs` (lungs, liver, kidneys, brain, stomach), `biology/body-systems`
    (respiratory, circulatory, nervous, skeletal, muscular) and `anatomy/kidney-parts` (cortex,
    nephron, ureter) rows now carry their own `source` and `locator`.
  - `anatomy/kidney-parts` drops `renal_medulla -> innermost_part`: its page does not state it.
  - `anatomy/skin-layer-function`'s subcutaneous rows carry the subcutis sentence as their own
    `source` instead of a table-wide `cites`.
