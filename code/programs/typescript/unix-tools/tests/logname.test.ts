/**
 * Tests for logname -- print the user's login name.
 *
 * We test the exported `getLoginName` function, which retrieves the
 * login name from environment variables (LOGNAME, then USER fallback).
 */

import { describe, it, expect } from "vitest";
import { getLoginName } from "../src/logname.js";

/** The environment is an argument, so each case just writes down its own. */
describe("getLoginName", () => {
  it.each([
    ["prefers LOGNAME over USER", { LOGNAME: "alice", USER: "bob" }, "alice"],
    ["falls back to USER", { USER: "charlie" }, "charlie"],
    ["returns null when neither is set", {}, null],
    // `??` passes over only null and undefined, so an empty name stands.
    ["keeps an empty LOGNAME", { LOGNAME: "", USER: "dave" }, ""],
    ["keeps special characters", { LOGNAME: "a-b_c" }, "a-b_c"],
  ])("%s", (_, env, expected) => {
    expect(getLoginName(env)).toBe(expected);
  });
});
