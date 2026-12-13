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

Apply the same order to container cardinality. Independent review found that
copying every supplied key into a set before checking exactly ten keys allocated
about 8.39 MB for a caller-preallocated 200,000-key map. Two public-API regressions
then measured about 2.10 MB for 50,000 keys against a coarse 262,144-byte helper-only
budget. Check exact dict type and length before input-sized copies or iteration.
Exclude caller allocation from the probe; do not claim timing, total process
memory or allocator/platform independence from this bounded observation.
