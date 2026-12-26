## [0.23.0] — 2026-06-28 (literal string comparison — LANG-FULL E4)

The JVM backend now lowers `str_cmp` over managed `String` locals by invoking
`java/lang/String.compareTo(String)` and normalizing the result with
`java/lang/Integer.signum(int)`.

