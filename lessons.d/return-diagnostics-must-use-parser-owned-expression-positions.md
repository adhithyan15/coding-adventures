---
category: Rust
---

# Return diagnostics must use parser-owned expression positions

Return-obligation diagnostics copied a three-variant position match and returned
`(0, 0)` for compound expressions and string literals, even though every parsed
expression already carried a position through `Expr::pos()`.

Two public parser/checker regressions first reproduced the lost location: an
unsupported compound result in Strict mode and a known wrong-kind string result
in Lenient mode. Both reported `(0, 0)` instead of the independently placed
expression at line 3, column 5. Use the parser-owned accessor in both diagnostic
paths and keep compound-form controls. A retained location does not turn Unknown
return evidence into a proof or alter the mode's admission policy.
