---
category: Testing & coverage
---

# A planted-removal run needs an unmutated control that passes, or a broken copy kills every mutant

Planted removals were run in a scratch copy of `test-bootstrap`. Every mutant
"failed", which looked like complete proof. The copy was missing
`code/packages/typescript/tsconfig.base.json` (the package's `tsconfig.json`
extends it), so `tsc` compiled with the wrong target, the built modules lacked
exports, and every test file failed to import. Two of the mutants in fact
survived, and one of them exposed a real gap in the code.

Run the unmutated copy through the same commands first and require it to pass.
Count a mutant as killed only when a named test fails, not when a whole file
does.
