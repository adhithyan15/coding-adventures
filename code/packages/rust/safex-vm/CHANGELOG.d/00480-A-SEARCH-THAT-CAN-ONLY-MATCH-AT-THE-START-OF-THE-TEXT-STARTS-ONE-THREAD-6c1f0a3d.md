### A search that can only match at the start of the text starts one thread

- A `search` pattern whose every way to read or to match passes `start of text`
  (`^abc`, `^a|^b`) was still run unanchored: a thread at every position, each
  dying at the assertion, so a miss walked the whole text. On a long text the
  M8 benchmark measured it about 245,000 times slower than the `regex` crate's
  PikeVM. It is now found at compile time and run from one start: an anchored
  miss on 100,000 characters takes 1 decode step, where it took 100,000.
- Answers and captures are unchanged. `Usage` is no larger in any meter, so a
  call that used to run out of budget may now answer. `memo_bytes` is 0 for
  these patterns, as for other one-start searches.
- Not covered: line starts (`start of line`), which hold after every line break
  and still walk every position, and an anchor inside an `after` window.
- Tests: the walk over each instruction; anchored, partly anchored and grouped
  or repeated anchors; a differential against a thread at every position, with
  a negative control; the cost of a miss on 10 and on 1,000,000 characters.
