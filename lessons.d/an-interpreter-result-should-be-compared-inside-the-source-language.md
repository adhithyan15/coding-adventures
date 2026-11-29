---
category: Testing & coverage
---

# An interpreter result should be compared inside the source language

HWEB24's TwigVM tests initially read returned managed lists through the
runtime's unsafe `car` and `cdr` helpers. Those reads were unnecessary for an
assurance test and put unsafe host code on the observation path. Build the
independent expected integer list in Rust, inject it as decimal Twig input, and
compare each VM-produced list with `equal?` inside Twig. Return only an integer
pass/failing-row sentinel to Rust. Keep each equality bounded below the
runtime's list-pair comparison limit. This keeps the comparison in Twig and
reports a useful row index on mismatch.
