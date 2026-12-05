# Human Languages

A personal, etymology-driven curriculum for learning spoken languages,
delivered two ways from the same content: a LaTeX **book** per language
(meant for free publication, CC BY-SA 4.0) and ~5-minute **units** meant to
be consumed by ear during a daily car commute. Framework and rationale live
in [`HL00`](../../specs/HL00-human-language-curriculum-framework.md) — read
that first. The migration to an ordered shared spine, strict sub-five-minute
lessons, Persian and Urdu extensions, and a single book/app/practice content
pipeline is specified in
[`HL04`](../../specs/HL04-shared-spine-and-content-pipeline.md). The move to
chapter-sized deployable capability — every chapter promising something the reader can
use immediately — is specified in
[`HL05`](../../specs/HL05-chapter-capability-and-step-by-step-shape.md), with the
book's visual system and inline script-writing figures in
[`HL06`](../../specs/HL06-visual-system.md) and the spine's growth through B1 in
[`HL07`](../../specs/HL07-spine-expansion-to-b1.md).
[`HL08`](../../specs/HL08-modality-gentle-ramp-and-the-drivable-course.md) marks which
chapters need eyes or a pen and which can be learned entirely by ear, and defines the
narration export a voice assistant reads aloud on a commute.
[`HL11`](../../specs/HL11-drizzled-script-ramp.md) covers the ramp none of the
others can express — the one climbed by a reader who does not already know the
alphabet: the book stays useful from page 1 while the script drizzles in one letter
at a time behind it, and no lesson may ask the reader to decode a glyph it has not
taught.
[`HL12`](../../specs/HL12-indic-pre-a1-to-c2.md) carries those six Indic tracks the
rest of the way, pre-A1 to C2, and turns on the observation that decoding and
meaning are two different ramps: the script one is finite and *ends*, the meaning
one is the whole climb. A lesson may sit at the frontier of one or the other,
never both, because a reader who fails a lesson that is new in both cannot tell
which one they failed. [`HL13`](../../specs/HL13-spine-layout-and-replication.md) sets the method for
everything above: the spine is laid out in **Spanish**, the script addendum in
**Tamil**, and both are then replicated across every language — because six
tracks in lockstep means every design mistake is made six times before anyone
finds it. This page is just an index.

Every track shares the same shape:

```text
<language>/
  README.md                  what this track is, how to use it, current progress
  CHANGELOG.d/               append-only per-chapter release-note owners
  CHANGELOG.md               ignored local view rendered from CHANGELOG.d when needed
  curriculum.d/              ordered shared-spine path + extensions, sharded by entry
  curriculum-membership.d/   one direct path/extension membership owner per lesson
  chapters.d/                authored chapter can-dos and payoffs, one file per chapter
  roadmap.md                  themed-chapter skeleton
  session-map.md              how lessons compose into commute sessions + review schedule
  pronunciation-reference.md   the sounds, to look up on demand (never a gate)
  lessons/*.md                 deep one-word practice lessons (slug-named)
  book/                        authored LaTeX fragments + chapters; book.tex is projected on demand
```

For every track, add one ranked fragment to `CHANGELOG.d/`; never edit or
commit the rendered `CHANGELOG.md`. The document-shard check rejects missing,
malformed, linked, case-fold-colliding, or resurrected owners. Spanish also
keeps 52 preserved historical implementation reports in `change-notes.d/`;
those are not release-note shards and new changelog entries do not go there.

The machine-readable layer alongside the tracks is:

```text
core/languages.json             complete active-language registry and default mix order
core/spine.d/*.json             ordered, language-independent can-do spine: one file per node
core/book-generation.d/*/*.json chapter, backmatter, and script-set book declarations
core/sound-tags.d/<language>.json authored pronunciation vocabulary, one owner per language
core/reading-reach-floor.d/<language>--<level>.json reading-reach ratchet, one owner per task shape
core/exam-inventory-{hindi,malayalam,marathi,sanskrit}-a1.d/*.json A1 metadata + one owner per exam point
core/latex-warning-baseline.json  per-track LaTeX warning debt the book gate holds the line on
core/lesson-modality/<language>.d/*.json generated voice/sight/pen, one owner per lesson
core/generated-book-hashes/<language>.d/ generated book hashes, one JSON owner per chapter
core/generated-narration-hashes/<language>.d/ generated narration hashes, one JSON owner per chapter
core/figure-generation.json     configured canonical-data SVG figures and safe book targets
core/generated-figure-hashes.d/ generated: per-track figure source/SVG drift fingerprints
concepts/taxonomy.json          cross-language semantic join keys
data/scripts/*.json             writing-system inventories and teaching metadata
```

Gentle-ramp metrics and findings are derived on demand from canonical lessons,
curricula, chapter policy, and chapter ledgers. There is no tracked generated
snapshot to refresh. `check:gentle-snapshots` now proves the retired path remains
absent and exercises the complete derivation; a resurrected aggregate or owner
tree fails. See [`HL38`](../../specs/HL38-retired-gentle-ramp-snapshots.md).

Exam-inventory regression evidence is language-owned too. Generic parser and
security behavior stays in the data package's `tests/exam-inventory.test.ts`;
coverage pins, exact unmapped-point queues, and source-specific assertions live
under `tests/exam-inventories/<language>.test.ts` or a track's older independent
`tests/exam-inventory-<language>.test.ts`. Adding one track's lesson or probe must
not edit a corpus-wide exam test.

The Hindi, Malayalam, Marathi, and Sanskrit A1 inventories are point-owned as well. Each `_meta.json` holds the
stable source/scope contract plus the ordered point-id completeness manifest;
each `NNNN-<point-id>.json` owns exactly one full point. The loader reconstructs
the unchanged public inventory, rejects missing/extra/reordered/noncanonical
owners and aggregate resurrection, and lets independent chapter agents update
different probes or notes without meeting in a language-wide file. See
[`HL37`](../../specs/HL37-sharded-exam-inventory-point-ownership.md).

The two generated-hash families use stable four-digit chapter owners rather
than per-language arrays: `_meta.json` carries document-wide fields and
`NNNN.json` carries exactly one chapter. There is no tracked language or corpus
aggregate. This lets independent agents regenerate different chapters of the
same language without sharing a manifest; `check:books` and `check:narration`
still fold and verify the complete corpus in memory. See
[`HL29`](../../specs/HL29-sharded-generated-chapter-hash-ownership.md).

The authored book-generation manifest uses the same stable chapter identity.
`targets.d/<language>-<NNNN>.json` and
`handwritten.d/<language>-<NNNN>.json` own one chapter declaration each;
backmatter kinds and ordered script sets have their own section directories.
Only `_meta.json` is shared, and it holds just the schema version and source URL.
The former per-language files and flat manifest are forbidden. Exact gates tie
targets to generated book hashes and tie all declared chapters to narration
hashes, chapter capabilities, and the active registry. See
[`HL30`](../../specs/HL30-sharded-book-generation-ownership.md).

### Sharded ledgers: `X.d/` (HL21)

A ledger that many people append to at once is a ledger that everybody conflicts
on. So the shared spine is stored as a DIRECTORY, one file per node:

```text
core/spine.d/_meta.json                    version, stages, strands
core/spine.d/0010-SPINE-MEET-GREET.json    one node
core/spine.d/0020-SPINE-COURTESY-THANK.json
```

Two people adding two nodes now write two different filenames, and git merges
them without noticing there was ever a question. The loader reads `X.d/` when it
exists and falls back to `X.json` when it does not, so ledgers migrate one at a
time.

The ordinal prefix is what makes sorted filename order reproduce AUTHORED order —
the spine is a ladder from pre-A1 to C2 and is not alphabetical. Ordinals are
spaced by ten so a node can be inserted as `0015` without renaming its
neighbours, which would be its own merge conflict.

`core/spine.json` no longer exists. Language Ladder's Vite plugin folds the
canonical shards into a virtual browser module at build time, with a key table
bounded by tracks rather than authored elements. The same is true for every
track's `curriculum.d/` and `chapters.d/`. Validate the shard-only corpus with:

```sh
npm run check:shards    # rebuilds in memory; fails if an aggregate returns
```

Edit only the owning shard. A resurrected monolith is ignored by readers and
therefore fails CI. The checker proves exact logical-owner completeness for the
shared spine and all 23 chapter and curriculum ledgers from independent
cross-ledger identities, rather than deriving expectations from whichever
owners survived. Stable-id owners may use an intermediate ordinal such as
`0015` without renaming neighbours. The four intentionally incomplete script
inventories have independent per-glyph declarations and per-owner static
evidence. Exact two-way identity checks catch missing, unexpected, duplicate,
or mismatched owners without a shared expected list or whole-inventory digest.

The closed lesson `sounds:` vocabulary is also shard-only. `_meta.json` owns
the stable registry version, while `core/sound-tags.d/<language>.json` owns one
track's sorted tags and repeats the language identity inside the record. The
loader requires the exact filename set from `core/languages.json` before it
opens owner bytes, so deleting a language owner cannot silently shrink the
vocabulary. There is no `core/sound-tags.json` compatibility aggregate.

Reading-reach floors are shard-only too. Every registered task-shape inventory
has one self-binding `core/reading-reach-floor.d/<language>--<level>.json`
owner, including an explicit zero owner before the first passage reaches an exam
part. The loader proves that owner set against task-shape identities before it
opens any owner bytes, folds only positive floors into the historical public
ratchet, and rejects a resurrected `core/reading-reach-floor.json` aggregate.
Raising one track/rung therefore never edits another track's policy owner.

Generated Class-B figures live beside the book that consumes them under
`<language>/book/figures/`. The data package renders them from canonical lesson
claims, Language Ladder bundles the same SVG, and the unified books job verifies the
hash manifest before converting SVG to PDF for XeLaTeX. Run `npm run
generate:figures` or `npm run check:figures` in
`code/packages/typescript/human-language-data`; authored image paths are restricted
to relative `figures/*` targets and cannot escape a track.

Every registered track has one `curriculum.d/`. Its ordered path can revisit a
shared spine node, attaches required/supporting/reference extensions before,
inline with, or after a local segment, and explicitly records canonical concepts
that the track omits or deliberately teaches elsewhere. The data-package gate
proves that every registered map covers its schema-v2 and canonical lessons without
jumping over a prerequisite. Books and the app still read the lesson Markdown;
the map is the shared scheduling contract, not a second copy of the content.

The path and extension shards define those nodes but do not repeat lesson ids.
`curriculum-membership.d/<lesson-id>.json` owns one lesson's path, stable order,
and zero or more attached extension edges. Its exact owner set is derived from
the track's lesson filenames, so deleting or adding either side alone fails.
Loaders reconstruct the historical `path[*].lessons` and
`extensions[*].lessons` arrays byte-for-byte in memory. Ordinary lesson work
therefore never appends to a shared curriculum array. See
[`HL40`](../../specs/HL40-direct-curriculum-lesson-membership.md).

The unified publication job also emits `curriculum-gaps.json` and
`curriculum-gaps.txt` beside the books. They record the effective duration budget
for every over-limit lesson, prerequisite omissions, lesson-to-book chapter
coverage, and each track's schema-migration status. Existing migration debt is
reported rather than hidden or treated as a new regression.

The same job also scans every compiled `book.log` and emits `latex-warnings.json`
beside the books. Overfull and underfull boxes, missing glyphs, hyperref warnings,
duplicate PDF destinations, and font substitutions are counted per track and compared
against `core/latex-warning-baseline.json`; a track fails only when it exceeds its
recorded numbers, and a track recorded as `null` has not been measured yet, so it is
reported and never failed. Until this gate existed, every track's "builds with zero
warnings" claim was prose that nothing checked.

`core/lesson-modality/<language>.d/` is generated, never authored. `_meta.json`
owns only stable format and derivation policy, while `<lesson-id>.json` owns that
lesson's modality row and findings. The checked-in corpus therefore has 4,485
independent files for 4,462 lessons: 4,462 lesson owners plus one metadata owner
for each of 23 registered languages. Two agents changing two lessons in Spanish
no longer regenerate the same Spanish aggregate.

The strict loader derives its exact language-directory set from
`core/languages.json`, then derives the exact lesson-owner set independently from
both parsed lesson Markdown and generated narration hashes. It accepts canonical
owner bytes only and rejects flat per-language aggregates; there is no compatibility
fallback. It folds the owners in memory to reconstruct source hashes, summaries,
chapter rollups, and the unchanged public manifest. This is what lets **two editions
build from one source**: the complete book keeps everything, including handwriting
instruction, while the planned dictation-friendly driving edition filters on
`drivable`. `check:modality` prevents a lesson that silently gained a paradigm table
from continuing to advertise itself as safe to learn at 70mph. See
[`HL32`](../../specs/HL32-sharded-lesson-modality-ownership.md).

Modality stays derived rather than written into every lesson frontmatter file, which
would create one place per lesson for it to go stale. The authored `modality:` override
with a `modality_reason:` remains available for the genuinely exceptional lesson.

### `book.tex` is an isolated generated compile input

`book.tex` was the last hand-maintained link in the lesson → chapter → book
chain, and the only one that could be forgotten without anything failing: a
chapter whose `\input` line is missing simply does not appear in the book, while
its `.tex` stays generated, committed and hash-checked. That has happened.

It is now split by **origin**, not by size:

```text
<track>/book/frontmatter.tex   AUTHORED — \documentclass, titlepage, licence,
                               preface, \tableofcontents, \mainmatter
<track>/book/backmatter.tex    AUTHORED — \backmatter, appendix inputs, \end{document}
<temporary>/<track>/book/book.tex  PROJECTED — the two, with the derived \input list between
```

Edit the authored halves; there is no tracked `book.tex` to edit. The canonical
`generatedBookOutputs()` projection still assembles all 23 entrypoints exactly,
but `npm run generate:books` never writes them into the curriculum tree.
`npm run check:books` exercises every projection and fails closed if a returned
root is resurrected as a file, directory, real link, junction, or dangling link.
The compile gate materializes each root under a caller-created empty temporary
directory, adds that track-specific directory ahead of the inherited TeX search
path, compiles from the authored book directory, and removes the projection on
exit.

The chapter list is folded from `core/book-generation.d/` — **both**
`targets.d/` and `handwritten.d/`, merged by chapter number. Using generated
targets alone silently drops every hand-authored chapter. Edit the one owning
`<language>-<NNNN>.json`; no compatibility aggregate is tracked.

Handwritten chapters also fail closed against canonical schema-v2 lessons. Each
such lesson must appear in exactly one manifest state:

- `embeddedLessonIds` means the lesson is learner-visible in the protected TeX
  body. The body must carry both `% canonical-insertion: <lesson-id>` and
  `\label{lesson:<lesson-id>}` evidence.
- `omittedLessonIds` is explicit migration debt and requires a positive
  `omissionIssue` pointing to its dependency-linked GitHub issue.

`npm run check:books` rejects undeclared lessons, stale or cross-chapter IDs,
duplicate states, issue-less omission debt, and embedded lessons without body
evidence. Narration, hashes, activities, answer keys, and source comments cannot
substitute for learner-visible book content. The pinned starting debt is 45
lessons across nine languages in #13117; that count may only move downward as
the handwritten bodies are repaired or fully generated.

Nothing checks that the LaTeX actually *compiles*; `check:books` only proves the
bytes match the generator. That gap is real — `src/book.ts`'s escape map was
once found missing a `ǵ`, which only a compiler catches. So:

```sh
npm run check:compile             # every track, ~100s
npm run check:compile spanish     # one track
```

It is opt-in and deliberately not part of `npm test`. Tracks with SVG figures
need `rsvg-convert` (or Inkscape, or ImageMagick's `magick`) on PATH, because
chapters reference figures as `.pdf` and only the `.svg` is committed; without a
converter those tracks are **skipped with a message**, not failed.

CI uses `check-book-compile.sh --strict`, where a skipped or unverified track
fails the gate. On TeX Live, the shared driver disables shell escape and pins
both read and write file policies to paranoid mode. The dedicated latexmk rc
selects the fixed generated `book.tex` through the approved input search path.
Run `python3 code/scripts/tests/verify-book-tex-read-policy.py` with real TeX
Live, latexmk and `pdftotext` to observe permissive sentinel disclosure versus
the driver's refusal of absolute, parent and dotfile reads. The same native
suite checks contents numbers and bilingual table layout after bidi's deferred
package adaptations, including wrapped contents titles, with the warning
baseline unchanged. Ubuntu CI installs `texlive-lang-arabic` with the other
TeX packages, verifies installed status and records package versions, then
requires `bidi.sty` to resolve to that package. Use a compatible distribution
package locally too: a newer upstream bidi can require macros missing from
an older LaTeX base. The real bilingual fixture checks compatibility beyond
the file lookup. These filename settings are TeX Live policies. On Linux,
the driver additionally requires Bubblewrap and working user namespaces: SVG
conversion and the complete native PDF process tree run with no checkout/home
mount, no host network, a cleared environment, read-only public resources and
a private writable book copy. Native tools receive empty standard input,
including when the caller redirects a private file into the driver. Only
validated generated `book.pdf` and `book.log` are streamed back in bounded
chunks for the existing manifest consumers, without retaining whole native
artifacts in host memory. Missing isolation
fails closed; the driver never retries native tools on the host. Non-Linux
runs explicitly report that this Linux boundary is unavailable.

Install `bubblewrap` alongside the TeX toolchain, then run
`python3 code/scripts/tests/verify-book-native-isolation.py` to exercise the
invisible PDF-stream disclosure control, native file/environment/network
refusals, ordinary compilation, SVG geometry and child termination on timeout.
The timeout probe waits for a real descendant to start and releases its output
only after timeout handling returns. Live-child and omitted-cleanup controls
verify that the probe detects survival even when the host waiter is delayed;
the production execution budgets remain 120 seconds per figure and 900 per
compile. Bubblewrap keeps its trusted PID-1 reaper. A separate isolated Python
supervisor owns each invocation, handles caller cancellation, and kills/reaps
remaining children before reporting success. This prevents native code from
bypassing lifetime control by clearing its own parent-death signal and avoids
adopted zombies on minimal hosts. Missing or incomplete supervisor results fail
closed; the importing caller's subreaper state stays unchanged.
These checks require actual native tools; the separate unit suite is
`python3 code/scripts/tests/test_book_native_sandbox.py`. See the
[native isolation contract](../../specs/book-native-isolation.md). The
[static SVG contract](../../specs/book-static-svg-inputs.md) separately limits
every renderer to UTF-8 local drawing primitives, numeric paths/transforms,
literal colors and plain text. The shared driver rejects external resources,
foreign XML, entities, styles and scripts before conversion. Python 3 is
required for this check on every platform. To validate the current figures
and the actual converter dispatch, run
`python3 code/scripts/tests/test_book_svg_policy.py`. The
[Books completion queue](../../specs/human-language-books-backlog.md) and
[security queue](../../specs/human-language-books-security-backlog.md) record
the remaining acceptance and dependencies.

The Books workflow's 15 external action invocations use nine recorded immutable
identities. Run `python3 code/scripts/check_books_action_pins.py` and
`python3 code/scripts/tests/test_books_action_pins.py` offline before changing
them. Deliberate updates must resolve the intended tag, peel annotated tags,
review the runtime metadata, and update the workflow's SHA/version comment and
`code/scripts/config/books-action-pins.json` provenance together. The guard
rejects unsupported YAML action syntax rather than claiming to parse arbitrary
YAML. See the [action identity contract](../../specs/book-action-identities.md).

The data package recognizes a book from its authored `frontmatter.tex`,
`backmatter.tex`, and `book/chapters/ch*.tex`, then exposes the projected
`<track>/book/book.tex` identity without requiring that generated root to exist
on disk. It checks that each authored book chapter maps to its short Markdown
lessons. This preserves the well-received book narrative while the pipeline
moves toward generating book and app views from one lesson AST.

## Download the books

The [public book catalog](https://adhithyan15.github.io/coding-adventures/human-languages/books/)
offers every currently authored LaTeX book as a free PDF download. Pull requests
install one focused XeLaTeX toolchain, compile every book in one job, and retain the
complete publication bundle as a workflow artifact for review. A dependency
preflight verifies the engine, every package used by the books, RTL support, and
Latin Modern before compilation begins. After a change reaches `main`, the same
validated PDFs and a machine-readable `catalog.json` are published to GitHub Pages
automatically. Tracks without a `book/` directory are omitted until their long-form
edition is authored.

The same canonical lessons power the public
[Language Ladder practice app](https://adhithyan15.github.io/coding-adventures/language-ladder/),
where any mix of tracks can advance independently through the shared spine and
enter cross-language review only after focused retrieval.

## Tracks

The registry-ordered progress table is an on-demand projection, so Spanish,
Gujarati, French, and every other curriculum can advance without rewriting
tracked presentation files. From `code/packages/typescript/human-language-data`,
run `npm run build && npm run report:progress` to print current canonical lesson,
mapped lesson, and book counts. The public Language Ladder app above is the
reader-facing live view; authoring PRs never wait for a presentation commit.

Spanish is the pilot that proved the format; every other track replicates it,
grounding each word against English plus whatever languages the learner already
knows (see `HL00`). Non-Latin scripts are taught **inline** — letters introduced
inside the word that first needs them, never as a gated reading course — using
vendored static Noto fonts (see [`_fonts/`](./_fonts/)) so local and CI builds
render identically.

**Mandarin is the scale test.** The first twenty tracks are Indo-European or
Dravidian, and the method's engine — anchoring each new word to English words the
reader already owns through a shared ancestor — depends on that shared ancestry.
Chinese has none, is logographic rather than alphabetic, and is tonal. Its track
was added to find out which parts of the framework describe language in general
and which quietly described Indo-European, and
[`chinese/README.md`](./chinese/README.md) states the answers plainly, including
the one place the signature device does not transfer at all.

**Latin and Sanskrit are taproot tracks.** Rather than being learned for
conversation, they are the classical sources the other tracks keep pointing back
to: Latin is the parent of the Spanish/French/Italian/Portuguese greetings (and
half of English's vocabulary), and Sanskrit is the parent of the
Hindi/Marathi/Punjabi/Bengali greetings — while both, as Indo-European sisters,
also reach into English (*na* ↔ *no* ↔ *nōn*, *su-* ↔ Greek *eu-*, √gam ↔ *come*).
They tie the two halves of the curriculum together.

**Japanese is the first track with no taproot the reader already owns.** Every
other track here is Indo-European or Semitic and can ground a new word in Latin,
Sanskrit, or a Semitic root the reader meets through English. Japanese cannot,
and no connection is invented for it. The method is redirected instead, onto
three things that are real: the **Sino-Japanese** layer (日本語 has checkable
relatives in Mandarin and Korean), **internal** etymology (ありがとう ← 有り難し,
"hard to exist"), and genuine **shared borrowings** (コーヒー and English *coffee*
both from Arabic *qahwa*, by different roads). Where no honest connection exists,
the lesson says so. Japanese is also the first track that needs three writing
systems at once; see [`japanese/README.md`](./japanese/README.md) for what that
cost the schema.
