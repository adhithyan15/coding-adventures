/**
 * hardening.test.ts — the "resources and leaks" half of issue #22609.
 *
 * Each block names the weakness class it guards against. The resource tests
 * count work and check typed refusals; none of them measures time, which
 * would pass or fail with the speed of the machine.
 */

import { describe, it, expect } from "@coding-adventures/test-bootstrap";
import {
  BUILTIN_HELP,
  BUILTIN_VERSION,
} from "@coding-adventures/cli-builder/src/help-generator.js";

describe("the built-in flag definitions are frozen", () => {
  for (const [name, flag] of [
    ["--help", BUILTIN_HELP],
    ["--version", BUILTIN_VERSION],
  ] as const) {
    it(`${name} and its lists cannot be changed`, () => {
      expect(Object.isFrozen(flag)).toBe(true);
      for (const list of [
        flag.enumValues,
        flag.conflictsWith,
        flag.requires,
        flag.requiredUnless,
      ]) {
        expect(Object.isFrozen(list)).toBe(true);
        expect(() => list.push("x")).toThrow(TypeError);
      }
      expect(() => {
        (flag as { long: string }).long = "changed";
      }).toThrow(TypeError);
    });
  }
});
