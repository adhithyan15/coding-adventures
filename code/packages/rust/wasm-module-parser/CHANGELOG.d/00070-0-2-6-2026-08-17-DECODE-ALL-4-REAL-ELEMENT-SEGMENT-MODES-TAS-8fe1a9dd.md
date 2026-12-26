## [0.2.6] — 2026-08-17 — decode all 4 real element-segment modes (task #97)

### Changed

- `parse_element_section` rewritten to decode the real binary flags
  byte and dispatch across the 4 element-segment modes this repo now
  represents (0/1/2/5 -- see `wasm-types`' own CHANGELOG entry for the
  full mode list and the real-corpus census that scoped it), instead
  of only ever reading mode 0 (active, implicit table 0, funcidx-list).
  Modes 1/2/5 previously had no decode path at all.
- New `read_elem_expr_entry` helper decodes a single exprs-list entry
  (`ref.func`/`ref.null`) directly -- NOT via the generic `read_expr`,
  which doesn't know to stop at these two opcodes' own immediates and
  would misparse the entry.



### Fixed

- `parse_data_section` used to read a leading LEB128 unconditionally as
  `memory_index` and always read an offset expression next -- decoding
  only mode 0 (active, implicit memory 0) correctly. It happened to
  "work" for every module this repo ever produced only because mode 0's
  flag byte (`0x00`) is bit-identical to `memory_index = 0` encoded as a
  LEB128. It could not have decoded a real mode 1 (passive -- no offset
  expression present at all, so the following data bytes would have
  been misread as one) or mode 2 (active with an explicit nonzero
  memory index -- the flag isn't the memory index at all) segment
  correctly. Now decodes the real segment-mode flag and branches on all
  3 real encodings; any other flag value is a clean `WasmParseError`
  (a real spec violation), not silently misparsed.

