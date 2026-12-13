# Check metadata resource limits before descriptor serialization

category: Testing & coverage

A bounded output parser does not bound a builder that serializes arbitrarily
large input strings before applying that parser. NN59's first offline descriptor
builder reached JSON serialization for oversized metadata and a lone surrogate.
Three actual failing public-helper controls retained this allocation-boundary
defect before repair. Check exact text types, character/UTF-8 caps and lexical
URL bounds before serialization or hashing payloads. Keep independent output
caps too. Recording a patched serializer call provides a deterministic boundary
oracle; elapsed time or successful rejection after allocation does not establish
that input validation happened first. This is bounded interface evidence, not
proof of class-wide resource safety or a sandbox.
