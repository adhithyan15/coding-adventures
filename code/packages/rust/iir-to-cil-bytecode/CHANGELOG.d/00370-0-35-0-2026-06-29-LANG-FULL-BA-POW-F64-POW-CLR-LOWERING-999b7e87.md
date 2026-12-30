## [0.35.0] — 2026-06-29 (LANG-FULL BA-pow — `f64_pow` CLR lowering)

Added `"f64_pow"` arm in `il_text`: loads base and exponent via `load_var`,
emits `call float64 [System.Runtime]System.Math::Pow(float64, float64)`, and
stores the result via `store_var`.  Two-argument static call, matching the
existing unary Math calls (Sqrt, Sin, etc.) but with a second argument.
