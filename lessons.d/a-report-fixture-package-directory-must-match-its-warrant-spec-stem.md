---
category: Rust
---

# A report fixture package directory must match its Warrant spec stem

**What went wrong.** The B2 positive fixture wrote a valid writer manifest under a temporary package directory named `b2_positive_subject`, while the manifest and source pinned `code/specs/b2_positive.warrant`. The report consumer derives the expected Warrant path from the package directory basename, so it correctly refused the mismatch. The previously generated artifact was kept intact.

**What fixed it.** Use `b2_positive` consistently for the package directory, Cargo and binding package identity, Warrant module, and spec filename. Write to a fresh artifact root, frame the exact source bytes before constructing the suite, and let the real writer produce the manifest and digests.

**What to do next time.** Check the complete package tree and its directory-derived spec path before running the consumer. Never make an artifact pass by editing writer-produced manifests or copying pins after generation; fix the fixture inputs and regenerate into a separate root.
