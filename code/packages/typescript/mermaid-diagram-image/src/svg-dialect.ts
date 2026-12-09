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
  "svg", "rect", "path", "ellipse", "circle", "line", "text", "g", "defs", "clipPath", "tspan",
]);

/** Result of validation: `null` when the document is inside the dialect. */
export type DialectError = string | null;

/** Is `name` an attribute that could carry script or an external reference? */
function forbiddenAttribute(name: string): boolean {
  const lower = name.toLowerCase();
  return lower.startsWith("on") || lower === "href" || lower === "xlink:href" || lower === "src" || lower === "style";
}

/**
 * Validate `svg` against the dialect.  Returns a human-readable reason for the
 * first violation, or `null` when the document is acceptable.
 *
 * Rules:
 *  - only {@link ALLOWED_ELEMENTS};
 *  - no comments, processing instructions, DOCTYPE or CDATA (entity tricks live there);
 *  - no `on*`, `href`, `xlink:href`, `src` or `style` attributes;
 *  - any `url(` must be a local fragment reference `url(#id)`;
 *  - the root is `<svg>` with a `viewBox`.
 */
export function validateSvgDialect(svg: string): DialectError {
  let i = 0;
  let sawRoot = false;
  let rootHasViewBox = false;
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
      const closing = body.slice(1).trim();
      if (!ALLOWED_ELEMENTS.has(closing)) return `element <${closing}> is not allowed`;
      continue;
    }
    const parsed = parseTag(body);
    if (parsed === null) return "malformed tag";
    if (!ALLOWED_ELEMENTS.has(parsed.name)) return `element <${parsed.name}> is not allowed`;
    if (!sawRoot) {
      if (parsed.name !== "svg") return "root element must be <svg>";
      sawRoot = true;
    }
    for (const [attr, value] of parsed.attrs) {
      if (forbiddenAttribute(attr)) return `attribute ${attr} is not allowed`;
      if (parsed.name === "svg" && attr === "viewBox") rootHasViewBox = true;
      const bad = badUrlReference(value);
      if (bad !== null) return bad;
    }
  }
  if (!sawRoot) return "no <svg> root element";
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
