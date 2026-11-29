# Book bidi layout compatibility prerequisite

Parent: Books #12206/#13295 and BS01 #12753 full-corpus acceptance.

Real TeX Live2025/dev/bidi25.2.2 reproduces existing main-branch layout debt: the deferred bidi book-class hook resets the preamble's2.8em contents chapter-number box to1.5em; its endtabular definition also emits a literal space after the closing math shift. A minimal real bilingual-package fixture produces one underfull alignment and one3.64635pt overfull paragraph; without bidi the same table is clean. A scratch exact-token correction is clean.

Correct only these known effective definitions after bidi's deferred adaptations. Retain bidi's RTL/direction and footnote behavior: patch its existing chapter-number dimension and remove the trailing table space rather than replacing its whole definitions. Synchronize the tabular-star alias only when its shared end definition was corrected. Apply the correction from the already-shared visual preamble, before any document content. Unaffected package versions and non-bidi tracks must be unchanged. Do not mute warnings, adjust fuzz/badness, increase warning baselines, rewrite lessons, or alter the TeX security settings.

Before implementation add a real production-driver regression using a fresh static book with actual bidi/polyglossia, vendored Arabic font data, three-/four-digit chapter numbers, contents and a small bilingual table. It must produce an actual PDF with the expected text and no overfull/underfull or missing-glyph warnings. The existing native read-policy suite remains effective. On this affected toolchain, record the regression failing before the shared correction and passing after it. Older already-unaffected library versions may need no correction and must still pass.

Rebuild the affected real books and inspect the unchanged warning scanner. Require all23 strict native manifests, the necessary clean Bengali retry after interrupted local output, and hosted final-head checks before BS01 closure. A successful PDF alone is not quality acceptance. The independent native PDF reader #20405 remains separately queued P0.
