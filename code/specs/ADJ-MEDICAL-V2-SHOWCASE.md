# Saved-reader end-to-end showcase

Demonstrate the completed v2 reader through real local inference, deterministic
ADJ construction, CPU rule execution, follow-up questions, a supplied typed
answer, immutable rule revision and cold replay. Do not change trained weights,
clinical rules or prior experiment artifacts. Add no dependencies or installers.

Use the hash-verified frozen runtime/reader from the existing replay archive and
the clinical assets from the complete training kit, plus the exact existing
Linux native binaries. Work in a fresh private directory. A fresh rerun on a
different native build creates a new case epoch; saved replay remains hash-bound.

Run three previously exposed synthetic controls: metadata family/history scope,
bacteremia with an explicitly supplied research profile, and the correlated
meningitis findings under the baseline rulebook. Add a supplied answer to a
CPU-generated bacteremia question and revise the baseline rulebook to the
existing dependency-corrected version, with zero new neural calls for either.
Retain all outputs, including any failures. Supplemental uncertainty/query
examples may show actual saved development predictions but must be labeled as
recorded controls rather than fresh inference or independent clinical accuracy.

Publish a readable walkthrough and a dependency-free HTML presentation of the
actual saved execution, including exact byte spans, raw/grounded frames, emitted
ADJ, question origins, supplied inputs, rule identities and replay evidence.
The HTML is a recorded execution viewer, not a live medical diagnostic service.
Escape source content and avoid external assets or network calls. Validate its
single route at mobile and desktop widths, keyboard expansion and light/dark
themes using existing local browser tooling. Offer the preview without opening
it for the user automatically.

Keep complete executable evidence in a downloadable archive with producer/input
hashes and rerun commands. Clearly disclose synthetic controls, unreviewed rules,
uncalibrated scores, illustrative treatment constraints, model-call counts and
the distinction between audit reproducibility and medical correctness.

## Hybrid archive publication

This specification describes the historical showcase captured in the immutable
Hugging Face evidence release, not a new deployed web consumer. Its original
HTML, frozen Python runtime, reader weights and standalone-download receipts
remain inside the archive. Compiled ADJ executables and standalone download
ZIPs are preserved separately in the original research workspace, not packaged
in this archive; verify their recorded identities before historical replay. Current
publication metadata is in `data/medical-shorthand/EVIDENCE_RELEASE.md`.
