# LANG94 promotion observation

**Result:** passed. The signed parameter comparison chain added six backend cells to Twig row 49. The selected Twig matrix passed **535/535** cells across 79 rows with zero skips: NativeAot 65, LLVM 65, WASM 65, JVM 62, CLR 60, VM 79, JIT 79, BEAM 60. The focused source profile passed 32/32 executions on the same eight runtime lanes.

Focused checks also passed: refined aliases 32/32 plus four Node/V8 executions; full-width i64 32/32 plus four Node/V8 executions; affine return 8/8; literal-zero truthiness 40/40; BEAM Boolean/nil terms 64/64; BEAM pair guards 15/15; nil and boxed-zero controls 8/8 each. The untyped LANG94 `f` used the generic JIT interpreter fallback and is not claimed as compiled-bytecode evidence.

The source/tool/runtime maps match before and after. The 559-entry runtime map covers the retained compiler/runtime/SDK payload set; it does not claim a complete operating-system or dynamic-loader closure. The matrix log and row 24 BEAM capture are retained, not one artifact per matrix cell.

The earlier LANG94-v2 BEAM refusal came from a contaminated shared-target rlib containing symbols absent from primary source. That attempt is archived as excluded evidence. A clean isolated-target run passed the same row 23 IIR; the final matrix uses a separate clean primary-target build.

See `LANG94-qualification.json` and the embedded payload manifest for hashes and exact paths.
