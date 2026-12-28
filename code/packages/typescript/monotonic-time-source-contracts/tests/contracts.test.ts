import assert from "node:assert/strict";
import { test } from "node:test";
import type { MonotonicTimeSource, MonotonicTimeSourceReadingError } from "../src/index.ts";

test("contract exposes one millisecond reading operation", () => {
  const source: MonotonicTimeSource = { readMilliseconds: () => 12.5 };
  assert.equal(source.readMilliseconds(), 12.5);
});

test("reading error contract discriminates regression details", () => {
  const error: MonotonicTimeSourceReadingError = Object.assign(
    new RangeError("reading regressed"),
    { name: "MonotonicTimeSourceReadingError" as const, code: "ReadingRegressed" as const, value: 2, previousMilliseconds: 3 },
  );
  assert.equal(error.name, "MonotonicTimeSourceReadingError");
  assert.equal(error.code, "ReadingRegressed");
  assert.equal(error.previousMilliseconds, 3);
});
