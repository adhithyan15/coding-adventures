---
category: CI & GitHub Actions
---

# A new repo-wide gate must be re-run against main's tip immediately before it merges

**What went wrong.** #21104 added the LANG106 compiler-IR freeze gate, which
fails on any *new* dependent of the frozen Route A. It was green at its own
head. Minutes before it merged, #21113 landed `ingot4-netlist`, whose
`Cargo.toml` had `nib-compiler` (a Route-A wrapper) as a dev-dependency. Each
PR passed on its own, but together they broke main. Every open PR then failed
"Repo-wide metadata contracts", because the gate scans the whole tree, not the
diff.

**Fix.** Moved the one test that needed the compiler (each golden `Gn.nib`
compiles to the committed image) into `nib-compiler/tests/ingot4_golden.rs`.
Then dropped the dev-dependency. The gate's own text forbids adding the package
to the allowlist, so that was not an option.

**Do differently.**
- A gate that scans the whole tree (not the diff) is only as fresh as the main
  it was last tested on. Right before merging such a gate, merge main's tip
  into its branch and run the gate locally. Re-check whenever main has moved,
  since auto-merge can land the gate long after its last CI run.
- When a whole-tree gate starts failing on an unrelated PR, first run it on
  `origin/main`. A failure there is main's breakage, not the PR's.
