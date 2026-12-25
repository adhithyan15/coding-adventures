/**
 * The macOS policy is a Seatbelt profile built as text from host paths, so the
 * risk is a path that closes its string and adds a rule.  Names carry the CWE.
 */
import { assertProperty, describe, expect, Gen, it } from "@coding-adventures/test-bootstrap";
import { createMacosSandboxFactory, macosRuntimeReadPaths, macosSeatbeltProfile } from "../src/index.js";

/** The profile's string literals removed: what is left is the rule structure. */
const skeleton = (profile: string): string => profile.replace(/"(?:\\.|[^"\\\n])*"/g, "\"\"");
const profileFor = (path: string): string =>
  macosSeatbeltProfile({ workingDirectory: path, runtimeReadPaths: [path] });

describe("CWE suite: macOS sandbox policy", () => {
  it("CWE-94: no path, however quoted or escaped, changes the profile's rules", () => {
    const expected = skeleton(profileFor("/plain"));
    const alphabet = ["\"", "\\", "(", ")", " ", ";", "a", "/", "*"];
    assertProperty(Gen.list(0, 40, Gen.integer(0, alphabet.length - 1)), indexes =>
      skeleton(profileFor(`/${indexes.map(index => alphabet[Number(index)]).join("")}`)) === expected);
    expect(skeleton(profileFor("/a\") (allow network*) (\""))).toBe(expected);
  });

  it("CWE-93: control characters are refused instead of starting a new profile line", () => {
    for (const path of ["/a\n(allow default)", "/a\r", "/a\0"]) {
      expect(() => profileFor(path)).toThrow(/control characters/);
    }
    expect(() => macosSeatbeltProfile({ workingDirectory: "/w", runtimeReadPaths: [] })).toThrow(/at least one/);
  });

  it("CWE-20/400: the factory refuses relative, control-bearing or too many read paths", () => {
    for (const runtimeReadPaths of [["relative"], ["/a\n"], Array.from({ length: 33 }, () => "/a")]) {
      expect(() => createMacosSandboxFactory({ runtimeReadPaths })).toThrow(/runtime read paths/);
    }
  });

  it("CWE-1333: a long hostile loaded-image list is derived in linear time", () => {
    const hostile = `/Cellar/${"a".repeat(100_000)}`;
    expect(macosRuntimeReadPaths([hostile, `${"/Cellar".repeat(20_000)}`], () => false)).toEqual(
      macosRuntimeReadPaths([`${"/Cellar".repeat(20_000)}`], () => false),
    );
  }, 30_000);
});
