### Fixed release artifact bounds and byte identity

- Harden the shared VER31 artifact reader under VER35c: no-follow host reads, one-open compressed digest/length, explicit roots, canonical paths and complete tar/gzip framing. Refuse duplicate/conflicting paths, links/special entries, unsupported metadata and observed file changes without extracting or executing.
- Bound compressed/expanded/payload/header resources, extension bodies, inferred path metadata and read operations. Keep license/report/ASSURANCE, manifest, review and authorization checks intact. Add local refusal controls and register them through the portfolio shard. Tracked in #21178; no publication authority is granted.
