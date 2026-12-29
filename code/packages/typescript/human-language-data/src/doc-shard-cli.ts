// doc-shard-cli — split a Markdown document into `X.d/`, render a local
// aggregate, or validate the shards (spec: HL21, extended by HL22/HL23).
//
// ---------------------------------------------------------------------------
// What this is for
// ---------------------------------------------------------------------------
//
// `src/doc-shard.ts` taught this package to split and rejoin a Markdown
// document. This is the other half: the tool that moves a document between the
// two forms and, more importantly, the `--check` that stops them drifting apart.
//
// The compromise is the same one `shard-cli` makes, and compromises rot when
// nobody remembers what they bought:
//
//   * `BACKLOG.d/` and `CHANGELOG.d/` are the SOURCE OF TRUTH. They are what
//     authors edit, and the reason they exist is that one file per entry means
//     five parallel level-authoring agents touch five different files.
//   * `BACKLOG.md` and `CHANGELOG.md` are optional LOCAL RENDERED VIEWS. They
//     are gitignored and must never be committed.
//
// Unlike `core/spine.json`, neither aggregate has a runtime consumer. Keeping
// them tracked therefore bought no delivery capability and preserved exactly
// the shared-file conflict the shards were meant to remove. HL23 deletes the
// tracked copies. Relative documentation links now point at the shard directory,
// and the repository policy recognises `CHANGELOG.d/_meta.md` as the package's
// changelog entry point. `--unshard` remains available when a reader wants one
// searchable file, but its output is local and ignored.
//
// ---------------------------------------------------------------------------
// Why the round trip is byte-exact, and why that is cheap here
// ---------------------------------------------------------------------------
//
// `unshard(shard(x))` must equal `x` byte for byte, or the two forms cannot both
// be trusted and `--check` becomes noise that people learn to ignore.
//
// On the JSON side that took work: `JSON.stringify(value, null, 2) + "\n"` had
// to be verified to reproduce the committed bytes, and the array had to be the
// last top-level key so it would land back where it started. None of that
// applies to prose. This tool never re-serializes anything — it slices the
// file's bytes at heading boundaries and writes the slices out verbatim, so the
// rebuild is `concat`, and `concat(split(x)) === x` for the same reason cutting
// a rope and taping it back together gives you the rope. `splitDocument`
// asserts it anyway, on every run.
//
// The migration therefore introduces NO normalization whatsoever. The
// regenerated monoliths are byte-identical to the pre-migration files, which was
// demonstrated by diffing them rather than by reasoning about them.

// `existsSync` is deliberately NOT imported. It uses `stat`, so it follows
// symlinks and reports a dangling link as absent — which silently skipped a
// guard placed behind it, twice, in two consecutive review rounds of the JSON
// sharder. Use `statIfPresent` below. Leaving the import out makes the next
// reach for it a compile error rather than a judgement call.
import {
  lstatSync,
  mkdirSync,
  readFileSync,
  readdirSync,
  realpathSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { createHash } from "node:crypto";
import { basename, dirname, join, normalize, relative as pathRelative, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { reportableFilename } from "./constants.js";
import { assertRelativeManifestPath } from "./manifest-path.js";
import {
  DOC_META_SHARD,
  type DocShardPlan,
  assertRealDocFile,
  docShardContents,
  docShardDirectoryFor,
  docSplitAt,
  isDocSharded,
  isValidDocShardName,
  joinDocShards,
  listDocShardNames,
  readDocShards,
  readDocumentFile,
} from "./doc-shard.js";

/**
 * The repository root.
 *
 * Not `defaultCurriculumRoot()`, and that difference is the one structural thing
 * this CLI does that `shard-cli` does not. The two documents live in two
 * different trees — one under `code/learning/human-languages`, one under
 * `code/packages/typescript/human-language-data` — so there is no single
 * narrower anchor that contains both.
 *
 * Widening the root widens what a path could reach, so the CLI never accepts an
 * arbitrary path to operate on: `--shard <path>` FILTERS `DOC_SHARD_PLANS` by
 * exact match and refuses anything not already in the table. A path that is not
 * a plan cannot be written, whatever it says. `safeDocumentPath` below is
 * belt-and-braces on top of that, applied to the table's own entries so that a
 * later edit to the table cannot quietly introduce an escape.
 *
 * The `..` count is the same from `src/` and from `dist/`, because `tsc` emits
 * `dist/` as a sibling of `src/` with `rootDir: "./src"`. That was checked
 * against `tsconfig.json`, not assumed — a CLI that resolves a different root
 * when compiled than when tested is a bug that only ever appears in CI.
 */
export function defaultRepoRoot(): string {
  const here = dirname(fileURLToPath(import.meta.url));
  // src|dist -> human-language-data -> typescript -> packages -> code -> repo
  return resolve(here, "..", "..", "..", "..", "..");
}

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
    path: "code/packages/rust/board-vm-client/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
    entryShape: "bullet",
  },
  {
    path: "code/packages/rust/board-vm-browser/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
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
  // The Board VM IR and runtime changelogs, sharded before new entries so that
  // concurrent bytecode and runtime changes add separate files.
  {
    path: "code/packages/rust/board-vm-ir/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    path: "code/packages/rust/board-vm-runtime/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    path: "code/packages/rust/board-vm-device/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    path: "code/packages/rust/board-vm-protocol/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    path: "code/packages/rust/board-vm-loopback/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    path: "code/packages/rust/board-vm-tcp-server/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    path: "code/packages/rust/board-vm-uno-r4-uart/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    path: "code/packages/rust/board-vm-uno-r4-usb-cdc/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    path: "code/packages/ruby/board_vm/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    path: "code/packages/rust/board-vm-esp32/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    path: "code/packages/rust/board-vm-pico/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    path: "code/packages/rust/board-vm-uno-r4/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  // Two more Board VM crates, sharded before the entries that record their
  // tests' move to budget stops at backward jumps. Each had one `## Unreleased`
  // section, which becomes its first shard.
  {
    path: "code/packages/rust/board-vm-uno-r4-firmware/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    path: "code/packages/rust/board-vm-host/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  // Board VM V2 train C: the line backend's shards.
  {
    path: "code/packages/rust/board-vm-line-backend/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  // Board VM V2 train C: the line backend's shards.
  {
    path: "code/packages/board-vm-line-backend/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  // Board VM V2 train B: shard directories that started sharded and had no plan.
  {
    path: "code/fixtures/board-vm/devices/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    path: "code/fixtures/board-vm/esp32-bench/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    path: "code/packages/rust/board-vm-arduino/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    path: "code/packages/rust/board-vm-esp32-firmware/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    path: "code/packages/rust/board-vm-fake-peripherals/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    path: "code/packages/rust/board-vm-pico-firmware/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    path: "code/packages/rust/board-vm-targets/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  // Board VM V2 train A: shard directories that started sharded and had no plan.
  {
    path: "code/packages/awk/board_vm_session/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    path: "code/packages/elixir/board_vm/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    path: "code/packages/lua/board_vm_session/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    path: "code/packages/python/board-vm-native/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    path: "code/packages/rust/board-vm-asm/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    path: "code/packages/rust/board-vm-cli/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    path: "code/packages/rust/board-vm-eject/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    path: "code/packages/rust/board-vm-port-tests/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    path: "code/packages/rust/board-vm-serial/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    path: "code/packages/rust/board-vm-session/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    path: "code/packages/rust/board-vm-stream/CHANGELOG.md",
    headingLevel: 2,
    newestFirst: true,
  },
  {
    path: "code/packages/rust/board-vm-language-core/CHANGELOG.md",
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

const BACKLOG_PATH = "code/learning/human-languages/BACKLOG.md";
const BACKLOG_FINGERPRINT_CUTOVER_RANK = 5_000;
const BACKLOG_HEADING = /^## HL-C([0-9]+)(?:-([0-9a-f]{8}))? — (\S(?:.*\S)?)$/u;

/**
 * Allocate the stable id for a new backlog subject.
 *
 * The decimal portion preserves the familiar chronological sequence. The
 * subject fingerprint is the concurrency-safe identity: two branches may both
 * select the same next number, but different subjects cannot silently claim the
 * same id. NFC makes the result independent of canonically equivalent Unicode
 * input, while retaining case and punctuation keeps genuinely different titles
 * distinct.
 */
export function backlogIdForSubject(sequence: number, subject: string): string {
  const normalized = subject.normalize("NFC").trim();
  if (!Number.isSafeInteger(sequence) || sequence < 1) {
    throw new Error(`backlog id sequence must be a positive safe integer, got ${sequence}`);
  }
  if (normalized.length === 0) {
    throw new Error("backlog id subject must not be empty");
  }
  const fingerprint = createHash("sha256")
    .update(normalized, "utf8")
    .digest("hex")
    .slice(0, 8);
  return `HL-C${sequence}-${fingerprint}`;
}

/** Validate post-cutover backlog headings without rewriting historical shards. */
export function backlogIdentityErrors(shards: ReadonlyMap<string, string>): string[] {
  const errors: string[] = [];
  const seen = new Map<string, string>();
  for (const [name, body] of shards) {
    if (name === DOC_META_SHARD) continue;
    const rank = Number.parseInt(name.slice(0, 5), 10);
    if (rank <= BACKLOG_FINGERPRINT_CUTOVER_RANK) continue;
    const heading = body.split("\n", 1)[0];
    const match = BACKLOG_HEADING.exec(heading);
    if (match === null || match[2] === undefined) {
      errors.push(
        `${name}: new backlog headings must use ` +
          "'## HL-C<number>-<subject fingerprint> — <subject>'",
      );
      continue;
    }
    const [, sequence, fingerprint, subject] = match;
    const expected = backlogIdForSubject(Number(sequence), subject);
    const actual = `HL-C${sequence}-${fingerprint}`;
    if (actual !== expected) {
      errors.push(`${name}: backlog id '${actual}' must be '${expected}' for subject '${subject}'`);
      continue;
    }
    const previous = seen.get(actual);
    if (previous !== undefined) {
      errors.push(`${name}: backlog id '${actual}' is already owned by ${previous}`);
    } else {
      seen.set(actual, name);
    }
  }
  return errors;
}

function nextBacklogId(root: string, subject: string): string {
  const plan = DOC_SHARD_PLANS.find((candidate) => candidate.path === BACKLOG_PATH)!;
  const document = safeDocumentPath(root, plan.path);
  const shards = readDocShards(document, plan);
  if (shards === null) throw new Error(`${BACKLOG_PATH}: shard directory is missing`);
  let maximum = 0;
  for (const body of shards.values()) {
    const match = /^## HL-C([0-9]+)/u.exec(body);
    if (match !== null) maximum = Math.max(maximum, Number(match[1]));
  }
  return backlogIdForSubject(maximum + 1, subject);
}

/**
 * `lstatSync`, or `undefined` if the path is not there at all.
 *
 * The replacement for `existsSync` throughout this file. `existsSync` uses
 * `stat`, which follows symlinks, so a DANGLING link reads as "not there" and
 * every guard placed behind one is skipped. `lstatSync` describes the link
 * itself, which is the thing being asked about.
 */
function statIfPresent(path: string): ReturnType<typeof lstatSync> | undefined {
  try {
    return lstatSync(path);
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code === "ENOENT") return undefined;
    throw error;
  }
}

/**
 * Resolve a document path inside the repository root, or throw.
 *
 * Lifted from `shard-cli`'s `safeLedgerPath`, for the same reason and with the
 * same shape. Containment is decided AFTER `resolve`, never by inspecting the
 * input string for `..` — `a/b/../../../etc` contains no leading `..` and still
 * escapes.
 *
 * `assertRelativeManifestPath` runs FIRST and is the part that is easy to think
 * unnecessary. `path.relative()` is not a containment check on Windows: when the
 * two paths sit on different roots it cannot express the journey as `..` steps,
 * so it returns the target unchanged. `relative('C:\\repo', 'D:\\evil.md')` is
 * `'D:\\evil.md'`, which is neither `".."` nor `"../"`-prefixed and sails
 * through the lexical test below. UNC paths (`\\server\share\evil.md`) do the
 * same, and turn a build step into an outbound write.
 *
 * `isAbsolute` alone cannot express that rule either, because it is
 * PLATFORM-DEPENDENT: on POSIX `D:\evil.md` is an ordinary relative filename, so
 * the check silently does nothing. The shared helper applies the drive-letter
 * and UNC patterns on EVERY platform, so the rule a document path must satisfy
 * is the same wherever it is read, and the seven CLIs in this package now share
 * one definition of it rather than seven.
 */
export function safeDocumentPath(root: string, relative: string): string {
  assertRelativeManifestPath(
    relative,
    `doc-shard-cli: document path must be relative to the repository root, got '${relative}'`,
  );
  const output = resolve(root, relative);
  const fromRoot = normalize(pathRelative(resolve(root), output)).replaceAll("\\", "/");
  if (
    fromRoot === "" ||
    fromRoot === ".." ||
    fromRoot.startsWith("../") ||
    !fromRoot.endsWith(".md")
  ) {
    throw new Error(`doc-shard-cli: unsafe document path '${relative}'`);
  }

  // And now the part that lexical containment cannot see.
  //
  // `lstat` does not follow the FINAL component — which is what every other
  // guard in this feature checks — but it follows every component BEFORE it. So
  // `BACKLOG.d` committed as a link is refused, and `human-languages` committed
  // as a link sails through: `rmSync` deletes out-of-tree files and
  // `writeFileSync` overwrites them, with every earlier guard satisfied.
  //
  // Only `realpath` can see this. Resolving the PARENT closes every intermediate
  // component at once, and returning the resolved path means the downstream
  // operations act on the real location rather than re-walking the links.
  //
  // Comparing realpath to realpath, not realpath to `root`, matters: on macOS
  // `/var` is a link to `/private/var`, so a checkout under a symlinked path
  // would otherwise fail this check for no reason. This repository is routinely
  // checked out under OneDrive on Windows and under `/tmp` worktrees on CI,
  // both of which are exactly that situation.
  const realParent = realpathSync(dirname(output));
  const inside = normalize(pathRelative(realpathSync(root), realParent)).replaceAll("\\", "/");
  if (inside === ".." || inside.startsWith("../")) {
    throw new Error(
      `doc-shard-cli: '${relative}' resolves outside the repository root — ` +
        `a parent directory is a symbolic link`,
    );
  }
  return join(realParent, basename(output));
}

/**
 * The document bytes that the shards on disk currently mean.
 *
 * Pure enough to be the shared definition: `--unshard` writes what this returns
 * and `--check` validates against what this returns, so the two cannot disagree
 * about what the shards say.
 */
export function unshardDocContents(root: string, plan: DocShardPlan): string {
  const monolith = safeDocumentPath(root, plan.path);
  const shards = readDocShards(monolith, plan);
  if (shards === null) {
    throw new Error(`${plan.path}: no ${docShardDirectoryFor(plan.path)} to rebuild from`);
  }
  return joinDocShards(shards, plan);
}

/**
 * Split a document into its `.d/` directory.
 *
 * THE GATE HERE IS `isDocSharded`, NOT `existsSync`, and the difference is the
 * whole security of this function. `existsSync` FOLLOWS symlinks, so with
 * `BACKLOG.d` committed as a symlink — which git tracks as a first-class object,
 * so a pull request can contain one — an `existsSync`-gated cleanup would delete
 * every `*.md` in the link's TARGET and then write shards there. Pointed at a
 * notes directory or a sibling checkout, `npm run shard:docs` on that branch is
 * arbitrary file deletion. `listDocShardNames`'s per-entry symlink check does
 * not help: entries reached THROUGH a symlinked parent report
 * `isSymbolicLink() === false`.
 *
 * `isDocSharded` uses `lstatSync` and throws on a link, so the whole branch is
 * refused before anything is unlinked. This is the JSON sharder's lesson applied
 * without having to relearn it: a guard that lives only in the reader is a guard
 * the writer forgets, and the writer is the dangerous one.
 */
export function shardDocument(root: string, plan: DocShardPlan): string[] {
  const monolith = safeDocumentPath(root, plan.path);
  const text = readDocumentFile(monolith);
  const contents = docShardContents(text, plan);
  const dir = docShardDirectoryFor(monolith);

  // Remove shards the document no longer produces. Leaving them behind would
  // make the next `--check` fail with an entry nobody can find in the source —
  // the "unexpected stale shard" case `modality-cli` already guards.
  if (isDocSharded(monolith)) {
    const existing = listDocShardNames(monolith, plan);
    const legacy = existing.filter((name) => !isValidDocShardName(name));
    if (legacy.length > 0) {
      throw new Error(
        `${plan.path}: cannot reshard ${legacy.length} append-only legacy fragment(s); ` +
          `add a strict rank/slug/digest shard instead`,
      );
    }
    for (const name of existing) rmSync(join(dir, name));
  } else if (statIfPresent(dir) !== undefined) {
    // `isDocSharded` returned false for a reason other than "absent" only if
    // something that is not a directory is squatting on the name. Refuse it
    // rather than letting `mkdirSync(..., { recursive: true })` no-op over it.
    throw new Error(`doc-shard-cli: '${dir}' exists and is not a directory`);
  }

  mkdirSync(dir, { recursive: true });
  const written: string[] = [];
  for (const [name, body] of contents) {
    // `wx` is O_EXCL, which does not follow symlinks and fails if the path
    // exists. Between the `rmSync` above and this write, anyone able to write
    // into the shard directory could otherwise plant a symlink at a shard name
    // and have the write follow it. Every name was just removed, so a collision
    // here means someone else is writing concurrently — which should fail the
    // run, not be papered over.
    writeFileSync(join(dir, name), body, { encoding: "utf8", flag: "wx" });
    written.push(name);
  }
  return written;
}

/**
 * Render a local monolith from the shards. Returns the bytes written.
 *
 * An existing target must be a real file because `O_TRUNC` follows symlinks.
 * An absent target is created with `wx`: `safeDocumentPath` already proved its
 * parent remains inside the checkout, and exclusive creation closes the race in
 * which another process plants a symlink between the absence check and write.
 */
export function unshardDocument(root: string, plan: DocShardPlan): string {
  const body = unshardDocContents(root, plan);
  const monolith = safeDocumentPath(root, plan.path);
  if (statIfPresent(monolith) === undefined) {
    writeFileSync(monolith, body, { encoding: "utf8", flag: "wx" });
  } else {
    assertRealDocFile(monolith);
    writeFileSync(monolith, body, "utf8");
  }
  return body;
}

export function runDocShardCli(
  args = process.argv.slice(2),
  root = defaultRepoRoot(),
): number {
  const usage =
    "usage: doc-shard-cli (--shard <path> | --unshard <path> | --check [<path>] | --backlog-id <subject>)\n";
  const mode = args[0];
  if (mode !== "--shard" && mode !== "--unshard" && mode !== "--check" && mode !== "--backlog-id") {
    process.stderr.write(usage);
    return 2;
  }
  if ((mode === "--shard" || mode === "--unshard") && args.length !== 2) {
    process.stderr.write(usage);
    return 2;
  }
  if (mode === "--check" && args.length > 2) {
    process.stderr.write(usage);
    return 2;
  }
  if (mode === "--backlog-id") {
    if (args.length !== 2) {
      process.stderr.write(usage);
      return 2;
    }
    process.stdout.write(`${nextBacklogId(root, args[1])}\n`);
    return 0;
  }

  const requested = args[1];
  const plans = requested
    ? DOC_SHARD_PLANS.filter((plan) => plan.path === requested.replaceAll("\\", "/"))
    : DOC_SHARD_PLANS;
  if (requested && plans.length === 0) {
    process.stderr.write(
      `doc-shard-cli: '${requested}' is not a sharded document. ` +
        `Known: ${DOC_SHARD_PLANS.map((plan) => plan.path).join(", ")}\n`,
    );
    return 2;
  }

  let failed = false;
  for (const plan of plans) {
    if (mode === "--shard") {
      const written = shardDocument(root, plan);
      process.stdout.write(`sharded ${plan.path} into ${written.length} files\n`);
      continue;
    }
    if (mode === "--unshard") {
      unshardDocument(root, plan);
      process.stdout.write(`rebuilt ${plan.path}\n`);
      continue;
    }

    // --check: can the committed shards produce one structurally complete
    // document? The rendered monolith is optional and deliberately untracked.
    const monolith = safeDocumentPath(root, plan.path);
    if (!isDocSharded(monolith)) {
      process.stderr.write(`${plan.path}: ${docShardDirectoryFor(plan.path)} is missing\n`);
      failed = true;
      continue;
    }
    const expected = unshardDocContents(root, plan);
    if (plan.path === BACKLOG_PATH) {
      const shards = readDocShards(monolith, plan)!;
      for (const error of backlogIdentityErrors(shards)) {
        process.stderr.write(`${plan.path}: ${error}\n`);
        failed = true;
      }
    }
    const shardCount = listDocShardNames(monolith, plan).length - 1; // `_meta.md`
    const sectionCount = docShardContents(expected, plan).size - 1;
    if (sectionCount !== shardCount) {
      // `docSplitAt`, not `plan.headingLevel`: the gate above is already
      // shape-aware, so only the MESSAGE would lie. For a bullet plan it would
      // report "exactly one level-2 section" about a document that has no
      // level-2 sections, sending the reader to hunt for `##` headings in a
      // file with one. The last surviving `headingLevel` read outside
      // `docSplitAt`, and exactly the divergence `entryStartPattern` exists to
      // stop.
      const at = docSplitAt(plan);
      process.stderr.write(
        `${plan.path}: ${shardCount} section shard(s) rebuild as ${sectionCount} section(s). ` +
          `Each non-meta shard must contain exactly one ` +
          `${at === "bullet" ? "top-level bullet entry" : `level-${at} section`}.\n`,
      );
      failed = true;
    }

    // If a developer rendered a local aggregate, validate it rather than letting
    // a stale ignored file masquerade as current history. Its absence is the
    // normal state of a clean checkout and is not an error.
    //
    // `lstatSync`, not `existsSync`, for the third time in this file: a dangling
    // link is invisible to `existsSync`, so the guard behind one never runs.
    if (statIfPresent(monolith) !== undefined) {
      assertRealDocFile(monolith);
      const actual = readFileSync(monolith, "utf8");
      if (actual !== expected) {
        process.stderr.write(
          `${plan.path}: local rendered monolith is stale. ` +
            `Run 'npm run unshard:docs -- ${plan.path}'. Do not commit the result.\n`,
        );
        failed = true;
      }
    }

    // And the reverse direction: a file in the shard directory that the join
    // silently ignored.
    //
    // This deliberately does NOT compare filenames against what `--shard` would
    // emit today, which is what the JSON `--check` does. Filenames here carry an
    // ordinal that authors are expected to choose by hand — an entry wedged in
    // as `00155-…` is a legitimate, conflict-free way to insert between two
    // others, and HL21 §2.2 explicitly promises that passes without a renumber.
    // Requiring canonical names would break that promise, and would also fail
    // any shard whose heading was edited without its file being renamed.
    //
    // A missing or corrupted `.md` shard needs no separate check: the rebuilt
    // document IS the shards, so losing one shows up immediately in the byte
    // comparison above. What that comparison cannot see is a file the join never
    // looked at. `listDocShardNames` takes only `*.md`, so an entry saved as
    // `.markdown`, `.txt` or `.md.orig` — the last being what a botched merge
    // leaves behind — sits in the directory looking like content and contributes
    // nothing. The document still rebuilds cleanly, which is exactly why nobody
    // would notice.
    const ignored = readdirSync(docShardDirectoryFor(monolith), { withFileTypes: true })
      .filter((entry) => !entry.isDirectory() && !entry.name.endsWith(".md"))
      .map((entry) => entry.name);
    for (const name of ignored) {
      process.stderr.write(
        `${plan.path}: ${reportableFilename(name)} is in ${docShardDirectoryFor(plan.path)} but is not ` +
          `a *.md shard, so its contents are not in the document. Rename it or remove it.\n`,
      );
      failed = true;
    }
  }
  return failed ? 1 : 0;
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  process.exitCode = runDocShardCli();
}
