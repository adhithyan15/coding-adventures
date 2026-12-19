---
category: Testing & coverage
---

# A conformance ledger must not record a value the program leaves undefined

The Nib conformance ledger (`lang-aot/tests/nib_conformance/nib-conformance-results.json`)
pins every cell's class and detail, and the ratchet fails on any difference. For a
`void main`, the LLVM and native backends still return a value (#21480). The detail recorded
it (`r: want 0, got 48`). That number is whatever was in the return register. It was stable
on the Linux runner that generated the ledger, but on `windows-2025` the same four cells
returned `-912213120`, `280017792` and so on. The ratchet failed the Windows build with
"4 difference(s)", although every class was unchanged.

**Fix:** when the program is `void`, record that a value came back, not the value
(`r: want 0 (void main), got a nonzero value`). Keep exact numbers wherever the program
defines them.

**Rule:** before a ledger or golden file pins a detail, ask whether the program defines it.
An undefined return register, an uninitialised read, a pointer or an address is not
reproducible across platforms, toolchains or ASLR. Record the fact that it is wrong, not
the bits.
