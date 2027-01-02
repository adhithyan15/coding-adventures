## [0.24.0] — 2026-06-28 (AL8-sqrt — `f64_sqrt` lowers to `Math.sqrt`)

The JVM backend now lowers `f64_sqrt` by emitting `dload r; invokestatic
java/lang/Math.sqrt:(D)D; dstore rd`.  HotSpot treats `Math.sqrt` as an
intrinsic and lowers it directly to `sqrtsd` on x86_64 with no JNI overhead.
NaN propagates; negative input returns NaN (IEEE-754, matches VM).

