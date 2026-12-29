### A yes/no answer records no captures

- An `is_match` search records no captures: its `Save`s write nothing, and no
  thread carries a capture vector. Before, a pattern with groups allocated a
  vector at every start position, and copied it on every later `Save`, for an
  answer that reads none of it.
- A `Save` is still charged its weight, so steps, and every bound on them, are
  unchanged. A program holding `EqualText` reads its captures and records them
  under `is_match` as before.
- Tests: the same span and the same steps with and without recording (only
  the recording run keeps a vector); `is_match` equals `find` on generated
  patterns with captures; and, as the negative control, a comparison still
  matches under `is_match` (both fail if the `EqualText` rule is removed).
- On the M8 log-captures workload, `is_match` went from about 12 to 25 MB/s.
