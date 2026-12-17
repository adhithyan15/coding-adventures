import { expect } from "@coding-adventures/test-bootstrap";

/**
 * Local replacement for Vitest's `toMatchObject`, which test-bootstrap does
 * not provide.
 *
 * Semantics (same as `toMatchObject`): plain objects match when every key of
 * `expected` is present in `actual` and matches recursively (extra keys on
 * `actual` are fine); arrays must have equal length and match element by
 * element; everything else must be deeply equal.
 */
export function expectMatchObject(actual: unknown, expected: unknown): void {
  if (Array.isArray(expected)) {
    expect(Array.isArray(actual)).toBe(true);
    const actualArray = actual as unknown[];
    expect(actualArray).toHaveLength(expected.length);
    expected.forEach((item, index) => expectMatchObject(actualArray[index], item));
    return;
  }
  if (expected !== null && typeof expected === "object") {
    expect(actual !== null && typeof actual === "object").toBe(true);
    const actualRecord = actual as Record<string, unknown>;
    for (const [key, value] of Object.entries(expected as Record<string, unknown>)) {
      expect(key in actualRecord).toBe(true);
      expectMatchObject(actualRecord[key], value);
    }
    return;
  }
  expect(actual).toEqual(expected);
}
