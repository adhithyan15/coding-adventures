---
category: Workspace & package metadata
---

# Validate changelog shard names against their own metadata contract

I compared warrant-grammar's numbered lowercase changelog shard with the root
CHANGELOG.d contract, which requires uppercase names and a digest. The package
has its own CHANGELOG.d/_meta.md with a different valid format; the proposed
rename was unnecessary. The attempted root-relative lookup failed before any
tracked file changed.

Read the metadata beside the actual shard before diagnosing a naming failure.
A repository can have distinct root and package formats. Check the full path
from git diff before changing it; a shortened diff display is not that path.
