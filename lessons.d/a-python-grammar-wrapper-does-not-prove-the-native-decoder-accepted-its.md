---
category: Native extensions & FFI
---

# A Python grammar wrapper does not prove the native decoder accepted its schema

The local rulebook authoring schema produced a truthy Python LlamaGrammar wrapper,
but the native decoder later rejected a regex escape during initialization and
the process exited 139 before returning a completion. The request and original
failed draft were retained; no rulebook was installed. A wrapper object alone
was insufficient evidence that the native grammar was usable.

Use declared finite predicate/argument vocabularies where possible, keep the
independent typed compiler as the acceptance boundary, and exercise the real
native decoding path. Avoid relying on unsupported regex-to-grammar conversions.
Disable core dumps in the local author CLI so native faults do not write model
or source memory to an uncontrolled crash artifact. Record a driver failure as
such; never manufacture a returned model completion.
