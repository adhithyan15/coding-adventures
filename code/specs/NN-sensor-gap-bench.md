# Sensor-gap comparison command v1

## Commands

The installed `sensor-gap-bench synthetic` command runs the fixed native CPU
panel once. It opens no input file. The installed
`sensor-gap-bench uci374 --member FILE` command runs the fixed UCI374 v1
comparison once. It accepts one caller-selected CSV member, without discovery,
downloads, archive extraction, or directory access. Other argument shapes
produce a fixed usage error. The pure comparison package retains zero host
capabilities.

The synthetic manifest uses five series p00–p04 with seeds 101–105 and 192
rows per series. The existing task generator supplies the modeled outage and
setpoints from the fixed CPU specification. The command assembles the existing
task loader, baseline projector and scaler, native DenseNetwork/matrix factory,
and MAE/nearest-rank p95 scorer. Validation locks and test rosters come from
the comparison core. The command does not repeat a fit or select a winner.

## Host boundary

The application edge binds the single argument as an unbuffered read-only
binary stream and checks the opened descriptor is a regular file before any
read. It uses nonblocking open where the platform provides it.
The comparison receives only bytes. The boundary reads in chunks of at most
64 KiB, up to 16 MiB plus one sentinel byte. A member outside the cap fails
before the comparison. The UCI loader checks both the exact 11,979,363-byte
size and pinned digest before any candidate fit. No host path is included in
success output or a diagnostic. Dependency injection exposes separate bounded
input and complete-output interfaces. It is an application boundary, without
claims of installed OS sandbox enforcement or generated capability binding.

## Report and errors

Successful invocations emit one UTF-8 JSON object followed by a newline. The
object uses schema version 1, sorted keys, compact separators, plain standard
JSON numeric values, and at most 256 KiB including the newline. It carries the
source and preprocessing identities, native backend identity, available
provenance and UCI attribution, validation locks, candidate attempts and
failures, coverage, simple comparison, paired summaries, and available tails,
horizon and block summaries. UCI v1 retains 18 attempts, 153 target steps per
role, and a ceiling of 54 checkpoint slots and 70,848 checkpoint bytes.
Report checkpoint sizes and parity with no checkpoint documents, row values,
reconstruction examples, or model parameters. Mark host costs unmeasured.
A valid report with an absent eligible stronger network preserves that
outcome with a null lock. It does not omit the simpler successful model.

A usage error, input denial, invalid data, invalid report, or comparison
failure returns a nonzero status and a fixed payload-blind error. Build and
check the full report before attempting the success write. Output delivery
requires a functioning destination. Failed delivery is surfaced as an error,
with no retry or second success write.

## Limits

Same-build bytes are repeatable. A UCI comparison describes one building
under artificial masks and remains exploratory. No runtime, RSS, field
quality, generalization, or release qualification is inferred.
