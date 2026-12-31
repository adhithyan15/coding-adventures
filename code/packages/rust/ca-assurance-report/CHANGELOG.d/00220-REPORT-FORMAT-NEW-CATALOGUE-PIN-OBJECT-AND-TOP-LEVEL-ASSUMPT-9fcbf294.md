- Report format: new `catalogue` pin object and top-level `assumptions`; each proof
  gains `stack` (`host-rustc`), `rung` (`R0`), `discharged` and `remaining_by_layer`;
  each exemption gains `assumptions`. All are parsed strictly (absent or mistyped is
  an error, not a default). The legacy strings `compiler.preserves_timing`,
  `memory.unaliased`, `heap-bound:unchecked`, `depth-bound:unchecked` are now seeds
  resolved through the catalogue (`wir.bound.*-unchecked`).
