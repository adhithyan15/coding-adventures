### VER35dt — Admit bounded foreign numeric JSON data

Add a separate pure numeric-data adapter with fixed byte/structure/token/
explicit-exponent bounds. Reuse the unchanged strict structural policy, then
parse original grammar with exact Decimal values and fixed duplicate/integer/
nonfinite handling. Preserve strings, true integer types and raw identities;
no parser hook, host service or coverage-schema authority is added.

Exercise context-independent precision, escaped lookalikes, original grammar
and real allocation/token boundary controls while old strict float refusals
remain unchanged. Saturation, segment/source mapping, effect/origin/capability
and release qualification remain separate obligations.
