### Unreleased — `lang_matrix` moved out of per-PR CI (2026-12-25, #22957)

- The package BUILD no longer runs any `lang_matrix` test. Its other test
  targets and `nib_conformance` are unchanged.
- New `code/scripts/lang-matrix-local.sh` runs the same filtered set (the same
  five command groups and `LANG_MATRIX_JVM_HELPER_CACHE`), or every test with
  `--full`, and names missing toolchains instead of letting columns skip.
- New main-only workflow `.github/workflows/iir-main-reconcile.yml` runs the
  filtered set and reports failures on one tracking issue. It blocks nothing.
- `build_filter_inventory_matches_intended_test_set` now reads the filter list
  from the script rather than from BUILD.
- The same workflow gains a `miri-gc-core` job (#22809), backed by the new
  `code/scripts/miri-gc-core.sh`; the README says how to run it.
