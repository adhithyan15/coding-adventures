# VER35q — Caller-pinned validator support snapshot

**Work item:** [#21216](https://github.com/adhithyan15/coding-adventures/issues/21216).
**Parent:** #21161/#21172/#21189, VER35n/o/p. This snapshot grants no authority.

Reuse the existing runtime-conformance harness/policy for installed validation.
Before guest linking, capture an exact caller-pinned prebuilt support asset set
as immutable bytes. Expected pins are trusted application policy, never package
data or a candidate build's own success assertion. Source/compiler/runtime
authenticity and dependency completeness are not established by this capture.

The bounded strict JSON pin record has exactly schema
ver35-validator-support-pins-v1, target x86_64-unknown-linux-gnu, rust_version
1.100.0, artifact_root, harness_sha256 and libraries. Artifact root is a trusted
absolute directory. Libraries is an exact 28-role map observed in the trusted
support build, including transitive inputs: memchr, aho_corasick, regex_syntax,
serde_core, regex_automata, zmij, graph, itoa, directed_graph, regex,
coding_adventures_bounded_json, serde_json, state_machine, read_write_separation,
url_parser, grammar_tools, coding_adventures_zeroize, lexer,
coding_adventures_sha256, parser, coding_adventures_json_lexer, libc,
coding_adventures_json_parser, coding_adventures_json_value, capability_cage,
operation_primitives, capability_os_sandbox and capability_runtime_conformance.
Each value has only path (canonical root-relative Cargo artifact path) and
sha256 (lowercase 64 hex). Reject duplicate/unknown fields, nonfinite values,
wrong types/profiles/roles and malformed or traversal paths.

Require each library basename to match its role and a 16-hex Cargo artifact
suffix as libROLE-HASH.rlib. Read without following symlinks or accepting
hardlinks/special/unstable files. Verify expected SHA-256 and only a minimal
nonempty ar-format premise; do not load or decode Rust/native metadata on the
host. Bound pin bytes64KiB, library bytes64MiB each/128MiB combined, relative
paths1024 bytes/16 components, and harness source256KiB. Capture the fixed
trusted tool checkout's wasm-leb128 runtime_capability.rs, not an override
source path, and verify its caller-pinned hash.
The observed prebuilt set is about123MiB; the bound is a ceiling, not a claim
of minimality. Shared-cache hardlinks are not admitted: the trusted application
may prepare private exclusive copies and pin those actual bytes. Do not relax
the untrusted-file reader's alias policy or claim this preparation proves source
origins. A changed dependency set requires a new reviewed profile.

Return frozen byte-bearing assets and a canonical path-free catalog of profile,
role, staging basename, digest and length, including harness identity. The
catalog identity covers its canonical exact bytes; changing any semantic asset
or profile changes it, while moving the host build root does not. CLI output
contains metadata only, not source paths/raw assets or a restorable digest-only
cache claim. In-process consumers retain actual bytes. Capture never runs
Cargo, a candidate source/object, native metadata tool or produced executable.

A separate caller-trusted support build may prepare these inputs without any
candidate dependency, and need not execute its produced test program. Its
metadata/source/cache origins remain preconditions; do not turn declared source
IDs into proof of executed bytecode or source-to-binary correctness. Linking
must use the package output in a distinct role and staged read-only inputs.
Future durable storage uses CAS02; executor integration follows KILN07 where
qualified. No new release-specific CAS/backend is introduced here.

Tests use harmless inert ar data and pinned files for strict profile/set/schema,
digest/path/link/budget refusal, immutable capture and path-independent catalog
identity. Exercise the known local support set separately. Independent security
review before push. Eligibility stays not-evaluated and source binding remains
not-established. F13 is unavailable. No authenticated receipt, host candidate
linking, registry publication or key/account operation.
