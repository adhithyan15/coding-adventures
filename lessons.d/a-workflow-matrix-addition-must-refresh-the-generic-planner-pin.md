---
category: CI & GitHub Actions
---

# A workflow matrix addition must refresh the generic planner pin

`code/scripts/ocaml_toolchain_lock.py` hashes the complete `Plan build matrix`
shell body in `.github/workflows/ci.yml`, even though that generic planner also
routes non-OCaml owners. Adding an incremental native Windows owner changed that
body but left `GENERIC_MATRIX_PLAN_RUN_SHA256` at its prior value. The native
Windows job ran successfully, while the repo-wide metadata contract failed on
otherwise unrelated PRs that executed it.

Run `python3 -m unittest discover -s code/scripts/tests -p 'test_ocaml_toolchain_lock.py'`
to obtain the exact `found` digest. Review the planner change against the parsed
production YAML, update only the pin and its adjacent explanation when owner
routing is unchanged, and rerun the focused contract tests. Keep the
OCaml-specific bootstrap pins, scheduling predicates, and mutation tests intact;
a generic planner digest refresh is not permission to change OCaml behavior.
