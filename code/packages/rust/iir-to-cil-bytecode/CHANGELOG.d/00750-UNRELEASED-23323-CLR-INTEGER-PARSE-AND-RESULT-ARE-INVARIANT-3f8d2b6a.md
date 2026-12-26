## Unreleased — #23323 — CLR integer input and the entry result ignore the host culture

- **Silent wrong result fixed.** `input_i64` called `TryParse(string, out n)`, which uses the current culture: under `ar_SA`, `fa_IR` and `he_IL` the inputs `-42` and `+5` read as `0`. It now passes `NumberStyles.Integer` and the invariant culture.
- The launcher's entry result on stderr is formatted with the invariant culture too (`TextWriter.Write(int32)` wrote U+2212 for the minus sign under `sv_SE`). `Run()` now declares `.maxstack 3`.
