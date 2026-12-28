/**
 * Tests for tty -- print the terminal name.
 *
 * `getTtyInfo` is told what standard input is, so both answers can be asked
 * for directly.
 */

import { describe, it, expect } from "vitest";
import { getTtyInfo } from "../src/tty.js";

describe("getTtyInfo", () => {
  it.each([undefined, false])("reports 'not a tty' when isTTY is %s", (isTTY) => {
    expect(getTtyInfo({ isTTY })).toEqual({ isTTY: false, name: "not a tty" });
  });

  it("names a device when standard input is a terminal", () => {
    expect(getTtyInfo({ isTTY: true })).toEqual({ isTTY: true, name: "/dev/tty" });
  });
});
