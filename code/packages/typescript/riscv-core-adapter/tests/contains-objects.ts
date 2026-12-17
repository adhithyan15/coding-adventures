import { expect } from "@coding-adventures/test-bootstrap";

/**
 * Local replacement for `expect(actual).toEqual(expect.arrayContaining([
 * expect.objectContaining(...), ...]))`, which test-bootstrap does not provide.
 *
 * `actual` must be an array, and every object in `expected` must be matched by
 * at least one element of `actual` that carries all of its keys with deeply
 * equal values (extra keys on the element are allowed). Order is irrelevant.
 */
export function expectContainsObjects(
  actual: unknown,
  expected: readonly Record<string, unknown>[],
): void {
  expect(Array.isArray(actual)).toBe(true);
  for (const wanted of expected) {
    const found = (actual as unknown[]).some((item) => {
      if (item === null || typeof item !== "object") return false;
      const record = item as Record<string, unknown>;
      return Object.entries(wanted).every(([key, value]) => {
        if (!(key in record)) return false;
        try {
          expect(record[key]).toEqual(value);
          return true;
        } catch {
          return false;
        }
      });
    });
    expect(found).toBe(true);
  }
}
