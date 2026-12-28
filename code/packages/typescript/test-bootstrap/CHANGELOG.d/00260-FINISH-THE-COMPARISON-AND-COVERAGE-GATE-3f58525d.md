### Finish the comparison and coverage-gate hardening, fail a describe body that throws

- **Behaviour change (#22704 item 2):** `toStrictEqual` and its `.not` now throw `UncomparableError` for two distinct values whose state cannot be read (`Headers`, `Promise`, `WeakMap`, `#private` fields); `.not` used to pass.
- **Behaviour change (#22723 item 1):** a `describe` body that throws or rejects adds a failing test, `describe body threw`. Such a run could exit 0.
- **Behaviour change:** where a matcher is involved, `{}` no longer matches a `Set`, `Map` or bytes, and a hole in an expected array is no longer skipped.
- **Pairing (#22704 item 1):** `Set`/`Map` pairing runs augmenting paths over all members after a greedy start, so `.not` cannot pass because of an early choice; matcher search looks into error fields.
- **Contrived false equals (item 3):** chosen `Symbol.toStringTag`s are not believed; the private-name scan reads past comments and space.
- **Limits (item 4):** one budget and depth per assertion, matchers included (`asymmetricMatch` takes the running comparison as an optional second argument); typed-array elements and key listings are counted; a `Set`/`Map` level counts as two; cycles inside matchers end; stack overflow is reported as `ComparisonLimitError`; a fully connected graph compares in linear time in its pairs. Large typed arrays tried against many partners now stop at the budget instead of running for a minute.
- **Coverage gate (item 5):** refuses more hits than found, repeated counts, counts outside a record and one file under two spellings. `BUILD_windows` now runs it.
- The fuzz, pbt and warrant tests read their fixtures at module load.
