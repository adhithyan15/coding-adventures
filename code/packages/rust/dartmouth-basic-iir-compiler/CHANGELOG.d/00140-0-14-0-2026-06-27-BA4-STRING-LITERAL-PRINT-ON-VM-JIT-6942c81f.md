## 0.14.0 — 2026-06-27 — BA4 string literal `PRINT` on VM/JIT

The first E4 source-language proof is live:

- `PRINT "literal"` now lowers to shared string ops: `str_const` materialises
  the literal and `print_str` writes it without an implicit newline.
- The existing BASIC `PRINT` separator/newline model is preserved: `;` joins
  tightly, `,` emits a space before the next item, and the final newline still
  comes from `putchar(10)`.
- The VM/JIT capture harnesses register a `print_str` sink, and the lang matrix
  now includes a VM/JIT-only `PRINT "HELLO"` proof. Managed/static backend
  string lowering remains the next E4 work.

