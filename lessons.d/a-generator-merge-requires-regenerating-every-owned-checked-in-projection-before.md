---
category: CI & GitHub Actions
---

# A generator merge requires regenerating every owned checked-in projection before the drift check

PR #20493 carried `vos-sched-any` and `vos-sched-fp-bitmap` BUILD pairs generated
before `vos-link` switched manifest cleanup from shell `rm`/`del` to its fixed
`clear-evidence` command. Their component code and evidence were current, but the
byte-exact CC03 check correctly rejected all four stale projections after the
generator change reached `main`.

After merging current `main`, run the owning generator for every affected
checked-in projection and inspect the diff before running the exact CI drift
check. For these components that means `vos-link gen-build` for both packages,
followed by `check-component`; do not hand-edit the generated regions or replay
their positive evidence suite for a metadata-only refresh. Verify that source,
bindings, manifests, and evidence remain unchanged. A local generator run
before the merge only proves compatibility with the older generator snapshot.
