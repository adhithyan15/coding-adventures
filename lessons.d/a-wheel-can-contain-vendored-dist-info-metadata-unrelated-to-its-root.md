---
category: Supply chain & CI pinning
---

# A wheel can contain vendored dist-info metadata unrelated to its root distribution

The first numerical dependency proposal stopped at setuptools because it treated
any nested `.dist-info/METADATA` as that wheel's own identity. Setuptools also
bundles metadata for vendored libraries. The identity check correctly refused
the mismatch; no final proposal was published and training was unaffected.

Validate the root distribution using only `<root>.dist-info/METADATA` at the
wheel root. Retain bounded licence candidates for vendored components separately
rather than misidentifying them as another installed root dependency. Preserve
the stopped producer/output and use a fresh versioned proposal root for retry.
