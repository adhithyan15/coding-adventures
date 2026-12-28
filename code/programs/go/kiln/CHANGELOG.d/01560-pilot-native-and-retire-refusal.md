## KILN22 slice 5a: lz77 is native; no move to retired yet

- `code/kiln/owners/typescript/lz77.json` moves from `shadow` to `native`.
  `BUILD` stays, and the gate compares it with Kiln as before. In this state a
  difference blocks the pull request that makes the move.
- `kiln pilot validate` refuses any move to `retired` (`retire-unproven`).
  KILN22 section 8.1 allows it only after 20 clean comparisons per host, and
  the job that checks that, `kiln-pilot-history`, does not exist yet.
