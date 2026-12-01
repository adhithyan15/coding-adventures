---
category: Testing & coverage
---

# Deferred package hooks can undo an otherwise correct book preamble layout

The real full-book compile exposed warnings even though the Arabic preamble
already widened contents numbers to2.8em. A tiny native probe printed the
effective definition before and after document start: bidi25.2.2's deferred
class adaptation reset it to1.5em after the preamble finished. Its table-ending
adaptation also included one literal space after the math shift, which made a
minimal English table underfull and then overfull by exactly one word-space.

Inspect the effective post-hook definitions and isolate the native behavior
before blaming generated lesson text or the new security setting. Preserve the
package's direction and footnote logic; patch the known dimension/space tokens
after adaptations instead of replacing whole definitions. A native bilingual
fixture and the unchanged all-book warning gate verify the correction. Do not
hide the warnings or inflate their baseline. Shared preamble load order varies
between tracks, so declare dependencies explicitly and validate actual callers.
