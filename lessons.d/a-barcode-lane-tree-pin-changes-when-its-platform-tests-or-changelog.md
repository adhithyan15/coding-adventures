---
category: Testing & coverage
---

# A barcode lane tree pin changes when its platform tests or changelog change

The barcode conformance registry binds each conformant lane to its whole Git
package tree. A platform test or changelog edit changes that tree even when
production layout behavior is identical. Running the Rust package tests alone
missed the stale evidence reference until repository metadata CI ran.

After the changed lane passes its suite, capture its package tree from the
verified commit and update the registry and its parity ledger entry together.
For lanes that share that ledger revision, compare every existing package tree
with the new revision before carrying its evidence forward. Run the barcode
fixture metadata suite from the final commit so it checks the committed trees.
