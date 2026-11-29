---
category: BUILD files & dependency management
---

# A rewritten exact BUILD selector can drop tests at its tail

**What went wrong.** While adding one isolated `lang_matrix` command, I
rewrote the preceding long exact-name BUILD line and accidentally left two
existing tail selectors (`twig_beam_match_union` and `twig_beam_string_ops`)
out. Cargo's exact filters do not report missing names as an error, so that
line would have silently reduced CI coverage.

**The fix.** Restore both selectors and let the compiled-libtest inventory
guard compare the complete selected set with the BUILD commands, including
one-time membership and per-group counts. Keep the original large selector
line byte-stable when adding another command.

**Do differently.** Before changing a long exact-filter list, parse its
current names and compare the full resulting BUILD union with the compiled
`--list` inventory. Review both the tail and the total/group counts; a passing
Cargo invocation alone does not establish that every intended test ran.

TODO: what went wrong, what the fix was, and what to do differently. Replace this line.
