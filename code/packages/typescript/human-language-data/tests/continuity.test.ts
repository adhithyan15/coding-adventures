// WHY SOME NUMBERS HERE ARE FLOORS, CEILINGS AND RATIOS RATHER THAN COUNTS
// ------------------------------------------------------------------------
// A corpus snapshot that hard-codes an exact count has to be edited by every
// tranche that adds a lesson. That is not merely tedious: this repository lands
// a pull request every few minutes, and a content tranche takes longer to
// author than the gap between merges, so two branches reliably move the same
// pin and conflict on it. The first Indic lexicon wave hit exactly that three
// times, and each recovery meant regenerating every measurement from a fresh
// base -- because a conflicted pin cannot be resolved by choosing a side. A
// measurement of neither corpus is not a compromise; it is a wrong number with
// a confident annotation attached.
//
// So each number is now asserted as the SHAPE it actually has:
//
//   FLOOR    (toBeGreaterThanOrEqual) for content volume -- lessons, chapters,
//            atoms taught. These only grow while a curriculum is being written,
//            so a floor catches the deletion an exact pin caught and ignores
//            the addition that only ever meant "we wrote more".
//
//   CEILING  (toBeLessThanOrEqual) for inherited debt -- lessons with no
//            sequence, forward prerequisites, forward reviews, forward
//            references. This is STRICTER than the exact pin was: it turns a
//            snapshot into a ratchet that cannot slip back.
//
//            Forward references PER TRACK are the one exception, and are
//            pinned EXACTLY (FORWARD_REFERENCE_CEILINGS below). A ceiling
//            alone is half a ratchet: a cleared reference leaves slack under
//            it, and the next lesson can spend that slack on a new one without
//            any test noticing. Debt falls only in a deliberate pass, so the
//            pass lowers the pin in the same change and the slack never exists.
//
//   RATIO    for debt that grows with honest content -- the reinforcement
//            windows, and atoms never revisited. Every atom at the tail of a
//            track is unrevisited until something follows it, so a floor would
//            bless the debt growing and a ceiling would fail on a legitimate
//            new lesson. The share is what the raw number was always a proxy
//            for, and it is the thing that should fall. The per-track corpus
//            pins do hold one slice of it at zero: atoms the track has gone a
//            whole R1 window past without ever practising again
//            (`atomsNeverRevisitedPastTheTail`), which excludes exactly the
//            tail that made a raw ceiling unworkable.
//
// The running annotations stay. They are the valuable part -- they record WHY
// each number moved, which is the institutional memory of this corpus. It is
// only the digits that churned.
//
// Verified rather than assumed: deleting one lesson still fails the floors
// (atomsTaught 3079 < 3080, lessons 2017 < 2018), and adding forty-two passes
// without touching a test file. Both were run.

// HL09 step 1 — does the course have a memory of itself? See src/continuity.ts.

import { describe, expect, it } from "vitest";
import { loadEverything } from "../src/loader.js";
import {
  diagnoseWholeWordSearch,
  measureContinuity,
  measureReinforcement,
  REINFORCEMENT_WINDOWS,
} from "../src/continuity.js";
import { parseLesson } from "../src/parse.js";
import { atomsNeverRevisitedPastTheTail } from "./corpus/assert-language-corpus.js";

/** A lesson with a declared order, an optional headword, and atom directives. */
function lesson(opts: {
  id: string;
  chapter: number;
  sequence?: number | "";
  headword?: string;
  type?: string;
  introduces?: string[];
  practises?: string[];
  prerequisites?: string[];
  body?: string;
}) {
  const seq = opts.sequence === undefined ? 10 : opts.sequence;
  const fm = [
    "schema_version: 2",
    `id: ${opts.id}`,
    `chapter: ${opts.chapter}`,
    ...(seq === "" ? [] : [`sequence: ${seq}`]),
    `type: ${opts.type ?? "word"}`,
    `headword: "${opts.headword ?? "x"}"`,
    "gloss: x",
    "concept_tag: GREETING-HELLO",
    ...(opts.introduces ? [`introduces.knowledge: [${opts.introduces.join(", ")}]`] : []),
    ...(opts.practises ? [`practises.knowledge: [${opts.practises.join(", ")}]`] : []),
    ...(opts.prerequisites ? [`prerequisites: [${opts.prerequisites.join(", ")}]`] : []),
  ].join("\n");
  return parseLesson(
    `---\n${fm}\n---\n\n# ${opts.id}\n\n## Warm-up\n\n${opts.body ?? "Say it."}\n`,
    "spanish",
  );
}

/** Filler so a track is long enough for a window to be judged. */
function filler(from: number, count: number) {
  return Array.from({ length: count }, (_, i) =>
    lesson({ id: `ES-F${from + i}`, chapter: 1, sequence: (from + i) * 10 }),
  );
}

describe("order integrity", () => {
  it("names a lesson with no declared reading order", () => {
    const report = measureContinuity([
      lesson({ id: "ES-1", chapter: 1, sequence: 10 }),
      lesson({ id: "ES-2", chapter: 1, sequence: "" }),
    ]);
    expect(report.summary.lessonsWithoutSequence).toBe(1);
    expect(report.order.find((d) => d.kind === "no-sequence")?.lessonId).toBe("ES-2");
  });

  it("catches two lessons claiming the same slot", () => {
    const report = measureContinuity([
      lesson({ id: "ES-1", chapter: 1, sequence: 10 }),
      lesson({ id: "ES-2", chapter: 1, sequence: 10 }),
    ]);
    expect(report.order.some((d) => d.kind === "duplicate-sequence")).toBe(true);
  });

  it("catches a lesson reviewing one that has not happened yet", () => {
    // You cannot review a lesson the learner has not reached. reviews_of cannot
    // close a reinforcement window (it names lessons, not atoms) but it is still an
    // authored claim about order, and a forward claim is wrong on its own terms.
    const reviewer = parseLesson(
      `---\nschema_version: 2\nid: ES-1\nchapter: 1\nsequence: 10\ntype: word\n` +
        `headword: "x"\ngloss: x\nconcept_tag: GREETING-HELLO\nreviews_of: [ES-2]\n---\n\n` +
        `# ES-1\n\n## Warm-up\n\nSay it.\n`,
      "spanish",
    );
    const report = measureContinuity([reviewer, lesson({ id: "ES-2", chapter: 1, sequence: 20 })]);
    expect(report.summary.forwardReviews).toBe(1);
    expect(report.order.find((d) => d.kind === "forward-review")).toMatchObject({
      lessonId: "ES-1",
      other: "ES-2",
    });
  });

  it("catches a prerequisite that comes later in reading order", () => {
    const report = measureContinuity([
      lesson({ id: "ES-1", chapter: 1, sequence: 10, prerequisites: ["ES-2"] }),
      lesson({ id: "ES-2", chapter: 1, sequence: 20 }),
    ]);
    expect(report.summary.forwardPrerequisites).toBe(1);
    expect(report.order.find((d) => d.kind === "forward-prerequisite")).toMatchObject({
      lessonId: "ES-1",
      other: "ES-2",
    });
  });
});

describe("a headword's article, and only its article", () => {
  /** A lesson whose headword is `headword`, with `body` as its only prose. */
  function withHeadword(id: string, sequence: number, headword: string, body: string, language = "spanish") {
    return parseLesson(
      `---\nschema_version: 2\nid: ${id}\nchapter: 1\nsequence: ${sequence}\ntype: phrase\n` +
        `headword: "${headword}"\ngloss: x\nconcept_tag: GREETING-HELLO\n---\n\n` +
        `# ${id}\n\n## Warm-up\n\n${body}\n`,
      language,
    );
  }

  it("strips a real article so the bare noun is still matched", () => {
    // The behaviour the rule exists for, asserted POSITIVELY: "el pan" must register
    // `pan`, so an EARLIER lesson using the bare noun is caught borrowing it. Asserting
    // zero with the teaching lesson first would have been true however taughtWords
    // behaved — including if it returned nothing at all.
    const report = measureContinuity([
      withHeadword("ES-1", 10, "comer", "Como **pan** hoy."),
      withHeadword("ES-2", 20, "el pan", "Bread."),
    ]);
    expect(report.summary.forwardReferences).toBe(1);
    expect(report.forwardReferences[0]).toMatchObject({ lessonId: "ES-1", word: "pan" });
  });

  it("does NOT strip a three-letter word that is not an article", () => {
    // The bug this replaced: `/^(\S{1,3})\s+(.+)$/` stripped any short leading word,
    // so "así que" registered `que` as first taught at the later lesson and reported
    // every earlier lesson using `que` as a forward reference to it. A census found
    // the rule firing on 246 of 1,453 headwords with only ~55 real articles among them.
    // The earlier lesson must EMPHASISE `que`: a word under four characters counts as
    // a forward reference only in marked text, which is why all nine real hits were.
    const report = measureContinuity([
      withHeadword("ES-1", 10, "hablar", "Hablo, y creo **que** bien."),
      withHeadword("ES-2", 20, "así que", "Llueve, así que leo."),
    ]);
    expect(report.summary.forwardReferences).toBe(0);
  });

  it("leaves a pronoun attached even where the same string is an article elsewhere", () => {
    // Spanish `lo` IS a neuter article, but in "lo siento" it is a pronoun, so it is
    // deliberately absent from the allowlist. Stripping it would register `siento`.
    const report = measureContinuity([
      withHeadword("ES-1", 10, "sentir", "Siento."),
      withHeadword("ES-2", 20, "lo siento", "Lo siento."),
    ]);
    expect(report.summary.forwardReferences).toBe(0);
  });

  it("keeps a track out of it entirely when its headwords carry no articles", () => {
    // Latin has no articles, so nothing may be stripped from a Latin headword —
    // "sex septem" must not register `septem` as a word LA-2 teaches.
    // LA-1's own headword must NOT be `septem`, or `earliestTeaching` resolves to it
    // either way and the test cannot tell the two rules apart.
    const report = measureContinuity([
      withHeadword("LA-1", 10, "unus", "Unus, **septem**.", "latin"),
      withHeadword("LA-2", 20, "sex septem", "Sex septem.", "latin"),
    ]);
    expect(report.summary.forwardReferences).toBe(0);
  });
});

describe("reinforcement windows", () => {
  it("flags an atom that is never practised again", () => {
    const report = measureContinuity([
      lesson({ id: "ES-1", chapter: 1, sequence: 10, introduces: ["A"] }),
      ...filler(2, 5),
    ]);
    expect(report.summary.atomsNeverRevisited).toBe(1);
    expect(report.summary.neverRevisitedPercent).toBe(100);
    expect(report.reinforcement[0]?.missed).toContain("R1");
  });

  it("counts an atom practised inside R1 as closing R1", () => {
    const report = measureContinuity([
      lesson({ id: "ES-1", chapter: 1, sequence: 10, introduces: ["A"] }),
      lesson({ id: "ES-2", chapter: 1, sequence: 20, practises: ["A"] }),
      ...filler(3, 4),
    ]);
    expect(report.summary.atomsNeverRevisited).toBe(0);
    expect(report.reinforcement[0]?.missed ?? []).not.toContain("R1");
  });

  it("does not judge a window the track is too short to contain", () => {
    // Three lessons cannot possibly satisfy R2 (n+5). Reporting it would blame a
    // track for not having got there yet.
    const report = measureContinuity([
      lesson({ id: "ES-1", chapter: 1, sequence: 10, introduces: ["A"] }),
      lesson({ id: "ES-2", chapter: 1, sequence: 20, practises: ["A"] }),
      lesson({ id: "ES-3", chapter: 1, sequence: 30 }),
    ]);
    expect(report.summary.missedByWindow.R2 / report.summary.atomsTaught)
      .toBeLessThanOrEqual(0.72) // RATIO, not a count: R2 is 5-15 lessons; a drizzled strand misses it by construction, so this
      // number grows with honest content and only its SHARE is meaningful;
    expect(report.summary.missedByWindow.R3).toBe(0);
    expect(report.summary.missedByWindow.R4).toBe(0);
  });

  it("gates a never-practised atom only once the track has gone a whole R1 past it", () => {
    // Synthetic on purpose: the real corpus is held at zero by the per-track
    // corpus pins, and a non-vacuity check that read the debt off the corpus
    // would go red the day the debt was paid. Six lessons, three atoms:
    //   A at 0, never practised, five lessons follow   -> gated
    //   B at 1, practised at 4                         -> fine
    //   C at 4, never practised, only one lesson after -> the tail, not judged
    const report = measureContinuity([
      lesson({ id: "ES-1", chapter: 1, sequence: 10, introduces: ["A"] }),
      lesson({ id: "ES-2", chapter: 1, sequence: 20, introduces: ["B"] }),
      ...filler(3, 2),
      lesson({ id: "ES-5", chapter: 1, sequence: 50, introduces: ["C"], practises: ["B"] }),
      lesson({ id: "ES-6", chapter: 1, sequence: 60 }),
    ]);
    expect(report.summary.atomsNeverRevisited).toBe(2);
    expect(atomsNeverRevisitedPastTheTail(report).map((finding) => finding.atom)).toEqual(["A"]);

    // Exactly R1 after the introducer is enough to be judged; one short is not.
    const atTheEdge = (after: number) =>
      atomsNeverRevisitedPastTheTail(
        measureContinuity([
          lesson({ id: "ES-1", chapter: 1, sequence: 10, introduces: ["A"] }),
          ...filler(2, after),
        ]),
      ).length;
    expect(atTheEdge(REINFORCEMENT_WINDOWS[0].to)).toBe(1);
    expect(atTheEdge(REINFORCEMENT_WINDOWS[0].to - 1)).toBe(0);
  });

  it("uses practises, not reviews_of, because reviews_of names lessons", () => {
    // 144 of Spanish's 146 lessons set reviews_of. If this measured that field the
    // corpus would look perfectly reinforced while teaching nothing twice.
    const withReviewsOnly = parseLesson(
      `---\nschema_version: 2\nid: ES-2\nchapter: 1\nsequence: 20\ntype: word\n` +
        `headword: "x"\ngloss: x\nconcept_tag: GREETING-HELLO\nreviews_of: [ES-1]\n---\n\n` +
        `# ES-2\n\n## Warm-up\n\nSay it.\n`,
      "spanish",
    );
    const report = measureContinuity([
      lesson({ id: "ES-1", chapter: 1, sequence: 10, introduces: ["A"] }),
      withReviewsOnly,
      ...filler(3, 4),
    ]);
    expect(report.summary.atomsNeverRevisited).toBe(1);
  });
});

describe("forward references", () => {
  it("catches a lesson using a word only a later lesson teaches", () => {
    // A short word is trusted only inside emphasis, where the corpus marks target
    // language. In plain English prose a three-letter match is as likely to be
    // English as Spanish, so the length rule guards it — see the `once` test below.
    const report = measureContinuity([
      lesson({ id: "ES-1", chapter: 1, sequence: 10, headword: "beber", body: "Como **pan** y bebo." }),
      lesson({ id: "ES-26-pan", chapter: 26, sequence: 20, headword: "el pan" }),
    ]);
    expect(report.forwardReferences).toHaveLength(1);
    expect(report.forwardReferences[0]).toMatchObject({
      lessonId: "ES-1",
      word: "pan",
      taughtBy: "ES-26-pan",
    });
  });

  it("leaves a short word in plain English prose alone", () => {
    // The other half of the same rule, stated as a test so it cannot drift: `pan`
    // unmarked in an English sentence is not evidence of anything.
    const report = measureContinuity([
      lesson({ id: "ES-1", chapter: 1, sequence: 10, body: "Heat the pan on the stove." }),
      lesson({ id: "ES-26-pan", chapter: 26, sequence: 20, headword: "el pan" }),
    ]);
    expect(report.forwardReferences).toHaveLength(0);
  });

  it("strips a leading article so 'el pan' matches bare 'pan'", () => {
    // Headwords carry their article; bodies do not. Without this the corpus's real
    // forward references — pan and agua, borrowed 74 lessons early — were invisible.
    const report = measureContinuity([
      lesson({ id: "ES-1", chapter: 1, sequence: 10, body: "bebo agua." }),
      lesson({ id: "ES-26-agua", chapter: 26, sequence: 20, headword: "el agua" }),
    ]);
    expect(report.forwardReferences[0]?.word).toBe("agua");
  });

  it("splits a range headword on its dash", () => {
    const report = measureContinuity([
      lesson({ id: "ES-1", chapter: 1, sequence: 10, body: "Tengo diecinueve." }),
      lesson({ id: "ES-31", chapter: 31, sequence: 20, headword: "dieciséis — diecinueve" }),
    ]);
    expect(report.forwardReferences[0]?.word).toBe("diecinueve");
  });

  it("does not report a word the lesson itself teaches", () => {
    const report = measureContinuity([
      lesson({ id: "ES-1", chapter: 1, sequence: 10, headword: "pan", body: "El pan." }),
      lesson({ id: "ES-2", chapter: 2, sequence: 20, headword: "pan" }),
    ]);
    expect(report.forwardReferences).toHaveLength(0);
  });

  it("ignores English words that collide with target vocabulary", () => {
    // Spanish `once` is eleven; English `once` is an adverb that appears constantly.
    // It was the single worst false positive in the first census, at 18 hits.
    const report = measureContinuity([
      lesson({ id: "ES-1", chapter: 1, sequence: 10, body: "Say it once, then again." }),
      lesson({ id: "ES-31", chapter: 31, sequence: 20, headword: "once" }),
    ]);
    expect(report.forwardReferences).toHaveLength(0);
  });

  it("ignores a single-character headword from a writing lesson", () => {
    // A writing lesson teaching one letter would otherwise match in every lesson of
    // that script — five scripts' worth of false positives in the first census.
    const report = measureContinuity([
      lesson({ id: "ES-1", chapter: 1, sequence: 10, body: "The letter е appears here." }),
      lesson({ id: "ES-W", chapter: 2, sequence: 20, headword: "е", type: "writing" }),
    ]);
    expect(report.forwardReferences).toHaveLength(0);
  });

  it("ignores pattern notation like e→ie", () => {
    const report = measureContinuity([
      lesson({ id: "ES-1", chapter: 1, sequence: 10, body: "The e→ie change." }),
      lesson({ id: "ES-2", chapter: 2, sequence: 20, headword: "e→ie", type: "grammar" }),
    ]);
    expect(report.forwardReferences).toHaveLength(0);
  });

  // ---- the boundary rule, pinned ----
  //
  // These eight say what "the word occurs here" MEANS, and they exist because the
  // matcher stopped being one regex per word. That regex was
  // `(?<![\p{L}\p{M}-])<word>(?![\p{L}\p{M}-])` and cost ~330µs per word to build
  // and first run, which at ~2,700 taught words was the largest single line in the
  // gap report's profile; it is now an `indexOf` walk plus a shared character class,
  // with the candidates indexed by leading run so a lesson is only asked about words
  // its own text could reach. Every case below passed under the regex and passes now.
  // They are the cases where a cheaper matcher would plausibly have drifted.

  it("will not match a word glued to a letter", () => {
    const report = measureContinuity([
      lesson({ id: "ES-1", chapter: 1, sequence: 10, body: "Abro el paraguas." }),
      lesson({ id: "ES-26-agua", chapter: 26, sequence: 20, headword: "el agua" }),
    ]);
    expect(report.forwardReferences).toHaveLength(0);
  });

  it("finds a free occurrence that follows a glued one", () => {
    // The reason every occurrence is examined and not just the first: `indexOf`
    // finds `paraguas` before it finds the real use, and stopping there would have
    // quietly lost the defect.
    const report = measureContinuity([
      lesson({ id: "ES-1", chapter: 1, sequence: 10, body: "Abro el paraguas y bebo agua." }),
      lesson({ id: "ES-26-agua", chapter: 26, sequence: 20, headword: "el agua" }),
    ]);
    expect(report.forwardReferences[0]?.word).toBe("agua");
  });

  it("treats a hyphen as part of the word, not as a boundary", () => {
    // "pan-Hispanic" is English wearing a Spanish syllable. `-` is inside the
    // adjacency class for exactly this reason.
    const report = measureContinuity([
      lesson({ id: "ES-1", chapter: 1, sequence: 10, body: "An agua-adjacent idea." }),
      lesson({ id: "ES-26-agua", chapter: 26, sequence: 20, headword: "el agua" }),
    ]);
    expect(report.forwardReferences).toHaveLength(0);
  });

  it("treats a following combining mark as part of the word", () => {
    // U+0301 COMBINING ACUTE ACCENT. `\p{M}` is in the adjacency class because a
    // base letter plus its mark is one grapheme, and half of one is not a word.
    const report = measureContinuity([
      lesson({ id: "ES-1", chapter: 1, sequence: 10, body: "Bebo agua\u0301 aqui." }),
      lesson({ id: "ES-26-agua", chapter: 26, sequence: 20, headword: "el agua" }),
    ]);
    expect(report.forwardReferences).toHaveLength(0);
  });

  it("matches a word sitting against an astral-plane character", () => {
    // U+1F600 is a surrogate PAIR in memory, and the character on each side of a
    // match is read as a code point rather than a code unit. Reading half a pair
    // here would ask whether an unpaired surrogate is a letter.
    const report = measureContinuity([
      lesson({ id: "ES-1", chapter: 1, sequence: 10, body: "Bebo \u{1F600}agua\u{1F600} hoy." }),
      lesson({ id: "ES-26-agua", chapter: 26, sequence: 20, headword: "el agua" }),
    ]);
    expect(report.forwardReferences[0]?.word).toBe("agua");
  });

  it("keeps a multi-word headword whole and still finds it", () => {
    // The candidate index is keyed on a word's LEADING run — `buenos` for
    // `buenos días` — so a phrase is reachable from a lesson containing its first
    // word. Indexing on the whole phrase, or on every token, would lose it.
    const report = measureContinuity([
      lesson({ id: "ES-1", chapter: 1, sequence: 10, body: "Digo **buenos días** hoy." }),
      lesson({ id: "ES-9", chapter: 9, sequence: 20, headword: "buenos días" }),
    ]);
    expect(report.forwardReferences[0]?.word).toBe("buenos días");
  });

  it("does not match a phrase whose words are merely both present", () => {
    // The other half of the index's contract: it only ever WIDENS the candidate
    // list, and the boundary walk still decides. `buenos` and `días` apart are not
    // an occurrence of `buenos días`.
    const report = measureContinuity([
      lesson({ id: "ES-1", chapter: 1, sequence: 10, body: "Digo **buenos** y **días**." }),
      lesson({ id: "ES-9", chapter: 9, sequence: 20, headword: "buenos días" }),
    ]);
    expect(report.forwardReferences).toHaveLength(0);
  });

  it("stays linear on a body built to defeat the matcher", () => {
    // A security review of the rewrite found this: rejecting an occurrence and
    // retrying ONE character later pays a full comparison at every position inside
    // a run, so a long headword against a long run of near-misses went quadratic —
    // 3.9 SECONDS for one word in one lesson, on a walk whose whole purpose was to
    // stop being quadratic. The matcher now skips the rest of the run, since every
    // position in it is preceded by a word-adjacent character and fails identically.
    //
    // Count the work instead of timing it. On this input, the first candidate is
    // glued to the rest of the long run and the second is the free-standing word.
    // The run skip therefore has exactly two candidate checks. Regressing to
    // `from = at + 1` makes this assertion see 39,602 checks, deterministically,
    // without depending on runner speed or parallel-suite contention.
    const word = "a".repeat(400);
    const body = `${"a".repeat(40_000)} ${word}`;
    expect(diagnoseWholeWordSearch(body, word)).toEqual({
      candidateChecks: 2,
      skippedRuns: 1,
      matched: true,
    });
  });

  it("matches a non-Latin word at its own boundaries", () => {
    // Devanagari carries its vowels as combining marks, so the adjacency class does
    // most of its work outside Latin script. `घरमें` is not a use of `घर`.
    const free = measureContinuity([
      lesson({ id: "HI-1", chapter: 1, sequence: 10, body: "यह **घर** है।" }),
      lesson({ id: "HI-9", chapter: 9, sequence: 20, headword: "घर" }),
    ]);
    expect(free.forwardReferences[0]?.word).toBe("घर");
    const glued = measureContinuity([
      lesson({ id: "HI-1", chapter: 1, sequence: 10, body: "यह **घरमें** है।" }),
      lesson({ id: "HI-9", chapter: 9, sequence: 20, headword: "घर" }),
    ]);
    expect(glued.forwardReferences).toHaveLength(0);
  });

  it("does not mistake a Malayalam word's source inside an etymology block for a lexical use", () => {
    const report = measureContinuity([
      lesson({
        id: "ML-C01-athe",
        chapter: 1,
        sequence: 10,
        headword: "അതെ",
        language: "malayalam",
        body:
          "## The word, taken apart\n\n**അതെ** grows from **അത്**.\n\n" +
          "## Guided Practice\n\nSay **അതെ**.",
      }),
      lesson({
        id: "ML-C41-that",
        chapter: 41,
        sequence: 20,
        headword: "അത്",
        language: "malayalam",
      }),
    ]);
    expect(report.forwardReferences).toHaveLength(0);
  });

  it("does not mistake a Tamil bound ending in a decomposition equation for the pronoun", () => {
    const report = measureContinuity([
      lesson({
        id: "TA-C33-puri",
        chapter: 33,
        sequence: 10,
        headword: "புரி",
        language: "tamil",
        body:
          "## Grammar Lens: the last slot\n\n" +
          "**புரி** + **கிற்** + **அது** → **புரிகிறது**\n\n" +
          "## Guided Practice\n\nSay **புரிகிறது**.",
      }),
      lesson({
        id: "TA-C40-that",
        chapter: 40,
        sequence: 20,
        headword: "அது",
        language: "tamil",
      }),
    ]);
    expect(report.forwardReferences).toHaveLength(0);
  });

  it("still reports a punctuation-adjacent Indic word in learner-facing practice", () => {
    const report = measureContinuity([
      lesson({
        id: "TA-C01-preview",
        chapter: 1,
        sequence: 10,
        language: "tamil",
        body: "## Guided Practice\n\nPoint and say (**அது**).",
      }),
      lesson({
        id: "TA-C40-that",
        chapter: 40,
        sequence: 20,
        headword: "அது",
        language: "tamil",
      }),
    ]);
    expect(report.forwardReferences[0]).toMatchObject({
      lessonId: "TA-C01-preview",
      word: "அது",
      taughtBy: "TA-C40-that",
    });
  });
});

// The real corpus, loaded and measured ONCE, at import.
//
// Each case below used to call loadEverything() and, four of them,
// measureContinuity() over all ~29,500 lessons inside its own 30s budget. Alone
// that fits; in a loaded full run the first case to pay for it timed out while
// every assertion held ("keeps Spanish reading order explicit", twice). Import
// time carries no per-test budget, and the measurement is a pure function of
// the lessons, so every case can read the same result. See
// lessons.d/whole-corpus-work-in-a-test-body-is-a-timeout-on-a.md.
const REAL_LESSONS = loadEverything().lessons;
const REAL_CONTINUITY = measureContinuity(REAL_LESSONS);

/**
 * Forward references per track: AN EXACT PIN THAT MAY ONLY BE LOWERED.
 *
 * A forward reference is a lesson that writes a target-language word a LATER
 * lesson teaches as its headword (`measureContinuity`, section (c)). Each track
 * is pinned here EXACTLY, so this is a full ratchet rather than a ceiling with
 * slack under it: a count that rises fails and lists the new borrowings, and a
 * count that falls ALSO fails, asking for the pin to be lowered to match in the
 * same change, so the cleared reference cannot be quietly spent on a new one.
 * Lower a pin when you clear one; never raise it. When a new lesson pushes a
 * track over, the fix
 * is in the lessons — say the next word in English, swap in a word the reader
 * already owns, move the example to the lesson that teaches it, or write a
 * decomposition as one `parts + … → whole` line (the shape `forwardReferenceBody`
 * already treats as a statement about parts) — not here.
 *
 * Measured when the gate was added, before → after the pass that added it:
 * italian 34 → 0, german 29 → 1, kannada 13 → 2, malayalam 12 → 0, marathi
 * 11 → 4, bengali 10 → 2, telugu 10 → 0, arabic 10 → 0, urdu 9 → 5, tamil 8 → 0,
 * punjabi 7 → 2, russian 5 → 0, sanskrit 3 → 0, persian 2 → 2. Spanish, French,
 * Portuguese and Latin were not worked in that pass; their pins were the counts
 * then. Hindi was worked next: 57 → 33. Portuguese later: 102 → 34. French
 * later: 156 → 52.
 *
 * Every non-zero pin in a worked track is one shape, read in place each time: a
 * phrase the track teaches WHOLE before a later lesson unpacks one of its words.
 * A multi-word headword owns no single token (lessons.d: a-multi-word-headword-
 * owns-no-single-token-so-a-later-one), so every earlier use of the phrase reads
 * as borrowing the word. The phrase is genuinely taught; rewording it away would
 * break the lesson that unpacks it, which says so. Hindi adds one more shape of
 * the same kind: a BUNDLE headword (पानी रोटी) that teaches separate words under
 * one string, so each word reads as untaught until a late lesson re-teaches it.
 * Portuguese adds two shapes that are not borrowing at all: a late headword that
 * is a HOMOGRAPH of a word inside a phrase taught whole (a chama, "a flame",
 * against Como se chama?), and an ENGLISH gloss that spells a late headword
 * (a massa, "pasta", against a pasta, "a folder").
 * French adds one: a word a GRAMMAR lesson teaches, which registers no matcher
 * (only word and phrase lessons do), so the credit falls to a later word lesson
 * (au and aux in FR-C35-au-aux, credited instead to FR-C157-au-dessus).
 */
const FORWARD_REFERENCE_CEILINGS: Readonly<Record<string, number>> = {
  arabic: 0,
  // BN-R156 and BN-R187 recall ইস্ত্রি করা and নিঃশ্বাস নেওয়া, each the
  // headword of an earlier phrase lesson, before ইস্ত্রি and নিঃশ্বাস get their own.
  bengali: 2,
  chinese: 0,
  // Every French hit is a phrase the track teaches whole, used before a late
  // vocabulary lesson gives one of its words a headword of its own, or is not
  // French borrowing at all. Phrases: de rien (FR-C03-de-rien; four of rien,
  // two of de), à plus tard (FR-C04; three of tard), au revoir (FR-C04; two of
  // au), et vous ? / et toi ? (FR-C03-practice glosses it "and you?"; one of et),
  // et quart / et demie (FR-C08; two of et), au printemps (FR-C09-en-saison;
  // two of au), du pain, de l'eau (FR-C11-du; one of de), j'ai vingt ans (taught
  // by the grammar lesson FR-C14-jai-vingt-ans, credited to
  // FR-C14-avoir-etre-langues; one), passé simple (FR-C15-passe-simple; five of
  // simple), les lettres que j'ai écrites (FR-C15-accord; two of que), j'ai mal
  // au ventre and C'est combien ? / combien de (taught in place by FR-C31-ventre
  // and FR-C32-combien; one of au, one of de, one of c'est), est-ce que
  // (FR-C32-est-ce-que; three of que), la pomme de terre (FR-C68; one of
  // terre), remplir un formulaire (FR-C145; one each of its two words), offrir
  // un cadeau (FR-C210; one of offrir), and the être /
  // ser · estar comparison headword (FR-C16-ser-estar), which credits être after
  // seven chapter-19 lessons that name the verb FR-C16-suis introduces and
  // FR-C16-etes derives. Two more of au follow the grammar lesson FR-C35-au-aux.
  // Not borrowing: three uses of Mars are the Roman war-god behind mardi, where
  // FR-C09-mars teaches mars, "March"; and five are the English gloss "to vote",
  // which spells FR-C248's le vote.
  french: 52,
  // GE-C02-ich-heisse teaches "mein Name ist" whole; GE-C36-mein opens "You
  // have said it since the second chapter as a single block."
  german: 1,
  gujarati: 0,
  // Every Hindi hit names a word the learner was taught EARLIER, inside a
  // multi-word headword, before a late vocabulary lesson gives it a headword of
  // its own. Phrases: … या … (HI-C68-ya; four), मदद करना (HI-C35-madad; two),
  // कितने साल के हो? (HI-C19-age-grammar; two), काम करना (HI-C05-karna; two),
  // के साथ and के पीछे (HI-C93; two each), कुछ नहीं (HI-C113), शौक़ से (HI-C115),
  // गर्मी है / ठंड है / बारिश हो रही है (HI-C20-mausam; four), एक मिनट (HI-C110).
  // Bundles of separate words under one headword: पानी रोटी (HI-C15; six uses of
  // रोटी), the six seasons (HI-C14-ritu; three of वसंत), and दोपहर आधी रात
  // (HI-C17; two of दोपहर, one of रात). Splitting a bundle's headword would leave
  // two lessons each claiming to introduce the same word.
  hindi: 33,
  italian: 0,
  japanese: 0,
  // KA-S114 finds ◌ೊ in ನನಗೆ ಕನ್ನಡ ಗೊತ್ತು (KA-C06's headword, two lessons
  // earlier; KA-C32-gottu unpacks it), and KA-R175 recalls ಗೊರಕೆ ಹೊಡೆ (KA-C167).
  kannada: 2,
  // Every Latin hit is a phrase the track teaches whole, used before a late
  // vocabulary lesson gives one of its words a headword of its own: grātiās
  // (tibi) agō (LA-C01-gratias; five uses of agō), quid tibi nōmen est? / mihi
  // nōmen est and puerō nōmen est (LA-C20; nine of nōmen), medius diēs, media
  // nox (LA-C12; five of medius/media), nihil est (LA-C23; four of nihil), ante
  // and post merīdiem (LA-C35) with salvē (post merīdiem) (LA-C36; four of
  // ante/post), and the weekday phrases diēs Lūnae… (LA-C05; one each of diēs
  // and lūnae).
  latin: 29,
  malayalam: 0,
  // Chapter 1's script ladder writes हो and नाही (MR-W01-o-matra, MR-W01-ii-matra)
  // before chapter 4's word lessons, and chapter 1 is at its twelve-atom ceiling;
  // MR-R201 recalls सावध करणे (MR-C195) before सावध (MR-C207).
  marathi: 4,
  marwadi: 0,
  // FA-R216 and FA-R252 recall لوله کش and چوب لباسی, each an earlier headword.
  persian: 2,
  // Every Portuguese hit is a phrase the track teaches whole, used before a late
  // vocabulary lesson gives one of its words a headword of its own, or is not
  // Portuguese borrowing at all. Phrases: Como se chama? (PT-C03-como-se-chama,
  // which glosses se and chama itself; two uses of se, and one more in
  // PT-C18-dizer's Como se diz…?), até logo / até amanhã / até breve (PT-C04;
  // six of até, two of them the same "até + when" frame: PT-C07's Até sexta!
  // and PT-C137's Pagar até segunda-feira), de nada (PT-C02; three
  // of nada), a pasta de dentes (PT-C95; three of pasta), ao lado and noutro
  // lado (PT-C89, PT-C151; three of lado), o fim de semana (PT-C128; five of
  // fim), a partir de agora (PT-C150), deitar fora (PT-C204), and the ser vs.
  // estar headword (PT-C16-ser-vs-estar; one of estar). Not borrowing: the four
  // uses of chama are the verb "calls", where PT-C195 teaches a chama, "a
  // flame"; and four are the English gloss "pasta; dough" of a massa (PT-C99),
  // which spells PT-C193's a pasta, "a folder".
  portuguese: 34,
  // PA-C09-pasand teaches ਮੈਨੂੰ ... ਪਸੰਦ ਹੈ whole and PA-C10-chaa recalls it;
  // PA-C35-mainu takes it apart ("why the phrase could be used long before").
  punjabi: 2,
  russian: 0,
  sanskrit: 0,
  spanish: 622,
  tamil: 0,
  telugu: 0,
  // UR-R155 (two), UR-R188 (two) and UR-R220 recall a "<noun> karnā/lenā"
  // phrase lesson's headword before the noun's own lesson.
  urdu: 5,
};

describe("the real corpus", () => {
  // Exact corpus state is checked per language in tests/corpus/*.test.ts.
  // Keep this shared file for algorithm fixtures and cross-track invariants only.
  it("gives the planner the full report's reinforcement defects in the same order", () => {
    expect(measureReinforcement(REAL_LESSONS)).toEqual(REAL_CONTINUITY.reinforcement);
  });
  it("keeps Spanish reading order explicit", () => {
    const spanish = REAL_CONTINUITY.tracks.find((track) => track.language === "spanish");
    expect(spanish).toMatchObject({
      lessonsWithoutSequence: 0,
      forwardPrerequisites: 0,
    });
  });
  it("resolves the -er/-ir chapter from its prerequisite chain and authored prose", () => {
    // The old map contradicted both the prose and `reviews_of`. HL-C65 makes the
    // dependency-safe order explicit, including the terminal practice lesson.
    // Chapter 7 -> 15 after HL-C94 split the four over-budget opening chapters;
    // 17 -> 21 after HL-C98 gave the first paradigm one cell per chapter. HL-C99d
    // then split chapter 21 itself: it is now the `comer` chapter alone, one -er
    // cell per lesson, and vivir/beber/que/donde moved into their own chapters.
    // 21 -> 23 after HL-C99f gave trabajar and estudiar a chapter each, then
    // 24 -> 25 after HL-C100 inserted un/una as a new chapter 3, and
    // 23 -> 24 after HL-C101 moved espanol ahead of the -ar synthesis chapter.
    // 25 -> 30 after HL-C88 inserted the three friends chapters at 23, which is
    // why chapter 25 now holds -mente rather than the comer family.
    // The lesson ids are stable slugs and deliberately do NOT renumber with it.
    const chapter = REAL_LESSONS
      .filter((lesson) => lesson.language === "spanish" && lesson.realization.chapter === 25)
      .sort((a, b) => Number(a.frontmatter.sequence) - Number(b.frontmatter.sequence))
      .map((lesson) => lesson.realization.lessonId);
    expect(chapter).toEqual(["ES-C56-mente"]);
  });

  it("keeps the later forward-reference debt without Chapters 7-8 vocabulary leaks", () => {
    const found = REAL_CONTINUITY.forwardReferences;
    const of = (word: string) => found.find((f) => f.language === "spanish" && f.word === word);

    // Chapter 7 now builds with previously learned café. Pan still leaks elsewhere;
    // agua no longer has any early use in Spanish.
    // Chapter 14 no longer borrows pan from Chapter 26.
    expect(of("pan")).toBeUndefined();
    expect(of("agua")).toBeUndefined();
    // Chapter 8 now stops at ten; Chapter 31 owns the teens and twenty.
    expect(of("diecinueve")).toBeUndefined();
    expect(of("veintiuno")).toBeUndefined();
    expect(of("veinte")).toBeUndefined();
  });

  it("keeps German Chapter 1 free of untaught target-language previews", () => {
    const german = REAL_CONTINUITY.forwardReferences.filter(
      (reference) => reference.language === "german",
    );

    // #12350 removes ten previews from the opening chapter. The learner now
    // meets each German form in its owning lesson instead of seeing evening,
    // night, farewell, and Chapter 2 pronoun vocabulary early. The remaining
    // track-wide debt is explicit and may fall, never grow: it is now pinned
    // exactly in FORWARD_REFERENCE_CEILINGS with every other track's (45 -> 1).
    // This test keeps only the chapter-1 rule; the pin itself is checked there.
    expect(german.length).toBeLessThanOrEqual(FORWARD_REFERENCE_CEILINGS.german!);
    expect(german.filter((reference) => reference.lessonId.startsWith("GE-C01-"))).toEqual([]);
  });

  it("keeps Italian Chapter 1 free of untaught target-language previews", () => {
    const italian = REAL_CONTINUITY.forwardReferences.filter(
      (reference) => reference.language === "italian",
    );

    // #12352 removes ten previews from the opening chapter, including a food
    // word 69 lessons early and an introduction phrase ten lessons early. The
    // remaining track-wide debt is explicit and may fall, never grow: it is now
    // pinned exactly in FORWARD_REFERENCE_CEILINGS (34 -> 0).
    expect(italian.length).toBeLessThanOrEqual(FORWARD_REFERENCE_CEILINGS.italian!);
    expect(italian.filter((reference) => reference.lessonId.startsWith("IT-C01-"))).toEqual([]);
  });

  it("pins a forward-reference ceiling for every track, and no track that is gone", () => {
    expect(Object.keys(FORWARD_REFERENCE_CEILINGS).sort()).toEqual(
      REAL_CONTINUITY.tracks.map((track) => track.language).sort(),
    );
  });

  for (const [language, pin] of Object.entries(FORWARD_REFERENCE_CEILINGS)) {
    it(`holds ${language}'s forward references at exactly ${pin} (a pin that may only be lowered)`, () => {
      const found = REAL_CONTINUITY.forwardReferences.filter(
        (reference) => reference.language === language,
      );
      // The message depends on the direction, because the two failures want
      // opposite fixes. A rise is a regression in the lessons: list WHICH lesson
      // borrowed WHICH word, not only that a number moved. A fall is progress
      // the table has not recorded yet: lower the pin so the slack is gone.
      const listing = found
        .map((reference) => `${reference.lessonId} uses ${reference.word} (${reference.taughtBy})`)
        .join("; ");
      const message =
        found.length > pin
          ? `${language} has ${found.length} forward references, above its pin of ${pin}. ` +
            `Fix the lessons, not the pin: ${listing}`
          : `${language} has ${found.length} forward references, below its pin of ${pin}. ` +
            `Lower FORWARD_REFERENCE_CEILINGS.${language} to ${found.length} in this change.` +
            (listing ? ` Remaining: ${listing}` : "");
      expect(found.length, message).toBe(pin);
    });
  }

  it("keeps the windows expanding, which is the whole point", () => {
    let previous = 0;
    for (const window of REINFORCEMENT_WINDOWS) {
      expect(window.from).toBeGreaterThan(previous);
      expect(window.to).toBeGreaterThan(window.from);
      previous = window.to;
    }
  });
});
