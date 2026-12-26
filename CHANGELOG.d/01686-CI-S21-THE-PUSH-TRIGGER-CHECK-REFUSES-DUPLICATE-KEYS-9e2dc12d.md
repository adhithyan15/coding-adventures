### CI-S21: the push-trigger check refuses duplicate keys

- `code/scripts/ci_push_triggers.py` now refuses a workflow that repeats a
  mapping key at any depth, including YAML 1.1 `on` against `true`.
- Only YAML loading is caught and reported as `cannot parse`; an error in the
  check's own rules now propagates.
