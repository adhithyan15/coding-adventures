---
category: Rust
---

# A report fixture package directory must match its Warrant spec stem

**What went wrong.** The B2 positive fixture wrote a valid writer manifest under a temporary package directory named `b2_positive_subject`, while the manifest and source pinned `code/specs/b2_positive.warrant`. The report consumer derives the expected Warrant path from the package directory basename, so it correctly refused the mismatch. The previously generated artifact was kept intact.

**What else blocked the consumer.** The copied assurance profile used the Rust module spelling `b2_positive` as its name, although profile labels accept only lowercase ASCII letters, digits, and hyphens. It also excluded CWE-407 as bounded even though the fixture Warrant has no declared `steps` bounds. The consumer correctly rejected both claims.

The report also needs a source-derived subject claim and passing exhaustive/property/fuzz evidence for each operation. For these all-public operations without cost obligations, the only valid proof row is a real P047 refusal-only `source-equivalence` record with a current frontend-refusal note, `not-live`, no certificate, and no claimed source equivalence. E0 needs the actual capability analyzer's generated module and certificate; `--allow-unverified` does not waive E0.

**What fixed it.** Use `b2_positive` consistently for the package directory, Cargo and binding package identity, Warrant module, and spec filename. Give the separate profile label the valid slug `b2-positive`, and declare CWE-407 applicable because the Warrant operations have no step bounds; the report derives only the unapproved missing-bound dispositions. Add true subject claims with passing generated operation suites, record only the actual bounded source-probe refusals as P047 not-live rows, and generate/verify the capability certificate with the analyzer. Write to a fresh artifact root, prepare all source/spec/binding inputs before suite construction, and let the real writer produce the test manifest and pins.

**What to do next time.** Check the package-directory-derived spec path and every profile field against the consumer contract before generating an artifact. Never make an artifact pass by editing writer-produced manifests or copying pins after generation; fix fixture inputs and regenerate into a separate root.
