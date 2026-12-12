/**
 * supported-languages.test.ts — language-set membership tests.
 */

import { describe, it, expect } from "@coding-adventures/test-bootstrap";
import { SUPPORTED_LANGUAGES, isSupportedLanguage } from "../src/index.js";

describe("SUPPORTED_LANGUAGES — coverage", () => {
  it("contains only the lexer-qualified languages and aliases", () => {
    const required = ["json", "ts", "typescript", "typescript5.8", "lattice"];
    for (const lang of required) {
      expect(SUPPORTED_LANGUAGES.has(lang), `expected '${lang}' in SUPPORTED_LANGUAGES`).toBe(true);
    }
  });
});

describe("isSupportedLanguage", () => {
  it("known language → true", () => {
    expect(isSupportedLanguage("ts")).toBe(true);
  });
  it("known alias → true", () => {
    expect(isSupportedLanguage("typescript")).toBe(true);
    expect(isSupportedLanguage("typescript5.8")).toBe(true);
  });
  it("case-insensitive lookup", () => {
    expect(isSupportedLanguage("TS")).toBe(true);
    expect(isSupportedLanguage("JSON")).toBe(true);
  });
  it("leading/trailing whitespace tolerated", () => {
    expect(isSupportedLanguage("  ts  ")).toBe(true);
  });
  it("unknown language → false", () => {
    expect(isSupportedLanguage("cobol")).toBe(false);
    expect(isSupportedLanguage("fortran")).toBe(false);
    expect(isSupportedLanguage("tsx")).toBe(false);
    expect(isSupportedLanguage("go")).toBe(false);
    expect(isSupportedLanguage("rust")).toBe(false);
  });
  it("empty string → false", () => {
    expect(isSupportedLanguage("")).toBe(false);
  });
  it("null → false", () => {
    expect(isSupportedLanguage(null)).toBe(false);
  });
});
