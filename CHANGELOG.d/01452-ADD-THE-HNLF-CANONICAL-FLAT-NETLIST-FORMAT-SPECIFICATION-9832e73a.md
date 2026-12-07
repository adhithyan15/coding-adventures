### Add the HNLF canonical flat netlist format specification

- Added `code/specs/hnl-flat-format.md`, a spec only. HNLF is a flat, integer-indexed, line-based netlist format with exactly one byte spelling per netlist. It is the file that simulation, the VER18 hardware proofs and Tiny Tapeout fabrication bind to, and its identity is `hnlf-sha256:<hex>`.
- How the design works:
  - A counts header is checked against limits and against the file size before anything is allocated.
  - Ids are numbered implicitly, so every id has exactly one driver and the HNL rules R8, R9 and R13 hold by construction.
  - Combinational cells may only read smaller ids, so a combinational loop cannot be expressed.
  - Clock, reset and set must be primary inputs.
- Hostile-input contract:
  - one forward pass with no recursion;
  - stops at the first error, with a closed error enum and escaped token echo;
  - O(bytes) time and heap, O(1) stack;
  - default limits sized at about 10× the largest planned chip.
- HNL JSON stays as the authoring and interchange format. It reaches HNLF through `flatten()` and a deterministic converter.
- `code/specs/gate-netlist-format.md`: a "Canonical flat form (HNLF)" note points to the new spec.
