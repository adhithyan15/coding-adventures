// plans.ts — every document the repository keeps sharded (HL22, HL23).
//
// This table is the authority. The CLI never accepts an arbitrary path to
// operate on: `--shard <path>` FILTERS this list by exact match and refuses
// anything not already in it, so a path that is not a plan cannot be written,
// whatever it says. `safeDocumentPath` in `operations.ts` checks the table's
// own entries as well, so a later edit to the table cannot quietly introduce
// an escape.
//
// It moved here from `human-language-data` with the rest of the sharder
// (REPO01 1a). The 51 curriculum plans move to the human-languages
// repository at cutover and are removed here then (REPO01 Phase 4).

import { type DocShardPlan, docShardDirectoryFor } from "./doc-shard.js";

/**
 * The Markdown documents HL22 has migrated. Grows one entry per follow-on PR.
 *
 * These documents were chosen by measurement, not by size. Of the last 200
 * human-languages commits on `main`, `BACKLOG.md` was touched by 100 and this
 * package's `CHANGELOG.md` by 75, while the per-language `<track>/CHANGELOG.md`
 * files were touched 4-11 times each. A later post-#12968 measurement found 34
 * touches to Language Ladder's changelog, so #13211 added that third plan.
 * Hindi and Malayalam first established direct per-track ownership after their
 * same-language contention crossed the measured threshold. Later audits
 * migrated every remaining registered track; #17703 closed the final Spanish
 * exception after its lowercase legacy `changelog.d/` reports moved to the
 * case-distinct `change-notes.d/` path.
 */
export const DOC_SHARD_PLANS: readonly DocShardPlan[] = [
  {
    // Python storage-sqlite: one section per release, newest first. Sharded
    // so concurrent fixes add files instead of sharing one append point.
    path: "code/packages/python/storage-sqlite/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    path: "code/packages/rust/board-vm-client/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
    entryShape: "bullet",
  },
  {
    path: "code/packages/rust/aarch64-backend/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    path: "code/packages/rust/gc-core-capi/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    path: "code/packages/rust/gc-core/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    path: "code/packages/rust/x86-64-gatelevel/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    path: "code/packages/rust/interpreter-ir/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    path: "code/packages/rust/iir-to-llvm/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    path: "code/packages/rust/x86-simulator/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    path: "code/packages/rust/x86_64-backend/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    // This Go package changelog is a compact Unreleased bullet list. Register
    // it for package format policy, not as a contention-ranking claim.
    path: "code/packages/go/storage-leveldb-read-write/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
    entryShape: "bullet",
  },
  {
    // Store history is also a compact Unreleased bullet list. Its five existing
    // entries are enough for an explicit package owner, not the global size
    // threshold or a contention-ranking claim.
    path: "code/packages/go/storage-lsm-run-store/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
    entryShape: "bullet",
  },
  {
    // The durable intent journal has one compact Unreleased bullet. Keep the
    // per-owner floor explicit rather than lowering the usual document floor.
    path: "code/packages/go/storage-lsm-run-intent-journal/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
    entryShape: "bullet",
  },
  {
    // 107 `##` sections, newest at the top. One of them is not an `HL-` entry
    // (`## Three rules this work keeps re-deriving`), which is why the shard
    // name is derived from the heading text rather than from an id pattern —
    // an id-based scheme would have had to special-case it or reject the file.
    path: "code/learning/human-languages/BACKLOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    // Malayalam's sustained chapter campaign made this the next per-track
    // monolith to cross the measured contention threshold: 57 historical
    // sections and 25 touches, now one stable owner per newest-first entry.
    path: "code/learning/human-languages/malayalam/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    // Japanese became the hottest remaining live document seam in HL44's
    // post-#17427 report: 29 historical sections and 22 touches. Its lesson
    // and script authors now own one newest-first entry apiece.
    path: "code/learning/human-languages/japanese/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    // 436 `###` entries, newest at the top. Split at level 3 rather than level
    // 2 because level 2 is the version heading and the hot spot is the entry
    // list underneath `## Unreleased` — every PR prepends there. The frozen
    // `## [0.3.0]` markers ride along inside the entry above them; see the
    // finding at the bottom of this file for the state they are in.
    path: "code/packages/typescript/human-language-data/CHANGELOG.md",
    headingLevel: 3,
    newestFirst: true,
  },
  // Keep the TypeScript grammar front end's version histories in their
  // existing order and give future changes independent changelog shards.
  {
    path: "code/packages/typescript/grammar-tools/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    path: "code/packages/typescript/lexer/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    path: "code/packages/typescript/parser/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    // The scalar-affine VM experiment owns one compact program changelog. Its
    // Unreleased entries are independently authored bullets and stay newest-first.
    path: "code/programs/python/scalar-affine-vm-experiment/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
    appendOnly: true,
    entryShape: "bullet",
  },
  {
    // Language Ladder's consumer-side glyph log is also newest-first. It uses
    // level-2 entry/version headings; historical level-3 subsections remain
    // attached to their owning version shard.
    path: "code/programs/typescript/language-ladder/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    // Hindi is the first per-track changelog whose same-language contention
    // crossed the migration threshold: a 24-section measurement baseline plus
    // one concurrently landed entry, newest first, with future entries owned
    // by independent fragments.
    path: "code/learning/human-languages/hindi/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  // The remaining Indian-track changelogs crossed the same contention
  // threshold in the 500-commit audit for #15740. Keep these together: each
  // document is newest-first, split at its independently authored level-2
  // chapter/release-note headings, and rendered only as a local view.
  ...[
    "bengali",
    "gujarati",
    "kannada",
    "marathi",
    "marwadi",
    "punjabi",
    "sanskrit",
    "tamil",
    "telugu",
    "urdu",
  ].map(
    (track): DocShardPlan => ({
      path: `code/learning/human-languages/${track}/CHANGELOG.md`,
      headingLevel: 2,
      newestFirst: true,
    }),
  ),
  {
    // The post-#17701 audit found Spanish was the sole registered track still
    // committing its projection. Its 213 independently authored entries use
    // the same strict newest-first level-2 ownership as every other track.
    path: "code/learning/human-languages/spanish/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  // The exact-main audit after #17696 found nine non-Indian track changelogs
  // still receiving 11-19 touches per 200 scoped commits. Their release notes
  // have the same direct-owner shape: newest-first level-2 entries, rendered
  // only as an ignored local projection.
  ...[
    "arabic",
    "chinese",
    "french",
    "german",
    "italian",
    "latin",
    "persian",
    "portuguese",
    "russian",
  ].map(
    (track): DocShardPlan => ({
      path: `code/learning/human-languages/${track}/CHANGELOG.md`,
      headingLevel: 2,
      newestFirst: true,
    }),
  ),
  // Indian-track planning documents are edited by the same independent
  // chapter agents as their lesson owners. Roadmaps split at section headings;
  // session maps split at numbered Markdown table rows so even the older
  // single-table maps no longer remain one shared owner. Both are oldest-first.
  ...[
    "bengali",
    "gujarati",
    "hindi",
    "kannada",
    "malayalam",
    "marathi",
    "marwadi",
    "punjabi",
    "sanskrit",
    "tamil",
    "telugu",
    "urdu",
  ].flatMap(
    (track): DocShardPlan[] => [
      {
        path: `code/learning/human-languages/${track}/roadmap.md`,
        headingLevel: 2,
        newestFirst: false,
        appendOnly: false,
      },
      {
        path: `code/learning/human-languages/${track}/session-map.md`,
        headingLevel: 2,
        newestFirst: false,
        appendOnly: false,
        entryShape: "table-row",
      },
    ],
  ),
  {
    // Script Ductus release notes are independently authored alongside script
    // evidence. Split at level 3 so each note owns one file; historical level-2
    // version markers remain attached to the preceding entry byte-for-byte.
    path: "code/packages/typescript/script-ductus/CHANGELOG.md",
    headingLevel: 3,
    newestFirst: true,
  },
  {
    // The first plan outside human-languages, and the repo's worst LIVE
    // conflict generator: 522 `##` sections, newest-first, every PR prepending
    // under `## Unreleased`. It carries the evidence in plain sight -- at the
    // time of writing it held TWO separate `## Unreleased` sections, because
    // two PRs each prepended one and both landed.
    //
    // Measured like the entries above, but by CLUSTERING rather than count: a
    // file touched 89 times spread evenly never collides. Counting touches
    // that land within one median PR-lifetime (1.19h here, derived from the
    // last 100 merged PRs) of the previous touch, this file leads at 90 close
    // touches of 143 over 21 days.
    //
    // That metric checks out against history: every document already sharded
    // -- BACKLOG.md, human-language-data, Language Ladder, Script Ductus, and
    // lessons.md -- also scores high on it and has since left `main`.
    //
    // Level 2 because the version heading IS the entry heading here
    // (`## 0.337.0 — ...`), the Language Ladder shape, unlike
    // human-language-data where level 2 banners a level-3 entry list.
    path: "code/packages/rust/lang-aot/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    // 275 newest-first `## <version> — <date> — <title>` sections, the same
    // shape as the plan above. 41 close touches of 89 over 21 days, measured
    // the same way (touches within one 1.16h median PR-lifetime of the
    // previous), and the highest-scoring document still shardable by this
    // tool: `adj-facts-stdlib/CHANGELOG.md` outscores it but is one heading
    // over 323 bullets, which `splitDocument` cannot divide.
    //
    // Weaker case than lang-aot, recorded so nobody reads it as equal: this
    // package's `src/lib.rs`, `Cargo.toml` and `CHANGELOG.md` all score
    // IDENTICALLY, so every PR touches all three and sharding removes one
    // conflict surface of three. lang-aot's changelog outscored its own
    // siblings, meaning PRs hit it more often than the code beside it.
    path: "code/packages/rust/algol-iir-compiler/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  // The IIR interpreter and JIT changelogs, sharded so concurrent language
  // pipeline changes add separate files (#22826, #22868). Newest-first
  // `## Unreleased — …` sections.
  {
    path: "code/packages/rust/vm-core/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    path: "code/packages/rust/jit-core/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    // The first BULLET plan, and the worst remaining live conflict generator:
    // 62 close touches of 110 over 21 days. Exactly one `##` heading over 323
    // top-level entries, so heading-splitting would emit a single shard holding
    // the whole 10,541-line document -- `entryShape: "bullet"` exists for this
    // file.
    //
    // The evidence here is not a proxy. The last EIGHT commits each insert at
    // LINE 8: `## Unreleased` is line 6 and every author writes directly
    // beneath it. That also settles `newestFirst` by observation rather than by
    // copying it from the plans above.
    //
    // `headingLevel` is not consulted under `"bullet"`; it is carried because
    // the field is required, and the preamble is the 161 bytes above the first
    // entry.
    path: "code/specs/data/adj-facts-stdlib/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
    entryShape: "bullet",
  },
  {
    // Bullets under one `## Unreleased`, newest first. Sharded before a large
    // MYCIN series whose parts each add an entry (#22124).
    path: "code/specs/data/medical-shorthand/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
    entryShape: "bullet",
  },
  {
    // `## <version>` sections, newest first, the lang-aot shape. Sharded
    // before the bcd decimal-adjust fix added an entry (#21473).
    path: "code/packages/rust/nib-iir-compiler/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },

  // The remaining contended package changelogs, migrated together rather than
  // one per PR. Every sharding PR edits this list and the two guard lists in
  // human-languages-books.yml, so they conflict with EACH OTHER and land
  // strictly one at a time -- this work is itself serialized on a shared file,
  // one level up from the problem it solves.
  //
  // `newestFirst` below is not copied from the plans above. For each of the
  // seven, the last six commits insert at the SAME line: 3 for the heading-mode
  // files, 5 for the bullet-mode ones.
  {
    // 166 `##` entries.
    path: "code/packages/rust/mermaid-parser/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    // 135 `##` entries AND 143 `###`. Split at level 2, so the level-3
    // subsections ride inside their parent shard -- the documented behaviour,
    // and the same choice Language Ladder made.
    path: "code/packages/rust/wasm-conformance/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    // 97 `##` entries.
    path: "code/packages/rust/diagram-ir/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    // The four wasm crates the GC struct.set/struct.get_u renumbering touches,
    // sharded before that fix adds its entries. 121 `##` entries (157 `###`
    // ride inside them).
    path: "code/packages/rust/wasm-execution/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    // 94 `##` entries (105 `###` ride inside them).
    path: "code/packages/rust/wasm-validator/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    // 107 `##` entries (105 `###` ride inside them).
    path: "code/packages/rust/wasm-wast-parser/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    // Top-level bullets under the `# Changelog` title, no `##` markers.
    path: "code/packages/rust/wasm-module-encoder/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
    entryShape: "bullet",
  },
  {
    // 77 `##` entries (21 `###` ride inside them).
    path: "code/packages/rust/iir-to-wasm/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    // 53 `##` entries.
    path: "code/packages/rust/diagram-to-paint/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    // 182 bullet entries under 10 `##` version markers. Under bullet mode a
    // marker attaches to the end of the preceding entry's shard and returns to
    // the same place on rejoin -- the "frozen version markers ride along"
    // behaviour human-language-data already relies on, confirmed here by round
    // trip rather than reasoned about.
    path: "code/packages/rust/spice-netlist-parser/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
    entryShape: "bullet",
  },
  {
    // 57 bullet entries under 9 `##` version markers.
    path: "code/packages/rust/venture-browser-core/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
    entryShape: "bullet",
  },
  {
    // 111 top-level bullets under `## [Unreleased]` and two released
    // versions whose `###` groups ride along with the bullet above them.
    // Sharded before the jsdom 31 upgrade adds its entry (#22437).
    path: "code/programs/mosaic/venture-browser/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
    entryShape: "bullet",
  },
  {
    // 31 bullet entries under 1 `##` heading.
    path: "code/packages/rust/oauth-broker/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
    entryShape: "bullet",
  },
  {
    // The monorepo changelog, and the last document this effort migrates. 100
    // `###` entries under a `## [Unreleased]` banner, so level 3 for the same
    // reason as human-language-data: level 2 is the version marker and the hot
    // spot is the entry list beneath it, where every PR prepends.
    //
    // Picked on a measured append-only signal rather than on being named
    // CHANGELOG: 10 of its last 10 commits touch the top, 9 of them in a single
    // hunk. The same measurement is why package-parity-roadmap.md is NOT here
    // despite 64 `##` sections -- 0 of 10 at the top, so it is edited
    // throughout and sharding would disguise semantic conflicts rather than
    // remove additive ones.
    path: "CHANGELOG.md",
    headingLevel: 3,
    newestFirst: true,
  },

  // The Mosaic and HTML changelogs, migrated as one batch for the reason given
  // above the mermaid-parser entry. Spec: code/specs/mosaic-html-changelog-
  // sharding.md, which also records the nine documents measured and left
  // whole.
  //
  // Each mode below matches the entry shape recent commits actually insert,
  // and `newestFirst` comes from where they insert it: every one of these
  // documents takes its new entries at the top. "Touches" is
  // `git log --since="21 days ago"` on the monolith as of 2026-09-26.
  {
    // 54 `###` entries under `## Unreleased`; the last 8 commits each insert
    // a `###` entry at line 5. 54 touches. Level 2 would leave the whole live
    // `## Unreleased` block as one shard.
    path: "code/packages/rust/mosaic-package-artifact-builder/CHANGELOG.md",
    headingLevel: 3,
    newestFirst: true,
  },
  {
    // 15 `##` sections. 11 of the last 12 commits insert a dated
    // `## 2026-09-24 (topic)` section at the top; 54 touches. The older `###`
    // entries stay inside the `## [Unreleased]` shard. Level 3 would put the
    // 13 dated sections into `_meta.md`, above every new entry.
    path: "code/packages/rust/mosaic-emit-compose/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    // 67 `###` entries under `## [Unreleased]`; the last 8 commits all insert
    // at line 8 (3 `###` entries, 5 bare bullets). 35 touches. Level 3 is the
    // only mode that keeps each `###` entry whole; the one bare bullet above
    // the first `###` stays in `_meta.md`.
    path: "code/packages/rust/mosaic-emit-flutter/CHANGELOG.md",
    headingLevel: 3,
    newestFirst: true,
  },
  {
    // 90 `###` entries; 7 of the last 8 commits insert at line 5 or 6 (5
    // `###` entries, 2 bare bullets). 22 touches. Level 2 would leave the live
    // `## [Unreleased]` block as one shard; the two bare bullets above the
    // first `###` stay in `_meta.md`.
    path: "code/packages/rust/mosaic-emit-xaml/CHANGELOG.md",
    headingLevel: 3,
    newestFirst: true,
  },
  {
    // 11 `##` sections, the compose shape: 4 of the last 5 commits insert a
    // dated `##` section at line 3. 20 touches. Level 3 would put the 5 dated
    // sections into `_meta.md`.
    path: "code/packages/rust/mosaic-emit-swiftui/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    // 84 top-level bullets; 6 of the last 8 commits insert a bare bullet at
    // line 5, directly under `## [Unreleased]`. 18 touches. Level 3 would put
    // the five newest entries into `_meta.md`. The 25 older `###` headings ride
    // at the end of the bullet above them, as version markers do elsewhere.
    path: "code/packages/rust/mosaic-emit-html/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
    entryShape: "bullet",
  },
  {
    // 19 `###` entries under `## Unreleased`; the last 8 commits each insert
    // a `###` entry at line 5. 10 touches.
    path: "code/packages/rust/mosaic-app-bindings/CHANGELOG.md",
    headingLevel: 3,
    newestFirst: true,
  },
  {
    // 15 `###` entries under `## Unreleased` above one released
    // `## [0.1.0]`; the last 8 commits each insert a `###` entry at line 5.
    // Phase 0 of UI92 adds one per security brick (#22352-#22355).
    path: "code/packages/rust/mosaic-package-resolver/CHANGELOG.md",
    headingLevel: 3,
    newestFirst: true,
  },
  {
    // 13 `###` entries under `## [Unreleased]` above one released
    // `## [0.1.0]`, newest first. Phase 0 of UI92 adds one per security
    // brick that touches manifest parsing (#22373).
    path: "code/packages/rust/mosaic-package-manifest/CHANGELOG.md",
    headingLevel: 3,
    newestFirst: true,
  },
  {
    // `###` entries under `## Unreleased` above one released `## [0.1.0]`,
    // newest first. Sharded before adding the manifest-load-failure entry.
    path: "code/packages/rust/mosaic-compile/CHANGELOG.md",
    headingLevel: 3,
    newestFirst: true,
  },
  {
    // 15 `###` entries under `## [Unreleased]` above the released
    // `## [0.1.1]` and `## [0.1.0]`, newest first. Phase 0 of UI92 adds one
    // per security brick that touches the layout analyzer (#22424).
    path: "code/packages/rust/moslayout-compiler/CHANGELOG.md",
    headingLevel: 3,
    newestFirst: true,
  },
  {
    // Sharded before an entry about ARIA and label lookups was added, as the
    // package policy requires; not a contention-ranking claim.
    path: "code/packages/rust/html-to-paint/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
    entryShape: "bullet",
  },
  {
    // Sharded before an entry about form values was added, as the package
    // policy requires; not a contention-ranking claim.
    path: "code/packages/rust/browser-form-submission/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
    entryShape: "bullet",
  },
  {
    // Sharded before an entry about launch diagnostics was added, as the
    // package policy requires; not a contention-ranking claim.
    path: "code/packages/rust/venture-browser-windows/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    // 196 top-level bullets; the last 8 commits each insert one at line 8,
    // under `## Unreleased` and above the frozen `### Added` / `### Fixed`
    // groups. 15 touches.
    path: "code/packages/rust/html-parser/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
    entryShape: "bullet",
  },
  {
    // Sharded so concurrent JPEG codec fixes add separate files (#23124).
    path: "code/packages/rust/image-codec-jpeg/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    // 2 bullet entries under 2 `##` version headings. Sharded before BR04
    // (#22450) adds its audit and hardening entries: BR04 queues several
    // dom-core bricks that would otherwise all append under `## Unreleased`.
    path: "code/packages/rust/dom-core/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
    entryShape: "bullet",
  },
  {
    // Two `##` version sections, newest first; see SMALL_DOCUMENT_FLOORS.
    path: "code/packages/rust/image-codec-gif/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    // 19 `###` entries under `## Unreleased`; the last 8 commits each insert
    // a `###` entry at line 5. 17 touches.
    path: "code/programs/mosaic/engram-app/CHANGELOG.md",
    headingLevel: 3,
    newestFirst: true,
  },
  {
    // 20 top-level bullets under one `## 0.1.0 — unreleased` heading; the last
    // 8 commits each insert one at line 5. 16 touches.
    path: "code/programs/mosaic/journal-app/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
    entryShape: "bullet",
  },

  // The three site changelogs (spec: code/specs/site-changelog-sharding.md).
  {
    // 57 top-level bullets under one `## [Unreleased]` and four `###` group
    // headings, which ride along at the end of the bullet above them. The last
    // five PRs inserted at lines 7, 7, 7, 36 and 81, so a `###` split would
    // have left them all editing the same `### Added` shard.
    path: "code/sites/products/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
    entryShape: "bullet",
  },
  {
    // 7 `###` sections, each a `### <Kind> (<topic>)` heading with its own
    // bullets; the last two commits insert a whole section at line 5. Below the
    // usual entry floor, see SMALL_DOCUMENT_FLOORS in the tests.
    path: "code/sites/landing-page/CHANGELOG.md",
    headingLevel: 3,
    newestFirst: true,
  },
  {
    // 7 bullets in one `### Added` group, created whole by a single commit, so
    // `newestFirst` is the repo convention rather than a measurement.
    path: "code/sites/blog/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
    entryShape: "bullet",
  },

  // D21l histories retain their existing section order while adopting the
  // repository's sharded-changelog standard. Only the generator is newest-first;
  // native tool integration notes were appended to their complete prior history.
  {
    path: "code/packages/typescript/capability-ts-generator/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  // Each release or Unreleased section is one entry (#22843).
  {
    path: "code/packages/rust/jit-loader-macos/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    path: "code/packages/rust/twig-aot/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  // The LANG110 SM20a shared-table transcription tests add an entry to each.
  {
    path: "code/packages/rust/wasm-types/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    path: "code/packages/rust/wasm-opcodes/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  // Each release or Unreleased section is one entry (#23619).
  {
    path: "code/packages/rust/html-lexer/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    path: "code/packages/rust/html-tree-builder/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    path: "code/packages/rust/state-machine-tokenizer/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    path: "code/programs/dotnet/build-tool-csharp/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: false,
  },
  {
    path: "code/programs/swift/build-tool/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: false,
  },

  // CSS pipeline changelogs, sharded with the #23118 fix (one section per
  // `## ` heading, newest first).
  {
    path: "code/packages/ruby/css_lexer/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    path: "code/packages/ruby/css_parser/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    path: "code/packages/rust/css-lexer/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    path: "code/packages/rust/css-parser/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    path: "code/packages/rust/html-to-layout/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },

  // Chief of Staff and Vault changelogs, migrated as one batch so parallel
  // Chief of Staff PRs add separate shard files instead of colliding on the one
  // "next bullet goes here" line under `## Unreleased`. Every document is a
  // list of top-level bullets, so each plan splits on bullets and any
  // `##`/`###` marker rides at the end of the bullet above it.
  // `newestFirst` is true when the document leads with `## Unreleased` (or
  // newest-first versions) and false for a single released section that is
  // appended to. Entries are [path, newestFirst].
  ...(
    [
      ["code/packages/elixir/chief-of-staff-channel-crypto/CHANGELOG.md", true],
      ["code/packages/elixir/chief-of-staff-channel-epoch-activation/CHANGELOG.md", false],
      ["code/packages/elixir/chief-of-staff-channel-store/CHANGELOG.md", false],
      ["code/packages/go/chief-of-staff-channel-crypto/CHANGELOG.md", true],
      ["code/packages/go/chief-of-staff-channel-epoch-activation/CHANGELOG.md", true],
      ["code/packages/go/chief-of-staff-channel-store/CHANGELOG.md", false],
      ["code/packages/python/chief-of-staff-channel-crypto/CHANGELOG.md", true],
      ["code/packages/python/chief-of-staff-channel-epoch-activation/CHANGELOG.md", true],
      ["code/packages/python/chief-of-staff-channel-store/CHANGELOG.md", true],
      ["code/packages/ruby/chief-of-staff-channel-crypto/CHANGELOG.md", true],
      ["code/packages/ruby/chief-of-staff-channel-epoch-activation/CHANGELOG.md", true],
      ["code/packages/ruby/chief-of-staff-channel-store/CHANGELOG.md", false],
      ["code/packages/rust/capability-os-sandbox/CHANGELOG.md", true],
      ["code/packages/rust/capability-runtime-conformance/CHANGELOG.md", true],
      ["code/packages/rust/http1-client/CHANGELOG.md", true],
      ["code/packages/wasm/css-parser/CHANGELOG.md", true],
      ["code/packages/rust/chief-of-staff-agent-broker/CHANGELOG.md", true],
      ["code/packages/rust/chief-of-staff-agent-discovery/CHANGELOG.md", true],
      ["code/packages/rust/chief-of-staff-agent-manifest/CHANGELOG.md", true],
      ["code/packages/rust/chief-of-staff-agent-stdio-host/CHANGELOG.md", true],
      ["code/packages/rust/chief-of-staff-agent-stdio-protocol/CHANGELOG.md", false],
      ["code/packages/rust/chief-of-staff-biometric-approval/CHANGELOG.md", true],
      ["code/packages/rust/chief-of-staff-broker-callbacks/CHANGELOG.md", true],
      ["code/packages/rust/chief-of-staff-broker-e2e/CHANGELOG.md", true],
      ["code/packages/rust/chief-of-staff-broker-launcher/CHANGELOG.md", true],
      ["code/packages/rust/chief-of-staff-broker-protocol/CHANGELOG.md", true],
      ["code/packages/rust/chief-of-staff-broker-roots/CHANGELOG.md", true],
      ["code/packages/rust/chief-of-staff-channel-crypto/CHANGELOG.md", true],
      ["code/packages/rust/chief-of-staff-channel-endpoints/CHANGELOG.md", true],
      ["code/packages/rust/chief-of-staff-channel-epoch-activation/CHANGELOG.md", true],
      ["code/packages/rust/chief-of-staff-channel-store/CHANGELOG.md", true],
      ["code/packages/rust/chief-of-staff-cli-core/CHANGELOG.md", true],
      ["code/packages/rust/chief-of-staff-cli/CHANGELOG.md", true],
      ["code/packages/rust/chief-of-staff-daemon-api/CHANGELOG.md", true],
      ["code/packages/rust/chief-of-staff-daemon-authority-provisioning/CHANGELOG.md", true],
      ["code/packages/rust/chief-of-staff-daemon-config/CHANGELOG.md", true],
      ["code/packages/rust/chief-of-staff-daemon-credential/CHANGELOG.md", false],
      ["code/packages/rust/chief-of-staff-daemon-installer/CHANGELOG.md", true],
      ["code/packages/rust/chief-of-staff-daemon-keyring/CHANGELOG.md", false],
      ["code/packages/rust/chief-of-staff-daemon-policy/CHANGELOG.md", true],
      ["code/packages/rust/chief-of-staff-daemon-runtime/CHANGELOG.md", false],
      ["code/packages/rust/chief-of-staff-daemon-secret-file/CHANGELOG.md", true],
      ["code/packages/rust/chief-of-staff-daemon-service-files/CHANGELOG.md", true],
      ["code/packages/rust/chief-of-staff-daemon/CHANGELOG.md", true],
      ["code/packages/rust/chief-of-staff-hardware-key-approval/CHANGELOG.md", true],
      ["code/packages/rust/chief-of-staff-host-control-protocol/CHANGELOG.md", true],
      ["code/packages/rust/chief-of-staff-host-data-plane/CHANGELOG.md", true],
      ["code/packages/rust/chief-of-staff-host-runtime/CHANGELOG.md", true],
      ["code/packages/rust/chief-of-staff-host/CHANGELOG.md", true],
      ["code/packages/rust/chief-of-staff-linux-sandbox/CHANGELOG.md", true],
      ["code/packages/rust/chief-of-staff-macos-sandbox/CHANGELOG.md", true],
      ["code/packages/rust/chief-of-staff-net-fetch/CHANGELOG.md", true],
      ["code/packages/rust/chief-of-staff-notification-approval/CHANGELOG.md", true],
      ["code/packages/rust/chief-of-staff-orchestrator-core/CHANGELOG.md", true],
      ["code/packages/rust/chief-of-staff-pipeline-bindings/CHANGELOG.md", true],
      ["code/packages/rust/chief-of-staff-process-hardening/CHANGELOG.md", true],
      ["code/packages/rust/chief-of-staff-process-supervisor/CHANGELOG.md", true],
      ["code/packages/rust/chief-of-staff-secure-host-channel/CHANGELOG.md", false],
      ["code/packages/rust/chief-of-staff-service-reconciler/CHANGELOG.md", true],
      ["code/packages/rust/chief-of-staff-service-registry/CHANGELOG.md", true],
      ["code/packages/rust/chief-of-staff-skill-package/CHANGELOG.md", true],
      ["code/packages/rust/chief-of-staff-skill-parser/CHANGELOG.md", true],
      ["code/packages/rust/chief-of-staff-skill-runtime/CHANGELOG.md", true],
      ["code/packages/rust/chief-of-staff-smart-home-tools/CHANGELOG.md", true],
      ["code/packages/rust/chief-of-staff-spawn-isolation/CHANGELOG.md", true],
      ["code/packages/rust/chief-of-staff-tool-api/CHANGELOG.md", true],
      ["code/packages/rust/chief-of-staff-tool-audit-store/CHANGELOG.md", false],
      ["code/packages/rust/chief-of-staff-trust-checker/CHANGELOG.md", true],
      ["code/packages/rust/chief-of-staff-vault-dispatch/CHANGELOG.md", true],
      ["code/packages/rust/chief-of-staff-vault-runtime/CHANGELOG.md", true],
      ["code/packages/rust/chief-of-staff-vault-secret-store/CHANGELOG.md", true],
      ["code/packages/rust/chief-of-staff-windows-sandbox/CHANGELOG.md", true],
      ["code/packages/rust/embeddable-tcp-server/CHANGELOG.md", true],
      ["code/packages/rust/native-event-core/CHANGELOG.md", true],
      ["code/packages/rust/smart-home-automation-runtime/CHANGELOG.md", false],
      ["code/packages/rust/smart-home-core/CHANGELOG.md", true],
      ["code/packages/rust/smart-home-platform-http/CHANGELOG.md", true],
      ["code/packages/rust/smart-home-runtime/CHANGELOG.md", false],
      ["code/packages/rust/stream-reactor/CHANGELOG.md", true],
      ["code/packages/rust/tls-platform/CHANGELOG.md", true],
      ["code/packages/rust/transport-platform/CHANGELOG.md", true],
      ["code/packages/rust/vault-leases/CHANGELOG.md", true],
      ["code/packages/rust/vault-sealed-store/CHANGELOG.md", true],
      ["code/packages/typescript/chief-of-staff-channel-crypto/CHANGELOG.md", true],
      ["code/packages/typescript/chief-of-staff-channel-epoch-activation/CHANGELOG.md", true],
      ["code/packages/typescript/chief-of-staff-channel-store/CHANGELOG.md", true],
      ["code/packages/typescript/chief-of-staff-sdk/CHANGELOG.md", true],
      ["code/packages/typescript/forme-plugin-host/CHANGELOG.md", true],
      // Same bullet shape; sharded before adding a release-workflow entry.
      ["code/programs/typescript/web-app-scaffold-generator/CHANGELOG.md", true],
    ] as const
  ).map(
    ([path, newestFirst]): DocShardPlan => ({
      path,
      headingLevel: 2,
      newestFirst,
      entryShape: "bullet",
    }),
  ),
  // 4 `##` version sections, sharded on main by the semver fix (#22960). Below
  // the usual entry floor, see SMALL_DOCUMENT_FLOORS in the tests.
  {
    path: "code/programs/typescript/engram-electron/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  // The IIR work (LANG83 A3, the host byte ops, onwards) has many branches
  // adding an entry to these Rust package changelogs, so they are sharded once
  // here. Every one is newest-first `##` sections.
  {
    path: "code/packages/rust/aot-core/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    path: "code/packages/rust/iir-to-jvm-class-file/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    path: "code/packages/rust/iir-to-cil-bytecode/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    path: "code/packages/rust/iir-to-beam/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    path: "code/packages/rust/riscv-backend/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
];

// ---------------------------------------------------------------------------
// What CI guards, derived from the table (REPO01 1a-ii)
// ---------------------------------------------------------------------------
//
// `--check` cannot see two failures, because both leave a tree that still
// rebuilds: a DELETED shard of an append-only history (the remaining shards
// join fine), and a rendered aggregate that has been committed again (it may
// be perfectly in sync). CI catches them with git, not with this package:
//
//   git diff --no-renames --diff-filter=D <base>...<head> -- <append-only globs>
//   git ls-files -- <render targets>
//
// Both lists used to be typed out by hand in the books workflow, and both
// drifted: Hindi had a plan and 72 committed shards and appeared in neither,
// so a pull request deleting its whole history would have passed. They are
// computed here instead, so a new plan is guarded the moment it exists.
//
// Every value is a literal repository path or a literal path plus `/*.md`.
// None starts with `:`, so git never reads one as pathspec magic; a test pins
// the character set.

/** One git pathspec glob per append-only document's shard directory. */
export function appendOnlyShardGlobs(plans: readonly DocShardPlan[] = DOC_SHARD_PLANS): string[] {
  return plans
    .filter((plan) => plan.appendOnly !== false)
    .map((plan) => `${docShardDirectoryFor(plan.path)}/*.md`);
}

/** Every rendered aggregate path, none of which may ever be tracked. */
export function renderTargets(plans: readonly DocShardPlan[] = DOC_SHARD_PLANS): string[] {
  return plans.map((plan) => plan.path);
}
