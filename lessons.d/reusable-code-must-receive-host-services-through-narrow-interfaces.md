---
category: Repo policy / workflow reminders
---

# Reusable code must receive host services through narrow interfaces

A library that opens a host file while parsing a specification couples its
core behavior to that filesystem, path syntax, runtime and access policy.
That also makes a future in-memory, archive, virtual filesystem or remote
file-like backend require changes inside the library.

### Dependency injection is the repository default

Inject services and replaceable collaborators through explicit constructor
or function parameters. Write the narrow interface the consumer actually
needs, using the language's interfaces, traits, protocols or function types.
Do not pass a general service container just to obtain one dependency, and
do not construct concrete service backends inside reusable code. Assemble
implementations at the application boundary. Global service locators and
implicit singleton backends conceal both dependencies and authority.

### Rule

Reusable core code must not import or call host filesystem/File APIs directly.
The same rule applies to networking, clocks, randomness, environment variables,
standard streams, process execution and platform FFI. The source of the
restricted interface is `required_capabilities.json`: declare what the
library needs, generate only the corresponding interfaces, traits or
protocols, and write the library against that generated surface. The consumer
explicitly links or injects an implementation when constructing the library
or builder. Direct host calls belong in that selected adapter; the core must
not silently fall back to host access when an adapter is absent.

### Manifest to interface to consumer binding

```text
required_capabilities.json -> generated restricted interface -> library code
consumer selects a scoped native, in-memory or virtual backend -> explicit binding
```

The manifest declares what a library accepts, not a grant it can mint for
itself. A read-only declaration must not produce write, delete, process or
network methods, nor an unrestricted host object that exposes them. The
consumer supplies authority within the declared scope and may narrow it
further. Missing required bindings fail before use; importing the core or
constructing a pure parser must not initialize a native adapter.

### Grants are local to the binding and limited to what is needed

Declaring `fs:read` is not a global permission to read the filesystem. If a
loader needs one configuration file, declare that exact target and give that
loader a read-only capability for that file. Do not substitute its parent
directory, sibling files, a wildcard, a read/write handle, or the consumer's
unrestricted filesystem service. Each instance receives its own explicit
binding; granting one loader access must not enable unrelated instances.

The effective grant is limited by the declared requirement, the consumer's
authorized grant and the narrower binding it passes. An overbroad provider
must be attenuated or rejected before delegation, not trusted merely because
it implements the interface. Validate targets before backend calls, and use
the race-safe resource handles and attenuation rules of VER00 §8.6.4 rather
than a string prefix check. A core contract must not leak a native handle
that lets a caller recover broader authority.

For scopeable resources, broad targets and wildcards require demonstrated
functional need and explicit review. Categories whose schema requires `*`,
such as time, do not grant access to other categories or create an ambient
service. Declaring access never creates a process-global permission toggle.

Contract and adapter tests must exercise the permitted operation on the
exact resource and reject sibling/parent resources, writes through a read-only
binding, and attempted scope widening. Include independent instances with
different grants to detect leaked global state. Filesystem adapters must also
test traversal, symlink and path-replacement escapes under the enforcement
they claim; an interface-only test is not evidence of OS confinement.

This is the existing object-capability design in
[VER00 §8.6.1–§8.6.4](../code/specs/VER00-verified-shipping-program.md).
Follow its requirements for attenuated handles, sealed construction and no
ambient grants. TypeScript structural typing or a constructible witness token
does not establish authority. Keep the independent analysis and runtime gates.

Generation must be deterministic and checked for drift against the manifest
and versioned operation contracts. Unsupported operations fail explicitly;
do not emit a broader fallback. Reuse existing schema and taxonomy rather
than inventing unreviewed manifest fields. Where a lane lacks consumer-bound
generation, record the gap and use a narrow injected interface as a temporary
bridge, without claiming generation or confinement is implemented.

Reuse an existing suitable interface before inventing another. Request only
the operations needed: a specification loader may need a byte reader, not
an unrestricted filesystem object. For example, expose `parseSpec(bytes)`
and, where needed, `loadSpec(resourceId, reader)`; a host adapter can translate
a resource identifier to a permitted native path. An in-memory implementation
must be usable without importing that host adapter or initializing host I/O.

At the time of this rule, the [Rust generator](../code/packages/rust/ca-capability-analyzer/src/generator.rs)
emits witness tokens (see also [VER23a §2.2](../code/specs/VER23a-rust-effect-modules.md)),
while [Go's cage generator](../code/programs/go/capability-cage-generator/main.go)
emits concrete host wrappers. Neither is evidence
that the consumer-bound interface design above is complete across languages.
[Issue #21007](https://github.com/adhithyan15/coding-adventures/issues/21007)
tracks the first TypeScript CLI Builder generation and binding increment.

### The manifest also drives static analysis and defense in depth

`required_capabilities.json` is a shared contract for generation, analysis and
runtime policy. Generating an interface does not establish that the code
actually uses it. Independently inspect implementations, adapters and the
dependency closure for undeclared effects, targets outside the declared scope,
direct host-API calls that bypass the required interface, and unsupported or
unresolved constructs. Declaring file access does not excuse a direct host
call inside reusable core code. Report what was analyzed; missing coverage
or unresolved effects must not become a clean-pass label.

Apply increasingly stringent checks as code moves toward a qualified artifact:

| Layer | What it checks | Limit to record |
| --- | --- | --- |
| Generated narrow interfaces and injected grants | The intended API surface and exact resources a consumer delegates | A type or wrapper can be bypassed; it is not kernel confinement |
| Independent static analysis | Detected code effects against declared operations/targets, plus host-API escape rules | Front-end, dynamic dispatch, native code, configuration and dependency coverage |
| Normal, hostile, property and recorded-fuzz tests | Behavior, scope boundaries, invariants and known adversarial cases | Exercised inputs and budgets do not cover every possible behavior |
| Locked-container enforcement and independent observation | Actual allowed/denied attempts against the manifest and narrower binding | Runtime/kernel/baseline assumptions and exercised paths |
| Artifact and release checks | Exact validated sources and bytes, dependency closure and authorized publishing | Toolchain, signer, registry and consumer trust assumptions |

Assume every layer can be individually defeated or misconfigured. Their
combination should require more independent bypasses and create more
reviewable evidence. Test the checks themselves with harmless negative
controls; a disabled analyzer or non-live sandbox must not report success.
Compare declared, statically detected and runtime-observed effects, including
attempts that code catches or hides after denial. A mismatch is evidence to
investigate, not a reason to widen the declaration automatically.

Treat changes to the manifest, analyzer policy, generated adapter or gate
configuration as security-sensitive review events. Keep the scope and bypass
limits visible. This is the friction-engineering intent of
[Spec 13](../code/specs/13-capability-security.md) and the layered assurance
model in [VER00 §8](../code/specs/VER00-verified-shipping-program.md).

### Portable interface checks

- Describe resources and byte/stream operations without requiring native
  paths, file descriptors or host SDK objects in the core contract. Host
  adapters may expose those platform details through their own explicit APIs.
- Specify relevant encoding, EOF, partial-read, error and resource-lifetime
  behavior. Require seeking, writing or directory access only when the caller
  actually needs it; backends must report unsupported operations explicitly.
- Exercise core behavior with in-memory implementations and recording or
  denying fakes that detect unexpected operations. Test host adapters
  separately, including errors and access restrictions, and use the same
  contract tests for alternative backends where applicable.
- Scope real adapters to the resources and operations the caller authorizes.
  Record their actual authority in `required_capabilities.json`, including
  transitive adapter use. An interface does not make file access pure, enforce
  a sandbox, or prove runtime capability conformance; those require the
  separate validation gates.

Apply this to new and changed host interactions. Migrate existing direct
callers incrementally when working on them; this rule does not claim that
existing packages already meet it.

The mandatory repository rule lives in [CLAUDE.md](../CLAUDE.md), which
[AGENTS.md](../AGENTS.md) requires every coding agent to follow.
