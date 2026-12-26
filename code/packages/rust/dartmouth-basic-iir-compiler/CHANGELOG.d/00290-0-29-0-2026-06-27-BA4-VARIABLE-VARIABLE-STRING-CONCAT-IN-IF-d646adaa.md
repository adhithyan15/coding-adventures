## 0.29.0 — 2026-06-27 — BA4 variable-variable string concat in IF inequality

String `IF` now has an explicit unit and matrix proof for a concatenation
expression whose operands are both scalar string variables and whose result
feeds the standard `<>` relop:

```basic
10 LET A$ = "O"
20 LET B$ = "K"
30 IF A$ + B$ <> "NO" THEN 60
40 PRINT "BAD"
50 END
60 PRINT "OK"
70 END
```

The compiler still lowers through E4 `str_concat` plus `str_eq`; the inequality
path branches with `jmp_if_false`, so no new string-compare opcode or runtime
string representation is introduced.

