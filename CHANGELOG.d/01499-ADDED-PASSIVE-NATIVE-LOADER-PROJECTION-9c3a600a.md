### [Added] Passive native loader projection

- Add a bounded data-only ELF64 glibc executable projection for expected Linux x86_64/aarch64 profiles. Bind dependency strings to actual LOAD mappings and reject ambiguous header/pages, unsupported loader directives, flags and malformed sonames.
- Preserve exact binary identity without loading or executing it. Runtime dependency authentication, immutable staging, capability qualification and owner authorization remain required; no F13 pass is added.
