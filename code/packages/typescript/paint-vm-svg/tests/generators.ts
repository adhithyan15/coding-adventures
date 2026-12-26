/**
 * Seeded generators for the property and fuzz tests.
 *
 * Every run of the suite draws the same inputs, so a failure names a seed and
 * an index that reproduce it exactly. `Math.random` is never used: a test
 * that fails one run in a thousand and cannot be replayed teaches nothing.
 *
 * Two tiers of scene come out of here, matching the two kinds of caller:
 *
 * - TYPED scenes have the shape the TypeScript types promise and hostile
 *   VALUES: NaN and infinite numbers, strings full of markup, quotes, control
 *   characters and lone surrogates, unknown enum strings. A TypeScript caller
 *   can build every one of them without a cast.
 * - CORRUPT scenes are typed scenes with one field replaced by a value of the
 *   wrong type, or deleted, the way a scene deserialized from untrusted JSON
 *   without a schema could arrive.
 */

import type { PaintInstruction, PaintScene, PathCommand } from "@coding-adventures/paint-instructions";

/** xorshift32: small, fast, and identical on every platform. */
export class Rng {
  private state: number;

  constructor(seed: number) {
    this.state = seed >>> 0 || 0x9e3779b9;
  }

  next(): number {
    let x = this.state;
    x ^= x << 13;
    x >>>= 0;
    x ^= x >>> 17;
    x ^= x << 5;
    this.state = x >>> 0;
    return this.state;
  }

  /** An integer in [0, bound). */
  below(bound: number): number {
    return this.next() % bound;
  }

  pick<T>(items: readonly T[]): T {
    return items[this.below(items.length)]!;
  }

  chance(percent: number): boolean {
    return this.below(100) < percent;
  }
}

/**
 * Pieces a hostile string is built from. Each is here for a reason:
 *
 * | piece                        | why                                            |
 * |------------------------------|------------------------------------------------|
 * | `<`, `>`, `&`, `"`, `'`      | the characters XML gives meaning to            |
 * | `]]>`                        | forbidden in character data even unescaped `>` |
 * | `\t`, `\n`, `\r`, `\r\n`     | legal, but normalized away unless escaped       |
 * | `\u0000`, `\u001b`, `\u007f` | C0 / DEL: illegal (NUL, ESC) or merely odd       |
 * | `\ud800`, `\udfff`           | lone surrogates: not characters at all         |
 * | `\ufffe`, `\uffff`           | noncharacters XML 1.0 excludes                 |
 * | `𝄞`, `தமிழ்`, `中文`, `ب`     | astral, combining, wide and right-to-left text   |
 * | `&amp;`, `&#0;`, `&#x41;`    | text that already looks like a reference        |
 * | `" onload="x`, `</text><script>` | classic attribute and element breakouts     |
 */
export const STRING_PIECES: readonly string[] = [
  "plain",
  " ",
  "<",
  ">",
  "&",
  '"',
  "'",
  "]]>",
  "\t",
  "\n",
  "\r",
  "\r\n",
  "\u0000",
  "\u0008",
  "\u001b[2K",
  "\u007f",
  "\u0085",
  "\ud800",
  "\udfff",
  "\ufffe",
  "\uffff",
  "\ud834\udd1e",
  "தமிழ்",
  "中文",
  "ب",
  "&amp;",
  "&#0;",
  "&#x41;",
  '" onload="alert(1)',
  "</text><script>alert(1)</script>",
  "url(#x)",
  "\u2028",
];

export function hostileString(rng: Rng, maxPieces = 6): string {
  let out = "";
  const count = rng.below(maxPieces + 1);
  for (let i = 0; i < count; i++) out += rng.pick(STRING_PIECES);
  return out;
}

/** A string made only of characters XML can carry. */
export function xmlSafeString(rng: Rng, maxPieces = 6): string {
  // eslint-disable-next-line no-control-regex
  const illegal = /[\u0000-\u0008\u000b\u000c\u000e-\u001f\ufffe\uffff]|[\ud800-\udbff](?![\udc00-\udfff])|(?<![\ud800-\udbff])[\udc00-\udfff]/;
  for (;;) {
    const candidate = hostileString(rng, maxPieces);
    if (!illegal.test(candidate)) return candidate;
  }
}

/**
 * A caller-supplied string for a typed scene: usually one XML can carry, so
 * most scenes render and the well-formedness property has output to judge,
 * and about one time in eight one that must be refused.
 */
export function value(rng: Rng, maxPieces = 6): string {
  return rng.chance(88) ? xmlSafeString(rng, maxPieces) : hostileString(rng, maxPieces);
}

export const NUMBERS: readonly number[] = [
  0,
  -0,
  1,
  -1,
  0.5,
  1e-7,
  123456.789,
  1e21,
  -1e21,
  Number.MAX_VALUE,
  Number.MIN_VALUE,
  Number.MAX_SAFE_INTEGER,
  Number.NaN,
  Number.POSITIVE_INFINITY,
  Number.NEGATIVE_INFINITY,
];

/** Mostly ordinary numbers, sometimes a hostile one. */
export function number(rng: Rng): number {
  return rng.chance(70) ? rng.below(2000) / 4 - 100 : rng.pick(NUMBERS);
}

const PATH_KINDS = ["move_to", "line_to", "quad_to", "cubic_to", "arc_to", "close"] as const;

function pathCommand(rng: Rng): PathCommand {
  const kind = rng.pick(PATH_KINDS);
  switch (kind) {
    case "move_to":
    case "line_to":
      return { kind, x: number(rng), y: number(rng) };
    case "quad_to":
      return { kind, cx: number(rng), cy: number(rng), x: number(rng), y: number(rng) };
    case "cubic_to":
      return { kind, cx1: number(rng), cy1: number(rng), cx2: number(rng), cy2: number(rng), x: number(rng), y: number(rng) };
    case "arc_to":
      return { kind, rx: number(rng), ry: number(rng), x_rotation: number(rng), large_arc: rng.chance(50), sweep: rng.chance(50), x: number(rng), y: number(rng) };
    default:
      return { kind: "close" };
  }
}

function commands(rng: Rng): PathCommand[] {
  return Array.from({ length: rng.below(6) }, () => pathCommand(rng));
}

/** A string that is sometimes from the instruction's own vocabulary. */
function choice(rng: Rng, valid: readonly string[]): string {
  return rng.chance(60) ? rng.pick(valid) : hostileString(rng, 3);
}

function optional<T>(rng: Rng, make: () => T): T | undefined {
  return rng.chance(50) ? make() : undefined;
}

/** Drop every key whose value is `undefined`, the way JSON would. */
function compact<T extends object>(value: T): T {
  return Object.fromEntries(Object.entries(value).filter(([, v]) => v !== undefined)) as T;
}

const FILTER_KINDS = ["blur", "drop_shadow", "color_matrix", "brightness", "contrast", "saturate", "hue_rotate", "invert", "opacity"] as const;

/**
 * One typed instruction. `depth` bounds the tree so a generated scene stays
 * small; the nesting-limit test builds its deep trees by hand.
 */
export function instruction(rng: Rng, depth: number): PaintInstruction {
  const leafKinds = ["rect", "ellipse", "path", "glyph_run", "text", "line", "gradient", "image"] as const;
  const containerKinds = ["group", "layer", "clip"] as const;
  const kind = depth > 0 && rng.chance(25) ? rng.pick(containerKinds) : rng.pick(leafKinds);
  const id = optional(rng, () => value(rng, 3));
  const children = (): PaintInstruction[] => Array.from({ length: rng.below(4) }, () => instruction(rng, depth - 1));
  const transform = (): [number, number, number, number, number, number] => [number(rng), number(rng), number(rng), number(rng), number(rng), number(rng)];
  switch (kind) {
    case "rect":
      return compact({ kind, id, x: number(rng), y: number(rng), width: number(rng), height: number(rng), fill: optional(rng, () => value(rng)), stroke: optional(rng, () => value(rng)), stroke_width: optional(rng, () => number(rng)), corner_radius: optional(rng, () => number(rng)), opacity: optional(rng, () => number(rng)) });
    case "ellipse":
      return compact({ kind, id, cx: number(rng), cy: number(rng), rx: number(rng), ry: number(rng), fill: optional(rng, () => value(rng)), stroke: optional(rng, () => value(rng)) });
    case "path":
      return compact({ kind, id, commands: commands(rng), fill: optional(rng, () => value(rng)), fill_rule: optional(rng, () => choice(rng, ["nonzero", "evenodd"])) as never, stroke_cap: optional(rng, () => choice(rng, ["butt", "round", "square"])) as never, stroke_join: optional(rng, () => choice(rng, ["miter", "round", "bevel"])) as never });
    case "glyph_run":
      return compact({ kind, id, glyphs: Array.from({ length: rng.below(4) }, () => ({ glyph_id: rng.chance(70) ? rng.below(0x110000) : rng.pick([...NUMBERS, 0xd800, 0xfffe, 1, 0x1f]), x: number(rng), y: number(rng) })), font_ref: value(rng, 2), font_size: number(rng), fill: optional(rng, () => value(rng)) });
    case "text":
      return compact({ kind, id, x: number(rng), y: number(rng), text: value(rng), font_ref: rng.chance(60) ? `${rng.pick(["svg:", "canvas:", ""])}${value(rng, 2)}@${number(rng)}:${choice(rng, ["400", "700", "1000"])}:${choice(rng, ["italic", "oblique"])}` : value(rng, 3), font_size: number(rng), fill: value(rng), text_align: optional(rng, () => choice(rng, ["start", "center", "end"])) as never });
    case "line":
      return compact({ kind, id, x1: number(rng), y1: number(rng), x2: number(rng), y2: number(rng), stroke: value(rng), stroke_width: optional(rng, () => number(rng)), stroke_cap: optional(rng, () => choice(rng, ["butt", "round", "square"])) as never });
    case "gradient":
      return compact({ kind, id, gradient_kind: rng.pick(["linear", "radial"] as const), stops: Array.from({ length: rng.below(4) }, () => ({ offset: number(rng), color: value(rng) })), x1: optional(rng, () => number(rng)), y1: optional(rng, () => number(rng)), x2: optional(rng, () => number(rng)), y2: optional(rng, () => number(rng)), cx: optional(rng, () => number(rng)), cy: optional(rng, () => number(rng)), r: optional(rng, () => number(rng)) });
    case "image":
      return compact({ kind, id, x: number(rng), y: number(rng), width: number(rng), height: number(rng), src: rng.chance(80) ? choice(rng, ["https://example.com/a.png", "data:image/png;base64,AAAA", "javascript:alert(1)", " \u0000data:x", "HTTPS://x"]) : { width: 1, height: 1, data: new Uint8ClampedArray(4) } as never, opacity: optional(rng, () => number(rng)) });
    case "group":
      return compact({ kind, id, children: children(), transform: optional(rng, transform), opacity: optional(rng, () => number(rng)) });
    case "layer":
      return compact({ kind, id, children: children(), transform: optional(rng, transform), opacity: optional(rng, () => number(rng)), blend_mode: optional(rng, () => choice(rng, ["normal", "multiply", "color_dodge", "luminosity"])) as never, filters: optional(rng, () => Array.from({ length: rng.below(4) }, () => filter(rng))) });
    default:
      return compact({ kind: "clip", id, x: number(rng), y: number(rng), width: number(rng), height: number(rng), path: optional(rng, () => commands(rng)), children: children() });
  }
}

function filter(rng: Rng): NonNullable<Extract<PaintInstruction, { kind: "layer" }>["filters"]>[number] {
  const kind = rng.pick(FILTER_KINDS);
  switch (kind) {
    case "blur":
      return { kind, radius: number(rng) };
    case "drop_shadow":
      return { kind, dx: number(rng), dy: number(rng), blur: number(rng), color: value(rng) };
    case "color_matrix":
      return { kind, matrix: Array.from({ length: rng.below(21) }, () => number(rng)) };
    case "hue_rotate":
      return { kind, angle: number(rng) };
    default:
      return { kind, amount: number(rng) };
  }
}

export function typedScene(rng: Rng): PaintScene {
  return compact({
    width: rng.chance(90) ? Math.abs(number(rng)) : number(rng),
    height: rng.chance(90) ? Math.abs(number(rng)) : number(rng),
    background: rng.chance(30) ? rng.pick(["transparent", "none", "#ffffff"]) : value(rng),
    instructions: Array.from({ length: rng.below(6) }, () => instruction(rng, 3)),
    id: optional(rng, () => value(rng, 2)),
  });
}

/** Values of every JSON type, for replacing a field with the wrong one. */
const WRONG: readonly unknown[] = [null, true, 0, -1, "", "x", "<a>", [], [1, "x"], {}, { kind: "rect" }, Number.NaN];

/**
 * A typed scene with one field somewhere inside it replaced or deleted.
 *
 * The walk picks a random object in the tree, then a random key of it, so
 * nested fields (a glyph's `x`, a stop's `color`, a child's `kind`) are hit as
 * often as top-level ones.
 */
export function corruptScene(rng: Rng): PaintScene {
  const scene = structuredClone(typedScene(rng)) as unknown as Record<string, unknown>;
  const objects: Record<string, unknown>[] = [];
  const walk = (value: unknown): void => {
    if (value === null || typeof value !== "object" || ArrayBuffer.isView(value)) return;
    if (!Array.isArray(value)) objects.push(value as Record<string, unknown>);
    for (const child of Object.values(value)) walk(child);
  };
  walk(scene);
  const target = rng.pick(objects);
  const keys = Object.keys(target);
  if (keys.length > 0) {
    const key = rng.pick(keys);
    if (rng.chance(25)) delete target[key];
    else target[key] = rng.pick(WRONG);
  }
  return scene as unknown as PaintScene;
}
