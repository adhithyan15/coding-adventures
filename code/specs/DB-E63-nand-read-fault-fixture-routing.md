# DB-E63 — Route the Go NAND read-fault schedule fixture

The reviewed DB04c1 Go package at `6300335e413` reads the exact shared
`code/specs/fixtures/database-media-v1/nand-read-fault-schedule.json`
vector. Its SHA-256 is
`9c9a2716a9f63e1533ff9e4d7058b630b64fe1f2acd3c5219044a9ab943f0889`.

Use the existing repository exact-input classification. Register
`repository-database-media-nand-read-fault-schedule-fixture-inputs`
with sole exact root `code/packages/go/nand-read-fault-schedule` and sole
input the shared vector. Add the matching Go route, fallback cache input
and Kiln input. Keep the exact reviewed package and vector untouched.

A change or deletion of the exact file directly selects the Go reader.
The file enters the reader's direct hash and Kiln inputs once. Nearby
paths, the original NAND fixture and other fault or FTL vectors keep
this direct hash stable. A change to source in the admitted Go
`nand-flash` module reaches the scheduler package through its declared
test dependency.

Regenerate the C# and Swift projections and every framed digest and
census assertion. Run focused Go, C#, Swift, Python and corpus checks
and the unchanged scheduler package's native suite. Verify the sole
exact input and both generated projections independently.
