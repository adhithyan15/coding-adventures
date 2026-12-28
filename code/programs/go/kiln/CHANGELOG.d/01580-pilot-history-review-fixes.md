## KILN22 slice 5b: fixes to the history check from security review

- A clean comparison counts only if the run's commit is the base commit or an
  ancestor of it: a tag named `main` also gives `head_branch: main`. A run that
  called one of this repository's workflows by another ref fails the check.
- The job is now the reusable workflow `.github/workflows/kiln-history.yml`,
  which `validate` holds byte for byte; `ci.yml`'s top-level `env` and
  `defaults` do not reach it. It uses absolute paths, and passes unbuilt only
  when base has the pilot gate and no history check.
- A short or empty page of runs, against `total_count`, fails the check.
- A completed job with no step data, neither skipped nor cancelled, is unclean.
