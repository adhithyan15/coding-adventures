import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { SourceAdmissionError, SourceDocument } from "../dist/index.js";

const directory = new URL("../../../../specs/fixtures/warrant-layout-v1/", import.meta.url);
const corpus = JSON.parse(readFileSync(new URL("expected.json", directory), "utf8"));
assert.equal(corpus.format, "warrant-layout-v1");
assert.ok(corpus.cases.length > 0);

for (const { input, sha256, error, tokens } of corpus.cases) {
  test(`source stage and original offsets agree for ${input}`, () => {
    assert.match(input, /^[A-Za-z0-9_-]+\.wsrc$/);
    const source = readFileSync(new URL(`inputs/${input}`, directory));
    assert.equal(createHash("sha256").update(source).digest("hex"), sha256);
    if (error?.stage === "source") {
      assert.throws(() => SourceDocument.admit(source), (refusal) => {
        assert.ok(refusal instanceof SourceAdmissionError);
        assert.equal(refusal.kind, error.kind);
        assert.deepEqual(refusal.range ?? null, error.range);
        return true;
      });
      return;
    }

    // A layout refusal must still pass the admission stage.
    const document = SourceDocument.admit(source);
    assert.equal(document.originalLength, source.length);
    const eof = document.originalSpan(document.normalizedLength, document.normalizedLength);
    assert.equal(eof.end.byteOffset, source.length);
    if (error) {
      assert.equal(error.stage, "layout");
      return;
    }
    assert.ok(Array.isArray(tokens));
    for (const [, , start, end, rawStart, startLine, startColumn, rawEnd, endLine, endColumn] of tokens) {
      assert.deepEqual(document.originalSpan(start, end), {
        start: { byteOffset: rawStart, line: startLine, byteColumn: startColumn },
        end: { byteOffset: rawEnd, line: endLine, byteColumn: endColumn },
      });
    }
  });
}
