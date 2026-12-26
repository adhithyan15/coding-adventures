---
category: Rust
---

# A hand-kept fingerprint of a shared file such as a lockfile makes every PR that touches it conflict; record identities at run time instead

`safex_rust_qualification.py` hard-coded the Git blob of 14 inputs, among them
the shared Rust workspace `Cargo.lock`. Any package's lockfile change had to
edit that one line, so two open PRs conflicted on it each time one merged; PR
#21966 needed three extra merges of main for that hunk alone, and SAFEX16 had
collected pages of "refresh only the lockfile entry" records.

The constant added nothing Git did not already know. To bind a run record to
its inputs, keep only the *list* of inputs and:

- require each file to equal the blob the recorded commit's tree holds
  (`git ls-tree`), so the commit ID really names the bytes that were tested;
- record the identities at the start of the run and compare again at the end;
- leave lockfile integrity to `cargo ... --locked`.

Keep an exact reviewed digest only where the file can change *what runs* (Cargo
config can name wrappers, linkers and runners), and say why next to it.
