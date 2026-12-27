## 0.1.0: stricter test controls

- Metamorphic controls count only a difference in results. A rewrite the
  crate refuses is a separate outcome and no longer counts as "caught". A new
  test blinds every comparison and requires every control to catch nothing.
- The split/join and identity-replace controls now break what the crate
  returns (a different pattern splits or replaces), not the test's own
  reconstruction.
- Hostile cases that only unwrapped their result now check it, against the
  oracle or a known answer.
