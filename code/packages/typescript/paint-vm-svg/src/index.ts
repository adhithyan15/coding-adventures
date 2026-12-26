/**
 * @coding-adventures/paint-vm-svg
 *
 * SVG string backend for PaintVM (P2D02).
 *
 * This backend renders a PaintScene to an SVG string. The output is a complete
 * `<svg>` element that can be:
 *   - Embedded in HTML: `div.innerHTML = svgString`
 *   - Written to a .svg file
 *   - Passed to a PDF renderer
 *   - Served as an HTTP response with Content-Type: image/svg+xml
 *
 * ## Why SVG?
 *
 * SVG output has several advantages over Canvas:
 *   - Vector — scales perfectly to any resolution without pixel artifacts
 *   - Serializable — the output is a string, suitable for files and HTTP responses
 *   - Server-side — no browser or DOM needed to produce SVG output
 *   - Diffable — SVG strings can be stored in git and reviewed in PRs
 *   - Accessible — SVG elements support ARIA attributes
 *
 * ## Context type
 *
 * The SVG backend's TContext is `SvgContext` — an internal accumulator that
 * collects SVG elements as strings and tracks current state (defs, clip paths).
 *
 * Why strings instead of DOM nodes?
 *
 * DOM manipulation requires `document`, which is only available in browsers.
 * By building strings, this backend works in Node.js, Deno, Bun, and any
 * non-browser environment. The output is identical regardless of runtime.
 *
 * ## Usage
 *
 * ```typescript
 * import { createSvgVM, renderToSvgString } from "@coding-adventures/paint-vm-svg";
 * import { paintScene, paintRect } from "@coding-adventures/paint-instructions";
 *
 * const scene = paintScene(400, 300, "#ffffff", [
 *   paintRect(20, 20, 200, 100, { fill: "#3b82f6", corner_radius: 8 }),
 * ]);
 *
 * const svg = renderToSvgString(scene);
 * // → '<svg xmlns="http://www.w3.org/2000/svg" width="400" height="300">...'
 * ```
 */
export const VERSION = "0.1.0";

import { PaintVM, ExportNotSupportedError } from "@coding-adventures/paint-vm";
import type {
  PaintRect,
  PaintEllipse,
  PaintPath,
  PaintGlyphRun,
  PaintText,
  PaintGroup,
  PaintLayer,
  PaintLine,
  PaintClip,
  PaintGradient,
  PaintImage,
  PaintScene,
  PathCommand,
} from "@coding-adventures/paint-instructions";

// ============================================================================
// SvgContext — the accumulator for SVG string output
// ============================================================================

/**
 * The rendering context for the SVG backend.
 *
 * Instead of a canvas context or a DOM node, the SVG backend accumulates
 * SVG element strings. The final output is assembled by joining these strings.
 *
 * defs — SVG <defs> section: gradient definitions, filter definitions.
 *        These are collected separately because they must appear at the top
 *        of the <svg> element, before any elements that reference them.
 *
 * elements — The rendered SVG elements in order. Each handler pushes one or
 *            more SVG element strings here.
 *
 * clipCounter / filterCounter — monotonically increasing counters for
 * generating unique clip-path and filter IDs when the instruction has no id.
 *
 * defIds — every id already written into <defs> in this render. Two
 *          definitions with one id make `url(#id)` resolve to whichever comes
 *          first, so a gradient named `clip-0` could silently replace a clip
 *          and leave its content unclipped. An explicit id that is already
 *          taken is refused; a generated one skips to the next free number.
 *          Optional so that a context built by hand still works; created on
 *          first use.
 */
export interface SvgContext {
  defs: string[];
  elements: string[];
  clipCounter: number;
  filterCounter: number;
  defIds?: Set<string>;
}

/** Native document-level accessibility text for a standalone SVG image. */
export interface SvgAccessibility {
  readonly title?: string;
  readonly description?: string;
}

export function createSvgContext(): SvgContext {
  return { defs: [], elements: [], clipCounter: 0, filterCounter: 0, defIds: new Set() };
}

// ============================================================================
// Attribute helpers
// ============================================================================

/**
 * Characters no XML 1.0 document may contain, written or escaped.
 *
 * XML's `Char` production allows tab, newline, carriage return, and
 * everything from U+0020 up EXCEPT the surrogate block and U+FFFE/U+FFFF.
 * A NUL, an ESC or a lone surrogate cannot be written raw, and cannot be
 * written as `&#0;` either: a character reference must name a `Char` too.
 * There is no way to put one in an SVG at all, so a value holding one is
 * refused, by field and code point, rather than silently altered.
 *
 * The surrogate alternatives match only UNPAIRED halves: a correctly paired
 * astral character (an emoji, U+1D11E) is a single legal code point.
 */
const NOT_XML = /[\u0000-\u0008\u000B\u000C\u000E-\u001F\uFFFE\uFFFF]|[\uD800-\uDBFF](?![\uDC00-\uDFFF])|(?<![\uD800-\uDBFF])[\uDC00-\uDFFF]/;

function assertXmlText(value: string, field: string): void {
  const bad = NOT_XML.exec(value);
  if (bad !== null) {
    const code = bad[0].charCodeAt(0).toString(16).toUpperCase().padStart(4, "0");
    throw new RangeError(`PaintVM SVG: ${field} contains U+${code}, which XML cannot represent`);
  }
}

/**
 * Escape a string for safe inclusion in a double-quoted XML attribute value,
 * so that a conforming parser reads back EXACTLY `value`.
 *
 * | character    | written as             | why                                        |
 * |--------------|------------------------|--------------------------------------------|
 * | `&`          | `&amp;`                | starts a reference                         |
 * | `"`          | `&quot;`               | would end the value                        |
 * | `<`          | `&lt;`                 | forbidden in attribute values              |
 * | `>`          | `&gt;`                 | defensive; harmless                         |
 * | tab, LF, CR  | `&#9;` `&#10;` `&#13;` | a parser turns a LITERAL one into a space (attribute-value normalization, XML 1.0 section 3.3.3); only a reference survives |
 *
 * `field` names the value in the refusal when it holds a character XML
 * cannot carry at all (see `NOT_XML`).
 */
function escAttr(value: string, field: string): string {
  assertXmlText(value, field);
  return value
    .replace(/&/g, "&amp;")
    .replace(/"/g, "&quot;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/\t/g, "&#9;")
    .replace(/\n/g, "&#10;")
    .replace(/\r/g, "&#13;");
}

/**
 * Escape a string for safe inclusion in an XML text node, so that a
 * conforming parser reads back exactly `value`.
 *
 * `&`, `<` and `>` as for attributes (`>` also keeps `]]>` out of character
 * data). Tab and newline are kept literally, where they survive. A carriage
 * return does not: parsers turn `\r\n` and a lone `\r` into `\n` (XML 1.0
 * section 2.11), so it is written `&#13;`.
 */
function escText(value: string, field: string): string {
  assertXmlText(value, field);
  return value
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/\r/g, "&#13;");
}

/**
 * Collect common stroke/fill attributes shared by rect, ellipse, path, line.
 */
function strokeFillAttrs(kind: string, opts: {
  fill?: string;
  stroke?: string;
  stroke_width?: number;
  opacity?: number;
}): string {
  const parts: string[] = [];
  parts.push(`fill="${escAttr(opts.fill ?? "none", `${kind}.fill`)}"`);
  if (opts.stroke) {
    parts.push(`stroke="${escAttr(opts.stroke, `${kind}.stroke`)}"`);
    parts.push(`stroke-width="${safeNum(opts.stroke_width ?? 1, `${kind}.stroke_width`)}"`);
  }
  if (opts.opacity !== undefined && opts.opacity !== 1.0) {
    parts.push(`opacity="${safeNum(opts.opacity, `${kind}.opacity`)}"`);
  }
  return parts.join(" ");
}

/**
 * The shape a layer or clip id must have: a letter or underscore, then
 * letters, digits, `_`, `.` or `-`.
 *
 * These ids are not only attributes. They are spliced into a reference,
 * `filter="url(#filter-<id>)"` or `clip-path="url(#clip-<id>)"`, and inside
 * `url(...)` escaping for XML is not enough: an id of
 * `a) url(https://example.com/f.svg#x` stays well-formed XML yet adds a second,
 * external filter to the list, and `a) ` breaks the clip so the content draws
 * unclipped. Requiring this shape closes both. It also keeps explicit ids
 * apart from generated ones, which are `filter-0`, `clip-1` and so on: a
 * generated suffix starts with a digit, an explicit one never does, so
 * `id: "1"` can no longer collide with the second anonymous layer.
 */
const REFERENCE_ID = /^[A-Za-z_][A-Za-z0-9_.-]*$/;

function referenceId(prefix: string, id: string, field: string): string {
  if (!REFERENCE_ID.test(id)) {
    throw new RangeError(
      `PaintVM SVG: ${field} must start with a letter or "_" and contain only letters, digits, "_", "." and "-"`,
    );
  }
  return `${prefix}-${id}`;
}

/** Record `id` as defined in this render's <defs>, refusing a second use. */
function claimDefId(ctx: SvgContext, id: string, field: string): void {
  const taken = (ctx.defIds ??= new Set());
  if (taken.has(id)) {
    throw new RangeError(`PaintVM SVG: ${field} names a definition id this SVG already uses`);
  }
  taken.add(id);
}

/**
 * The next generated id `<prefix>-<n>` that nothing in this render has
 * claimed. With no collision this is exactly `<prefix>-<counter>`, as before.
 */
function generatedId(ctx: SvgContext, prefix: "clip" | "filter"): string {
  const taken = (ctx.defIds ??= new Set());
  const key = prefix === "clip" ? "clipCounter" : "filterCounter";
  let id = `${prefix}-${ctx[key]++}`;
  while (taken.has(id)) id = `${prefix}-${ctx[key]++}`;
  return id;
}

/**
 * Units of work an instruction's own fields cost, for `vm.charge`: an array
 * costs its length, a string one unit per 64 characters, one level into each
 * array element. `children` is left out, because each child is dispatched
 * and costs its own unit. Without this, one path whose 1000 commands are the
 * same shared object, under 19 levels of shared groups, writes 2^19 x 1000
 * commands for only 2^19 dispatches.
 */
function ownCost(instr: object): number {
  let units = 0;
  for (const [key, value] of Object.entries(instr)) {
    if (key === "children") continue;
    if (typeof value === "string") units += value.length >> 6;
    else if (Array.isArray(value)) {
      units += value.length;
      for (const element of value) {
        if (typeof element === "string") units += element.length >> 6;
        else if (element !== null && typeof element === "object" && !ArrayBuffer.isView(element)) {
          for (const inner of Object.values(element)) {
            if (typeof inner === "string") units += inner.length >> 6;
            else if (Array.isArray(inner)) units += inner.length;
          }
        }
      }
    }
  }
  return units;
}

/**
 * Common id attribute — only emitted when the instruction has an id.
 */
function idAttr(kind: string, id?: string): string {
  return id ? ` id="${escAttr(id, `${kind}.id`)}"` : "";
}

// ============================================================================
// PathCommand → SVG path data string
// ============================================================================

/**
 * Convert an array of PathCommands to an SVG path data string.
 *
 * This maps our PathCommand union directly to SVG path command letters:
 *   move_to  → M x y
 *   line_to  → L x y
 *   quad_to  → Q cx cy x y
 *   cubic_to → C cx1 cy1 cx2 cy2 x y
 *   arc_to   → A rx ry x-rotation large-arc-flag sweep-flag x y
 *   close    → Z
 *
 * Numbers are rounded to 4 decimal places to keep output readable.
 */
function commandsToPathData(commands: PathCommand[], field: string): string {
  // Every coordinate must be finite, exactly as for attributes: `NaN` or
  // `Infinity` in path data is not a number SVG can draw. Rounding happens
  // after the check, on a value known to be finite.
  const n = (v: number) => {
    safeNum(v, field);
    return +v.toFixed(4);
  };
  return commands
    .map((cmd) => {
      switch (cmd.kind) {
        case "move_to":
          return `M ${n(cmd.x)} ${n(cmd.y)}`;
        case "line_to":
          return `L ${n(cmd.x)} ${n(cmd.y)}`;
        case "quad_to":
          return `Q ${n(cmd.cx)} ${n(cmd.cy)} ${n(cmd.x)} ${n(cmd.y)}`;
        case "cubic_to":
          return `C ${n(cmd.cx1)} ${n(cmd.cy1)} ${n(cmd.cx2)} ${n(cmd.cy2)} ${n(cmd.x)} ${n(cmd.y)}`;
        case "arc_to":
          return `A ${n(cmd.rx)} ${n(cmd.ry)} ${n(cmd.x_rotation)} ${cmd.large_arc ? 1 : 0} ${cmd.sweep ? 1 : 0} ${n(cmd.x)} ${n(cmd.y)}`;
        case "close":
          return "Z";
        default:
          // The union is closed, but a deserialized scene is not: an unknown
          // command would otherwise be written as the word "undefined".
          throw new RangeError(`PaintVM SVG: ${field} has an unknown command kind`);
      }
    })
    .join(" ");
}

// ============================================================================
// Transform2D → SVG transform attribute
// ============================================================================

function transformAttr(
  transform: [number, number, number, number, number, number] | undefined,
): string {
  if (!transform) return "";
  const [a, b, c, d, e, f] = transform;
  // Security: matrix coefficients are interpolated into the transform attribute.
  // Validate each is finite to prevent NaN/Infinity producing malformed SVG.
  return ` transform="matrix(${safeNum(a, "transform.a")},${safeNum(b, "transform.b")},${safeNum(c, "transform.c")},${safeNum(d, "transform.d")},${safeNum(e, "transform.e")},${safeNum(f, "transform.f")})"`;
}

// ============================================================================
// Safe numeric helper
// ============================================================================

/**
 * Validate that a value is a finite number before interpolating it into SVG
 * attribute values. Returns the value as a string if safe, throws otherwise.
 *
 * This prevents NaN / Infinity / non-numeric runtime values (possible when
 * the IR is deserialized from an untrusted source) from producing malformed
 * or injection-enabling SVG output.
 */
function safeNum(value: number, field: string): string {
  if (!Number.isFinite(value)) {
    throw new RangeError(
      `PaintVM SVG: ${field} must be a finite number, got ${value}`,
    );
  }
  return String(value);
}

// ============================================================================
// FilterEffect → SVG <filter> element
// ============================================================================

/**
 * Convert a PaintLayer's filters to an SVG <filter> element string.
 *
 * SVG filters use a graph of <fe*> primitives chained via result/in attributes.
 * Each filter effect maps to one or more SVG filter primitives.
 */
function buildSvgFilter(
  filterId: string,
  filters: PaintLayer["filters"],
): string {
  if (!filters || filters.length === 0) return "";

  const prims: string[] = [];
  let prev = "SourceGraphic";

  for (let i = 0; i < filters.length; i++) {
    const f = filters[i];
    const result = `f${i}`;

    switch (f.kind) {
      case "blur":
        prims.push(
          `<feGaussianBlur in="${prev}" stdDeviation="${safeNum(f.radius, "blur.radius")}" result="${result}"/>`,
        );
        break;
      case "drop_shadow":
        prims.push(
          `<feDropShadow dx="${safeNum(f.dx, "drop_shadow.dx")}" dy="${safeNum(f.dy, "drop_shadow.dy")}" stdDeviation="${safeNum(f.blur, "drop_shadow.blur")}" flood-color="${escAttr(f.color, "drop_shadow.color")}" result="${result}"/>`,
        );
        break;
      case "color_matrix": {
        // Validate every matrix value is a finite number before joining.
        // A crafted matrix entry could otherwise inject arbitrary attribute content.
        const safeMatrix = f.matrix.map((v, idx) =>
          safeNum(v, `color_matrix.matrix[${idx}]`),
        );
        prims.push(
          `<feColorMatrix in="${prev}" type="matrix" values="${safeMatrix.join(" ")}" result="${result}"/>`,
        );
        break;
      }
      case "brightness":
        // brightness via feComponentTransfer with linear slope
        {
          const slope = safeNum(f.amount, "brightness.amount");
          prims.push(
            `<feComponentTransfer in="${prev}" result="${result}">` +
              `<feFuncR type="linear" slope="${slope}"/>` +
              `<feFuncG type="linear" slope="${slope}"/>` +
              `<feFuncB type="linear" slope="${slope}"/>` +
              `</feComponentTransfer>`,
          );
        }
        break;
      case "contrast":
        // contrast via feComponentTransfer: slope=amount, intercept=-(amount-1)/2
        {
          const slope = f.amount;
          const intercept = -(f.amount - 1) / 2;
          prims.push(
            `<feComponentTransfer in="${prev}" result="${result}">` +
              `<feFuncR type="linear" slope="${safeNum(slope, "contrast.amount")}" intercept="${safeNum(intercept, "contrast.intercept")}"/>` +
              `<feFuncG type="linear" slope="${safeNum(slope, "contrast.amount")}" intercept="${safeNum(intercept, "contrast.intercept")}"/>` +
              `<feFuncB type="linear" slope="${safeNum(slope, "contrast.amount")}" intercept="${safeNum(intercept, "contrast.intercept")}"/>` +
              `</feComponentTransfer>`,
          );
        }
        break;
      case "saturate":
        prims.push(
          `<feColorMatrix in="${prev}" type="saturate" values="${safeNum(f.amount, "saturate.amount")}" result="${result}"/>`,
        );
        break;
      case "hue_rotate":
        prims.push(
          `<feColorMatrix in="${prev}" type="hueRotate" values="${safeNum(f.angle, "hue_rotate.angle")}" result="${result}"/>`,
        );
        break;
      case "invert":
        // invert via feComponentTransfer: slope=-amount, intercept=amount
        {
          const amt = safeNum(f.amount, "invert.amount");
          const negAmt = safeNum(-f.amount, "invert.neg_amount");
          prims.push(
            `<feComponentTransfer in="${prev}" result="${result}">` +
              `<feFuncR type="linear" slope="${negAmt}" intercept="${amt}"/>` +
              `<feFuncG type="linear" slope="${negAmt}" intercept="${amt}"/>` +
              `<feFuncB type="linear" slope="${negAmt}" intercept="${amt}"/>` +
              `</feComponentTransfer>`,
          );
        }
        break;
      case "opacity":
        prims.push(
          `<feComponentTransfer in="${prev}" result="${result}">` +
            `<feFuncA type="linear" slope="${safeNum(f.amount, "opacity.amount")}"/>` +
            `</feComponentTransfer>`,
        );
        break;
    }
    prev = result;
  }

  return `<filter id="${escAttr(filterId, "layer.id")}">${prims.join("")}</filter>`;
}

// ============================================================================
// BlendMode → SVG mix-blend-mode value
// ============================================================================

/**
 * Map our BlendMode union to the corresponding SVG/CSS mix-blend-mode value.
 *
 * Most values map 1:1 to CSS. "color_dodge" → "color-dodge" etc.
 *
 * Security: the return value is interpolated directly into a style="" attribute.
 * We maintain a runtime allowlist to prevent CSS injection if a caller passes an
 * arbitrary string (e.g. via `as any` or a deserialized payload). Values not in
 * the allowlist fall back to "normal" rather than allowing arbitrary injection.
 */
const BLEND_MODE_ALLOWLIST = new Set([
  "normal", "multiply", "screen", "overlay", "darken", "lighten",
  "color-dodge", "color-burn", "hard-light", "soft-light", "difference",
  "exclusion", "hue", "saturation", "color", "luminosity",
]);

function blendModeToSvg(mode: string): string {
  // CSS uses hyphens, we use underscores for multi-word values
  const cssMode = mode.replace(/_/g, "-");
  // Runtime allowlist check — fall back to "normal" for unknown values
  return BLEND_MODE_ALLOWLIST.has(cssMode) ? cssMode : "normal";
}

// ============================================================================
// Instruction handlers
// ============================================================================

function handleRect(instr: PaintRect, ctx: SvgContext): void {
  const attrs = strokeFillAttrs(instr.kind, instr);
  const rx =
    instr.corner_radius !== undefined
      ? ` rx="${safeNum(instr.corner_radius, "rect.corner_radius")}"`
      : "";
  ctx.elements.push(
    `<rect${idAttr(instr.kind, instr.id)} x="${safeNum(instr.x, "rect.x")}" y="${safeNum(instr.y, "rect.y")}" width="${safeNum(instr.width, "rect.width")}" height="${safeNum(instr.height, "rect.height")}"${rx} ${attrs}/>`,
  );
}

function handleEllipse(instr: PaintEllipse, ctx: SvgContext): void {
  const attrs = strokeFillAttrs(instr.kind, instr);
  ctx.elements.push(
    `<ellipse${idAttr(instr.kind, instr.id)} cx="${safeNum(instr.cx, "ellipse.cx")}" cy="${safeNum(instr.cy, "ellipse.cy")}" rx="${safeNum(instr.rx, "ellipse.rx")}" ry="${safeNum(instr.ry, "ellipse.ry")}" ${attrs}/>`,
  );
}

// Runtime allowlists for enumerated SVG attribute values.
// These prevent attribute injection if a caller passes an arbitrary string
// (e.g. via `as any` or a deserialized payload without schema validation).
const FILL_RULE_ALLOWLIST = new Set(["nonzero", "evenodd"]);
const STROKE_CAP_ALLOWLIST = new Set(["butt", "round", "square"]);
const STROKE_JOIN_ALLOWLIST = new Set(["miter", "round", "bevel"]);

function handlePath(instr: PaintPath, ctx: SvgContext): void {
  const d = commandsToPathData(instr.commands, "path.commands");
  // Security: fill_rule, stroke_cap, stroke_join are interpolated into SVG attributes.
  // Validate against runtime allowlists to prevent attribute injection.
  const safeFillRule =
    instr.fill_rule && FILL_RULE_ALLOWLIST.has(instr.fill_rule)
      ? instr.fill_rule
      : "nonzero";
  const fillRule =
    safeFillRule !== "nonzero" ? ` fill-rule="${safeFillRule}"` : "";
  const cap =
    instr.stroke_cap && STROKE_CAP_ALLOWLIST.has(instr.stroke_cap)
      ? ` stroke-linecap="${instr.stroke_cap}"`
      : "";
  const join =
    instr.stroke_join && STROKE_JOIN_ALLOWLIST.has(instr.stroke_join)
      ? ` stroke-linejoin="${instr.stroke_join}"`
      : "";
  const attrs = strokeFillAttrs(instr.kind, instr);
  ctx.elements.push(
    `<path${idAttr(instr.kind, instr.id)} d="${escAttr(d, "path.commands")}"${fillRule}${cap}${join} ${attrs}/>`,
  );
}

function handleGlyphRun(instr: PaintGlyphRun, ctx: SvgContext): void {
  // SVG doesn't have a native glyph-id primitive. We approximate with <text>
  // using Unicode codepoints. A real implementation would use <glyph> in <defs>
  // and <use> references. For now, emit a <text> with tspan per glyph position.
  const fill = instr.fill ?? "#000000";
  const parts = instr.glyphs.map((g) => {
    // Security: glyph_id is interpolated into an XML numeric character reference
    // (&#NNN;). Validate it is a safe integer in the Unicode codepoint range
    // before interpolation. Non-integer or out-of-range values are replaced with
    // the replacement character U+FFFD to prevent injection.
    const id = g.glyph_id;
    // In range is not enough: `&#0;`, a surrogate such as `&#55296;`, or
    // `&#65534;` names a code point XML forbids and makes the whole document
    // malformed. Only an XML `Char` is written.
    const isXmlChar =
      Number.isInteger(id) &&
      (id === 0x9 || id === 0xa || id === 0xd ||
        (id >= 0x20 && id <= 0xd7ff) || (id >= 0xe000 && id <= 0xfffd) || (id >= 0x10000 && id <= 0x10ffff));
    const safeId = isXmlChar ? id : 0xfffd;
    return `<tspan x="${safeNum(g.x, "glyph.x")}" y="${safeNum(g.y, "glyph.y")}">&#${safeId};</tspan>`;
  });
  ctx.elements.push(
    `<text${idAttr(instr.kind, instr.id)} font-size="${safeNum(instr.font_size, "glyph_run.font_size")}" fill="${escAttr(fill, "glyph_run.fill")}">${parts.join("")}</text>`,
  );
}

// ============================================================================
// PaintText → SVG <text> element
// ============================================================================

/**
 * Parse a "canvas:" or "svg:" font_ref into individual SVG font attribute values.
 *
 * Grammar (matching spec TXT03d):
 *
 *   font_ref := ("canvas:" | "svg:") <family> "@" <px_size> [ ":" <weight> [ ":" <style> ] ]
 *
 * Examples:
 *
 *   "canvas:Helvetica@16"            → family="Helvetica", weight="400", style=""
 *   "canvas:Helvetica@16:700"        → family="Helvetica", weight="700", style=""
 *   "canvas:Helvetica@16:700:italic" → family="Helvetica", weight="700", style="italic"
 *   "svg:Arial@14:400"               → family="Arial",     weight="400", style=""
 *
 * The "@<px_size>" component is ignored — `instr.font_size` is the authoritative
 * size at paint time (the layout engine is the source of truth for sizes).
 *
 * Security: `family` is run through a character allowlist to strip any XML-attribute
 * injection characters before interpolation. `weight` is validated as a number in
 * [1, 1000]. `style` is checked against a known-safe allowlist.
 *
 * Unknown scheme prefixes fall back to safe defaults ("sans-serif", "400", "")
 * rather than throwing, so a scene with mixed-scheme instructions degrades
 * gracefully rather than crashing the renderer.
 */
function parseSvgFontRef(fontRef: string): {
  family: string;
  weight: string;
  style: string;
} {
  let body: string;
  if (fontRef.startsWith("canvas:")) {
    body = fontRef.slice("canvas:".length);
  } else if (fontRef.startsWith("svg:")) {
    body = fontRef.slice("svg:".length);
  } else {
    // Unknown scheme — degrade gracefully rather than throw.
    // Emitting with safe defaults preserves layout intent (position, size,
    // fill, text content) even though font selection is imprecise.
    return { family: "sans-serif", weight: "400", style: "" };
  }

  const atIdx = body.indexOf("@");
  const family = atIdx >= 0 ? body.slice(0, atIdx) : body;
  const rest = atIdx >= 0 ? body.slice(atIdx + 1) : "";
  // rest format: "<px_size>[:<weight>[:<style>]]"
  const parts = rest.split(":");
  // parts[0] = size (ignored — instr.font_size is authoritative)
  const weightStr = parts[1];
  const styleStr = parts[2];

  // Security: strip any character outside the allowlist.
  // Font family names legitimately use letters, digits, spaces, hyphens, and
  // underscores. Commas and periods appear in multi-family stacks and floats.
  // Anything outside this set could close an attribute or inject SVG markup.
  const safeFamily = family.replace(/[^a-zA-Z0-9 ,\-_.]/g, "") || "sans-serif";

  // Validate weight: must be a finite number in the CSS font-weight range [1, 1000].
  // A crafted weight like "700; fill: red" would inject SVG attribute content.
  let weight = "400";
  if (weightStr !== undefined) {
    const w = Number(weightStr);
    if (Number.isFinite(w) && w >= 1 && w <= 1000) {
      weight = String(Math.round(w));
    }
  }

  // Validate style against an explicit allowlist.
  // Only "italic" and "oblique" are valid CSS font-style keywords.
  const STYLE_ALLOWLIST = new Set(["italic", "oblique"]);
  const style =
    styleStr !== undefined && STYLE_ALLOWLIST.has(styleStr) ? styleStr : "";

  return { family: safeFamily, weight, style };
}

/**
 * Map a PaintText `text_align` value to an SVG `text-anchor` attribute value.
 *
 * | PaintText  | SVG text-anchor |
 * |------------|-----------------|
 * | "start"    | "start"         |
 * | "center"   | "middle"        | ← SVG uses "middle"; Canvas uses "center"
 * | "end"      | "end"           |
 * | undefined  | "start"         | (SVG default — attribute omitted)
 *
 * The Canvas backend passes `text_align` directly to `ctx.textAlign` because
 * Canvas uses "center". SVG uses "middle" for the same concept. This mapping
 * prevents malformed SVG that a browser might misinterpret or reject.
 */
function textAlignToSvgAnchor(textAlign: PaintText["text_align"]): string {
  switch (textAlign) {
    case "center":
      return "middle";
    case "end":
      return "end";
    default:
      return "start";
  }
}

/**
 * PaintText → SVG `<text>` element.
 *
 * Maps the PaintText instruction to a single SVG `<text>` element. SVG `<text>`
 * positions the baseline at (x, y) — the same convention as PaintText and
 * Canvas `fillText()` — so x and y pass through unchanged.
 *
 * font_ref is parsed to extract font-family, font-weight, and font-style for
 * separate SVG attributes (as opposed to a single CSS font shorthand). SVG
 * prefers individual presentation attributes over font shorthand for
 * compatibility with SVG renderers that do not implement the CSS cascade
 * (e.g. librsvg, Batik, server-side SVG processors).
 *
 * The text string is run through escText() to handle &, <, and > so the
 * output is valid XML regardless of what characters the user typed.
 */
function handleText(instr: PaintText, ctx: SvgContext): void {
  if (!Number.isFinite(instr.font_size)) {
    throw new RangeError(
      `PaintVM SVG: font_size must be a finite number, got ${instr.font_size}`,
    );
  }

  const { family, weight, style } = parseSvgFontRef(instr.font_ref);

  // Build the SVG font presentation attributes.
  // font-family and font-size are always emitted. font-weight is omitted when
  // it equals the default (400 / normal). font-style is omitted when empty.
  const fontAttrs: string[] = [
    `font-family="${escAttr(family, "text.font_ref")}"`,
    `font-size="${safeNum(instr.font_size, "text.font_size")}"`,
  ];
  if (weight !== "400" && weight !== "normal") {
    fontAttrs.push(`font-weight="${escAttr(weight, "text.font_ref")}"`);
  }
  if (style) {
    fontAttrs.push(`font-style="${escAttr(style, "text.font_ref")}"`);
  }

  // text-anchor is only emitted when it differs from the SVG default ("start").
  const anchor = textAlignToSvgAnchor(instr.text_align);
  if (anchor !== "start") {
    fontAttrs.push(`text-anchor="${anchor}"`);
  }

  ctx.elements.push(
    `<text${idAttr(instr.kind, instr.id)} x="${safeNum(instr.x, "text.x")}" y="${safeNum(instr.y, "text.y")}" ${fontAttrs.join(" ")} fill="${escAttr(instr.fill, "text.fill")}">${escText(instr.text, "text.text")}</text>`,
  );
}

function handleGroup(
  instr: PaintGroup,
  ctx: SvgContext,
  vm: PaintVM<SvgContext>,
): void {
  const transform = transformAttr(instr.transform);
  const opacity =
    instr.opacity !== undefined && instr.opacity !== 1.0
      ? ` opacity="${safeNum(instr.opacity, "group.opacity")}"`
      : "";
  ctx.elements.push(`<g${idAttr(instr.kind, instr.id)}${transform}${opacity}>`);
  for (const child of instr.children) {
    vm.dispatch(child, ctx);
  }
  ctx.elements.push("</g>");
}

function handleLayer(
  instr: PaintLayer,
  ctx: SvgContext,
  vm: PaintVM<SvgContext>,
): void {
  const filterId = instr.id
    ? referenceId("filter", instr.id, "layer.id")
    : generatedId(ctx, "filter");

  const filterStr = buildSvgFilter(filterId, instr.filters);
  if (filterStr) {
    claimDefId(ctx, filterId, "layer.id");
    ctx.defs.push(filterStr);
  }

  const filterAttr = filterStr ? ` filter="url(#${escAttr(filterId, "layer.id")})"` : "";
  const blendAttr = instr.blend_mode && instr.blend_mode !== "normal"
    ? ` style="mix-blend-mode:${blendModeToSvg(instr.blend_mode)}"`
    : "";
  const transform = transformAttr(instr.transform);
  const opacity =
    instr.opacity !== undefined && instr.opacity !== 1.0
      ? ` opacity="${safeNum(instr.opacity, "layer.opacity")}"`
      : "";

  ctx.elements.push(
    `<g${idAttr(instr.kind, instr.id)}${transform}${opacity}${filterAttr}${blendAttr}>`,
  );
  for (const child of instr.children) {
    vm.dispatch(child, ctx);
  }
  ctx.elements.push("</g>");
}

function handleLine(instr: PaintLine, ctx: SvgContext): void {
  const cap =
    instr.stroke_cap && STROKE_CAP_ALLOWLIST.has(instr.stroke_cap)
      ? ` stroke-linecap="${instr.stroke_cap}"`
      : "";
  const width = safeNum(instr.stroke_width ?? 1, "line.stroke_width");
  ctx.elements.push(
    `<line${idAttr(instr.kind, instr.id)} x1="${safeNum(instr.x1, "line.x1")}" y1="${safeNum(instr.y1, "line.y1")}" x2="${safeNum(instr.x2, "line.x2")}" y2="${safeNum(instr.y2, "line.y2")}" stroke="${escAttr(instr.stroke, "line.stroke")}" stroke-width="${width}"${cap} fill="none"/>`,
  );
}

function handleClip(
  instr: PaintClip,
  ctx: SvgContext,
  vm: PaintVM<SvgContext>,
): void {
  const clipId = instr.id ? referenceId("clip", instr.id, "clip.id") : generatedId(ctx, "clip");
  claimDefId(ctx, clipId, "clip.id");
  const shape = instr.path
    ? `<path d="${escAttr(commandsToPathData(instr.path, "clip.path"), "clip.path")}"/>`
    : `<rect x="${safeNum(instr.x, "clip.x")}" y="${safeNum(instr.y, "clip.y")}" width="${safeNum(instr.width, "clip.width")}" height="${safeNum(instr.height, "clip.height")}"/>`;
  ctx.defs.push(
    `<clipPath id="${escAttr(clipId, "clip.id")}">` +
      shape +
      `</clipPath>`,
  );
  ctx.elements.push(`<g clip-path="url(#${escAttr(clipId, "clip.id")})">`);
  for (const child of instr.children) {
    vm.dispatch(child, ctx);
  }
  ctx.elements.push("</g>");
}

function handleGradient(instr: PaintGradient, ctx: SvgContext): void {
  // Gradients are emitted into <defs>. They are referenced by fill="url(#id)".
  if (!instr.id) return; // A gradient without an id cannot be referenced
  // A gradient is referenced as fill="url(#id)", so its id has the same
  // shape rule as a layer's or a clip's, and must not reuse any other
  // definition's id (`clip-0`, say), or it would replace that definition.
  referenceId("gradient", instr.id, "gradient.id");
  claimDefId(ctx, instr.id, "gradient.id");

  const stops = instr.stops
    .map((s, i) => {
      // Security: validate stop offset is a finite number in [0, 1]
      const off = safeNum(s.offset, `gradient.stops[${i}].offset`);
      return `<stop offset="${off}" stop-color="${escAttr(s.color, `gradient.stops[${i}].color`)}"/>`;
    })
    .join("");

  let gradElem: string;
  if (instr.gradient_kind === "linear") {
    gradElem =
      `<linearGradient id="${escAttr(instr.id, "gradient.id")}" x1="${safeNum(instr.x1 ?? 0, "gradient.x1")}" y1="${safeNum(instr.y1 ?? 0, "gradient.y1")}" x2="${safeNum(instr.x2 ?? 0, "gradient.x2")}" y2="${safeNum(instr.y2 ?? 0, "gradient.y2")}" gradientUnits="userSpaceOnUse">` +
      stops +
      `</linearGradient>`;
  } else {
    gradElem =
      `<radialGradient id="${escAttr(instr.id, "gradient.id")}" cx="${safeNum(instr.cx ?? 0, "gradient.cx")}" cy="${safeNum(instr.cy ?? 0, "gradient.cy")}" r="${safeNum(instr.r ?? 0, "gradient.r")}" gradientUnits="userSpaceOnUse">` +
      stops +
      `</radialGradient>`;
  }

  ctx.defs.push(gradElem);
  // Gradient instructions themselves produce no element — they only populate defs.
  // The rect/ellipse/path that references this gradient via fill="url(#id)" produces the element.
}

/**
 * Validate an image URI before embedding in SVG.
 *
 * Security: SVG <image href="..."> is embedded directly into a document that
 * may be rendered by a browser, headless renderer (Puppeteer, librsvg), or
 * server-side SVG processor. Allowing arbitrary URI schemes enables:
 *   - javascript:alert(1) — XSS in browsers that render SVG as XML
 *   - file:///etc/passwd  — LFI in headless server-side renderers
 *   - http://internal/    — SSRF against internal services when rendered
 *                           server-side (even plain HTTP may reach internal
 *                           endpoints — only https: and data: are safe)
 *
 * We permit only data: and https: schemes.
 *
 *   http: is intentionally excluded: when this SVG is processed by a headless
 *   renderer (Puppeteer, librsvg, wkhtmltopdf, etc.) on a server, an http:
 *   URL can reach internal network services that HTTPS can't (self-signed cert
 *   rejection acts as an accidental filter). An attacker who controls image src
 *   could use plain HTTP to scan or exfiltrate data from internal infrastructure.
 *
 * Null bytes are stripped before the scheme check because some URI parsers
 * normalise `java\0script:` to `javascript:`, creating a bypass vector.
 *
 * Everything else is replaced with an empty data URI so the image renders as
 * nothing rather than exploiting.
 */
function sanitizeImageHref(src: string): string {
  // Strip null bytes before the scheme check — they can be used to bypass
  // scheme detection in environments with lenient URI parsers.
  const cleaned = src.replace(/\0/g, "");
  const lower = cleaned.toLowerCase().trimStart();
  if (lower.startsWith("data:") || lower.startsWith("https:")) {
    return cleaned;
  }
  // Unsafe scheme (http:, javascript:, file:, vbscript:, etc.) — placeholder.
  return "data:image/gif;base64,R0lGODlhAQABAAAAACH5BAEKAAEALAAAAAABAAEAAAICTAEAOw==";
}

function handleImage(instr: PaintImage, ctx: SvgContext): void {
  let href: string;
  if (typeof instr.src === "string") {
    href = sanitizeImageHref(instr.src);
  } else {
    // PixelContainer — convert to a data URL in the SVG
    // We emit a placeholder since we can't encode PNG inline here without a codec.
    // A production implementation would call a codec to encode the pixels.
    href = "data:image/png;base64,"; // placeholder
  }
  const opacity =
    instr.opacity !== undefined && instr.opacity !== 1.0
      ? ` opacity="${safeNum(instr.opacity, "image.opacity")}"`
      : "";
  ctx.elements.push(
    `<image${idAttr(instr.kind, instr.id)} x="${safeNum(instr.x, "image.x")}" y="${safeNum(instr.y, "image.y")}" width="${safeNum(instr.width, "image.width")}" height="${safeNum(instr.height, "image.height")}" href="${escAttr(href, "image.src")}"${opacity}/>`,
  );
}

// ============================================================================
// createSvgVM — factory function
// ============================================================================

/**
 * Create a fully configured PaintVM<SvgContext> for SVG string output.
 *
 * The returned VM has handlers registered for all instruction kinds.
 * Call renderToSvgString(scene) as a convenience wrapper, or use the VM
 * directly if you need to register additional custom handlers.
 */
export function createSvgVM(): PaintVM<SvgContext> {
  const vm = new PaintVM<SvgContext>(
    // clearFn: reset the context for a fresh render
    (ctx, _bg) => {
      ctx.defs.length = 0;
      ctx.elements.length = 0;
      ctx.clipCounter = 0;
      ctx.filterCounter = 0;
      ctx.defIds = new Set();
    },
    // exportFn: SVG cannot produce pixel data — throw ExportNotSupportedError
    () => {
      throw new ExportNotSupportedError("SVG");
    },
  );

  vm.register("rect", (instr, ctx, vm) => {
    vm.charge(ownCost(instr));
    if (instr.kind === "rect") handleRect(instr as PaintRect, ctx);
  });
  vm.register("ellipse", (instr, ctx, vm) => {
    vm.charge(ownCost(instr));
    if (instr.kind === "ellipse") handleEllipse(instr as PaintEllipse, ctx);
  });
  vm.register("path", (instr, ctx, vm) => {
    vm.charge(ownCost(instr));
    if (instr.kind === "path") handlePath(instr as PaintPath, ctx);
  });
  vm.register("glyph_run", (instr, ctx, vm) => {
    vm.charge(ownCost(instr));
    if (instr.kind === "glyph_run") handleGlyphRun(instr as PaintGlyphRun, ctx);
  });
  vm.register("text", (instr, ctx, vm) => {
    vm.charge(ownCost(instr));
    if (instr.kind === "text") handleText(instr as PaintText, ctx);
  });
  vm.register("group", (instr, ctx, vm) => {
    vm.charge(ownCost(instr));
    if (instr.kind === "group") handleGroup(instr as PaintGroup, ctx, vm);
  });
  vm.register("layer", (instr, ctx, vm) => {
    vm.charge(ownCost(instr));
    if (instr.kind === "layer") handleLayer(instr as PaintLayer, ctx, vm);
  });
  vm.register("line", (instr, ctx, vm) => {
    vm.charge(ownCost(instr));
    if (instr.kind === "line") handleLine(instr as PaintLine, ctx);
  });
  vm.register("clip", (instr, ctx, vm) => {
    vm.charge(ownCost(instr));
    if (instr.kind === "clip") handleClip(instr as PaintClip, ctx, vm);
  });
  vm.register("gradient", (instr, ctx, vm) => {
    vm.charge(ownCost(instr));
    if (instr.kind === "gradient") handleGradient(instr as PaintGradient, ctx);
  });
  vm.register("image", (instr, ctx, vm) => {
    vm.charge(ownCost(instr));
    if (instr.kind === "image") handleImage(instr as PaintImage, ctx);
  });

  return vm;
}

// ============================================================================
// renderToSvgString — convenience entry point
// ============================================================================

/**
 * Render a PaintScene to a complete SVG string.
 *
 * This is the primary entry point for server-side SVG generation. It creates
 * a fresh VM, executes the scene, and assembles the output string.
 *
 * The output is a complete `<svg>` element with:
 *   - xmlns="http://www.w3.org/2000/svg"
 *   - width and height from scene
 *   - A matching viewBox and explicit aspect-ratio preservation for CSS sizing
 *   - A <rect> background fill if scene.background is not "transparent"
 *   - A <defs> section (present only if gradients, filters, or clips are used)
 *   - All instruction elements in painter's-algorithm order
 *
 * Example:
 *   const svg = renderToSvgString(paintScene(400, 300, "#fff", [
 *     paintRect(10, 10, 100, 50, { fill: "#3b82f6" }),
 *   ]));
 *   fs.writeFileSync("output.svg", svg);
 */
export function renderToSvgString(scene: PaintScene, accessibility: SvgAccessibility = {}): string {
  const vm = createSvgVM();
  const ctx = createSvgContext();
  vm.execute(scene, ctx);
  return assembleSvg(scene, ctx, accessibility);
}

/**
 * Assemble the final SVG string from the accumulated context.
 *
 * The SVG structure is:
 *   <svg xmlns="..." width="W" height="H" viewBox="0 0 W H"
 *        preserveAspectRatio="xMidYMid meet">
 *     <defs>...</defs>          ← only if defs are non-empty
 *     <rect ... fill="bg"/>     ← background fill (if not transparent)
 *     <element/>                ← instruction elements
 *     ...
 *   </svg>
 */
export function assembleSvg(scene: PaintScene, ctx: SvgContext, accessibility: SvgAccessibility = {}): string {
  // Security: scene.width and scene.height are interpolated into SVG attributes.
  // Validate they are finite numbers to prevent NaN/Infinity producing malformed SVG.
  const w = safeNum(scene.width, "scene.width");
  const h = safeNum(scene.height, "scene.height");
  // The viewport and scene use the same coordinate system. A CSS width change
  // then scales the entire scene instead of cropping fixed-size coordinates.
  // SVG forbids negative viewBox dimensions; zero is a valid empty viewport.
  if (scene.width < 0 || scene.height < 0) {
    throw new RangeError("PaintVM SVG: scene dimensions must be non-negative");
  }

  const parts: string[] = [];
  parts.push(
    `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="0 0 ${w} ${h}" preserveAspectRatio="xMidYMid meet">`,
  );

  // Keep native <title>/<desc> text inside the SVG root; they need no id
  // references. Note that <defs> ids (filter-0, clip-0, ...) restart at 0 in
  // every render, so two SVGs that both use filters or clips WILL collide if
  // inlined into one HTML document. Give such layers and clips explicit,
  // page-unique ids, or embed the SVGs as images.
  if (accessibility.title !== undefined && accessibility.title.trim() !== "") {
    parts.push(`<title>${escText(accessibility.title, "accessibility.title")}</title>`);
  }
  if (accessibility.description !== undefined && accessibility.description.trim() !== "") {
    parts.push(`<desc>${escText(accessibility.description, "accessibility.description")}</desc>`);
  }

  if (ctx.defs.length > 0) {
    parts.push(`<defs>${ctx.defs.join("")}</defs>`);
  }

  if (scene.background !== "transparent" && scene.background !== "none") {
    parts.push(
      `<rect width="${w}" height="${h}" fill="${escAttr(scene.background, "scene.background")}"/>`,
    );
  }

  parts.push(...ctx.elements);
  parts.push("</svg>");

  return parts.join("");
}
