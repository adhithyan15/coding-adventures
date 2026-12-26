## [0.22.0] — 2026-06-28 (literal string slice — LANG-FULL E4)

The JVM backend now lowers `str_slice` over managed `String` locals by loading
the source, narrowing i64 start/end bounds with `l2i` when needed, and invoking
`java/lang/String.substring(II)Ljava/lang/String;`. The resulting string local
can feed the existing `str_index`, `str_len`, `str_eq`, and `print_str` paths.

