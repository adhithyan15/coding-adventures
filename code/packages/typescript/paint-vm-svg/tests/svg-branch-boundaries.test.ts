import { expect, it } from "@coding-adventures/test-bootstrap";
import {
  paintClip,
  paintGradient,
  paintLine,
  paintPath,
  paintScene,
  paintText,
  type PaintLine,
} from "@coding-adventures/paint-instructions";
import { renderToSvgString } from "../src/index.js";

it("renders a rounded quadratic path and the alternate arc flags", () => {
  const svg = renderToSvgString(paintScene(32, 32, "transparent", [
    paintPath([
      { kind: "move_to", x: 0, y: 0 },
      { kind: "quad_to", cx: 1.234567, cy: 2, x: 3, y: 4 },
      { kind: "arc_to", rx: 5, ry: 6, x_rotation: 10, large_arc: true, sweep: false, x: 20, y: 24 },
    ]),
  ]));

  expect(svg).toContain('d="M 0 0 Q 1.2346 2 3 4 A 5 6 10 1 0 20 24"');
});

it("uses the font family without a size suffix and falls back for an empty family", () => {
  const named = renderToSvgString(paintScene(32, 32, "transparent", [
    paintText(1, 2, "named", "svg:Inter", 14, "#000"),
  ]));
  const empty = renderToSvgString(paintScene(32, 32, "transparent", [
    paintText(1, 2, "empty", "svg:@14", 14, "#000"),
  ]));

  expect(named).toContain('font-family="Inter"');
  expect(empty).toContain('font-family="sans-serif"');
});

it("defaults line width and emits only supported line caps", () => {
  const rounded = paintLine(1, 2, 3, 4, "#000", { stroke_cap: "round" });
  const unsupported = { ...rounded, stroke_cap: "unsupported" } as unknown as PaintLine;
  const validSvg = renderToSvgString(paintScene(32, 32, "transparent", [rounded]));
  const invalidSvg = renderToSvgString(paintScene(32, 32, "transparent", [unsupported]));

  expect(validSvg).toContain('stroke-width="1" stroke-linecap="round"');
  expect(invalidSvg).toContain('stroke-width="1" fill="none"');
  expect(invalidSvg).not.toContain("stroke-linecap");
});

it("reuses the explicit clip id for the definition and its group", () => {
  const svg = renderToSvgString(paintScene(32, 32, "transparent", [
    paintClip(0, 0, 16, 16, [], { id: "figure" }),
  ]));

  expect(svg).toContain('<clipPath id="clip-figure">');
  expect(svg).toContain('<g clip-path="url(#clip-figure)">');
});

it("uses zero for coordinates omitted from linear and radial gradients", () => {
  const stops = [{ offset: 0, color: "#000" }];
  const svg = renderToSvgString(paintScene(32, 32, "transparent", [
    paintGradient("linear", stops, { id: "linear-defaults" }),
    paintGradient("radial", stops, { id: "radial-defaults" }),
  ]));

  expect(svg).toContain('<linearGradient id="linear-defaults" x1="0" y1="0" x2="0" y2="0"');
  expect(svg).toContain('<radialGradient id="radial-defaults" cx="0" cy="0" r="0"');
});
