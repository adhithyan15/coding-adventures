// HL05 chapter-capability gates (HL-C03).
//
// Each gate gets a fixture that fires it and a control that does not, because a rule
// asserted only in its failing direction cannot tell "the gate works" from "the gate
// always fires". The corpus snapshot assertions live in chapters-corpus.test.ts.

import { describe, expect, it } from "vitest";
import { chapterTitleFromTex } from "../src/loader.js";
import { CHAPTER_GATE_CODES, runChapterGates, runPatternGates } from "../src/chapters.js";
import { EXEMPT_TYPES } from "../src/constants.js";
import { parseLesson } from "../src/parse.js";
import type { BookCorpus, ChapterPolicy, TrackChapters } from "../src/types.js";

const POLICY: ChapterPolicy = {
  version: 1,
  payoffRepresentativeness: 0.5,
  maxNewAtomsPerLesson: 3,
  maxNewAtomsPerChapter: 12,
  maxLinearisableTableColumns: 3,
};

it("reads complete LaTeX chapter titles that contain nested formatting commands", () => {
  expect(chapterTitleFromTex("\\chapter{\\emph{Ser} and \\emph{Estar} --- Two Ways to Be}", "fallback"))
    .toBe("\\emph{Ser} and \\emph{Estar} --- Two Ways to Be");
});

/** A lesson that introduces the given atoms via its block directive. */
function lesson(id: string, chapter: number, introduces: string[] = []) {
  const directive =
    introduces.length > 0
      ? `<!-- hl-knowledge: introduces=[${introduces.join(", ")}]; assesses=[] -->\n\n`
      : "";
  return parseLesson(
    `---\nschema_version: 2\nid: ${id}\nchapter: ${chapter}\ntype: word\n` +
      `headword: hola\ngloss: hello\nconcept_tag: GREETING-HELLO\n---\n\n` +
      `# ${id}\n\n## Warm-up\n\n${directive}Say it.\n`,
    "spanish",
  );
}

function patternLesson(options: {
  introduces?: string[];
  requires?: string[];
  slots?: string;
  examples?: string[];
}) {
  const introduces = options.introduces ?? ["ES-PATTERN-FRAME"];
  const requires = options.requires ?? ["ES-LEX-HABLAR", "ES-LEX-COMER"];
  const slots = options.slots ?? "  infinitive: [ES-LEX-HABLAR, ES-LEX-COMER]";
  const examples = options.examples ?? ["hablaré", "comerás", "hablará"];
  return parseLesson(
    `---\nschema_version: 2\nid: ES-P01-frame\nchapter: 1\ntype: pattern\n` +
      `headword: infinitive + ending\ngloss: a productive frame\n` +
      `requires:\n  knowledge: [${requires.join(", ")}]\n` +
      `introduces:\n  knowledge: [${introduces.join(", ")}]\n` +
      `slots:\n${slots}\n---\n\n# A frame\n\n` +
      `## Warm-up\n<!-- hl-knowledge: introduces=[]; assesses=[] -->\n\nRecall the verbs.\n\n` +
      `## Grammar Lens: the frame\n<!-- hl-knowledge: introduces=[${introduces.join(", ")}]; assesses=[] -->\n\nNotice it.\n\n` +
      `## Guided Practice\n<!-- hl-knowledge: introduces=[]; assesses=[${introduces[0]}] -->\n\n` +
      `${examples.map((example) => `- ${example}`).join("\n")}\n\n` +
      `## Wrap-up Recall\n<!-- hl-knowledge: introduces=[]; assesses=[${introduces[0]}] -->\n\nRecall it.\n`,
    "spanish",
  );
}

function books(chapters: Array<{ chapter: number; title: string }>): BookCorpus {
  return {
    books: [
      {
        language: "spanish",
        chapters: chapters.map((c) => ({ ...c, label: `ch:${c.chapter}`, tex: "x".repeat(200) })),
      },
    ],
  } as unknown as BookCorpus;
}

function ledger(chapters: TrackChapters["chapters"]): TrackChapters[] {
  return [{ version: 1, language: "spanish", chapters }];
}

const GOOD_CHAPTER = {
  chapter: 1,
  title: "Greetings",
  label: "ch:1",
  canDo: "I can greet someone.",
  spineNodes: [],
  payoff: {
    lesson: "ES-C01-practice",
    kind: "dialogue" as const,
    summary: "A greeting.",
    assesses: ["ES-LEX-HOLA"],
  },
};

describe("the gate catalogue", () => {
  it("publishes all nine HL05 codes", () => {
    expect(CHAPTER_GATE_CODES).toHaveLength(9);
    expect(CHAPTER_GATE_CODES).toContain("chapter-missing-capability");
    expect(CHAPTER_GATE_CODES).toContain("pattern-multiple-atoms");
    expect(EXEMPT_TYPES).toContain("pattern");
  });
});

describe("the chapter gates", () => {
  it("CONTROL: a well-formed chapter fires nothing", () => {
    const report = runChapterGates({
      books: books([{ chapter: 1, title: "Greetings" }]),
      lessons: [lesson("ES-C01-hola", 1, ["ES-LEX-HOLA"]), lesson("ES-C01-practice", 1)],
      trackChapters: ledger([GOOD_CHAPTER]),
      policy: POLICY,
    });
    expect(report.findings).toEqual([]);
    expect(report.tracks[0]?.clean).toBe(true);
  });

  it("chapter-missing-capability: a book chapter with no ledger entry", () => {
    const report = runChapterGates({
      books: books([
        { chapter: 1, title: "Greetings" },
        { chapter: 2, title: "Farewells" },
      ]),
      lessons: [lesson("ES-C01-hola", 1, ["ES-LEX-HOLA"]), lesson("ES-C01-practice", 1)],
      trackChapters: ledger([GOOD_CHAPTER]),
      policy: POLICY,
    });
    expect(report.findings.map((f) => f.code)).toEqual(["chapter-missing-capability"]);
    expect(report.findings[0]?.chapter).toBe(2);
    expect(report.summary.chaptersWithoutCapability).toBe(1);
  });

  it("chapter-unknown-payoff-lesson: the payoff names a lesson that does not exist", () => {
    const report = runChapterGates({
      books: books([{ chapter: 1, title: "Greetings" }]),
      lessons: [lesson("ES-C01-hola", 1, ["ES-LEX-HOLA"])],
      trackChapters: ledger([GOOD_CHAPTER]),
      policy: POLICY,
    });
    expect(report.findings.map((f) => f.code)).toContain("chapter-unknown-payoff-lesson");
  });

  it("chapter-payoff-not-closed: the payoff assesses an atom taught LATER", () => {
    const report = runChapterGates({
      books: books([{ chapter: 1, title: "Greetings" }]),
      lessons: [
        lesson("ES-C01-practice", 1),
        // Taught in chapter 2 — the reader does not have it yet at chapter 1.
        lesson("ES-C02-adios", 2, ["ES-LEX-ADIOS"]),
      ],
      trackChapters: ledger([
        { ...GOOD_CHAPTER, payoff: { ...GOOD_CHAPTER.payoff, assesses: ["ES-LEX-ADIOS"] } },
      ]),
      policy: POLICY,
    });
    expect(report.findings.map((f) => f.code)).toContain("chapter-payoff-not-closed");
  });

  it("CONTROL: an atom taught in an EARLIER chapter is closed", () => {
    const report = runChapterGates({
      books: books([{ chapter: 2, title: "Farewells" }]),
      lessons: [lesson("ES-C01-hola", 1, ["ES-LEX-HOLA"]), lesson("ES-C02-practice", 2)],
      trackChapters: ledger([
        {
          ...GOOD_CHAPTER,
          chapter: 2,
          title: "Farewells",
          payoff: { ...GOOD_CHAPTER.payoff, lesson: "ES-C02-practice", assesses: ["ES-LEX-HOLA"] },
        },
      ]),
      policy: POLICY,
    });
    expect(report.findings.map((f) => f.code)).not.toContain("chapter-payoff-not-closed");
  });

  it("chapter-payoff-not-representative: assessing one atom of four is below the floor", () => {
    const report = runChapterGates({
      books: books([{ chapter: 1, title: "Greetings" }]),
      lessons: [
        lesson("ES-C01-a", 1, ["A1", "A2", "A3", "A4"]),
        lesson("ES-C01-practice", 1),
      ],
      trackChapters: ledger([
        { ...GOOD_CHAPTER, payoff: { ...GOOD_CHAPTER.payoff, assesses: ["A1"] } },
      ]),
      policy: POLICY,
    });
    const codes = report.findings.map((f) => f.code);
    expect(codes).toContain("chapter-payoff-not-representative");
    // Half of four clears the same floor — the rule is a threshold, not a demand for all.
    const ok = runChapterGates({
      books: books([{ chapter: 1, title: "Greetings" }]),
      lessons: [lesson("ES-C01-a", 1, ["A1", "A2", "A3", "A4"]), lesson("ES-C01-practice", 1)],
      trackChapters: ledger([
        { ...GOOD_CHAPTER, payoff: { ...GOOD_CHAPTER.payoff, assesses: ["A1", "A2"] } },
      ]),
      policy: POLICY,
    });
    expect(ok.findings.map((f) => f.code)).not.toContain("chapter-payoff-not-representative");
  });

  it("chapter-duplicate: two entries for one chapter number", () => {
    const report = runChapterGates({
      books: books([{ chapter: 1, title: "Greetings" }]),
      lessons: [lesson("ES-C01-hola", 1, ["ES-LEX-HOLA"]), lesson("ES-C01-practice", 1)],
      trackChapters: ledger([GOOD_CHAPTER, { ...GOOD_CHAPTER }]),
      policy: POLICY,
    });
    expect(report.findings.map((f) => f.code)).toContain("chapter-duplicate");
  });

  it("chapter-title-drift: the book and the ledger disagree about the name", () => {
    const report = runChapterGates({
      books: books([{ chapter: 1, title: "Hello and Good Day" }]),
      lessons: [lesson("ES-C01-hola", 1, ["ES-LEX-HOLA"]), lesson("ES-C01-practice", 1)],
      trackChapters: ledger([GOOD_CHAPTER]),
      policy: POLICY,
    });
    expect(report.findings.map((f) => f.code)).toContain("chapter-title-drift");
  });

  it("collects across every chapter instead of stopping at the first", () => {
    const report = runChapterGates({
      books: books([
        { chapter: 1, title: "Greetings" },
        { chapter: 2, title: "Farewells" },
        { chapter: 3, title: "Numbers" },
      ]),
      lessons: [lesson("ES-C01-practice", 1)],
      trackChapters: ledger([GOOD_CHAPTER]),
      policy: POLICY,
    });
    // Chapters 2 and 3 are both missing; the run does not stop after chapter 2.
    expect(report.findings.filter((f) => f.code === "chapter-missing-capability")).toHaveLength(2);
  });
});

describe("the pattern gates", () => {
  it("CONTROL: one pattern atom, closed slots, and three productions fire nothing", () => {
    const parsed = patternLesson({});
    expect(parsed.patternSlots).toEqual([
      { name: "infinitive", fillers: ["ES-LEX-HABLAR", "ES-LEX-COMER"] },
    ]);
    expect(runPatternGates([parsed])).toEqual([]);
  });

  it("pattern-multiple-atoms: the pattern atom must be the lesson's only introduction", () => {
    const findings = runPatternGates([
      patternLesson({ introduces: ["ES-PATTERN-FRAME", "ES-GRAMMAR-EXTRA"] }),
    ]);
    expect(findings.map((finding) => finding.code)).toContain("pattern-multiple-atoms");
  });

  it("pattern-missing-production: fewer than three instantiations are not productive", () => {
    const findings = runPatternGates([patternLesson({ examples: ["hablaré", "comerás"] })]);
    expect(findings.map((finding) => finding.code)).toContain("pattern-missing-production");
  });

  it("pattern-missing-production: repeated copies do not count as distinct instantiations", () => {
    const findings = runPatternGates([
      patternLesson({ examples: ["hablaré", "hablaré", "hablaré"] }),
    ]);
    expect(findings.map((finding) => finding.code)).toContain("pattern-missing-production");
  });

  it("pattern-slot-not-closed: every declared filler must be required knowledge", () => {
    const findings = runPatternGates([
      patternLesson({ slots: "  infinitive: [ES-LEX-HABLAR, ES-LEX-VIVIR]" }),
    ]);
    expect(findings.map((finding) => finding.code)).toContain("pattern-slot-not-closed");
    expect(findings[0]?.message).toContain("ES-LEX-VIVIR");
  });

  it("pattern-slot-not-closed: a pattern cannot omit or scalarize its slot list", () => {
    const missing = patternLesson({ slots: "" });
    const scalar = patternLesson({ slots: "  infinitive: ES-LEX-HABLAR" });
    expect(runPatternGates([missing]).map((finding) => finding.code)).toContain(
      "pattern-slot-not-closed",
    );
    expect(runPatternGates([scalar]).map((finding) => finding.code)).toContain(
      "pattern-slot-not-closed",
    );
  });
});
