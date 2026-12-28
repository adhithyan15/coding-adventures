# Private execution report collection audit

Source checkpoint: f156f627a8466fe034bd93b9d6d5dc7e42024af8, parent main
40bd392b4f67fb31944404b062a1cf8d62d88a33. This audit describes observations,
not a security certification or a performance result.

`Meters.execution` has only two production public-return consumers:
`CheckedPattern::find_reported` and `CheckedPattern::is_match_reported` in
src/checked.rs. Both use `scan::<true>`. Its writers are the reference entry
in checked.scan and bulk entry/scalar-test event in literal.run_rule. Meters
initializes the field to an empty report. No matcher, budget decision, error
conversion, input admission, output conversion or generator consumes it.
CheckedPattern.execution is a distinct configured selection, retained unchanged.

| Route | REPORT | Reason |
| --- | --- | --- |
| find / find_with_usage / find_within → find_admitted | false | returns result/Usage only |
| is_match / is_match_with_usage | false | returns Boolean/Usage only |
| is_match_within | false | internal budgeted Boolean/Usage only |
| find_reported / is_match_reported | true | public actual executor receipt |
| visited / trace scan | true | reference diagnostic retained |
| each_match / iteration operations | true | conservative existing collection |
| test probe scan | true | existing instrumentation retained |

All current `self.scan` and `literal::run` call sites were enumerated. Literal
`run_rule` tests explicitly use true. Source-only owned Choice faults exercise
both omission of required reports and accidental collection of unrequested
metadata; no public switch, global, provider or runtime fallback is introduced.
The reference trace fallback remains selected when the trace vector is active.

The diff leaves dynamic workspace recomputation/comparison, modeled workspace
assignment, start charge, live-thread check, decode-before-work, end/Match
charges, and result admission in their original positions. Both specializations
retain logical Usage. Narrower internal work budgets still reside in Meters;
the code has no new limit cache or new source of execution authority.

Focused controls cover input/live/work/decode/workspace/result refusal boundaries,
simultaneous decode/work refusal, text misses/hits/Unicode and narrowed internal
work caps. They compare exact typed errors and successful Usage. Reported paths
also expose Usage after failure. No test claims identical allocator/OOM outcomes
or a complete proof of all matching behavior. Full BUILD, baseline analyzer
comparison, native source coverage and controlled performance evidence are
separate qualification steps.
