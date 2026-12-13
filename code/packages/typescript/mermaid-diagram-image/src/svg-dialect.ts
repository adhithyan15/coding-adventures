/**
 * svg-dialect.ts — the restricted SVG dialect an MD05 image may use (MD05 §3.6).
 *
 * Why a validator at all?  `paint-vm-svg` XML-escapes text and attribute
 * values, but "escaped" is not the same as "safe to publish": a generic Paint VM
 * is not an SVG sanitizer (MD03).  An SVG shown through `<img>` cannot run
 * script, yet the same bytes may also be opened directly, embedded with
 * `<object>`, or fed to a different consumer.  So we check the bytes we are
 * about to publish against an allow-list, independently of the code that
 * produced them.  A defence in depth layer: the producer should never trip it,
 * and the tests prove each forbidden construct *does* trip it (negative
 * controls).
 *
 * The check is a small tokenizer, not a regular expression over the whole
 * document, so a hostile label cannot hide a tag inside text and a long run of
 * `<` cannot cause catastrophic backtracking.
 */

/** Elements an MD05 diagram may contain.  Everything else is refused. */
export const ALLOWED_ELEMENTS: ReadonlySet<string> = new Set([
  "svg", "title", "desc", "rect", "path", "ellipse", "circle", "line", "text", "g", "defs", "clipPath", "tspan",
]);

/** Result of validation: `null` when the document is inside the dialect. */
export type DialectError = string | null;

/** The one namespace an MD05 image may declare on its root. */
export const SVG_NAMESPACE = "http://www.w3.org/2000/svg";

/**
 * Attributes every drawable element may carry: identity, paint, and the
 * accessibility attributes (`role`, `aria-*`).  `paint-vm-svg` emits `id`,
 * `fill`, `stroke`, `stroke-width`, `opacity` and `transform` on the shapes
 * and groups it draws; `role`/`aria-*` are the standard way to label an SVG and
 * carry no behaviour.
 */
const COMMON_ATTRIBUTES: readonly string[] = [
  "id", "role", "aria-label", "aria-labelledby", "aria-describedby", "aria-hidden",
  "fill", "stroke", "stroke-width", "opacity", "transform",
];

/** Presentation attributes for path-like outlines (`paint-vm-svg` `strokeFillAttrs`, caps and joins). */
const OUTLINE_ATTRIBUTES: readonly string[] = ["fill-rule", "stroke-linecap", "stroke-linejoin"];

/**
 * Which attributes each allowed element may carry.  This is derived from
 * exactly what `paint-vm-svg` emits for the diagram scenes `diagram-to-paint`
 * produces (rect, ellipse, path, text, line, plus the group/clip machinery the
 * Paint VM can add), not from "everything SVG has".  An attribute that is
 * allowed on one element but not another (say `d` on a `rect`) is refused: the
 * producer never writes it, so seeing it means the bytes did not come from us.
 * `style`, `href`, `xlink:href`, `src` and every `on*` handler are absent
 * because no element lists them.
 */
export const ALLOWED_ATTRIBUTES: Readonly<Record<string, ReadonlySet<string>>> = {
  svg: new Set([...COMMON_ATTRIBUTES, "xmlns", "viewBox", "width", "height", "preserveAspectRatio"]),
  title: new Set([]),
  desc: new Set([]),
  g: new Set([...COMMON_ATTRIBUTES, "clip-path"]),
  defs: new Set(["id"]),
  clipPath: new Set(["id"]),
  rect: new Set([...COMMON_ATTRIBUTES, ...OUTLINE_ATTRIBUTES, "x", "y", "width", "height", "rx", "ry"]),
  ellipse: new Set([...COMMON_ATTRIBUTES, ...OUTLINE_ATTRIBUTES, "cx", "cy", "rx", "ry"]),
  circle: new Set([...COMMON_ATTRIBUTES, ...OUTLINE_ATTRIBUTES, "cx", "cy", "r"]),
  path: new Set([...COMMON_ATTRIBUTES, ...OUTLINE_ATTRIBUTES, "d"]),
  line: new Set([...COMMON_ATTRIBUTES, "stroke-linecap", "x1", "y1", "x2", "y2"]),
  text: new Set([...COMMON_ATTRIBUTES, "x", "y", "font-family", "font-size", "font-weight", "font-style", "text-anchor"]),
  tspan: new Set([...COMMON_ATTRIBUTES, "x", "y", "dx", "dy"]),
};

/**
 * Validate `svg` against the dialect.  Returns a human-readable reason for the
 * first violation, or `null` when the document is acceptable.
 *
 * Rules:
 *  - only {@link ALLOWED_ELEMENTS};
 *  - no comments, processing instructions, DOCTYPE or CDATA (entity tricks live there);
 *  - only the attributes {@link ALLOWED_ATTRIBUTES} lists for that element
 *    (so no `on*`, `href`, `xlink:href`, `src`, `style` or unknown attributes),
 *    each at most once;
 *  - closing tags are exactly `</name>` (optional trailing whitespace only);
 *  - the root `xmlns` is exactly {@link SVG_NAMESPACE};
 *  - any `url(` must be a local fragment reference `url(#id)`;
 *  - the root is `<svg>` with a `viewBox`.
 */
export function validateSvgDialect(svg: string): DialectError {
  let i = 0;
  let sawRoot = false;
  let sawRootAttrs = false;
  let rootHasViewBox = false;
  let rootHasNamespace = false;
  const n = svg.length;
  while (i < n) {
    const lt = svg.indexOf("<", i);
    if (lt === -1) break;
    if (svg.startsWith("<!", lt) || svg.startsWith("<?", lt)) {
      return "comments, doctype, CDATA and processing instructions are not allowed";
    }
    const gt = tagEnd(svg, lt);
    if (gt === -1) return "unterminated tag";
    const body = svg.slice(lt + 1, gt);
    i = gt + 1;
    if (body.startsWith("/")) {
      // A closing tag is `</name>` and nothing else: no attributes, no junk.
      const closing = /^\/([A-Za-z][A-Za-z0-9]*)\s*$/.exec(body);
      if (closing === null) return "malformed closing tag";
      if (!ALLOWED_ELEMENTS.has(closing[1]!)) return `element <${closing[1]}> is not allowed`;
      continue;
    }
    const parsed = parseTag(body);
    if (parsed === null) return "malformed tag";
    if (!ALLOWED_ELEMENTS.has(parsed.name)) return `element <${parsed.name}> is not allowed`;
    if (!sawRoot) {
      if (parsed.name !== "svg") return "root element must be <svg>";
      sawRoot = true;
    }
    const isRoot = parsed.name === "svg" && !sawRootAttrs;
    if (isRoot) sawRootAttrs = true;
    const allowed = ALLOWED_ATTRIBUTES[parsed.name]!;
    const seen = new Set<string>();
    for (const [attr, value] of parsed.attrs) {
      if (!allowed.has(attr)) return `attribute ${attr} is not allowed on <${parsed.name}>`;
      if (seen.has(attr)) return `attribute ${attr} is repeated`;
      seen.add(attr);
      if (isRoot && attr === "xmlns") {
        if (value !== SVG_NAMESPACE) return `root xmlns must be ${SVG_NAMESPACE}`;
        rootHasNamespace = true;
      }
      if (isRoot && attr === "viewBox") rootHasViewBox = true;
      const bad = badUrlReference(value);
      if (bad !== null) return bad;
    }
  }
  if (!sawRoot) return "no <svg> root element";
  if (!rootHasNamespace) return "root <svg> has no xmlns";
  if (!rootHasViewBox) return "root <svg> has no viewBox";
  return null;
}

/**
 * Find the `>` that ends the tag starting at `lt`, skipping `>` characters that
 * sit inside quoted attribute values.  (paint-vm-svg escapes `>` in values, but
 * the validator must not rely on that.)
 */
function tagEnd(svg: string, lt: number): number {
  let quote: string | null = null;
  for (let j = lt + 1; j < svg.length; j += 1) {
    const ch = svg[j]!;
    if (quote !== null) {
      if (ch === quote) quote = null;
    } else if (ch === '"' || ch === "'") {
      quote = ch;
    } else if (ch === ">") {
      return j;
    }
  }
  return -1;
}

interface ParsedTag {
  name: string;
  attrs: [string, string][];
}

/** Split `name a="b" c='d' /` into a name and attribute pairs. */
function parseTag(body: string): ParsedTag | null {
  const m = /^([A-Za-z][A-Za-z0-9:_-]*)/.exec(body);
  if (m === null) return null;
  const attrs: [string, string][] = [];
  let i = m[0].length;
  while (i < body.length) {
    while (i < body.length && /\s/.test(body[i]!)) i += 1;
    if (i >= body.length || body[i] === "/") break;
    const start = i;
    while (i < body.length && /[A-Za-z0-9:_-]/.test(body[i]!)) i += 1;
    const name = body.slice(start, i);
    if (name === "") return null;
    if (body[i] !== "=") return null;
    i += 1;
    const quote = body[i];
    if (quote !== '"' && quote !== "'") return null;
    const close = body.indexOf(quote, i + 1);
    if (close === -1) return null;
    attrs.push([name, body.slice(i + 1, close)]);
    i = close + 1;
  }
  return { name: m[1]!, attrs };
}

/** `url(...)` is only allowed as a local fragment: `url(#id)`. */
function badUrlReference(value: string): string | null {
  const lower = value.toLowerCase();
  let at = lower.indexOf("url(");
  while (at !== -1) {
    const rest = lower.slice(at + 4).trimStart();
    if (!rest.startsWith("#")) return "only local url(#fragment) references are allowed";
    at = lower.indexOf("url(", at + 4);
  }
  if (lower.includes("javascript:") || lower.includes("data:")) return "script and data URLs are not allowed";
  return null;
}
