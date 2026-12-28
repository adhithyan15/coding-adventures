# Historical research evidence on Hugging Face

The bulk artifacts from [PR #22124](https://github.com/adhithyan15/coding-adventures/pull/22124)
are published at the immutable dataset revision
[`7acc4845ec37b6572f63a08d46add9c660e16250`](https://huggingface.co/datasets/adhithyan15/medical-byte-reader-evidence/tree/7acc4845ec37b6572f63a08d46add9c660e16250).
Current source, small fixtures and the technical report stay in Git. This avoids
a 200,000-line generated-data PR while preserving the original research record.

[The registry](EVIDENCE_RELEASE.json) is the release pin;
[the receipt](EVIDENCE_VERIFICATION.json) records a complete public download and
verification against the independently retained original files. The original
Git branch remains provenance, not a dependency that must merge wholesale.

## Archive

Download [medical-byte-reader-evidence-v1.zip](https://huggingface.co/datasets/adhithyan15/medical-byte-reader-evidence/resolve/7acc4845ec37b6572f63a08d46add9c660e16250/medical-byte-reader-evidence-v1.zip)
from this pinned revision. Its exact length is **59,035,632 bytes** and its SHA256 is
`a83c14386aeba9fd744b654afe3eca1e3a9c07d1c5e2586882f1cce55a3855c7`.
The adjacent hosted `.sha256` file and dataset card also match the prepared release.

This ZIP contains 5,527 physical payload files plus four physical manifests and
an internal README (5,532 members). Every path, length, SHA256 and original Git
blob identity was checked. Original logical inventories describe **5,848 files**;
**334 runtime members** are preserved in nested `runtime-snapshot.zip` files.
These counts intentionally describe different storage views.

| Epoch | Physical files | Logical inventory entries | Archived runtime members |
| --- | ---: | ---: | ---: |
| source-million-v1 | 1,383 | 1,454 | 74 |
| full-million-curriculum-v1 | 1,541 | 1,620 | 82 |
| layout-repair-v2 | 1,889 | 1,975 | 89 |
| showcase-v2 | 714 | 799 | 89 |

Inside the archive, `manifests/<epoch>.json` binds files under
`evidence/<epoch>/`. Original inventories, metadata, weights, recorded predictions, binary identity
receipts, standalone-download receipts and license notices remain byte-exact.
The compiled ADJ executables and original standalone download ZIPs themselves
were not Git payloads and are not inside this archive. They remain preserved in
the original research workspace; obtain them separately and verify the recorded
hashes before runtime replay. Frozen Python runtime sources are included.
No in-progress BERT or Pool of Experts experiment is included. This publication
does not replace the separately published tiny v2 model.

## Explicit local use

Verify the archive length and digest before opening it. The standard-library
`hashlib.sha256` function or a platform SHA256 utility can perform that check;
compare with the registry, rather than trusting an unpinned branch URL. Use a
fresh destination for any manual extraction and retain the manifest structure.
Acquisition and materialization are user-initiated local work, never implicit CI
setup. The separate storage-tooling PR #23798 verifies original logical payloads
and restores captured runtime members without importing or executing them.
Historical commands that expect `medical-shorthand/evidence/<epoch>` require
explicit materialization; this metadata PR alone does not restore those paths.

## Interpretation

These are synthetic research notes and exposed demonstration controls, not
patient data or clinical validation. Raw regressions, observed/exposed-test
limitations, boundary errors, privacy/cost limits and clinician review remain
part of the record. Replay proves recorded computation, not medical truth.
Historical showcase HTML is available within the captured epoch; it is not a
new active product route or a claim of newly qualified browser deployment.
Captured runtime sources and binary identities are evidence, not instructions
to execute untrusted software.
Licenses vary by payload; retained notices are authoritative and this migration
does not relicense third-party material.

The author's eight-page report and superseded seven-page hashes remain in its
separate Git report PR. Zenodo DOI `10.5281/zenodo.25544473` is author-recorded;
the remote deposit bytes were not independently verified here (API returned 403).

## Small audit evidence retained in Git

The original `evidence/local-numerical-boundary-v1/` records and
`evidence/showcase-v2-archive-replay.json` are small audit evidence retained here,
outside the four bulk epochs. Their bytes are unchanged, and the original
medical/root historical changelog entries are retained with unique new ranks.
[The split map](EVIDENCE_SPLIT_MAP.json) records path renames explicitly. Historical
logs describe their own run, not the current split's CI or new qualification.
