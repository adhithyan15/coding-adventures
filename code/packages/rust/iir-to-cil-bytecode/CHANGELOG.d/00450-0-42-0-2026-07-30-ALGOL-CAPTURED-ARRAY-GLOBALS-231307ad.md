## 0.42.0 - 2026-07-30 - ALGOL captured-array globals

The textual CIL emitter now gives module globals their concrete storage type.
Existing scalar fields remain `int64`; `array<i64>`, `array<f64>`, and
`array<str>` globals become `int32[]`, `float64[]`, and `string[]` fields and
flow through reference `ldsfld`/`stsfld` operations. Captured ALGOL arrays can
therefore survive a procedure call on real CoreCLR.

