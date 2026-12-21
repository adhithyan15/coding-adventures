---
category: Python
---

# Load pinned model identities as data rather than mutating sys modules

The local medical adapter registered a dynamically loaded teacher module with
`sys.modules[name] = module` to satisfy dataclass annotation resolution. The
repository's PY3 policy correctly refused that global interpreter mutation.
Only model identities were needed, not executable module loading. Copy the
exact reviewed pins into a versioned JSON registry, read them into immutable
records, include the registry bytes in the invocation fingerprint, and retain
the source manifest/hash. Historical experiment records keep their old software
pins; replay them with that recorded implementation rather than relabelling
their provenance after this fix.
