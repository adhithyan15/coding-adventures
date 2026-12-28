## 0.55.0 - 2026-08-13 - boolean literal merge slots

- Boolean constants now seed the LLVM `i1` sidecar used by promoted merge
  slots, so branch-selected literal booleans store on every path instead of
  leaving the slot uninitialized.

