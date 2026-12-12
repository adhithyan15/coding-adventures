---
category: Testing & coverage
---

# Test-only fixture suffixes must participate in the owning package hash

The Mermaid image TypeScript tests read `.mmd` fixture files, and the Rust
bridge tests compile `.mmd` golden inputs with `include_str!`. The language
source-input registry listed `.json` and other test resources but omitted this
suffix in both lanes. The ordinary changed-path selector still chose each
package, but the real Go package hasher returned the identical digest after a
same-length mutation to either `.mmd` input. A warm cache could therefore skip
the test package after its consumed fixture changed.

When adding or changing a test fixture, trace its actual reader to the package
input selector. Prove the fixture-only mutation changes the owning package
hash and that restoring the exact bytes restores the hash; separately prove
the changed path selects the intended package. Then regenerate all projections
from the canonical registry rather than editing digest pins by hand.

