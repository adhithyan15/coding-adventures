# Helper-only execution report collection audit

Source bdf6f657dd3f8be9e4e6f21702edc8ede6525269, independent parent main
d003dc92549a7cffe21e8d4f7d66ed39441020f6. Entire VM/bootstrap/workspace Cargo
manifest/lock match the experiment baseline40bd as recorded in prepared.json.
This audit is not independent security certification or performance proof.

The only production public-return consumers of Meters.execution remain
CheckedPattern::find_reported and is_match_reported. Both pass the closed private
LiteralReporting::Record enum. The separate CheckedPattern.execution field is
configured backend selection, untouched by this change. No budget, matcher,
result conversion or generator decision consumes Meters.execution.

| Route | LiteralReporting | Reference bookkeeping |
| --- | --- | --- |
| find / find_with_usage / find_within → find_admitted | Omit | retained |
| is_match / is_match_with_usage | Omit | retained |
| is_match_within | Omit | retained |
| find_reported / is_match_reported | Record | retained |
| visited / trace scan | Record | retained |
| each_match / iteration | Record | retained |
| test probe scan | Record | retained |

The private enum cannot be swapped with scan's existing first-match Boolean.
It reaches only literal::run's once-before-loop dispatch. run_rule is statically
specialized on metadata; scan itself is nongeneric and enters Reference
unconditionally. Actual emitted code, not this source structure alone, must
confirm whether the compiler retains one scan body.

Workspace recomputation/comparison, modeled Usage assignment, start work/live
admission, each ordered decode/work pair, EOF/end/Match and common result
admission remain in their original order. Meters still owns narrower internal
work limits. No workspace cache, forced inline, length shortcut, new executor,
public option, callback, dependency or authority is added.

Owned tests compare both choices across resource boundaries and detect missing
required and retained unrequested bulk reports. Reference intentionally retains
its receipt under both choices. Trace fallback is tested with both enum values;
its actual backend remains Reference and the selected configuration stays Bulk.
Native six-API snapshots include Reference class/alternation cases and do not
pretend Boolean queries allocate Match result bytes. No globals or foreign
state are mutated. Qualification and native timings are separate gates.
