# One compiler-facing contract experiment

KILN09 tests a narrow question with a fixed Go provider and consumer: can an
implementation change leave the provider's complete compiler-facing artifact
unchanged, so an already compiled consumer can be relinked with the new
implementation? This is a fixture/session experiment, not production build
selection, an action cache, Warrant evidence or a general interface guarantee.

The selected Go compiler writes separate archives with `-o` and `-linkobj`.
The first carries the compiler-facing export data; the second carries linker
implementation data. The probe compares the complete archive bytes, including
headers and fingerprints. It does not extract declarations or remove metadata
to obtain a match.

## What must be observed

Each edit starts from the same baseline provider, and the consumer source
remains unchanged:

| Provider edit | Required observation |
| --- | --- |
| `//go:noinline` Scalar body `+1` → `+2` | Equal compiler archive, changed linker archive, no second consumer compile, then relink and execute the changed result |
| Inline body | Changed compiler archive, recompile consumer, relink and execute |
| Generic body | Changed compiler archive, recompile consumer, relink and execute |
| Exported constant | Changed compiler archive, recompile consumer, relink and execute |
| Exported struct layout | Changed compiler archive, recompile consumer, relink and execute |

Reusing a consumer compilation is conditional on exact equality of its entire
explicit context: actual compiler bytes, all consumer source bytes, exact
importcfg bytes, ordered flags/paths, package identity, target, full effective
environment and every standard runtime archive's bytes. The previous and new
provider compiler archives must also be exactly equal. Hashes in reports are
readable identities; the decision compares full immutable bytes.

This explains why a list of exported function signatures is insufficient for
Go: inline bodies, generic bodies, constants and layout can affect consumer
compilation. The probe checks those concrete cases; it does not prove a rule
for arbitrary packages or compiler versions.

A separate negative link intentionally combines the original consumer linker
archive with the inline-edited provider. It must actually fail with the linker's
`fingerprint mismatch` diagnostic. An unrelated failure does not satisfy the
control, and the probe never disables fingerprint checks or runs the failed
link output. It subsequently recompiles that consumer correctly, relinks and
runs the expected changed result.

A complete accepted trace has six provider compilations, five consumer
compilations, seven link attempts (one expected refusal) and six successful
executions. Every successful case relinks and runs; unchanged compiler bytes
never authorize keeping an old executable.

## Effects and limits

Run only the fixed probe on Linux/amd64 with the official pinned SDK archive:

```sh
python3 code/programs/go/kiln/ci/go_contract_probe_native.py \
  --sdk-archive /absolute/path/go1.26.1.linux-amd64.tar.gz \
  --output /absolute/path/new-private-probe
```

The output directory must be new and outside the checkout. The command selects
its committed adjacent `testdata/go-compiler-contract.json`; it accepts no
source, arbitrary command or replacement-fixture option. Keep its report,
bounded command streams and generated artifacts for inspection. A failed
obligation exits nonzero and cannot be called an accepted experiment.

`compiler_contract.py` contains only a frozen validated context and exact-value
`can_reuse` decision. Named data is opaque; this core opens no host resources
and chooses no provider. Application orchestration receives four explicit
fixture runner operations for provider compilation, consumer compilation,
linking and execution. Recording fakes test decisions and call order.

Only the selected native adapter opens files, binds the pinned official Go
1.26.1 Linux/amd64 SDK, creates the private session and executes processes.
The fixture is explicitly reviewed source in a trusted developer/CI host
profile. There is no arbitrary-source or arbitrary-command service. It is not
executed through native Kiln's sandbox, and interfaces are not containment.
Runtime preparation may write private Go cache/scratch; the probe does not
attest hermetic reads or impose an OS disk quota.

Artifacts, context collections and captured streams have explicit bounds.
Runtime discovery, compiler/linker calls and executable runs have separate
timeouts. Capture limits apply while reading; truncation is a failure. Reports
and generated sources, archives and binaries stay outside Git. A report's
presence alone is not success: every artifact, trace, diagnostic, status and
runtime result must satisfy the fixed obligations.

See [KILN09](../../../../specs/KILN09-go-compiler-contract-probe.md) for the
exact fixture, commands, context budgets and expected output bytes. Neither
this experiment nor KILN08's verified output availability authorizes production
cache hits, dependency cutoffs, source migration or Warrant verification.

The focused declared-package workflow runs the two exact contract/probe unit
test files and this fixed host experiment using its already pinned SDK archive.
Its earlier bitset stages exercise native sandbox execution; this host probe
does not inherit that qualification simply by sharing a CI job.
An independent workflow check reads all 25 fixed command records and their
bounded raw streams. It requires the six exact cases, decisions and operation
counts, actual stale-link status/diagnostic and every changed runtime byte
sequence. It opens only synthesized ordinal filenames, not paths from a report.
It also reads the complete retained provider and consumer artifacts at fixed
case paths, recomputes lengths/digests, compares exact provider bytes and checks
that the reused consumer bytes remain the baseline bytes.
Only the small report and bounded command diagnostics are uploaded; SDK,
runtime archives, compiler artifacts and executables stay out of the artifact.
