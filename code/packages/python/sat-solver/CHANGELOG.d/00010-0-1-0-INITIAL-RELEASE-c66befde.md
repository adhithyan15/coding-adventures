### 0.1.0 (initial release)

- CDCL solver ported from the TypeScript and Go `sat-solver` packages (VER09e):
  two watched literals, 1-UIP learning, backjumping, VSIDS, phase saving, Luby
  restarts, learnt-clause reduction, assumptions with a failed core.
- Per-call conflict, decision and propagation-step bounds returning `Unknown`.
- Tseitin `and`, `or`, `not`, `implies`, `equiv`, `ite`.
- Strict, bounded DIMACS reader and writer.
