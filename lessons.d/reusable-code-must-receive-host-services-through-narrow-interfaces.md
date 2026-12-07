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
standard streams, process execution and platform FFI. Put those calls in
explicit platform adapters and supply them through interfaces, traits,
protocols or function parameters appropriate to the language. The application
boundary selects and wires the adapter; the core must not silently fall back
to host access when an adapter is absent.

Reuse an existing suitable interface before inventing another. Request only
the operations needed: a specification loader may need a byte reader, not
an unrestricted filesystem object. For example, expose `parseSpec(bytes)`
and, where needed, `loadSpec(resourceId, reader)`; a host adapter can translate
a resource identifier to a permitted native path. An in-memory implementation
must be usable without importing that host adapter or initializing host I/O.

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
