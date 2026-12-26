---
category: Rust
---

# A check that rebuilds something to compare it must charge the rebuild to a budget

`define_once` checked a reuse by building the module again in a throw-away builder with a fresh
ledger. Every limit was per builder, so the rebuild was free: 100 000 requests ran for seconds, and
modules that each asked for their child twice cost 2^k. A test that repeated four helpers 100 000
times went from 0.02 s to 30.8 s and nothing failed.

The fix is one meter shared by every throw-away builder, charged where bytes are stored. Do not
cache "this name was already checked": a later caller may pass a different build.

Size the budget against the ordinary caller, not just the attacker: at one storage ledger, a
helper that asks once per instance was refused before the netlist's own limits (712 ALUs).

When a change makes a suite pass, also compare its run time with the base.
