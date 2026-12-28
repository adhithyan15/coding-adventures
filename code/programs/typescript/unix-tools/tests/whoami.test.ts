/**
 * Tests for whoami -- print effective user name.
 *
 * We test the exported `getEffectiveUsername` function, which retrieves
 * the current user's name via `os.userInfo()` with a fallback to
 * `process.env.USER`.
 *
 * The environment is passed in. `os.userInfo()` is the real one, so these
 * tests describe the system they run on.
 */

import { describe, it, expect } from "vitest";
import * as os from "node:os";
import { getEffectiveUsername } from "../src/whoami.js";

describe("getEffectiveUsername", () => {
  // -------------------------------------------------------------------------
  // Normal operation
  // -------------------------------------------------------------------------

  it("should return a non-empty string", () => {
    const username = getEffectiveUsername({});
    expect(username).toBeTruthy();
    expect(typeof username).toBe("string");
  });

  it("should return the same value as os.userInfo().username", () => {
    const expected = os.userInfo().username;
    const result = getEffectiveUsername({});
    expect(result).toBe(expected);
  });

  it("should return a string without leading/trailing whitespace", () => {
    const username = getEffectiveUsername({});
    expect(username).not.toBeNull();
    expect(username!.trim()).toBe(username);
  });

  it("should return a non-empty username on any normal system", () => {
    const username = getEffectiveUsername({});
    expect(username).not.toBeNull();
    expect(username!.length).toBeGreaterThan(0);
  });

  // -------------------------------------------------------------------------
  // Verify it matches the system username
  // -------------------------------------------------------------------------

  it("should not let USER override the system", () => {
    // The system's answer wins over whatever the environment claims.
    const username = getEffectiveUsername({ USER: "somebody-else" });
    expect(username).toBe(os.userInfo().username);
  });

  it("should return a string that contains only valid username characters", () => {
    const username = getEffectiveUsername({});
    expect(username).not.toBeNull();
    // Unix usernames typically contain only alphanumeric, underscore, hyphen, dot
    expect(username).toMatch(/^[a-zA-Z0-9._-]+$/);
  });
});
