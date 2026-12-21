### [Added] Passive native loader projection

- Add a bounded data-only ELF64 glibc executable projection for expected Linux x86_64/aarch64 profiles. Bind dependency strings to actual LOAD mappings and reject ambiguous header/pages, unsupported loader directives, flags and malformed sonames.
- Preserve exact binary identity without loading or executing it. Runtime dependency authentication, immutable staging, capability qualification and owner authorization remain required; no F13 pass is added.

Standalone prerequisite delivery #21993 retains the production projection and
adds CI-S16-compatible direct closed-argument/frozen-result controls plus real
64MiB file and512-entry dynamic-table boundaries and+1. The raw section inventory
#21405 depends on this reader; it is distinct from the merged loader journal.
No parser/backend knob, policy allowance or runtime confinement claim is added.
