## 0.47.0 - 2026-08-02 - boolean procedure call results

Boolean user-function calls now retain their LLVM `i1` companion value, and
typed boolean procedure result slots use `i1` storage. A subsequent logical
operation or conditional branch therefore does not truncate an `i1` result as
if it were an `i64` slot.

