## [0.49.0] — 2026-10-20 (LANG83 PR6a — shortest round-trip float output)

- **`write_f64_py` / `write_f64_js`** on the textual path ([LANG83](../../../specs/LANG83-iir-standard-operation-registry.md) PR6a):
  `ldloc x; ldc.i4.0|1; call void <Asm>Program::__iir_write_f64(float64,
  int32)`. The module carries one IL helper: digits from
  `Math.Abs(x).ToString("R", CultureInfo.InvariantCulture)` (shortest
  round-trip on .NET Core 3.0+), re-parsed with `IndexOf` / `Substring` /
  `Remove` / `TrimStart('0')` / `TrimEnd('0')` / `Int32.Parse`, then written
  piece by piece with `Console.Write`. The stack is empty at every label and
  branch. A non-float operand and a user function named `__iir_write_f64` are
  refused. The binary (32-bit simulator) path refuses both builtins.
- No local `dotnet`. `tests/lang83_pr6a.rs` walks every path of the helper
  with a stack-depth model (Perl 4a's lesson) and executes it on an IL
  interpreter model, fed .NET-style, all-scientific and all-fixed `"R"`
  strings. Both checks are mutation-tested.

