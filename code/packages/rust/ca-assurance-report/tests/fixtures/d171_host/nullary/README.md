# D167 nullary host snapshot

`code/packages/rust/b2_nullary/evidence/test-manifest.json` is copied byte-for-byte
from the actual writer output at
`/tmp/vos-d005b2-packages/b2_nullary/code/packages/rust/b2_nullary/evidence/test-manifest.json`.
Its SHA-256 is `5e53df3e02d2e00442601f1f14d546f748bd98cbc27875cdd59fd1249b0921ce`.
The exact native source, capability module, Warrant spec, and raw bindings are
copied from the same writer package and match the checked-in producer fixtures
byte-for-byte. Their pins are source frame
`b0499d01ea12898ef42a6093050774e4d2cde6815ee2c0dbc6afa97942f6ecdd`, spec
`5d1924fa00b8b66da6d16ea58f417c2f26e2f348c8303ac603973a1e210c96e6`, and
bindings `1d4dc25fb1215e026c9ea8aaff34c9bc89203006bc345b35d725cb54cc2fbc4d`.

The retained run log is `/tmp/vos-d167-nullary-fixture-run.log` (SHA-256
`2e56dca711933c0eb101aa50f74524cb45534ec7ff5c93f20a3ac6842266e9a9`). It records a successful release-profile run of
`b2_nullary_evidence.rs`, including the intentionally panicking example. The
retained log does not record the original Cargo argv, so this fixture makes no
claim about that historical command line. The outcome recorded by the writer
and independently consumed by the host reader is:

- `start_honest`: Pass, calls attempted/completed/admitted = 1/1/1, nullary marker true, init status `evidenced`.
- `bad_model`: Fail, calls attempted/completed/admitted = 1/1/1, nullary marker true, init status `not-stated`.
- `panic_init`: Fail, calls attempted/completed/admitted = 1/0/0, nullary marker true, init status `not-stated`.

A separate full report-generation attempt refused because the fixture has no
proof obligations for operation `start`; it is retained at
`/tmp/vos-d167-nullary-report-generate.log`. This host snapshot test exercises
only the source-pinned host observation API. It does not assert a full section-8
report or compiled-proof result.
