import { describe, expect, it } from "vitest";
import { loadLessonsAsync, loadMetalanguage } from "../src/loader.js";
import { measureMetalanguage, renderMetalanguage } from "../src/metalanguage.js";

// Measure the read-only corpus once. Both assertions consume the same report,
// and the small term and inventory controls run without loading the corpus.
const committedReport = measureMetalanguage(await loadLessonsAsync(), loadMetalanguage());

describe("the committed corpus", () => {
  it("pins the first measurement", () => {
    const r = committedReport;
    expect(r.summary.terms).toBe(54);
    expect(r.summary.lessonsUsingTerms).toBeGreaterThanOrEqual(2002) // FLOOR — content only grows; see the note at the top of this file; // +8: HL-C94 // +4: HL-C98 // +40: vocabulary wave 5 // +4: HL-C88 slices 5-6 // +3: HL-C88 slice 8 // +54: vocabulary wave 6 // +3: HL-C113 preterite plural // HL-C113 preterite close // HL-C113: HL-C113 imperfect subjunctive // HL12: +30 recognition segments (telugu/kannada/malayalam 8 each, sanskrit 6). Every segment says letter, consonant, vowel sign or abugida, and none of those is introduced first -- the same debt HL11's Tamil segments added, now in four more tracks // HL12 payment two: +8 Hindi segments

    // No lesson declares an introduction yet, so every use is early. The total
    // says how pervasive the assumption is; the technical count says what to fix.
    expect(r.summary.usesBeforeIntroduction).toBeGreaterThanOrEqual(9120) // FLOOR — content only grows; see the note at the top of this file; // +5: ES-C03-vos and the two practice edits use ordinary terms (word, plural, ending) // +15: HL-C98's four lessons use ordinary terms (ending, verb, form) // +112: vocabulary wave 5 // +17: HL-C88 slices 5-6 // +11: HL-C88 slice 8 // +235: vocabulary wave 6 // HL-C113: grammar chapters cite tense and person names heavily, so these move in steps of ten rather than ones // HL11: +23. The nine letter segments talk about letters -- vowel, consonant, baseline, stroke, abugida -- and none of those terms is introduced first. Exactly the debt HL10 section 7.5 exists to burn down, now visible in new content rather than only in old // HL12: +63. The 30 recognition segments talk about letters -- consonant, vowel sign, abugida, nasal -- and none of those terms is introduced first. Exactly the debt HL10 section 7.5 exists to burn down, and it now shows up in four more tracks // HL12 payment two: +22, Hindi's eight segments using the same untaught terms
    expect(r.summary.technicalUsesBeforeIntroduction).toBeGreaterThanOrEqual(2736) // FLOOR — content only grows; see the note at the top of this file; // +4: HL-C98 // +26: vocabulary wave 5 // +7: HL-C88 slices 5-6 // +3: HL-C88 slice 8 // +49: vocabulary wave 6 // HL-C113: grammar chapters cite tense and person names heavily, so these move in steps of ten rather than ones
    expect(r.summary.technicalLessons).toBeGreaterThanOrEqual(1358) // FLOOR — content only grows; see the note at the top of this file; // +4: HL-C98 // +21: vocabulary wave 5 // +4: HL-C88 slices 5-6 // +2: HL-C88 slice 8 // +27: vocabulary wave 6 // HL-C113: grammar chapters cite tense and person names heavily, so these move in steps of ten rather than ones

    expect(r.summary.worstTerms.slice(0, 2).map((e) => e.term)).toEqual(["verb", "noun"]); // FLOOR — content only grows; exact pins serialize parallel tranches
    expect(r.summary.worstTerms[0]?.lessons ?? 0).toBeGreaterThanOrEqual(1016); // spanish pre-A1 survival tranche: +15 lessons, +3 chapters (chapters 303-305): +2 // Marathi's explicit review sessions retrieve its verb families at distance. // FLOOR — content only grows; exact pins serialize parallel tranches
    expect(r.summary.worstTerms[1]?.lessons ?? 0).toBeGreaterThanOrEqual(533); // spanish pre-A1 survival tranche: +15 lessons, +3 chapters (chapters 303-305): +2 // Marathi's family review explicitly contrasts the noun histories. // FLOOR — content only grows; exact pins serialize parallel tranches
      /* Historical cumulative context:
      { term: "verb", lessons: 1010 }, // HL-C247: +4 -- a chapter about three verbs necessarily says "verb"; french modal chapter (ch33) // hindi pre-A1 round 2: +35 lessons, +7 chapters (chapters 52-58) // +4: HL-C98 // +2: HL-C99 // +8: vocabulary wave 5 // +3: HL-C88 slices 5-6 // +11: vocabulary wave 6 // +2: B1 si-condition rung // +3: HL-C113 preterite plural // +2: HL-C113 preterite close (strong plurals, review, synthesis) // +2: HL-C113 imperfect subjunctive // +3: HL-C113 unreal condition // HL-C113 step 7: +4 // HL-C128 step 3: +1 // HL-C128 step 5: +2 // HL-C127: +3 // HL-C128 step 7: +2 // HL-C128 step 8: +2 // HL-C128 step 9: +4 // HL-C128 step 10: +3 // HL-C134: +1 each — the carried prose says 'verb' and 'noun' in lessons whose markdown had not, though the book always did // HL-C152: Spanish realizes SPINE-NEGATE-AND-ASK — five lessons, one chapter, A2 complete at 5/5 // kannada pre-A1 tranche: +35 lessons, +7 chapters (chapters 46-52) // hindi pre-A1 tranche: +35 lessons, +7 chapters (chapters 45-51) // latin pre-A1 tranche: +20 lessons, +4 chapters (chapters 44-47) // french questions chapter: +9 lessons, +1 chapter (ch32) -- the interrogation category, 0/5 -> 5/5
      { term: "noun", lessons: 528 }, // hindi pre-A1 round 2: +35 lessons, +7 chapters (chapters 52-58) // +1: ES-C02-concordancia names the noun it agrees with // +4: vocabulary wave 5 // +3: HL-C88 slices 5-6 // +1: HL-C88 slice 7 (ES-C09-ncia) // +1: HL-C88 slice 8 (-ario, review, synthesis) // +14: vocabulary wave 6 // HL-C113 step 6: +1 // HL-C128 step 2: +4 // HL-C128 step 3: +4 // HL-C128 step 8: +1 // HL-C128 step 9: +3 // HL-C128 step 10: +4 // HL-C134: +1 each — the carried prose says 'verb' and 'noun' in lessons whose markdown had not, though the book always did // kannada pre-A1 tranche: +35 lessons, +7 chapters (chapters 46-52) // latin pre-A1 tranche: +20 lessons, +4 chapters (chapters 44-47) // french questions chapter: +9 lessons, +1 chapter (ch32) -- the interrogation category, 0/5 -> 5/5
      */
  });

  it("reports the technical subset in the rendered lines", () => {
    const text = renderMetalanguage(committedReport).join("\n");
    expect(text).toContain("technical terms");
    expect(text).toContain("verb");
  });
});
