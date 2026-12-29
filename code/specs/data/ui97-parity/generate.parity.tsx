/**
 * UI97 brick 26: the one-off generator for the Code 39 parity corpus.
 *
 * The corpus answers one question: does the Rust stack show what the old React
 * page showed? So the expected values are not worked out here. For every input
 * value this file does what a person did:
 *
 *   1. renders the real `App` of `code39-visualizer`,
 *   2. types the value into its input,
 *   3. reads the status line, the statistics list and the character cards back
 *      out of the DOM.
 *
 * The scene (bar positions and widths) is the one thing the page does not show
 * as numbers, so it comes from `layoutCode39` of the TypeScript package, with
 * the same options the page passes, and is then checked against the rectangles
 * in the SVG the page drew.
 *
 * This file is not run from here. `generate.sh` copies it into the page's
 * `tests/` directory, so that `react`, `vitest` and the `@coding-adventures`
 * packages resolve exactly as they do for the page. See README.md.
 */
import { writeFileSync } from "node:fs";
import path from "node:path";
import { cleanup, fireEvent, render } from "@testing-library/react";
import { expect, it } from "vitest";
import {
  DEFAULT_RENDER_CONFIG,
  encodeCode39,
  layoutCode39,
  normalizeCode39,
} from "@coding-adventures/code39";
import { App } from "../src/App.js";

/** The fixture, seen from `code/programs/typescript/code39-visualizer/tests`. */
const OUTPUT = path.resolve(__dirname, "../../../../specs/data/ui97-parity/code39-parity.tsv");

/** The 43 characters Code 39 can carry. `*` is the start/stop marker. */
const ALPHABET = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ-. $/+%";

/**
 * The longest label the Rust layout accepts (`MAX_LABEL_SCALARS` in
 * `barcode-layout-1d`). The old page has no limit at all, so the corpus holds
 * one value on each side of this line.
 */
const RUST_LONGEST = 4096;

/**
 * Cases where the Rust stack is meant to differ from the old page. The file
 * still records what the old page did; the extra `divergence` record says why
 * Rust is held to something else. Adding one needs the owner's decision.
 */
const DIVERGENCES = new Map<string, string>([
  [
    "one-past-rust-cap",
    "Rust refuses more than 4096 characters. Real scanners read a few dozen, " +
      "and the limit bounds the scene built from untrusted input. " +
      "Approved by the owner on 2026-12-29.",
  ],
]);

/** `length` characters, walking the alphabet round and round. */
function cycle(length: number): string {
  return Array.from({ length }, (_, index) => ALPHABET[index % ALPHABET.length]).join("");
}

/**
 * The corpus, in the order it is written. A value may not hold CR or LF: a
 * one-line text input strips them, so the old page could never see them.
 */
function corpus(): [string, string][] {
  const cases: [string, string][] = [
    ["default", "CODE39-123"],
    ["empty", ""],
    ...Array.from(ALPHABET, (char): [string, string] => [
      `char-${char.codePointAt(0)!.toString(16).padStart(2, "0")}`,
      char,
    ]),
    ["alphabet", ALPHABET],
    ["alphabet-reversed", Array.from(ALPHABET).reverse().join("")],
    ["lowercase", "abcdefghijklmnopqrstuvwxyz"],
    ["mixed-case", "Hello-39 world"],
    ["spaces-only", "   "],
    ["spaces-around", "  A B  "],
    // Characters that are not in the table but whose uppercase form is.
    ["sharp-s", "stra\u00dfe"],
    ["ligature-fi", "\ufb01le"],
    ["ligature-st", "\ufb06"],
    ["dotless-i", "\u0131"],
    ["long-s", "\u017f"],
    // Refused values. Where two characters are bad, the first one wins.
    ["star", "*"],
    ["star-inside", "A*B"],
    ["star-after-lowercase", "hello*"],
    ["star-then-underscore", "A*_"],
    ["underscore-then-star", "_*"],
    ["underscore", "ab_c"],
    ["hash", "#1"],
    ["e-acute", "caf\u00e9"],
    ["dotted-capital-i", "\u0130"],
    ["micro-sign", "5\u00b5"],
    ["fullwidth-a", "\uff21"],
    ["emoji", "A\u{1f600}"],
    ["quote", "A\"B"],
    ["backslash", "A\\B"],
    ["tab", "A\tB"],
    ["nul", "A\u0000B"],
    ["no-break-space", "A\u00a0B"],
    ["kelvin-sign", "\u212a"],
    // Long values.
    ["longest-accepted", cycle(RUST_LONGEST)],
    ["one-past-rust-cap", cycle(RUST_LONGEST + 1)],
  ];
  return cases;
}

/**
 * One field of the fixture. Printable ASCII stays as it is; everything else,
 * the backslash, and a leading or trailing space (which an editor might trim)
 * become `\u{hex}`.
 */
function escapeField(text: string): string {
  const chars = Array.from(text);
  return chars
    .map((char, index) => {
      const code = char.codePointAt(0)!;
      const edgeSpace = code === 0x20 && (index === 0 || index === chars.length - 1);
      if (code >= 0x20 && code <= 0x7e && char !== "\\" && !edgeSpace) {
        return char;
      }
      return `\\u{${code.toString(16)}}`;
    })
    .join("");
}

function line(...fields: (string | number)[]): string {
  return fields.map((field) => escapeField(String(field))).join("\t");
}

/** A number that must be a whole count of modules. */
function modules(pixels: number): number {
  const count = pixels / DEFAULT_RENDER_CONFIG.moduleWidth;
  expect(Number.isInteger(count)).toBe(true);
  return count;
}

/**
 * The bars of the package's scene, as `[x, width]` pairs in pixels, and the
 * same bars packed for the fixture: the module where the first bar starts, then
 * one digit per element (bar, gap, bar, gap, ... bar). Code 39 elements are 1
 * or 3 modules, so one digit is enough; anything else stops the generator.
 */
function sceneFields(normalized: string) {
  const scene = layoutCode39(normalized, {
    renderConfig: { ...DEFAULT_RENDER_CONFIG, includeHumanReadableText: false },
  });
  const bars: [number, number][] = [];
  let digits = "";
  let end = 0;
  let first = 0;
  for (const instruction of scene.instructions) {
    if (instruction.kind !== "rect") throw new Error(`unexpected ${instruction.kind}`);
    expect(instruction.y).toBe(0);
    expect(instruction.height).toBe(DEFAULT_RENDER_CONFIG.barHeight);
    expect(instruction.fill).toBe(DEFAULT_RENDER_CONFIG.foreground);
    const start = modules(instruction.x);
    const width = modules(instruction.width);
    if (bars.length === 0) {
      first = start;
    } else {
      const gap = start - end;
      expect(gap).toBeGreaterThanOrEqual(1);
      expect(gap).toBeLessThanOrEqual(9);
      digits += String(gap);
    }
    expect(width).toBeGreaterThanOrEqual(1);
    expect(width).toBeLessThanOrEqual(9);
    digits += String(width);
    end = start + width;
    bars.push([instruction.x, instruction.width]);
  }
  expect(scene.background).toBe(DEFAULT_RENDER_CONFIG.background);
  return { scene, bars, first, digits };
}

/** Render the old page, type `value`, and report what it shows. */
function observe(value: string, symbols: Map<string, string>): string[] {
  const { container } = render(<App />);
  const input = container.querySelector<HTMLInputElement>("#barcode-input")!;
  fireEvent.change(input, { target: { value } });
  // The control must hold exactly the value under test.
  expect(input.value).toBe(value);

  const status = container.querySelector(".status")!;
  const ok = status.getAttribute("role") === "status";
  const lines = [line("status", ok ? "ok" : "error", status.textContent!)];

  const stats = new Map(
    Array.from(container.querySelectorAll("dl.stats > div"), (row) => [
      row.querySelector("dt")!.textContent!,
      row.querySelector("dd")!.textContent!,
    ]),
  );
  if (!ok) {
    // A refused value shows no statistics and no cards.
    expect(stats.size).toBe(0);
    expect(container.querySelector(".token-card")).toBeNull();
    cleanup();
    return lines;
  }

  expect([...stats.keys()]).toEqual([
    "Normalized", "Encoded chars", "Runs", "Bars", "Spaces", "Scene", "Renderer",
  ]);
  const normalized = stats.get("Normalized")!;
  expect(normalized).toBe(normalizeCode39(value));

  // The cards read `*`, the normalized value, `*`, each with its pattern.
  const cards = Array.from(container.querySelectorAll(".token-card"));
  const expected = Array.from(`*${normalized}*`);
  expect(cards.length).toBe(expected.length);
  cards.forEach((card, index) => {
    const char = card.querySelector("h3")!.textContent!;
    const pattern = card.querySelector(".token-pattern")!.textContent!;
    expect(char).toBe(expected[index]);
    expect(card.querySelector(".token-label")!.textContent).toBe(
      char === "*" ? "Start / Stop" : `Character ${index}`,
    );
    expect(symbols.get(char)).toBe(pattern);
  });

  // The picture on the page holds exactly the bars of the package's scene.
  const { scene, bars, first, digits } = sceneFields(normalized);
  const drawn = Array.from(container.querySelectorAll(".barcode-frame svg rect"))
    .filter((rect) => rect.getAttribute("fill") === DEFAULT_RENDER_CONFIG.foreground)
    .map((rect) => [Number(rect.getAttribute("x")), Number(rect.getAttribute("width"))]);
  expect(drawn).toEqual(bars);
  expect(stats.get("Scene")).toBe(`${scene.width} x ${scene.height}`);

  lines.push(
    line("normalized", normalized),
    // The "Renderer" row is left out: the new screen has no renderer toggle.
    line(
      "stats",
      stats.get("Encoded chars")!,
      stats.get("Runs")!,
      stats.get("Bars")!,
      stats.get("Spaces")!,
      stats.get("Scene")!,
    ),
    line("scene", modules(scene.width), scene.height, first, digits),
    line("label", String(scene.metadata!.label)),
  );
  cleanup();
  return lines;
}

it("writes the UI97 Code 39 parity corpus", { timeout: 600_000 }, () => {
  const symbols = new Map(
    Array.from(`*${ALPHABET}`).map((char) => {
      // encodeCode39 wraps its input in `*`, so `*` is read from that wrapper.
      const encoded = encodeCode39(char === "*" ? "" : char);
      return [char, encoded[char === "*" ? 0 : 1].pattern] as const;
    }),
  );

  const lines = [
    "# Generated by generate.sh. Do not edit. See README.md.",
    line("format", "ui97-code39-parity", 1),
  ];
  for (const [char, pattern] of symbols) {
    lines.push(line("symbol", char, pattern));
  }

  // Every single code point the old package accepts, with what it becomes.
  let accepted = 0;
  for (let code = 0; code <= 0x10ffff; code += 1) {
    if (code >= 0xd800 && code <= 0xdfff) continue;
    let normalized: string;
    try {
      normalized = normalizeCode39(String.fromCodePoint(code));
    } catch {
      continue;
    }
    lines.push(line("accepts", code.toString(16), normalized));
    accepted += 1;
  }

  const cases = corpus();
  for (const [name, value] of cases) {
    lines.push(line("case", name), line("value", value), ...observe(value, symbols));
    const divergence = DIVERGENCES.get(name);
    if (divergence !== undefined) lines.push(line("divergence", divergence));
    lines.push("end");
  }
  lines.push(line("eof", symbols.size, accepted, cases.length), "");
  writeFileSync(OUTPUT, lines.join("\n"), "utf8");
});
