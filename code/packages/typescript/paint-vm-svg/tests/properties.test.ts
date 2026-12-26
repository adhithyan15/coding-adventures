/**
 * Property and fuzz tests for the SVG backend (REPO01 1b).
 *
 * The book figures embed this package's output inside other documents, so the
 * bar is not "looks right in a browser" but:
 *
 *   1. Every render is WELL-FORMED XML, judged by an independent strict
 *      parser (`tests/xml.ts`), or it fails with a deliberate, typed error.
 *      A stack overflow or a `TypeError` from deep inside is not deliberate.
 *   2. Every string a caller supplies comes back out of a conforming parser
 *      EXACTLY as it went in (text, ids, colours, titles), or is refused by
 *      name when XML cannot carry it at all (a NUL, a lone surrogate).
 *   3. Output size is bounded by input size: no instruction can make the
 *      renderer write without limit.
 *
 * Inputs come from seeded generators (`tests/generators.ts`), so a failure
 * names the seed and index that reproduce it.
 */

import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import {
  paintClip,
  paintGradient,
  paintGroup,
  paintLayer,
  paintPath,
  paintRect,
  paintScene,
  paintText,
  type PaintInstruction,
  type PaintScene,
} from "@coding-adventures/paint-instructions";
import { NestingTooDeepError, SceneTooLargeError, UnknownInstructionError } from "@coding-adventures/paint-vm";
import { renderToSvgString } from "../src/index.js";
import { Rng, corruptScene, typedScene, value, xmlSafeString } from "./generators.js";
import { elements, parseXml, textOf, XmlError } from "./xml.js";

/**
 * A deliberate refusal: one of the errors this package or the VM documents.
 * Everything else that escapes a render is a crash.
 */
function isDeliberate(error: unknown): boolean {
  return (
    error instanceof UnknownInstructionError ||
    error instanceof NestingTooDeepError ||
    error instanceof SceneTooLargeError ||
    (error instanceof RangeError && error.message.startsWith("PaintVM SVG:"))
  );
}

type Outcome = { svg: string } | { refused: Error };

function render(scene: PaintScene, accessibility?: { title?: string; description?: string }): Outcome {
  try {
    return { svg: renderToSvgString(scene, accessibility) };
  } catch (cause) {
    return { refused: cause as Error };
  }
}

const CASES = 3000;

describe("the strict XML judge (negative controls)", () => {
  // A judge that accepts everything proves nothing. Each of these is a
  // mistake an escaper could make; the judge must reject every one.
  const broken = [
    '<svg a="x"y="1"/>',
    '<svg a="<"/>',
    '<svg a="&"/>',
    "<svg>&bogus;</svg>",
    "<svg>&#0;</svg>",
    "<svg>&#xD800;</svg>",
    "<svg>\u0000</svg>",
    "<svg>\ud800</svg>",
    "<svg>]]></svg>",
    "<svg><a></svg>",
    "<svg/><svg/>",
    "<svg a='x'/>",
    '<svg a="1" a="2"/>',
    "<svg><!-- x --></svg>",
  ];
  for (const text of broken) {
    it(`rejects ${JSON.stringify(text)}`, () => {
      expect(() => parseXml(text)).toThrow(XmlError);
    });
  }

  it("decodes references and normalizes attribute white space as XML requires", () => {
    const root = parseXml('<svg a="&amp;&lt;&quot;&#9;\t"><t>x&#x41;\r\ny</t></svg>');
    expect(root.attributes.get("a")).toBe('&<"\t ');
    expect(textOf([...elements(root)][1]!)).toBe("xA\ny");
  });
});

describe("every typed scene renders well-formed XML or is refused deliberately", () => {
  it(`holds for ${CASES} generated scenes`, () => {
    const rng = new Rng(0x9a17);
    let rendered = 0;
    for (let index = 0; index < CASES; index++) {
      const scene = typedScene(rng);
      const outcome = render(scene, { title: value(rng), description: value(rng) });
      if ("refused" in outcome) {
        if (!isDeliberate(outcome.refused)) {
          throw new Error(`seed 0x9a17 case ${index}: undeliberate ${outcome.refused.name}: ${outcome.refused.message}`);
        }
        continue;
      }
      rendered++;
      try {
        parseXml(outcome.svg);
      } catch (cause) {
        throw new Error(`seed 0x9a17 case ${index}: ${(cause as Error).message}`);
      }
      // Bounded output. The constant covers the fixed SVG wrapper; the factor
      // covers the widest expansion (a NUL-free control character written
      // as a six-byte reference, a glyph written as a tspan).
      const budget = 4096 + 64 * JSON.stringify(scene, (_k, v) => (ArrayBuffer.isView(v) ? [] : v)).length;
      expect(outcome.svg.length <= budget).toBe(true);
    }

    // The property is vacuous if every scene is refused.
    expect(rendered > CASES / 10).toBe(true);
  });

  it(`in ${2 * CASES} scenes, every filter and clip-path is one url(#id) to an id the SVG defines`, () => {
    // What XML escaping cannot guarantee: these attributes are CSS-like
    // values, and an id spliced into url(...) could close it and add more.
    const rng = new Rng(0x1d5);
    let references = 0;
    // Half are fully generated scenes; half are aimed at this property: a
    // filtered layer around a clip, each with no id, a well-formed id, or a
    // generated (often hostile) one.
    const ID_START = "abcXYZ_";
    const ID_REST = "abcXYZ_09.-";
    const maybeId = (): { id?: string } => {
      const roll = rng.below(3);
      if (roll === 0) return {};
      if (roll === 1) return { id: value(rng, 2) };
      let id = ID_START[rng.below(ID_START.length)]!;
      for (let n = rng.below(6); n > 0; n--) id += ID_REST[rng.below(ID_REST.length)]!;
      return { id };
    };
    for (let index = 0; index < 2 * CASES; index++) {
      const base = typedScene(rng);
      const scene =
        index % 2 === 0
          ? base
          : paintScene(base.width, base.height, base.background, [
              paintLayer([paintClip(0, 0, 5, 5, [paintRect(0, 0, 1, 1)], maybeId())], {
                ...maybeId(),
                filters: [{ kind: "blur", radius: 1 }],
              }),
            ]);
      const outcome = render(scene);
      if ("refused" in outcome) continue;
      const all = [...elements(parseXml(outcome.svg))];
      // The element url(#id) resolves to is the FIRST with that id in
      // document order; it must be the right kind, and the only definition
      // (filter, clipPath or gradient) carrying that id.
      const DEFINITIONS = new Set(["filter", "clipPath", "linearGradient", "radialGradient"]);
      const firstWithId = new Map<string, string>();
      const definitionsWithId = new Map<string, number>();
      for (const element of all) {
        const id = element.attributes.get("id");
        if (id === undefined) continue;
        if (!firstWithId.has(id)) firstWithId.set(id, element.name);
        if (DEFINITIONS.has(element.name)) definitionsWithId.set(id, (definitionsWithId.get(id) ?? 0) + 1);
      }
      for (const element of all) {
        for (const name of ["filter", "clip-path"]) {
          const reference = element.attributes.get(name);
          if (reference === undefined) continue;
          references++;
          const match = /^url\(#([A-Za-z0-9_.-]+)\)$/.exec(reference);
          if (!match) throw new Error(`seed 0x1d5 case ${index}: ${name}="${reference}" is not a single url(#id)`);
          const want = name === "filter" ? "filter" : "clipPath";
          if (firstWithId.get(match[1]!) !== want) throw new Error(`seed 0x1d5 case ${index}: ${name} #${match[1]} resolves to ${firstWithId.get(match[1]!) ?? "nothing"}, not a ${want}`);
          if (definitionsWithId.get(match[1]!) !== 1) throw new Error(`seed 0x1d5 case ${index}: #${match[1]} is defined ${definitionsWithId.get(match[1]!)} times`);
        }
      }
    }
    // Vacuous if no scene ever used a filter or a clip.
    expect(references > CASES / 2).toBe(true);
  });

  it("a layer or clip id that could break out of url(...) or collide is refused by name", () => {
    const blur = [{ kind: "blur" as const, radius: 2 }];
    for (const id of ["a) url(https://example.com/f.svg#x", "a) ", "1", "0", "-x", "x y", "x\"y", "é"]) {
      const layer = render(paintScene(10, 10, "#fff", [paintLayer([], { id, filters: blur })]));
      expect("refused" in layer && /layer\.id must start with a letter/.test(layer.refused.message)).toBe(true);
      const clip = render(paintScene(10, 10, "#fff", [paintClip(0, 0, 1, 1, [], { id })]));
      expect("refused" in clip && /clip\.id must start with a letter/.test(clip.refused.message)).toBe(true);
    }
    for (const id of ["a", "_", "glow", "fig-3.layer_2", "Z9"]) {
      const outcome = render(paintScene(10, 10, "#fff", [paintLayer([], { id, filters: blur }), paintLayer([], { filters: blur })]));
      if ("refused" in outcome) throw new Error(`refused ${id}: ${outcome.refused.message}`);
      expect(outcome.svg).toContain(`filter="url(#filter-${id})"`);
      // The anonymous layer gets a generated id that cannot equal the explicit one.
      expect(outcome.svg).toContain('filter="url(#filter-0)"');
    }
  });
});

describe("a corrupt scene never yields malformed output", () => {
  it(`holds for ${CASES} scenes with one field replaced or deleted`, () => {
    // A corrupt scene (wrong types, missing fields) is outside what the types
    // allow, so ANY thrown Error is an acceptable refusal here. What is not
    // acceptable is output a parser rejects, or a non-Error being thrown.
    const rng = new Rng(0xc0ffee);
    for (let index = 0; index < CASES; index++) {
      const outcome = render(corruptScene(rng));
      if ("refused" in outcome) {
        expect(outcome.refused instanceof Error).toBe(true);
        continue;
      }
      try {
        parseXml(outcome.svg);
      } catch (cause) {
        throw new Error(`seed 0xc0ffee case ${index}: ${(cause as Error).message}`);
      }
    }
  });
});

describe("caller strings round-trip exactly, or are refused by name", () => {
  it("text content, ids, fills, title and description come back unchanged", () => {
    const rng = new Rng(0x7e47);
    for (let index = 0; index < CASES; index++) {
      const value = xmlSafeString(rng);
      const scene = paintScene(100, 50, value, [
        paintRect(0, 0, 10, 10, { id: `r${value}`, fill: value }),
        paintText(5, 5, value, "svg:Inter@12", 12, value, { id: `t${value}` }),
      ]);
      const outcome = render(scene, { title: `T${value}`, description: `D${value}` });
      if ("refused" in outcome) throw new Error(`case ${index}: refused XML-safe ${JSON.stringify(value)}: ${outcome.refused.message}`);
      const all = [...elements(parseXml(outcome.svg))];
      const text = all.find((element) => element.name === "text")!;
      const rect = all.find((element) => element.name === "rect" && element.attributes.has("id"))!;
      expect(textOf(text)).toBe(value);
      expect(text.attributes.get("id")).toBe(`t${value}`);
      expect(text.attributes.get("fill")).toBe(value);
      expect(rect.attributes.get("id")).toBe(`r${value}`);
      expect(rect.attributes.get("fill")).toBe(value);
      expect(textOf(all.find((element) => element.name === "title")!)).toBe(`T${value}`);
      expect(textOf(all.find((element) => element.name === "desc")!)).toBe(`D${value}`);
      if (!["transparent", "none"].includes(value)) {
        const background = all.find((element) => element.name === "rect" && !element.attributes.has("id") && !element.attributes.has("x"))!;
        expect(background.attributes.get("fill")).toBe(value);
      }
    }
  });

  it("a string XML cannot carry is refused, naming the field and the character", () => {
    for (const bad of ["\u0000", "a\u001bb", "\ud800", "x\udfff", "\ufffe", "\uffff"]) {
      const text = render(paintScene(10, 10, "#fff", [paintText(0, 0, bad, "svg:Inter@12", 12, "#000")]));
      expect("refused" in text && isDeliberate(text.refused)).toBe(true);
      expect("refused" in text && /text\.text .*U\+/.test(text.refused.message)).toBe(true);
      const id = render(paintScene(10, 10, "#fff", [paintRect(0, 0, 1, 1, { id: bad })]));
      expect("refused" in id && /rect\.id .*U\+/.test(id.refused.message)).toBe(true);
    }
  });
});

describe("nesting is bounded", () => {
  function nested(depth: number, make: (child: PaintInstruction[]) => PaintInstruction): PaintScene {
    let node: PaintInstruction = paintRect(0, 0, 1, 1);
    for (let level = 0; level < depth; level++) node = make([node]);
    return paintScene(10, 10, "#fff", [node]);
  }

  it("renders a deep but reasonable tree", () => {
    const outcome = render(nested(200, (children) => paintGroup(children)));
    expect("svg" in outcome).toBe(true);
  });

  it("refuses a tree deeper than the limit with a typed error, not a stack overflow", () => {
    for (const make of [(c: PaintInstruction[]) => paintGroup(c), (c: PaintInstruction[]) => paintLayer(c)]) {
      const outcome = render(nested(100_000, make));
      expect("refused" in outcome && outcome.refused instanceof NestingTooDeepError).toBe(true);
    }
  });

  it("refuses a scene that contains itself", () => {
    const group = paintGroup([]);
    (group.children as PaintInstruction[]).push(group);
    const outcome = render(paintScene(10, 10, "#fff", [group]));
    expect("refused" in outcome && outcome.refused instanceof NestingTooDeepError).toBe(true);
  });
});

describe("definition ids are unique within one SVG", () => {
  const blur = [{ kind: "blur" as const, radius: 2 }];
  const ids = (svg: string, name: string): string[] =>
    [...elements(parseXml(svg))].filter((element) => element.name === name).map((element) => element.attributes.get("id")!);

  it("a gradient named like a generated id pushes the generated one to the next free number", () => {
    const stops = [{ offset: 0, color: "#000" }];
    const outcome = render(
      paintScene(10, 10, "#fff", [
        paintGradient("linear", stops, { id: "clip-0" }),
        paintGradient("linear", stops, { id: "filter-0" }),
        paintClip(0, 0, 5, 5, [paintRect(0, 0, 9, 9)]),
        paintLayer([], { filters: blur }),
      ]),
    );
    if ("refused" in outcome) throw outcome.refused;
    expect(ids(outcome.svg, "clipPath")).toEqual(["clip-1"]);
    expect(ids(outcome.svg, "filter")).toEqual(["filter-1"]);
    expect(outcome.svg).toContain('clip-path="url(#clip-1)"');
    expect(outcome.svg).toContain('filter="url(#filter-1)"');
  });

  it("an explicit id used by two definitions is refused by name", () => {
    const stops = [{ offset: 0, color: "#000" }];
    const cases: PaintInstruction[][] = [
      [paintClip(0, 0, 1, 1, [], { id: "host" }), paintClip(0, 0, 1, 1, [], { id: "host" })],
      [paintLayer([], { id: "x", filters: blur }), paintLayer([], { id: "x", filters: blur })],
      [paintLayer([], { id: "x", filters: blur }), paintGradient("linear", stops, { id: "filter-x" })],
      [paintGradient("radial", stops, { id: "g" }), paintGradient("linear", stops, { id: "g" })],
    ];
    for (const instructions of cases) {
      const outcome = render(paintScene(10, 10, "#fff", instructions));
      expect("refused" in outcome && /already uses/.test(outcome.refused.message)).toBe(true);
    }
    // A layer without filters writes no definition, so its id is not claimed.
    const fine = render(paintScene(10, 10, "#fff", [paintLayer([], { id: "x" }), paintLayer([], { id: "x", filters: blur })]));
    expect("svg" in fine).toBe(true);
  });

  it("a gradient id that could break out of url(...) is refused", () => {
    const outcome = render(paintScene(10, 10, "#fff", [paintGradient("linear", [], { id: "g) url(https://example.com/x#y" })]));
    expect("refused" in outcome && /gradient\.id must start with a letter/.test(outcome.refused.message)).toBe(true);
  });

  it("the id register is reset between renders on one VM", () => {
    const scene = paintScene(10, 10, "#fff", [paintClip(0, 0, 1, 1, [], { id: "host" })]);
    expect("svg" in render(scene)).toBe(true);
    expect("svg" in render(scene)).toBe(true);
  });
});

describe("an instruction's own size counts against the render budget", () => {
  function sharedGroups(leaf: PaintInstruction, k: number): PaintInstruction {
    let node = leaf;
    for (let level = 0; level < k; level++) node = paintGroup([node, node]);
    return node;
  }

  it("a path of 1000 shared commands under 19 shared groups is refused, not rendered to gigabytes", () => {
    const command = { kind: "line_to" as const, x: 1, y: 1 };
    const path = paintPath(new Array(1000).fill(command));
    const started = Date.now();
    const outcome = render(paintScene(10, 10, "#fff", [sharedGroups(path, 19)]));
    expect("refused" in outcome && outcome.refused instanceof SceneTooLargeError).toBe(true);
    expect(Date.now() - started).toBeLessThan(10_000);
  });

  it("a 100 KB text run under 12 shared groups is refused", () => {
    const text = paintText(0, 0, "x".repeat(100_000), "svg:Inter@12", 12, "#000");
    const outcome = render(paintScene(10, 10, "#fff", [sharedGroups(text, 12)]));
    expect("refused" in outcome && outcome.refused instanceof SceneTooLargeError).toBe(true);
  });

  it("the same instructions without the sharing render normally", () => {
    const command = { kind: "line_to" as const, x: 1, y: 1 };
    const outcome = render(paintScene(10, 10, "#fff", [paintPath(new Array(1000).fill(command)), paintText(0, 0, "x".repeat(100_000), "svg:Inter@12", 12, "#000")]));
    expect("svg" in outcome).toBe(true);
  });
});
