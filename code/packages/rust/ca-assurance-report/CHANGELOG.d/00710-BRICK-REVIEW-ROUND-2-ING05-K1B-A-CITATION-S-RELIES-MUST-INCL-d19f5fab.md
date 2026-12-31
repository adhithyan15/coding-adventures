- **Brick review round 2 (ING05 K1b).** A citation's `relies` must include the kind's minimum
  (comb: the miter; seq: a reset row, a functional step row, every invariant base and step) and is closed
  under row cites. The manifest's `brick_cites` entry now has `version` as the string `"v<N>"` (a JSON
  number would also read as `1.0` or `1e0`), `requires` (the rows the claim lists), one id per `relies`
  element (at most 64, checked before any join) and no unknown key. The report prints
  `brick-cite <name> v<N> params <p> | label <x> (claimed) | <rung> | relies <n>/<m>`: the label is the
  chip client's statement and the report cannot verify it. Forbidden words in `params` are refused in
  the receipt reader and in `brick_cites`; a base and its step pair by exact id; a step row cites each
  base and its step; a block `miter` is the functional row of a `seq` brick only if `sat-drat`;
  `bounded` goes with the kind `bmc` and its label (`N >= 1`). Caps: 256 pinned receipts, 4 MiB per
  receipt. `differs()` and the receipt-list error echo at most 160 printable characters. One isolating
  test per refusal (each proved by deleting its check; every one killed), the vacuous asserts fixed, an
  Ingot-4 render golden file (`tests/fixtures/brick_cite/ingot4-render.txt`, equal to the text the merge
  base prints), and the shared damage corpus extended as in `hw-proof`'s changelog. `effect_certificate.json`
  regenerated.

