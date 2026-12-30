---
category: Python
---

# Source metadata pins can be a subset of derived record provenance

The first real-text importer compared the full per-record provenance object to
the corpus statistics' attribution map. The pinned corpus was valid, but the
statistics map contained only search metadata: DOI, title, journal, publication
date and publication type. Each record also carried XML hashes, licence text
and canonicalization details, so whole-object equality incorrectly rejected it.

Inspect the upstream contract before comparing objects. Verify every field the
source map actually pins, retain derived fields separately, and keep the entire
source file hash locked. Tests should cover both a valid subset map and a
changed field within that map. A subset comparison is appropriate only for a
declared subset; it must not become a generic permission to ignore provenance.
