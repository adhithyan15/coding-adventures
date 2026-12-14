---
category: Cryptography & security review
---

# A checker that re-proves nothing must be told by its caller which files it checks against, never by the artefact under check

`ca-assurance-report --check-hw-claims` (#20808) holds a hardware claim manifest
to the proof receipts it was made from. It re-runs no proof; the receipts are
made true by `ingot4-proofs check` / `check-cpu`, which regenerate
`receipts/blocks.txt` and `receipts/cpu.txt` byte for byte. It failed its
security review twice, both times because the checked side still chose part of
what it was checked against.

1. **The manifest listed its own receipt files.** Every per-file check held
   (plain name, inside the package, no symlink, SHA-256, row-for-row equality),
   and a manifest that listed `receipts/blocks-v2.txt`, a sibling with one row
   edited from a restricted domain to `domain full`, passed and raised `tested`
   to `exhaustive`. `check` never opens that file. A manifest that listed one
   receipt and dropped the other's rows also passed.
2. **The trust root had a default.** With no `--repo-root` the reader used the
   nearest catalogue above the working directory, so a package that shipped its
   own `code/assumptions` was its own trust root when the reader ran inside it,
   and the "no shadow below the root" scan looks at nothing when the root is
   the package.
3. **A file was validated after it was read.** The symlink check on the
   catalogue files ran after a link-following, blocking read: a link to a FIFO
   hung the reader before the check that would have refused it.

**Do instead:**

- A verifier that relies on another step ("the receipts are checked by
  `check`") must take the *same file list* that step verifies, from its caller
  (`--receipts receipts/blocks.txt,receipts/cpu.txt`), and require the artefact's
  own list to equal it exactly and completely. "Any well-formed file the
  artefact names" is not a binding to anything.
- Write the dependency down where the gate is defined: which steps, in which
  order, on which files, make the verifier's answer mean something. A reader
  run alone must be documented as proving nothing.
- No default for a trust root, and refuse `root == package`: an inclusive
  "nothing planted between the package and the root" scan is empty when the
  two are equal.
- Check, then open without blocking, then check the handle, then read, in one
  helper, and route *every* untrusted or semi-trusted file through it. A
  check placed after a read protects nothing.
- Probe with artefacts that are internally consistent. Each of these attacks
  passed every local consistency rule; only the question "who chose this
  input?" finds them.
