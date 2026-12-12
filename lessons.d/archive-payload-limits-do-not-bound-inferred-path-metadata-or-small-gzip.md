---
category: Security boundaries
---

# Archive payload limits do not bound inferred path metadata or small gzip reads

While hardening VER31 artifact inspection for VER35, the first local reader
bounded payloads and expanded tar bytes but inferred every ancestor of every
member into a directory index. Many deep paths can multiply retained metadata
far beyond their input size. Separately, gzip filename/comment fields and many
empty gzip segments can consume excessive tiny read operations while delivering
little output.

Bound each resource where it is spent: path depth, unique explicit/inferred
nodes and their key bytes, plus read operations at both compressed and expanded
layers. Use one path index with explicit file/directory/implicit-directory
states instead of retaining ancestors in several structures. VER35c records
the reviewed limits and tests them with small lowered-budget controls; no
memory-exhaustion fixture is needed to verify a refusal.
