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

Tests: `tests/read_cost.rs`. Five cost shapes, each failing on the old
code:

- 8,000 reads of an 8,000-name value, against the layout bound to a literal;
- the same from the package itself;
- 2,000 × 2,000 under 59 loops;
- a 2,000-name value capturing all 20 of a Card's loops, so every loop is
  renamed (9.6 s against a 1.7 s bound in release on the old code);
- 90,000 caller child names, spread over 300 spliced children, under 59
  loops against one loop. The fastest of three alternating runs each is
  compared against a bound of 1.5× plus 250 ms. On the old code, 59 loops
  cost about 2.1× one loop (3.42 s against a 2.73 s bound in release).

The first security review found that the first version of the child-name
test could not fail: both of its runs paid the per-loop copy. The control
is now the same children under one loop. The second review found that the
rebuilt test failed on correct code under load. Unoptimised, with every
core busy, the fixed code's 59-loop run cost 1.7-2.0× its one-loop run, as
much as the old copy, so no bound separates them. Optimised, it stays
under the bound with every core busy (two runs). The test is ignored in
debug, with that reason, and `BUILD` runs `tests/read_cost.rs` again with
`--release`, so CI still runs it. The other four timing tests also
compare the fastest of three alternating runs, after one single-sample
run failed on correct code in debug with every core loaded twice over.

Six capture pins, with a literal as the negative control, recorded on the
old code. 12 mutants of the new lookups, all killed: two survived the
first run and gained pins (a loop's own binder shadowing a binding in its
body, and a `slot:` read inside an expression).

Not fixed here, and filed by the same review: renaming in a deep loop
nest still costs O(body bytes × depth) before any budget charges it
(#22491), and substituting a large bound expression costs about 1.2 s per
mount (#22492). Neither got worse.
