## [0.31.0] — 2026-06-28 — textual CLR literal string comparison (LANG-FULL E4)

The textual `.il` path now lowers `str_cmp` over managed string locals by
calling `System.String::CompareOrdinal(string,string)` and
`System.Math::Sign(int32)`.

