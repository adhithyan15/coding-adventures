# Rosie canonical profile grammars

`rosie.tokens`/`rosie.grammar` retain the R0c literal/class/raw-sequence profile.
`rosie-choice.tokens`/`rosie-choice.grammar` separately recognize the opt-in R0d
raw-choice syntax. Both use the shared language tools and generated native
tables. `OTHER` preserves unsupported input for a full-input refusal; bounded
typed conversion validates literal/class data and original byte ranges.

`UNTERMINATED` takes the rest of the source after an unclosed quote, and
`UNTERMINATED_CLASS` the rest of its line after an unclosed bracket. No rule
accepts either. Without them every later quote or bracket restarted the same
failing scan, which made lexing quadratic.

R0d factors `raw_group = LBRACE item raw_tail RBRACE`, where the tail is either
an ordinary item sequence or `/ item` alternatives. Every multi-item arm needs
its own raw group. Adjacency and `/` have equal precedence and associate right
in pinned Rosie; these files never assign conventional regex precedence.
Syntax acceptance is not an equal-width eligibility certificate. CPU lowering
separately proves positive common ASCII byte widths and all budgets.

Parentheses and ambient unbraced sequences are cooked and remain refused. No
file represents full RPL syntax, capture semantics or general PEG-to-regex
lowering. See [SAFEX28](../../specs/SAFEX28-rosie-frontend.md) and the
[bounded wrapper](../../packages/rust/safex-rosie/README.md).
