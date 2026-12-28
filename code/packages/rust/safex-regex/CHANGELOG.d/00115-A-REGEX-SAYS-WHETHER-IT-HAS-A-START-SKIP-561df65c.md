### A regex says whether it has a start skip

- `RegexPattern::has_start_skip()` says whether calls may pass over the
  positions where no match can begin, a new behaviour of `safex-vm`. It
  changes the time a call takes, never its answer, its `Usage` or its errors.
