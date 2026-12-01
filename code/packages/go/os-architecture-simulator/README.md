# OS Architecture Simulator (Go)

This dependency-free HOS03 library provides a deterministic event machine for
OS policy profiles. The machine owns JSON-shaped stimuli, virtual ticks,
bounded `Step`/`Run`, ordered effects, snapshots, and history replay. Its
synthetic batch monitor and protected message scheduler reproduce the two
shared `os-architecture-v1` fixture traces.

The complete serialized snapshot envelope is limited to 100,000 JSON value
nodes and depth 64. Initial state, queued stimuli, and each prospective
transition are checked against that envelope before acceptance; `Restore`
checks the serialized input before replaying it. A rejected injection or
transition leaves the machine snapshot and tick unchanged.

HOS03 defines per-string/key, node, and depth limits, but no aggregate text
budget. This Go implementation additionally caps text at 10,000,000 UTF-16
code units per `normalizeJSON` call. Its serialized-envelope validator counts
nodes, depth, and each string/key across the whole snapshot without applying
that aggregate text cap. This implementation-specific normalization budget can
reject an otherwise portable value; failures remain atomic.
Profile IDs are bounded JSON strings captured when a machine is created;
events and snapshots keep that identity if the caller later mutates the profile
object. Restore validates the supplied profile ID before decoding or replaying.

The package also provides `VirtualReadinessProfile` and
`VirtualCompletionProfile` for HOS03f. These are pure virtual policies: they
model readiness and queued operation completions without real descriptors,
sockets, host clocks, or OS event APIs. The external fixture verifier reads
the shared `virtual-io-v1/cases.json` corpus and checks both traces plus
restore-with-pending continuation.

The scope and the exact parity claim are recorded in
[HOS03d](../../../specs/HOS03d-go-semantic-simulator.md). This package does
not run a guest ISA or model hardware, host I/O, or Unix syscalls.

Run `BUILD` from this directory to execute the pure package tests, vet, and
the fixture-adjacent conformance verifier. The verifier imports this library,
reads the shared fixture outside the package tree, and checks both profile
traces plus snapshot/restore/replay continuation. A stdout demo is deferred to
a separate program so this reusable package has no host I/O capability.
