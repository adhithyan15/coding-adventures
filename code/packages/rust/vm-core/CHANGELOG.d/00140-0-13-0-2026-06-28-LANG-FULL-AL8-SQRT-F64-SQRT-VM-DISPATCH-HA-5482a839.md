## [0.13.0] — 2026-06-28 (LANG-FULL AL8-sqrt — `f64_sqrt` VM dispatch handler)

Added `handle_f64_sqrt` to the dispatch table.  The handler extracts the first
source operand as a `Value::Float`, calls Rust's `f64::sqrt()` (IEEE-754
hardware sqrt — NaN propagates, negative input returns NaN), and writes
`Value::Float(result)` to the dest slot.  The JIT falls back to the VM for all
`_f64`-suffix ops via the existing fallback path, so no JIT changes were needed.

