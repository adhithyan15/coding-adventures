---
category: Rust
---

# A new scan added to a lexical analyzer needs a bounded window, or nested input makes it quadratic

A new attribute scan in the Rust capability analyzer started at every `#` and
ran to the matching bracket. Unbalanced `#[#[#[...` input has no matching
bracket, so each scan ran to the end of the file, and the existing M4 timing
tests went from milliseconds to over two minutes.

Key the scan on the rare token it is looking for (here `link`), look at a fixed
number of tokens after it, and run the whole hostile-input suite, not only the
new feature's tests, after touching the token walk.
