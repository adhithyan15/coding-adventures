import { afterAll, afterEach, describe, expect, it, vi } from "vitest";
import { cpSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join, relative, sep } from "node:path";
import { tmpdir } from "node:os";
import { runCompletionPlan, runCompletionPlanAsync } from "../src/plan-cli.js";
import { defaultCurriculumRoot, loadLanguageRegistry } from "../src/loader.js";
import { EXAM_INVENTORY_META_OWNER } from "../src/exam-inventory-shards.js";

// `plan-cli` had no test file at all, so every one of the security review's dirty
// controls left the suite green. These pin the coupling the review found: the
// presence list, the coverage measurement, and what happens when they disagree.

const roots: string[] = [];
// Undo for every edit a case makes to the SHARED corpus below, newest first.
const restores: Array<() => void> = [];
// The cleanup states its own budget, as every case below does. The package-wide
// 30s `hookTimeout` covered the per-case corpus deletes until the Sanskrit, Italian
// and French A2 tranches added some 6,000 files between them. After that, a delete
// overran 30s on a loaded CI runner while the test it followed had passed, so the
// hook failed even though nothing asserted wrongly. The hook keeps the same 120s as
// the cases it cleans up after. It now deletes only the small inventories-only
// fixture and rewrites at most one edited file; the full copy is deleted once, in
// `afterAll` at the bottom of this file.
afterEach(() => {
  // Each step runs even if an earlier one throws, so one failed restore cannot
  // leave the next case a corrupted copy or strand a private corpus on disk.
  // The first error is rethrown once everything has had its turn.
  const errors: unknown[] = [];
  const attempt = (step: () => void) => {
    try {
      step();
    } catch (error) {
      errors.push(error);
    }
  };
  for (const restore of restores.splice(0).reverse()) attempt(restore);
  for (const root of roots.splice(0)) attempt(() => rmSync(root, { recursive: true, force: true }));
  attempt(() => vi.restoreAllMocks());
  if (errors.length > 0) throw errors[0];
}, 120_000);

// What the plan CLI never reads, so a case's copy can leave it behind.
//
// These are build products and ledgers of build products. They make up close to
// half of the corpus's files, and copying and then deleting them was most of what
// each case spent. They were found by tracing every fs read the plan makes over
// the real corpus:
//   - per track: the spoken narration export, and the generated book chapters and
//     figures (the plan reads only book/frontmatter.tex and book/backmatter.tex,
//     to tell which tracks have a book at all);
//   - in core/: the modality manifest and the generated book, narration and figure
//     hash ledgers, plus the book-generation targets.
//
// A list like this goes stale silently if the CLI later starts reading one of
// these paths. So the second case below runs the plan on a pruned copy and on the
// real corpus, and requires byte-identical output. A pruning mistake fails there,
// and is not left to look like a planner change in a later case.
const NEVER_READ_TRACK_DIRS = new Set(["narration"]);
const NEVER_READ_BOOK_DIRS = new Set(["chapters", "figures"]);
const NEVER_READ_CORE_DIRS = new Set([
  "lesson-modality",
  "generated-book-hashes",
  "generated-narration-hashes",
  "generated-figure-hashes.d",
  "book-generation.d",
]);

function readByPlan(source: string): boolean {
  const parts = relative(defaultCurriculumRoot(), source).split(sep);
  if (parts[0] === "core") return !NEVER_READ_CORE_DIRS.has(parts[1] ?? "");
  if (NEVER_READ_TRACK_DIRS.has(parts[1] ?? "")) return false;
  return !(parts[1] === "book" && NEVER_READ_BOOK_DIRS.has(parts[2] ?? ""));
}

function copyCorpus(inventoriesOnly: boolean): string {
  const root = mkdtempSync(join(tmpdir(), "hl-plan-"));
  try {
    copyInto(root, inventoriesOnly);
  } catch (error) {
    // A copy that fails partway must not leave its temp directory behind: the
    // caller never receives the path, so no afterEach/afterAll could remove it.
    rmSync(root, { recursive: true, force: true });
    throw error;
  }
  return root;
}

function copyInto(root: string, inventoriesOnly: boolean): void {
  if (inventoriesOnly) {
    // The same NEVER_READ_* pruning applies here. core/ alone is about 26,500
    // files, and about 25,500 of them are the modality manifest and the
    // generated hash ledgers the plan never opens. Copying those (and then
    // deleting them in afterEach) was nearly all this fixture spent, and it
    // pushed the duplicated-inventory case past its budget on a loaded machine
    // while the assertion itself had passed. The second case's identical-output
    // check is what keeps this filter honest.
    for (const directory of ["core", "concepts", "data"]) {
      cpSync(join(defaultCurriculumRoot(), directory), join(root, directory), {
        recursive: true,
        filter: readByPlan,
      });
    }
    // The assessment-prerequisite screen now verifies that every registered
    // track directory exists before reporting its missing artifacts. Preserve
    // that real directory boundary without copying lessons: this fixture is
    // intentionally an inventory-only corpus with every mock still absent.
    for (const track of loadLanguageRegistry(root).languages) {
      if (typeof track.id !== "string" || !/^[a-z][a-z0-9-]*$/.test(track.id)) {
        throw new Error(`inventory fixture: unsafe track id '${String(track.id)}'`);
      }
      mkdirSync(join(root, track.id));
    }
  } else {
    cpSync(defaultCurriculumRoot(), root, { recursive: true, filter: readByPlan });
  }
}

/** A small corpus of the inventory ledgers alone, private to one case. */
function inventoriesOnlyCorpus(): string {
  const root = copyCorpus(true);
  roots.push(root);
  return root;
}

// ONE pruned full-corpus copy for the whole file, made at import.
//
// Every case used to make its own. Each copy is about 85,000 files: some 20s to
// copy and 9s to delete on an idle machine, which a loaded runner multiplies.
// Four cases paid that four times over, and the first case paid it inside its own
// 120s budget, on top of two full plan runs, which is how it came to sit near that
// budget under contention while every assertion held.
//
// Nothing in this file needs a private copy. The plan only reads, so the clean
// cases can share one. The two cases that corrupt an inventory do it through
// `editInventory`, which records the file's exact original bytes and has
// `afterEach` write them back, so the next case sees the clean corpus again
// whether or not the edit's case passed. Import time carries no per-test budget;
// see lessons.d/whole-corpus-work-in-a-test-body-is-a-timeout-on-a.md.
const sharedRoot = copyCorpus(false);
afterAll(() => {
  rmSync(sharedRoot, { recursive: true, force: true });
}, 120_000);

// The plan over the clean shared copy, computed at most once.
//
// The first two cases need it at head 200 (the second compares it against the
// real corpus); the last case needs only its exit code, to show `--root` with a
// real value is fine before showing `--root --format` is refused. The exit code does not depend on
// the head size (it is non-zero only for an unreadable inventory), so the last
// case reads the same run instead of planning the whole corpus again. Memoising
// is safe because the shared copy is clean whenever no case is mid-edit, and the
// value is computed lazily, so either case alone still computes it for itself.
let cleanShared: Promise<{ code: number; out: string; err: string }> | undefined;
function cleanSharedRun(): Promise<{ code: number; out: string; err: string }> {
  cleanShared ??= runAsync(sharedRoot, 200);
  return cleanShared;
}

async function runAsync(root: string, headSize = 25): Promise<{ code: number; out: string; err: string }> {
  let out = "";
  let err = "";
  vi.spyOn(process.stdout, "write").mockImplementation((chunk) => ((out += chunk), true));
  vi.spyOn(process.stderr, "write").mockImplementation((chunk) => ((err += chunk), true));
  const code = await runCompletionPlanAsync(["--root", root, "--head", String(headSize)]);
  return { code, out, err };
}

function run(root: string, headSize = 25): { code: number; out: string; err: string } {
  let out = "";
  let err = "";
  vi.spyOn(process.stdout, "write").mockImplementation((chunk) => ((out += chunk), true));
  vi.spyOn(process.stderr, "write").mockImplementation((chunk) => ((err += chunk), true));
  const code = runCompletionPlan(["--root", root, "--head", String(headSize)]);
  return { code, out, err };
}

function editInventory(root: string, name: string, edit: (doc: Record<string, unknown>) => void): void {
  const path = join(root, "core", name);
  const original = readFileSync(path);
  // Registered BEFORE the write, so a throw from `edit` or the write still restores.
  restores.push(() => writeFileSync(path, original));
  const doc = JSON.parse(original.toString("utf8")) as Record<string, unknown>;
  edit(doc);
  writeFileSync(path, JSON.stringify(doc));
}

function committedInventoryPairs(root = defaultCurriculumRoot()): Set<string> {
  const directory = join(root, "core");
  return new Set(
    readdirSync(directory, { withFileTypes: true })
      .filter(
        (entry) =>
          entry.name.startsWith("exam-inventory-") &&
          (entry.name.endsWith(".json") || entry.name.endsWith(".d")),
      )
      .map((entry) => {
        const source = entry.name.endsWith(".d")
          ? join(directory, entry.name, EXAM_INVENTORY_META_OWNER)
          : join(directory, entry.name);
        const doc = JSON.parse(readFileSync(source, "utf8")) as {
          language?: string;
          level?: string;
        };
        return `${doc.language}/${doc.level}`;
      }),
  );
}

function committedInventorySummary(root = defaultCurriculumRoot()): {
  complete: number;
  partial: number;
  pairs: Set<string>;
} {
  const directory = join(root, "core");
  const statuses = new Map<string, boolean>();
  for (const entry of readdirSync(directory, { withFileTypes: true })) {
    if (
      !entry.name.startsWith("exam-inventory-") ||
      !(entry.name.endsWith(".json") || entry.name.endsWith(".d"))
    ) {
      continue;
    }
    const source = entry.name.endsWith(".d")
      ? join(directory, entry.name, EXAM_INVENTORY_META_OWNER)
      : join(directory, entry.name);
    const doc = JSON.parse(readFileSync(source, "utf8")) as {
      language?: string;
      level?: string;
      scope?: Record<string, { status?: string }>;
    };
    const pair = `${doc.language}/${doc.level}`;
    const complete =
      doc.scope !== undefined &&
      Object.keys(doc.scope).length > 0 &&
      Object.values(doc.scope).every((dimension) => dimension.status === "complete");
    statuses.set(pair, complete);
  }
  const complete = [...statuses.values()].filter(Boolean).length;
  return {
    complete,
    partial: statuses.size - complete,
    pairs: new Set(statuses.keys()),
  };
}

// What one full plan run over the whole corpus costs, per platform.
//
// The two clean-corpus cases run the complete plan (every lesson in every
// track). On Linux and Windows that fits 120 s with room, and
// it stays 120 s there so a real slowdown in the plan still fails fast.
//
// macOS gets 300 s. Its CI runner has 7 GB of RAM, so vitest.config.ts runs
// this package one file at a time there, and the whole package took 5,034 s
// against 929 s on Ubuntu (#21106, 2026-12-10). This file alone took 319 s,
// and "does not let an unreadable inventory look like an absent one" passed
// 120 s while every assertion held. The budget is for the same work on a
// slower machine; it does not hide a slower plan, which Linux still catches.
const FULL_PLAN_BUDGET = process.platform === "darwin" ? 300_000 : 120_000;

describe("the plan CLI", () => {
  it("leads French and German with their exam gap on a clean corpus", async () => {
    // HL16 adds one assessment-contract item per track ahead of content proxy
    // work. Ask for the complete enumerable queue so this test continues to
    // assert that the measured French/German exam gaps survive behind that gate.
    // The NEVER_READ_* guard that used to sit here is the next case.
    const { code, out } = await cleanSharedRun();
    expect(code).toBe(0);
    expect(out).toMatch(/exam-point — french/);
    expect(out).toMatch(/exam-point — german/);
    // Spanish USED to teach 100% of the points enumerated, so it got no
    // exam-point item at all. Enumerating the functional, notional and
    // orthographic dimensions took it to 223/273, so it now has 50 uncovered
    // points and joins the queue. That is the planner behaving correctly: the
    // work did not appear, it was always there and was invisible while the
    // target list covered one of four content dimensions.
    expect(out).toMatch(/exam-point — spanish/);
    // Hindi is the first Indic track with a target list, so it is the first one
    // whose exam gap is a MEASUREMENT rather than a proxy. It joins the queue
    // for the same reason Spanish did: the work was always there and was
    // invisible while no inventory named it.
    expect(out).toMatch(/exam-point — hindi/);
    expect(out).toMatch(/human-validation — marwadi/);
    // Curriculum progress does not make an unfinished B1 mock reviewable.
    // The completed pre-A1 forms remain eligible for their missing human review.
    expect(out).toMatch(/human-validate 2 of 2 pre-A1 full mock\(s\) for marwadi/);
    // Marathi joins with an A1 inventory of its own, so this is the first
    // exam-point item on a track with no external syllabus behind it.
    expect(out).toMatch(/exam-point — marathi/);
    // Telugu is the third track with no external syllabus behind it, and the
    // first whose inventory is bounded by the Spanish proxy ALONE: unlike Hindi
    // it has no timed mocks to mine, and unlike Marathi it has no task shapes
    // either. Its exam gap is still a measurement rather than a proxy, which is
    // the property this assertion pins.
    expect(out).toMatch(/exam-point — telugu/);
    // Still PARTIAL, and therefore still "0 complete": the pronunciation half
    // of phonology-orthography has no A1-only boundary in the source, so that
    // single dimension keeps the whole inventory partial. This is the HL20 rule
    // doing its job — three complete dimensions do not add up to a complete
    // file, and the inventory item is not suppressed.
    //
    // 4 -> 5 partial: Hindi A1 lands, and lands partial in all FOUR dimensions.
    // No Hindi awarding body publishes a content syllabus — DBHPS names its
    // examinations and prescribes readers, and stops — so the file is bounded by
    // the CEFR A1 descriptors and this project's own checked-in A1 mocks. A
    // wholly editorial inventory is exactly what `partial` is for.
    // 4 -> 5 partial: `exam-inventory-marathi-a1.json` is a PROJECT-DEFINED
    // equivalent, since `exam-levels.json` records Marathi as `basis: editorial`
    // with no widely-sat ladder. Every one of its four dimensions is partial and
    // says why, so it lands on exactly the same side of this gate as the three
    // externally-sourced files. An editorial basis buys no discount here, which
    // is the property that makes the number worth pinning.
    // 6 -> 7 partial: `exam-inventory-telugu-a1.json` lands, and lands partial in
    // all FOUR dimensions like the two Indic files before it. Its phonology
    // dimension is partial for a reason worth keeping visible — the track's sound
    // material lives in per-lesson `sounds:` front matter and in a reference page,
    // neither of which declares an atom, so no probe can reach it.
    // 7 -> 8 partial: `exam-inventory-tamil-a1.json` lands, partial in all four
    // for the same reason every proxy-derived file is: a proxy lends a level and
    // cannot close a dimension.
    // 8 -> 9 partial: `exam-inventory-sanskrit-a1.json` lands, and lands partial
    // in all four for that reason plus one of its own. Sanskrit's
    // `exam-levels.json` caveat says the traditional ladder is ordered by
    // grammar and text rather than by function, so the proxy cannot reach it at
    // all; the file carries a Register category that says so and a deliberately
    // uncovered point, SA-A1-RG-02, rather than pretending a functional
    // inventory measures a pariksha.
    // 9 -> 10 partial: `exam-inventory-kannada-a1.json`.
    // 10 -> 11 partial: `exam-inventory-malayalam-a1.json` lands, partial in all
    // four dimensions for the reason every proxy-derived file is. Malayalam's
    // `exam-levels.json` entry carries NO caveat, so unlike Sanskrit and Tamil
    // it has no external steer to answer; the file measures the corpus's own
    // register fields instead and claims a borrowed-against-inherited lexical
    // split rather than importing Tamil's diglossia column.
    // 11 -> 12 partial: `exam-inventory-french-a2.json` lands. It is the SECOND
    // A2 file and only the second file at any level above A1, and it is partial
    // in all four dimensions for a reason the German A2 file does not share:
    // Goethe publishes a finite ~1,300-item A2 word list to close a lexicon
    // against, and there is no published French equivalent. So its fifteen
    // lexical points are enumerated at the level of the DOMAIN, and every
    // covered one carries a note naming the exact set the corpus holds.
    //
    // AND THAT IS THE LAST TIME THIS NUMBER IS WRITTEN DOWN. HL-C315.
    //
    // The two entries above landed from branches that were open at the same
    // time. Each raised the literal from 10 to 11 and each was correct when it
    // was written, so git merged the assertion CLEANLY -- both sides said 11 --
    // and the agreed value was one short of the truth. A conflict would have
    // been the safe outcome; agreement was the dangerous one, and no gate can
    // see it, because the test still passes against a corpus it under-counts by
    // one file. HL-C310 removed the sibling `uncovered point(s)` literal for a
    // milder version of the same problem and left this one standing.
    //
    // A ratchet is not available: the numbers move whenever an inventory lands
    // or a partial inventory is source-closed, which is the work we most want.
    // Assert what the test actually owns -- every distinct written inventory is
    // counted exactly once, with its current complete/partial status -- against
    // a summary derived independently from the directory listing.
    const written = committedInventorySummary();
    expect(written.pairs.size).toBeGreaterThan(0);
    expect(out).toMatch(
      new RegExp(`${written.complete} complete and ${written.partial} partial of 138`),
    );
  }, FULL_PLAN_BUDGET);

  // Split out of the case above, which used to plan the WHOLE corpus twice in
  // one 120 s budget: once over the pruned shared copy (outside the real root,
  // so the lesson cache cannot serve it and every lesson is parsed) and once
  // over the committed corpus. On a 3-core macOS runner under full-suite load
  // the pair overran the budget while every assertion held. Each case now runs
  // one plan; the shared run is memoised, so whichever case runs first pays
  // for it and either case alone still computes everything it needs.
  it("plans the pruned shared copy exactly as it plans the committed corpus", async () => {
    // This guards NEVER_READ_* above. The plan only reads, so running it on the
    // committed corpus is safe, and the pruned copy must plan identically. If it
    // ever differs, one of those directories has become an input and must come
    // off the list.
    const pruned = await cleanSharedRun();
    vi.restoreAllMocks();
    // Both roots exercise the bounded source reads used by the shipped CLI.
    const real = await runAsync(defaultCurriculumRoot(), 200);
    expect(pruned).toEqual(real);
  }, FULL_PLAN_BUDGET);

  it("does not let an unreadable inventory look like an absent one", async () => {
    // The HIGH finding. `listExamInventories` lists any file that parses;
    // `loadExamInventory` is stricter. A file in the gap was listed as PRESENT
    // (so no `exam-inventory` item) and threw on load (so no `exam-point` item) —
    // the track vanished from both families while the report asserted its
    // inventory existed, silently, at exit 0.
    const root = inventoriesOnlyCorpus();
    // The plan projects one inventory per level per realized track. Keep
    // one authored lesson per track so the exact inventory counts still
    // exercise that projection without reparsing the complete curriculum.
    for (const { id } of loadLanguageRegistry(root).languages) {
      const source = join(defaultCurriculumRoot(), id, "lessons");
      const lesson = readdirSync(source, { withFileTypes: true })
        .filter((entry) => entry.isFile() && entry.name.endsWith(".md"))
        .map((entry) => entry.name)
        .sort()[0];
      if (lesson === undefined) throw new Error(`inventory fixture: no authored lesson in ${id}`);
      const target = join(root, id, "lessons");
      mkdirSync(target);
      cpSync(join(source, lesson), join(target, lesson));
    }
    editInventory(root, "exam-inventory-french-a1.json", (doc) => {
      doc.points = [];
    });
    // The counts under test come from the inventories and the registry.
    // The clean-corpus parity tests above exercise the lesson-dependent plan.
    const asynchronous = await runAsync(root);
    vi.restoreAllMocks();
    // Keep the synchronous API in the parity check with real inventory and
    // lesson inputs, including the diagnostics and exit status.
    expect(run(root)).toEqual(asynchronous);
    const { code, out, err } = asynchronous;
    expect(code).toBe(1);
    expect(err).toMatch(/french A1 inventory exists but could not be read/);
    // It comes BACK as an inventory to write, which is what the old comment
    // falsely claimed already happened.
    const written = committedInventorySummary();
    expect(out).toMatch(new RegExp(`${138 - written.complete}\\s+exam-inventory`));
    // 3 -> 4: French is the one made unreadable here, and Hindi A1 now sits
    // alongside Spanish and the two German files in the readable remainder.
    // 3 -> 4: Spanish A1, German A1, German A2 and Marathi A1 still parse; only
    // the French file was corrupted by this test.
    // 5 -> 6: Telugu A1 joins the readable remainder. The French file is still
    // the only one this test corrupts, so this number tracks the written total
    // minus exactly one.
    // 6 -> 7: Tamil A1 joins it too, on the same rule.
    // 7 -> 8: Sanskrit A1 joins it as well. French is still the only file this
    // test corrupts, so this number stays the written total minus exactly one.
    // 8 -> 9: Kannada A1 joins it, on the same rule.
    // 9 -> 10: Malayalam A1 joins it too, and 10 -> 11: French A2. Both landed
    // from branches open at the same time and both raised this literal to 10,
    // so it merged cleanly at a value one short of the truth -- the same silent
    // agreement described at length above. Derived from the same listing for
    // the same reason. `- 1` because this test corrupts exactly one file, which
    // is the property the sentence above has been asserting in prose since the
    // fourth entry; it is now asserted in code.
    const readablePartial = written.partial - 1;
    expect(out).toMatch(
      new RegExp(`${written.complete} complete and ${readablePartial} partial of 138`),
    );
    expect(out).toMatch(/1 exist but could not be READ/);
  }, FULL_PLAN_BUDGET);

  it("refuses an inventory whose points lost their probe key", () => {
    // `covered` is `probe !== null && …`, and a missing key is `undefined`, which
    // is not `null` — so an inventory with every probe deleted reported 100% and
    // suppressed its own work item. It never reached the try/catch. This is an
    // inventory schema refusal, not a lesson-coverage assertion: keep the real
    // inventory and registry but do not reparse every lesson under full-suite
    // load just to reach the same error. The clean-corpus cases above still
    // exercise the complete lesson path.
    const root = inventoriesOnlyCorpus();
    editInventory(root, "exam-inventory-french-a1.json", (doc) => {
      for (const point of doc.points as Record<string, unknown>[]) delete point.probe;
    });
    const { code, err } = run(root);
    expect(code).toBe(1);
    expect(err).toMatch(/french A1 inventory exists but could not be read.*has no usable probe/);
  }, 120_000);

  it("counts a duplicated inventory once", () => {
    // `listExamInventories` dedupes nothing, so two files declaring the same
    // (language, level) produced two items with the IDENTICAL id, a doubled
    // projection, and a shrunken inventory backlog.
    //
    // This assertion used to pin the absolute corpus total, e.g.
    // `851 uncovered point(s) across 10 written`. That number is NOT what this
    // test is about -- it was only standing in for "the duplicate did not double
    // the count" -- and pinning it made this the most contended line in the
    // repo. In one day it read 529 -> 686 -> 793 -> 792 -> 775 -> 774 -> 786 ->
    // 839 -> 851, because it rises when an inventory lands and falls when a
    // tranche covers points. Every parallel author had to edit it, four PRs sat
    // DIRTY on it at once, and -- worse than the churn -- two branches that both
    // lower it merge QUIETLY because they agree, leaving an agreed wrong value.
    // Composing it by arithmetic was wrong every time it was tried, including
    // once when the arithmetic happened to agree.
    //
    // A ratchet is not available either: the number legitimately RISES when an
    // inventory lands, because an inventory enumerates points that were
    // previously unmeasurable. A ceiling would fail on exactly the work we most
    // want. So assert the invariant this test actually owns -- duplication
    // changes nothing -- by comparing the two runs. HL-C310.
    // Inventory deduplication needs the real inventory and registry inputs,
    // but no lesson coverage. Keep all points uncovered in this fixture so
    // duplicating an inventory must still leave both projection totals intact.
    // The clean-corpus test above separately exercises real lesson coverage.
    const root = inventoriesOnlyCorpus();
    const clean = run(root);
    cpSync(
      join(root, "core", "exam-inventory-french-a1.json"),
      join(root, "core", "exam-inventory-fr-a1.json"),
    );
    const { out } = run(root);

    const gap = /(\d+) uncovered point\(s\) across (\d+) written/;
    const before = clean.out.match(gap);
    const after = out.match(gap);
    expect(before, "clean corpus must report an exam-point gap").not.toBeNull();
    expect(after, "duplicated corpus must report an exam-point gap").not.toBeNull();

    // The duplicate must change NEITHER figure. Comparing the runs keeps the
    // real claim while letting both numbers move freely as authors land work.
    expect(after![1]).toBe(before![1]);
    expect(after![2]).toBe(before![2]);

    // And the written count must equal the distinct (language, level) pairs on
    // disk -- derived from the directory listing, which is not produced by the
    // plan engine, so this is a genuine cross-check rather than f(x) == x.
    const distinct = committedInventoryPairs();
    expect(Number(before![2])).toBe(distinct.size);
    expect(distinct.size).toBeGreaterThan(0);
  });

  it("rejects a flag used as another flag's value", async () => {
    expect((await cleanSharedRun()).code).toBe(0);
    let err = "";
    vi.spyOn(process.stderr, "write").mockImplementation((chunk) => ((err += chunk), true));
    expect(runCompletionPlan(["--root", "--format"])).toBe(2);
    expect(err).toMatch(/--root requires a value/);
  }, 120_000);
});
