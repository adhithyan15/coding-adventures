### Fixed — a bound value's names are found once per mount (#22434)

Before substitution, the capture check asks each callee `For` which
consumer names substitution would bring into its body. It re-scanned the
whole bound value each time the body read it (re-tokenising it,
camelCasing every name and inserting each into a set), and asked again
for every enclosing loop, once to look for a capture and once to rename.
K reads of a V-name value under D loops cost O(K × V × D), all before
the byte budget could charge anything (HIGH, CWE-407/CWE-400). Measured
in release by the third review of PR #22356:

- one loop, K = V = 16,000: 36.7 s;
- the same value written by the package itself: 22.2 s;
- 60 nested loops, K = V = 4,000: 91.7 s.

The caller's child names were also copied into a set for every enclosing
loop (INFO): 120,000 names under 60 loops took 2.71 s.

- `Brought` holds a mount's bound values and child names, and finds a
  binding's names the first time a loop asks about it, then keeps them
  for the rest of the mount.
- `bindings_read` (was `substituted_names`) collects the bindings a body
  reads, each once.
- `capturing_binders` looks each binder (at most two, UI29 §3.1) up in
  those bindings' names and, when the children splice into the body, in
  the child names where they are.

The names a loop is judged against are unchanged, so every rename is the
same: 200,000 random callee/consumer pairs (46,970 of them renaming a
binder) resolve to identical layouts on the old and new code.

Tests: `tests/read_cost.rs`. Four cost shapes (8,000 reads of an
8,000-name value, the same from the package itself, 2,000 × 2,000 under
59 loops, 30,000 child names under 59 loops), each against the same
layout bound to a literal; the old code took minutes on them in debug.
Six capture pins, with a literal as the negative control, recorded on the
old code. 12 mutants of the new lookups, all killed: two survived the
first run and gained pins (a loop's own binder shadowing a binding in its
body, and a `slot:` read inside an expression).
