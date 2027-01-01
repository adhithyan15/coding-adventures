import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { defaultRepoRoot } from "../src/doc-shard-cli.js";

describe("TypeScript Graph Books migration prerequisite", () => {
  const workflow = () => readFileSync(
    join(defaultRepoRoot(), ".github/workflows/human-languages-books.yml"),
    "utf8",
  );

  it("pins the literal append-only shard glob exactly once", () => {
    const glob = "'code/packages/typescript/graph/CHANGELOG.d/*.md'";
    expect(workflow().split("\n").filter((line) => line.trim() === glob)).toHaveLength(1);
  });

  it("conditions the aggregate argument on its own tracked shard metadata", () => {
    const text = workflow();
    const start = text.indexOf("tracked_doc_monoliths=$(git ls-files --");
    const end = text.indexOf("CHANGELOG.md)", start);
    expect(start).toBeGreaterThan(-1);
    expect(end).toBeGreaterThan(start);
    const block = text.slice(start, end);

    expect(text).toContain("ts_graph_meta=code/packages/typescript/graph/CHANGELOG.d/_meta.md");
    expect(text).toContain('git ls-files --error-unmatch -- "$ts_graph_meta"');
    expect(text).toContain('if [ "$status" -ne 1 ]; then');
    expect(block).toContain(
      '$(if [ "$ts_graph_migrated" = true ]; then printf \'%s\' \'code/packages/typescript/graph/CHANGELOG.md\'; fi) \\',
    );
    expect(block).not.toContain("code/packages/typescript/graph/CHANGELOG.md \\");
  });
});
