import type { MonotonicTimeSourceReadingError } from "../src/index.ts";

const validRegression: MonotonicTimeSourceReadingError = Object.assign(
  new RangeError("regressed"),
  { name: "MonotonicTimeSourceReadingError" as const, code: "ReadingRegressed" as const, value: 1, previousMilliseconds: 2 },
);
void validRegression;

// @ts-expect-error A regression error must retain the previous reading.
const missingPrevious: MonotonicTimeSourceReadingError = Object.assign(
  new RangeError("regressed"),
  { name: "MonotonicTimeSourceReadingError" as const, code: "ReadingRegressed" as const, value: 1 },
);
void missingPrevious;
