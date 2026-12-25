// Compare lists of node handles by identity. Every handle is an empty frozen
// object, so `assert.deepEqual` cannot tell one from another: it passed for
// the wrong node in the right place.
import assert from "node:assert/strict";

/** `actual` holds exactly the handles of `expected`, in that order. */
export function sameNodes(actual, expected, message) {
  assert.equal(actual.length, expected.length, message ?? "node count");
  expected.forEach((node, i) => assert.ok(actual[i] === node, message ?? `a different node at ${i}`));
}
