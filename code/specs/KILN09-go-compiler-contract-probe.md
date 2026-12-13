# KILN09 — A Go compiler-facing contract experiment

## Scope and claim

This fixed-fixture experiment follows [KILN08](KILN08-verified-output-cas.md).
It distinguishes a provider's complete compiler-facing artifact from its
linker-facing implementation artifact. The experiment asks whether one pinned
Go compiler can leave an already compiled consumer unchanged for one provider
body edit while relinking and executing the changed implementation.

This is not a production dependency cutoff, action cache, reusable compilation
certificate, semantic-interface guarantee or Warrant integration. It does not
attest hermetic reads, sandbox confinement, reproducibility across machines or
compiler correctness. Complete declared context and exact artifact equality
are evidence for this fixture and session, not authority to skip other work.
The selected host adapter executes only this reviewed fixture with trusted
pinned tools in a developer/CI host profile outside native Kiln's sandbox.
It is not an untrusted-source execution service, repository migration or
sandbox acceptance; byte equality and an interface do not establish containment.

## Fixed fixture and independent transitions

Use the following exact provider source with LF line endings:

```go
package provider

//go:noinline
func Scalar(x int) int { return x + 1 }
func Inline(x int) int { return x + 3 }
func Generic[T ~int](x T) T { return x + 4 }
const Constant = 5
type Layout struct { A int64; B int32; C int32 }
```

The consumer is one fixed `package main` source importing
`kilnfixture/provider` and `unsafe`. Its `main` contains:

```go
println(provider.Scalar(40), provider.Inline(40), provider.Generic(40),
    provider.Constant, unsafe.Sizeof(provider.Layout{}))
```

The application commits the exact source templates; no arbitrary user package,
source path or shell snippet is admitted by this probe. Each variant changes
only the designated occurrence in the baseline provider template. Preserve
all other whitespace and source locations. Each negative starts independently
from the same baseline, never from the preceding variant.

| Case | Sole provider edit | Required runtime stderr |
| --- | --- | --- |
| `baseline` | none | `41 43 44 5 16\n` |
| `scalar_body` | Scalar `+ 1` → `+ 2` | `42 43 44 5 16\n` |
| `inline_body` | Inline `+ 3` → `+ 4` | `41 44 44 5 16\n` |
| `generic_body` | Generic `+ 4` → `+ 5` | `41 43 45 5 16\n` |
| `exported_constant` | Constant `5` → `6` | `41 43 44 6 16\n` |
| `exported_layout` | Layout B `int32` → `int64` | `41 43 44 5 24\n` |

Every accepted execution exits zero and has empty stdout. Go's builtin
`println` writes the specified bytes to stderr in this selected profile.

The baseline compiles both packages, links and runs. `scalar_body` must produce
byte-for-byte equal full provider compiler artifacts and different full linker
artifacts. It must perform no second consumer compilation, but must relink with
the new provider implementation and run with the specified changed result.
Each of the four negatives must change the compiler artifact, compile the
consumer again, relink and run. Unexpected artifact equality or inequality is
a failed experiment, not permission to reinterpret the selected case.

## Exact compiler and link artifacts

Select the official Go 1.26.1 Linux/amd64 SDK archive, bounded at 128 MiB and
verified against SHA-256
`031f088e5d955bab8657ede27ad4e3bc5b7c1ba281f05f245bcc304f327c987a`
before tar parsing or extraction. Extract only admitted regular/directory
members under `go/`, without links or path escapes. Explicitly bind and retain
identities of actual `bin/go` and `pkg/tool/linux_amd64/{compile,asm,link}` bytes.
There is no ambient SDK lookup, automatic toolchain download or shell command.

Use the direct pinned compiler with the following effective arguments for each
package, recording their actual order and exact values:

```text
-p <kilnfixture/provider|main> -pack -lang=go1.26 -goversion go1.26.1
-buildid= -trimpath <same-owned-work-root>=>/kilnfixture
-importcfg <stable-package-importcfg>
-o <package.compiler.a> -linkobj <package.link.a> <fixed-package-source>
```

`-o` with `-linkobj` produces the split compiler archive and linker archive.
Compare and retain their complete immutable archive bytes, including archive
headers, compiler/export metadata, source positions and embedded fingerprints.
Do not compare only declarations, extracted members, fingerprints or a digest
projection; do not strip or rewrite bytes until equality happens. A combined
package archive is not a substitute for this split-artifact experiment.

The consumer compiler importcfg maps `kilnfixture/provider` to the current
provider **compiler** archive. The linker importcfg maps it to the current
provider **linker** archive, plus every frozen standard-library archive below.
Use pinned `link` with `-linkmode=internal -libgcc=none -buildid=`, the complete
link importcfg, explicit executable destination and current consumer linker
archive. All normal fingerprint checks remain enabled. Relink every case,
including the successful consumer-compilation reuse case.

Use stable filenames and argument paths within one private session, an empty
build ID and the same trimpath mapping for baseline and every variant. Any
necessary substantive change to the accepted commands or artifact definition
requires a reviewed spec amendment; an unsupported compiler flag is a failed
attempt, not grounds to drop the check silently.

## Complete declared consumer context

Discover standard runtime inputs with the pinned
`go list -deps -export -json runtime`, using a new private GOCACHE and an
explicit complete environment. Require standard packages, retain every
nonempty `Export` archive, and record the exact import-path-to-full-archive-byte
map. `unsafe` is compiler-special and has no archive; an unexpected missing
export is not silently ignored. Freeze copies before comparison or linking.
Do not retain only runtime.a, short IDs, mtimes or paths as archive identities.

The selected target is GOOS `linux`, GOARCH `amd64`, GOAMD64 `v1`, with
CGO_ENABLED `0`, GOEXPERIMENT empty, GOFLAGS empty, GOENV and GOWORK `off`,
GOTOOLCHAIN `local`, GOPROXY and GOSUMDB `off`, and GOTELEMETRY `off`.
Bind GOROOT, HOME, TMPDIR, GOPATH, GOCACHE, PATH and locale explicitly to the
selected SDK/private session or fixed values. Inherit no additional environment
or credentials. Record the entire effective map, not a subset of variables.
Keep runtime discovery configuration and archive identities in evidence.

The pure `ci/compiler_contract.py` surface is:

```text
CompileContext(compiler, argv, package, target, environment,
               sources, importcfg, archives)
can_reuse(previous_context, next_context,
          previous_provider_compiler, next_provider_compiler) -> bool
CompileContextError(ValueError)
```

`CompileContext` is frozen. Its single public construction path validates and
snapshots explicit named mappings/sequences into sorted immutable tuples;
argument order remains unchanged. Leaf content is exact immutable `bytes`,
never a mutable view or native resource. It includes the actual compiler bytes,
all consumer source names/bytes, exact compiler importcfg bytes, full ordered
compiler argv, package import path, target tuple `(GOOS, GOARCH, GOAMD64)`, full
effective environment and every named frozen standard archive's actual bytes.
Provider source belongs to provider compilation, not consumer source: the
provider's complete compiler archive is supplied separately to `can_reuse`.
Provider linker bytes are always supplied freshly to linking.
Named inputs accept mappings or bounded sequences of name/value pairs;
duplicate sequence names refuse. Immutable byte buffers may be retained by
reference while their containing mappings/sequences are snapshotted.

Reject malformed types, duplicate names, invalid UTF-8 labels, NUL-bearing
arguments/environment and over-budget values. Names are opaque nonempty
identifiers in the pure contract, not filesystem paths or authority grants.
Fixed context admission bounds are:

- Compiler and each provider artifact: nonempty, at most 64 MiB.
- Consumer sources: at most 16, each at most 64 KiB, 256 KiB aggregate.
- Named standard archives: at most 256, each at most 64 MiB, 256 MiB aggregate.
- Source/archive/package labels: at most 1,024 UTF-8 bytes; target has exactly
  three nonempty strings of at most 64 UTF-8 bytes each.
- Compiler importcfg: at most 1 MiB.
- Argv: at most 256 nonempty strings, 4,096 UTF-8 bytes each, 64 KiB aggregate.
- Environment: at most 64 unique keys, 128 UTF-8 bytes per key, 4,096 per value,
  64 KiB aggregate. Empty values are valid.

Bound collections before retaining or encoding excessive data. Invalid inputs
raise `CompileContextError` with safe field/failure classification, without
source, archive or environment payloads. `can_reuse` admits only valid immutable
contexts and bounded nonempty compiler archives. It returns true precisely when
both complete contexts and both full provider compiler byte strings are equal;
any otherwise valid difference returns false. No hashing provider, CAS, native
adapter or host effect is needed for this exact-value decision.

## Injected fixture runner and native adapter

Keep the gate and fixture runner contract free of ambient filesystem, process,
network, environment, clock or default-provider access. The application
orchestration receives an explicit fixture runner with four narrow operations:

```text
compile_provider(source, context) -> SplitArtifacts(compiler, linker)
compile_consumer(source, provider_compiler, context) -> SplitArtifacts
link(consumer_linker, provider_linker, runtime_archives, link_settings) -> bytes
execute(executable) -> ExecutionResult(exit_code, stdout, stderr)
```

These values are immutable bytes/named values, not host handles or a service
container. Orchestration calls this runner, builds every provider, consults the
pure gate, conditionally compiles the consumer, and always links and executes.
Recording fakes check the exact operation trace; they are not native evidence.

Only the explicitly selected native CLI adapter binds the verified SDK, private
filesystem and process implementation. It owns bounded regular-file admission,
exclusive source/config/artifact writes and process execution. Run no arbitrary
caller command or shell. Require a fresh owned session outside the checkout;
no generated sources, archives, binaries or reports are committed. Declare host
effects in the existing capability schema and record the manual-interface
and independent-analysis gaps. Interfaces alone do not enforce confinement.

Each captured process stream and runtime JSON stream is limited to 1 MiB while
reading, before unbounded allocation; truncation is a refusal, not parsed
success. Runtime discovery has a 600-second timeout, compile/link 120 seconds,
and executable runs 10 seconds. Stop on unexpected exit, signal, timeout,
over-limit output or malformed discovery. Close owned resources and terminate
and wait for owned child attempts on failure; any process-group handling belongs
to the selected adapter. No hostile-descendant guarantee is made. These are application limits,
not an OS disk quota or hard bound on uninterruptible host I/O. Cold Go runtime
compilation writes internal cache/scratch in the private session; this probe
provides no hermetic-read or hostile-host lifecycle attestation.

## Stale-consumer negative control and evidence

For `inline_body`, retain the baseline consumer linker bytes and attempt to
link them with the newly compiled negative provider linker bytes. Keep every
other link input, runtime archive, tool and setting equal. Require actual
nonzero linker status and bounded stderr containing literal
`fingerprint mismatch`. A syntax error, unrelated failure, absent diagnostic,
or disabled fingerprint check does not satisfy this control. Never execute
that failed link output. Then compile the consumer correctly against the new
compiler artifact, relink normally and observe the specified successful result.

A successful fixed-fixture trace has six provider compilations, five consumer
compilations, seven link attempts (one expected fingerprint failure) and six
successful executions. Evidence records actual case decisions, exact artifact
lengths and full SHA-256 identities, source/context/runtime-input identities,
ordered effective commands, actual statuses and bounded output bytes. Context
identity remains descriptive; the decision itself uses full byte equality.
Report failure at the first unmet obligation; do not replace native observations
with mocked traces or claim success from a report's presence.

Acceptance covers the real baseline/positive/four independent negatives and
stale-link refusal; context mismatches for source, importcfg, tool bytes,
argument order/flags, target, environment and every runtime archive; strict
bounds and immutable snapshot behavior; and a denied-host-effect pure test.
No test may claim browser qualification, a production cache hit, Warrant
verification, or protection against unobserved/undeclared native reads.
