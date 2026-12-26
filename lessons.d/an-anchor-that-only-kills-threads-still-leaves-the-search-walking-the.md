---
category: Rust
---

# An anchor that only kills threads still leaves the search walking the whole text

In the SafeX VM, a `search` pattern beginning with `^` got every answer right:
the thread started at each later position ran into the assertion and died. So no
test on answers could fail, and the step bound held too. It still cost one seed
and one decode per character, which a benchmark against another engine showed as
a ratio in the hundreds of thousands on anchored misses.

In a Pike VM, "no thread can survive here" is not the same as "stop here": the
loop goes on while it may still start a thread. Decide at compile time whether a
thread started past offset 0 can ever read or match, and if not, start one.

Test work, not only answers: assert that an anchored miss reports the same
`Usage` on a text of ten characters and of a million.
