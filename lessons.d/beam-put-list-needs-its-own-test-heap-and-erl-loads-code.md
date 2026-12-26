---
category: Compiler / VM / language pipeline
---

# BEAM put_list needs its own test_heap, and erl loads code without it

`iir-to-beam` emitted `put_list` for cons pairs and closures without a
`test_heap`. Small programs passed on real `erl`; a loop building 300 000 pairs
crashed it with SIGSEGV. `erl` does not run `beam_validator` when it loads a
`.beam`, so a passing run proves nothing about heap, liveness or frame rules.

Fix: reserve two words per cell before the first `put_list`, and place the
reservation where `live` still covers every register that matters. To check a
rule by hand, write the instructions as `.S` and run `erlc +from_asm`, which
does validate. `beam-strict-machine` checks the same rules on every load.
