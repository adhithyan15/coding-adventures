---
category: Repo policy / workflow reminders
---

# Reusable code must receive host services through narrow interfaces

A library that opens a host file while parsing a specification couples its
core behavior to that filesystem, path syntax, runtime and access policy.
That also makes a future in-memory, archive, virtual filesystem or remote
file-like backend require changes inside the library.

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

### Portable contracts and verification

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
