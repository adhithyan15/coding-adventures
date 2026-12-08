import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, renameSync, rmdirSync, rmSync, symlinkSync, unlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { defaultCurriculumRoot, loadTaskShapeInventory } from "../src/loader.js";
import { listMockAssessmentStatuses } from "../src/mock-assessment.js";
import { gurmukhiTokens, introducedAndPractised } from "../src/mock-book-prerequisites.js";
import type { ParsedLesson } from "../src/parse.js";
import * as mockEvidenceReader from "../src/mock-evidence-read.js";
import { runAssessmentArtifactCli } from "../src/assessment-artifact-cli.js";
import type { TaskShapeInventory } from "../src/task-shapes.js";

let root: string;
const source = defaultCurriculumRoot();

function write(relative: string, content: string): void {
  const path = join(root, relative);
  mkdirSync(join(path, ".."), { recursive: true });
  writeFileSync(path, content, "utf8");
}

beforeEach(() => {
  root = mkdtempSync(join(tmpdir(), "hl-mock-assessment-"));
  mkdirSync(join(root, "core"), { recursive: true });
  cpSync(join(source, "core", "assessment-policy.json"), join(root, "core", "assessment-policy.json"));
  write("core/languages.json", `${JSON.stringify({
    version: 1, languages: [{ id: "spanish", name: "Spanish", family: "Romance", script: "latin", status: "active", bridges: [] }],
  })}\n`);
  const contract = JSON.parse(readFileSync(join(source, "spanish", "assessment.json"), "utf8"));
  const a1 = contract.levels.find((entry: { level: string }) => entry.level === "A1");
  a1.fullMocks[0].paper = "mocks/a1/mock-1.md";
  a1.fullMocks[0].manifest = "mocks/a1/mock-1-manifest.json";
  write("spanish/assessment.json", `${JSON.stringify(contract)}\n`);
  write("spanish/task-shapes/a1.json", readFileSync(join(source, "spanish", "task-shapes", "a1.json"), "utf8"));
  const shape: TaskShapeInventory = loadTaskShapeInventory("spanish", "A1", root);
  const manifest = {
    version: 1, language: "spanish", level: "A1", mockId: "a1-mock-1",
    sections: shape.sections.map((section) => {
      const variant = section.variants[0];
      return {
        skill: section.skill,
        minutes: typeof section.minutes === "number" ? section.minutes : section.minutes.minimum,
        ...(variant === undefined ? {} : { variantId: variant.id }),
        partIds: variant === undefined ? section.parts.map((part) => part.id) : variant.partIds,
      };
    }),
  };
  write("spanish/mocks/a1/mock-1-manifest.json", `${JSON.stringify(manifest)}\n`);
  write("spanish/mocks/a1/mock-1.md", "# Learner paper\n" +
    manifest.sections.flatMap((section) => section.partIds.map((id) =>
      `<!-- mock-part:${id} -->\nRead or perform this ${section.skill} prompt.\n<!-- /mock-part:${id} -->\n`,
    )).join("\n"));
  write("spanish/mocks/a1/rubric.md", "# Scoring rubric\n" +
    manifest.sections.flatMap((section) => section.partIds.map((id) =>
      `<!-- mock-part:${id} -->\nScore this ${section.skill} response against the published criteria.\n<!-- /mock-part:${id} -->\n`,
    )).join("\n"));
  write("spanish/mocks/a1/mock-1-answer-key.md", "# Answer key\n" +
    manifest.sections.flatMap((section) => section.partIds.map((id) =>
      `<!-- mock-part:${id} -->\nExpected ${section.skill} response or examiner guidance.\n<!-- /mock-part:${id} -->\n`,
    )).join("\n"));
});

afterEach(() => rmSync(root, { recursive: true, force: true }));

describe("full-mock coverage measurement", () => {
  it("compares exact Gurmukhi tokens, not fragments or related words", () => {
    const tested = gurmukhiTokens("ਪੰਜਾਬੀ ਪੰਜਾਬ");
    expect([...tested]).toEqual(["ਪੰਜਾਬੀ", "ਪੰਜਾਬ"]);
    expect(gurmukhiTokens("ਪੰਜਾਬੀ").has("ਪੰਜਾਬ")).toBe(false);
    expect(gurmukhiTokens("<!-- ਪੰਜਾਬ --> ਪੰਜਾਬੀ")).toEqual(new Set(["ਪੰਜਾਬੀ"]));
  });
  it("does not mistake comment-only lesson prose or practice for book teaching", () => {
    const atom = "MW-FUNCTION-A1-PREFERENCE";
    const lesson = (teaching: string, prompt: string): ParsedLesson => ({
      frontmatter: { "introduces.knowledge": [atom] },
      blocks: [{
        knowledge: { introduces: [atom] }, markdown: teaching,
        activities: [{ assesses: [atom], prompt, answer: "I prefer this." }],
      }],
    }) as unknown as ParsedLesson;
    expect(introducedAndPractised([lesson("<!-- hidden explanation -->", "Say your preference")], atom)).toBe(false);
    expect(introducedAndPractised([lesson("I prefer this.", "<!-- hidden prompt -->")], atom)).toBe(false);
    expect(introducedAndPractised([lesson("I prefer this.", "Say your preference")], atom)).toBe(true);
  });
  it("blocks known book-taught gaps without hiding an independent ready mock", () => {
    const statuses = listMockAssessmentStatuses(source);
    expect(statuses.find((status) => status.language === "marwadi" && status.level === "A1"))
      .toMatchObject({ missingMocks: ["a1-mock-1", "a1-mock-2"],
        blockedBy: ["book-teaching/marwadi/A1/a1-mock-1/functional-frames"] });
    expect(statuses.find((status) => status.language === "punjabi" && status.level === "A2"))
      .toMatchObject({ missingMocks: ["a2-mock-1", "a2-mock-2"],
        blockedBy: ["book-teaching/punjabi/A2/a2-mock-1/surface-closure"] });
    expect(statuses.find((status) => status.language === "russian" && status.level === "pre-A1"))
      .toMatchObject({ blockedBy: [] });
  });
  it("counts only the mock with a present paper, distinct key and rubric, and valid manifest", () => {
    const statuses = listMockAssessmentStatuses(root);
    expect(statuses.find((status) => status.level === "A1")).toMatchObject({
      requiredMocks: 2, completeMocks: 1, missingMocks: ["a1-mock-2"], blockedBy: [],
      forms: [
        { id: "a1-mock-1", complete: true, blockedBy: [] },
        { id: "a1-mock-2", complete: false, blockedBy: ["mock-evidence/spanish/A1/a1-mock-2"] },
      ],
    });
    expect(statuses.find((status) => status.level === "A2")).toMatchObject({
      completeMocks: 0, blockedBy: ["task-shape/spanish/A2"],
    });
  });

  it("reports extra declared forms even when the policy minimum hides an incomplete sibling", () => {
    const contract = JSON.parse(readFileSync(join(root, "spanish/assessment.json"), "utf8"));
    const rung = contract.levels.find((entry: { level: string }) => entry.level === "A1");
    const extra = { ...rung.fullMocks[0], id: "a1-mock-extra", paper: "mocks/a1/extra-paper.md",
      answerKey: "mocks/a1/extra-key.md", manifest: "mocks/a1/extra-manifest.json" };
    rung.fullMocks.push(extra);
    write("spanish/assessment.json", JSON.stringify(contract));
    write("spanish/" + extra.paper, readFileSync(join(root, "spanish", rung.fullMocks[0].paper), "utf8"));
    write("spanish/" + extra.answerKey, readFileSync(join(root, "spanish", rung.fullMocks[0].answerKey), "utf8"));
    const manifest = JSON.parse(readFileSync(join(root, "spanish", rung.fullMocks[0].manifest), "utf8"));
    write("spanish/" + extra.manifest, JSON.stringify({ ...manifest, mockId: extra.id }));
    const status = listMockAssessmentStatuses(root).find((entry) => entry.level === "A1")!;
    expect(status).toMatchObject({ requiredMocks: 2, completeMocks: 2, missingMocks: [] });
    expect(status.forms.map((entry) => [entry.id, entry.complete])).toEqual([
      ["a1-mock-1", true], ["a1-mock-2", false], ["a1-mock-extra", true],
    ]);
  });

  it("round-trips non-Latin mock text through the anchored reader", () => {
    const path = join(root, "spanish", "mocks", "a1", "mock-1.md");
    write("spanish/mocks/a1/mock-1.md", `${readFileSync(path, "utf8")}\nਪੰਜਾਬੀ ਪੰਜਾਬੀ\n`);
    expect(listMockAssessmentStatuses(root).find((status) => status.level === "A1"))
      .toMatchObject({ completeMocks: 1 });
  });

  it("refuses a declared manifest whose parts no longer cover the task inventory", () => {
    const path = join(root, "spanish", "mocks", "a1", "mock-1-manifest.json");
    const manifest = JSON.parse(readFileSync(path, "utf8"));
    manifest.sections[0].partIds.pop();
    write("spanish/mocks/a1/mock-1-manifest.json", `${JSON.stringify(manifest)}\n`);
    expect(() => listMockAssessmentStatuses(root)).toThrow(/part IDs/);
  });

  it("does not promote an absent paper to a complete mock", () => {
    rmSync(join(root, "spanish", "mocks", "a1", "mock-1.md"));
    expect(listMockAssessmentStatuses(root).find((status) => status.level === "A1"))
      .toMatchObject({ completeMocks: 0, missingMocks: ["a1-mock-1", "a1-mock-2"] });
  });

  it("refuses a paper that names no task parts even when the manifest is valid", () => {
    write("spanish/mocks/a1/mock-1.md", "# Learner paper\n");
    expect(() => listMockAssessmentStatuses(root)).toThrow(/missing task-shape part marker/);
    expect(() => runAssessmentArtifactCli(["--check"], root, () => {}, () => {}, () => {}))
      .toThrow(/missing task-shape part marker/);
  });

  it("does not count comment-only markup as learner-facing part content", () => {
    const path = join(root, "spanish", "mocks", "a1", "mock-1.md");
    const paper = readFileSync(path, "utf8");
    write("spanish/mocks/a1/mock-1.md", paper.replace(
      /Read or perform this reading prompt\./,
      "<!-- TODO: write a prompt -->&nbsp;",
    ));
    expect(() => listMockAssessmentStatuses(root)).toThrow(/no visible content/);
  });

  it("rejects raw HTML inside a marked part rather than treating it as text", () => {
    const path = join(root, "spanish", "mocks", "a1", "mock-1.md");
    const paper = readFileSync(path, "utf8");
    write("spanish/mocks/a1/mock-1.md", paper.replace(
      /Read or perform this reading prompt\./,
      "<scr<!-- hidden -->ipt>alert(1)</script>",
    ));
    expect(() => listMockAssessmentStatuses(root)).toThrow(/raw HTML is not allowed/);
  });

  it("rejects a rubric with no per-part scoring spans", () => {
    write("spanish/mocks/a1/rubric.md", "# Rubric\n");
    expect(() => listMockAssessmentStatuses(root)).toThrow(/mock rubric: missing task-shape part marker/);
  });

  it("rejects an answer key with no per-part response spans", () => {
    write("spanish/mocks/a1/mock-1-answer-key.md", "# Answer key\n");
    expect(() => listMockAssessmentStatuses(root)).toThrow(/mock answer key: missing task-shape part marker/);
  });

  it("the required artifact CLI rejects a malformed declared manifest", () => {
    const path = join(root, "spanish", "mocks", "a1", "mock-1-manifest.json");
    const manifest = JSON.parse(readFileSync(path, "utf8"));
    manifest.sections[0].partIds.pop();
    write("spanish/mocks/a1/mock-1-manifest.json", `${JSON.stringify(manifest)}\n`);
    expect(() => runAssessmentArtifactCli(["--check"], root, () => {}, () => {}, () => {}))
      .toThrow(/part IDs/);
  });

  it("refuses a stale manifest monolith when its shard directory exists", () => {
    mkdirSync(join(root, "spanish", "mocks", "a1", "mock-1-manifest.d"));
    expect(() => runAssessmentArtifactCli(["--check"], root, () => {}, () => {}, () => {}))
      .toThrow(/anchored read failed/);
  });

  it("the required gate refuses a mock ancestor swapped to a junction after audit", () => {
    const directory = join(root, "spanish", "mocks", "a1");
    const moved = join(root, "spanish", "mocks", "a1-original");
    const outside = join(root, "outside-mock-evidence");
    cpSync(directory, outside, { recursive: true });
    const originalRead = mockEvidenceReader.readMockEvidence;
    let swapped = false;
    const readSpy = vi.spyOn(mockEvidenceReader, "readMockEvidence").mockImplementation((...args) => {
      renameSync(directory, moved);
      symlinkSync(outside, directory, process.platform === "win32" ? "junction" : "dir");
      swapped = true;
      return originalRead(...args);
    });
    try {
      expect(() => runAssessmentArtifactCli(["--check"], root, () => {}, () => {}, () => {}))
        .toThrow(/anchored read failed/);
      expect(swapped).toBe(true);
    } finally {
      readSpy.mockRestore();
      if (swapped) {
        if (process.platform === "win32") rmdirSync(directory);
        else unlinkSync(directory);
      }
      if (existsSync(moved)) renameSync(moved, directory);
    }
  });
});
