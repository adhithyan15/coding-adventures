/**
 * Property tests for the builders (REPO01 1b).
 *
 * The builders are thin, so the properties are about the one thing they
 * decide: how a builder's own arguments combine with its options.
 *
 *   1. A builder's `kind` and positional fields always win. Options that
 *      try to replace them -- possible at runtime even though the types
 *      forbid it, for an options object parsed from JSON -- are ignored.
 *   2. Every other option is kept, unchanged.
 *   3. Key order is exactly what `{ ...own, ...options }` produced before
 *      the fix, so a scene serializes to the same JSON as it always did.
 */

import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import {
  paintClip,
  paintEllipse,
  paintGradient,
  paintGroup,
  paintImage,
  paintLayer,
  paintLine,
  paintPath,
  paintRect,
  paintScene,
  paintText,
} from "../src/index.js";

type Built = Record<string, unknown>;

/** Each builder with its positional arguments, as (name, own fields, call). */
const BUILDERS: readonly [string, Built, (options: Built) => Built][] = [
  ["scene", { width: 10, height: 20, background: "#fff", instructions: [] }, (o) => paintScene(10, 20, "#fff", [], o as never) as unknown as Built],
  ["rect", { kind: "rect", x: 1, y: 2, width: 3, height: 4 }, (o) => paintRect(1, 2, 3, 4, o as never) as unknown as Built],
  ["ellipse", { kind: "ellipse", cx: 1, cy: 2, rx: 3, ry: 4 }, (o) => paintEllipse(1, 2, 3, 4, o as never) as unknown as Built],
  ["path", { kind: "path", commands: [] }, (o) => paintPath([], o as never) as unknown as Built],
  ["line", { kind: "line", x1: 1, y1: 2, x2: 3, y2: 4, stroke: "#000" }, (o) => paintLine(1, 2, 3, 4, "#000", o as never) as unknown as Built],
  ["group", { kind: "group", children: [] }, (o) => paintGroup([], o as never) as unknown as Built],
  ["layer", { kind: "layer", children: [] }, (o) => paintLayer([], o as never) as unknown as Built],
  ["clip", { kind: "clip", x: 1, y: 2, width: 3, height: 4, children: [] }, (o) => paintClip(1, 2, 3, 4, [], o as never) as unknown as Built],
  ["gradient", { kind: "gradient", gradient_kind: "linear", stops: [] }, (o) => paintGradient("linear", [], o as never) as unknown as Built],
  ["image", { kind: "image", x: 1, y: 2, width: 3, height: 4, src: "https://example.com/a.png" }, (o) => paintImage(1, 2, 3, 4, "https://example.com/a.png", o as never) as unknown as Built],
  ["text", { kind: "text", x: 1, y: 2, text: "t", font_ref: "svg:Inter@12", font_size: 12, fill: "#000" }, (o) => paintText(1, 2, "t", "svg:Inter@12", 12, "#000", o as never) as unknown as Built],
];

describe("a builder's own fields cannot be overridden by its options", () => {
  for (const [name, own, build] of BUILDERS) {
    it(`${name}: every own field wins over a conflicting option; other options are kept`, () => {
      const hostile: Built = { id: "kept", metadata: { a: 1 } };
      for (const key of Object.keys(own)) hostile[key] = key === "kind" ? "text" : "OVERRIDDEN";
      const built = build(hostile);
      for (const [key, value] of Object.entries(own)) expect(built[key]).toEqual(value);
      expect(built.id).toBe("kept");
      expect(built.metadata).toEqual({ a: 1 });
    });

    it(`${name}: key order is what it always was, so JSON is unchanged`, () => {
      const options: Built = { id: "x", opacity: 0.5 };
      expect(JSON.stringify(build(options))).toBe(JSON.stringify({ ...own, ...options }));
      expect(JSON.stringify(build(undefined as unknown as Built))).toBe(JSON.stringify(own));
    });
  }
});
