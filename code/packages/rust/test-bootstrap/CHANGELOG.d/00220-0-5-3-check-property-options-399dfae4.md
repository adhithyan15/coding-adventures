## 0.5.3 — check_property honours max_retries and max_shrink_steps

- `check_property` now honours `PbtOptions::max_retries` and
  `max_shrink_steps`, which it silently ignored. It is `check_property_with`
  with no step or time limit, so there is no entry point that reads only some
  options. The signature is unchanged. This supersedes the line in the
  previous entry saying `check_property` is unchanged.
- Behaviour that can differ: with the default options a generator reporting
  `property-exhausted` is redrawn up to 100 times, and shrinking stops after
  1000 accepted candidates.
