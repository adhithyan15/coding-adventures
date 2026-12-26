## Review fixes

- Declares `env:read` (arguments only), `thread:spawn` and `time:sleep`; BUILD
  runs the capability analyzer.
- A timed-out decoder's whole process group is killed; files are opened
  without blocking on a swapped-in pipe.
- `known.tsv` rows pin how bad each known failure is.
- Exploit tests plant what they attack; wait and output failures are injected.
