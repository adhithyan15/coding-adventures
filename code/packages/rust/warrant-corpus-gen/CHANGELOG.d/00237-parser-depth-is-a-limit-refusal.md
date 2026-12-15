# A parser depth refusal is a `limit` refusal, as in the oracle

warrant-grammar now refuses an over-deep expression tree at parse time with
`RecursionDepth` (#21525). The CLI reported that as `check at '--warrant'`, where it
used to report `limit` (from lowering, "an expression nests deeper than 64 nodes"),
which is also the oracle's category (`lower.py`). `--warrant` parsing now maps
`RecursionDepth` to `limit`; every other parser refusal stays `check`. Exit code 2
either way. Test: `an_over_deep_expression_is_a_limit_refusal_like_the_oracles`.
