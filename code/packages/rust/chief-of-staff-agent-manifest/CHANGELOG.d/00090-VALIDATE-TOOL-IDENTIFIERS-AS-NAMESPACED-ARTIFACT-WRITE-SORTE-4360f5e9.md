- Validate tool identifiers as namespaced (`artifact.write`), sorted, and
  deduplicated, bounded by `MAX_ALLOWED_TOOLS`. A bare namespace is rejected
  because it names no tool and invites prefix matching.
