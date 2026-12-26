/**
 * # The strict fragment parser (BR05 §6.4)
 *
 * `innerHTML` turns a string into structure, which is where markup injection
 * happens (CWE-79). So this reads a **small, exact subset** of HTML and refuses
 * everything else. It never repairs: there is no guessing that a browser and
 * this parser could do differently.
 *
 * ```text
 *   fragment = (text | element | comment)*
 *   element  = "<" name (SPACE name (= "value" | = 'value')?)* "/"? ">"
 *              fragment "</" name ">"
 *   text     = no "<"; "&" only as &amp; &lt; &gt; &quot; &apos; &nbsp;
 *              &#123; or &#x1F600;
 * ```
 *
 * The result is a flat list of tokens, so nothing here touches a tree: a
 * refused string changes nothing. One pass, no regular expression, no
 * recursion (CWE-1333, CWE-674); length, depth and node count are limited
 * (CWE-400, CWE-770). Errors never quote the input (CWE-117).
 */
import { DomBudgetError, DomRefusedError, DomSyntaxError } from "./errors.js";
import type { DomEnvBudget } from "./budget.js";
import { asciiLower, attributeName, elementName, isAsciiSpace, utf8LengthUpTo } from "./names.js";

const HTML = "http://www.w3.org/1999/xhtml";
const SVG = "http://www.w3.org/2000/svg";

export type Token =
  | {
      readonly kind: "open";
      readonly namespace: typeof HTML | typeof SVG;
      readonly name: string;
      readonly attributes: readonly (readonly [string, string])[];
    }
  | { readonly kind: "close" }
  | { readonly kind: "text" | "comment"; readonly data: string };

/** Where the fragment is going: the element whose `innerHTML` was set. */
export interface Context {
  readonly namespace: typeof HTML | typeof SVG;
  readonly localName: string;
  /** How deep that element already is, itself included. */
  readonly depth: number;
}

/**
 * Elements refused by name, in either namespace. The first nine are BR05
 * §6.4's; the rest are those whose content a browser reads by other rules, or
 * which it will not nest where they are written.
 */
const REFUSED: ReadonlySet<string> = new Set(
  (
    "script iframe object embed template base link meta style " +
    "applet body frame frameset head html math noembed noframes noscript plaintext xmp"
  ).split(" "),
);

/** Elements with no content and no end tag. */
export const VOID: ReadonlySet<string> = new Set(
  "area base br col embed hr img input link meta source track wbr".split(" "),
);

/** Their content is text, whatever it looks like. */
const TEXT_ONLY: ReadonlySet<string> = new Set(["textarea", "title"]);

/** A browser drops one newline right after these. */
const EATS_NEWLINE: ReadonlySet<string> = new Set(["listing", "pre", "textarea"]);

const URL_ATTRIBUTES: ReadonlySet<string> = new Set(
  "href xlink:href src action formaction data poster".split(" "),
);
const SCHEMES = ["javascript:", "vbscript:", "data:"];

const ENTITIES: ReadonlyMap<string, string> = new Map([
  ["amp", "&"],
  ["lt", "<"],
  ["gt", ">"],
  ["quot", '"'],
  ["apos", "'"],
  ["nbsp", "\u00a0"],
]);

function refuse(): never {
  throw new DomSyntaxError("innerHTML");
}

/** Well formed, but something this parser will not build (CWE-79, CWE-83). */
function forbid(what: string): never {
  throw new DomRefusedError(`${what} in markup`);
}

function codePoint(digits: string, radix: number): string {
  if (digits === "") return refuse();
  let code = 0;
  for (let i = 0; i < digits.length; i++) {
    const digit = "0123456789abcdef".indexOf(asciiLower(digits[i]));
    if (digit < 0 || digit >= radix) return refuse();
    code = code * radix + digit;
    if (code > 0x10ffff) return refuse();
  }
  // NUL, surrogates, and the controls a browser would read as something else.
  if (code === 0 || (code >= 0xd800 && code <= 0xdfff) || (code >= 0x7f && code <= 0x9f)) return refuse();
  return String.fromCodePoint(code);
}

/** The longest reference: `&#1114111;` and a few leading zeros. */
const MAX_REFERENCE = 16;

/** Replace each character reference; refuse any other `&`. */
function decode(text: string): string {
  let out = "";
  let from = 0;
  for (let at = text.indexOf("&"); at >= 0; at = text.indexOf("&", from)) {
    const semicolon = text.slice(at, at + MAX_REFERENCE).indexOf(";");
    if (semicolon < 0) return refuse();
    const body = text.slice(at + 1, at + semicolon);
    const hex = body.startsWith("#x") || body.startsWith("#X");
    const found = hex
      ? codePoint(body.slice(2), 16)
      : body.startsWith("#")
        ? codePoint(body.slice(1), 10)
        : (ENTITIES.get(body) ?? refuse());
    out += text.slice(from, at) + found;
    from = at + semicolon + 1;
  }
  return out + text.slice(from);
}

/** A URL attribute whose decoded value would run or smuggle a document. */
function hostileUrl(value: string): boolean {
  let bare = "";
  // Browsers ignore these anywhere in a scheme; 11 letters is the longest.
  for (let i = 0; i < value.length && bare.length < 11; i++) {
    if (value.charCodeAt(i) > 0x20) bare += value[i];
  }
  const lower = asciiLower(bare);
  return SCHEMES.some((scheme) => lower.startsWith(scheme));
}

interface Cursor {
  readonly text: string;
  readonly budget: DomEnvBudget;
  at: number;
}

function skipSpace(cursor: Cursor): boolean {
  const from = cursor.at;
  while (isAsciiSpace(cursor.text.charCodeAt(cursor.at))) cursor.at++;
  return cursor.at > from;
}

/** A tag or attribute name: everything up to a space, `/`, `>` or `=`. */
function word(cursor: Cursor): string {
  const from = cursor.at;
  const { text } = cursor;
  for (; cursor.at < text.length; cursor.at++) {
    const char = text[cursor.at];
    if (char === "/" || char === ">" || char === "=" || isAsciiSpace(char.charCodeAt(0))) break;
  }
  return text.slice(from, cursor.at);
}

/** A name the tree will take: otherwise refused as the string's fault. */
function checked(check: typeof elementName, name: string, budget: DomEnvBudget): string {
  try {
    return check(name, budget);
  } catch (error) {
    if (error instanceof DomBudgetError) throw error;
    return refuse();
  }
}

interface Tag {
  readonly name: string;
  readonly attributes: [string, string][];
  readonly selfClosing: boolean;
}

/** After `<`: a start tag. */
function startTag(cursor: Cursor, svg: boolean): Tag {
  const { text, budget } = cursor;
  const name = checked(elementName, word(cursor), budget);
  if (name.includes(":")) return refuse();
  if (REFUSED.has(asciiLower(name))) return forbid("an element");
  const attributes: [string, string][] = [];
  const seen = new Set<string>();
  for (;;) {
    const spaced = skipSpace(cursor);
    if (text[cursor.at] === ">") {
      cursor.at++;
      return { name, attributes, selfClosing: false };
    }
    if (text.startsWith("/>", cursor.at)) {
      cursor.at += 2;
      return { name, attributes, selfClosing: true };
    }
    if (!spaced) return refuse();
    const called = checked(attributeName, word(cursor), budget);
    const lower = asciiLower(called);
    if (lower.startsWith("on")) return forbid("an event handler attribute");
    if (lower === "srcdoc") return forbid("a srcdoc attribute");
    if (seen.has(svg ? called : lower)) return refuse();
    seen.add(svg ? called : lower);
    const after = cursor.at;
    let value = "";
    skipSpace(cursor);
    if (text[cursor.at] === "=") {
      cursor.at++;
      skipSpace(cursor);
      const quote = text[cursor.at];
      const end = quote === '"' || quote === "'" ? text.indexOf(quote, cursor.at + 1) : -1;
      if (end < 0) return refuse();
      value = decode(text.slice(cursor.at + 1, end));
      cursor.at = end + 1;
    } else cursor.at = after;
    if (URL_ATTRIBUTES.has(lower) && hostileUrl(value)) return forbid("a script or data URL");
    if (attributes.length >= budget.maxAttributesPerElement) {
      throw new DomBudgetError("maxAttributesPerElement", budget.maxAttributesPerElement);
    }
    attributes.push([called, value]);
  }
}

/** After `<!--`: the comment's data, by the rules that end one in a browser. */
function comment(cursor: Cursor): string {
  const { text } = cursor;
  const end = text.indexOf("-->", cursor.at);
  if (end < 0) return refuse();
  const data = text.slice(cursor.at, end);
  if (data.startsWith(">") || data.startsWith("->") || data.includes("--!>") || data.endsWith("<!-")) return refuse();
  cursor.at = end + 3;
  return data;
}

/** After `</`: the name must close the element now open. */
function endTag(cursor: Cursor, open: string): void {
  const name = word(cursor);
  skipSpace(cursor);
  if (asciiLower(name) !== asciiLower(open) || cursor.text[cursor.at] !== ">") refuse();
  cursor.at++;
}

interface Open {
  readonly name: string;
  readonly namespace: typeof HTML | typeof SVG;
}

/** The namespace of what is written inside `open`. */
function inside(open: Open): typeof HTML | typeof SVG {
  return open.namespace === SVG && open.name !== "foreignObject" ? SVG : HTML;
}

/** Line breaks as a browser reads them: CR LF and CR are LF. */
function lines(text: string): string {
  return text.split("\r\n").join("\n").split("\r").join("\n");
}

export function parseFragment(source: string, context: Context, budget: DomEnvBudget): Token[] {
  const { maxMarkupBytes, maxDepth, maxNodes } = budget;
  // UTF-16 length first: no string is shorter in bytes than in units.
  if (source.length > maxMarkupBytes || utf8LengthUpTo(source, maxMarkupBytes) > maxMarkupBytes) {
    throw new DomBudgetError("maxMarkupBytes", maxMarkupBytes);
  }
  if (source === "") return [];
  // A target whose content is not markup takes none.
  const target = asciiLower(context.localName);
  // `body`, `head` and `html` are refused as written, but hold markup.
  const sealed = REFUSED.has(target) && target !== "body" && target !== "head" && target !== "html";
  if (context.namespace === HTML && (sealed || VOID.has(target) || TEXT_ONLY.has(target))) {
    forbid("children of this element");
  }
  if (source.includes("\0")) refuse();

  const cursor: Cursor = { text: lines(source), budget, at: 0 };
  const { text } = cursor;
  const root: Open = { name: context.localName, namespace: context.namespace };
  const open: Open[] = [];
  const tokens: Token[] = [];
  let nodes = 0;
  let references = 0;
  const add = (token: Token): void => {
    if (++nodes > maxNodes) throw new DomBudgetError("maxNodes", maxNodes);
    if (context.depth + open.length + 1 > maxDepth) throw new DomBudgetError("maxDepth", maxDepth);
    tokens.push(token);
  };
  while (cursor.at < text.length) {
    if (text[cursor.at] !== "<") {
      const found = text.indexOf("<", cursor.at);
      const end = found < 0 ? text.length : found;
      add({ kind: "text", data: decode(text.slice(cursor.at, end)) });
      cursor.at = end;
      continue;
    }
    cursor.at++;
    if (text.startsWith("!--", cursor.at)) {
      cursor.at += 3;
      add({ kind: "comment", data: comment(cursor) });
      continue;
    }
    if (text[cursor.at] === "/") {
      cursor.at++;
      endTag(cursor, (open.pop() ?? refuse()).name);
      tokens.push({ kind: "close" });
      continue;
    }
    const outer = inside(open[open.length - 1] ?? root);
    const svg = outer === SVG || startsSvg(text, cursor.at);
    const tag = startTag(cursor, svg);
    const namespace = svg ? SVG : HTML;
    const name = svg ? tag.name : asciiLower(tag.name);
    // Radios that name a form are compared with each other (CWE-407).
    if (!svg && tag.attributes.some(([called]) => asciiLower(called) === "form")) {
      const { maxMarkupFormReferences } = budget;
      if (++references > maxMarkupFormReferences) {
        throw new DomBudgetError("maxMarkupFormReferences", maxMarkupFormReferences);
      }
    }
    add({ kind: "open", namespace, name, attributes: tag.attributes });
    const isVoid = !svg && VOID.has(name);
    if (isVoid || (svg && tag.selfClosing)) {
      tokens.push({ kind: "close" });
      continue;
    }
    if (tag.selfClosing) refuse(); // `<div/>` opens an element in a browser
    open.push({ name, namespace });
    if (!svg && EATS_NEWLINE.has(name) && text[cursor.at] === "\n") cursor.at++;
    if (!svg && TEXT_ONLY.has(name)) {
      const end = closing(text, cursor.at, name);
      if (end > cursor.at) add({ kind: "text", data: decode(text.slice(cursor.at, end)) });
      cursor.at = end;
    }
  }
  if (open.length > 0) refuse();
  return tokens;
}

/** Does the tag name at `at` read `svg`? It starts SVG content. */
function startsSvg(text: string, at: number): boolean {
  const next = text[at + 3] ?? "";
  return asciiLower(text.slice(at, at + 3)) === "svg" && (next === ">" || next === "/" || isAsciiSpace(next.charCodeAt(0)));
}

/** Where the `</name` that ends a text-only element starts. */
function closing(text: string, from: number, name: string): number {
  for (let at = text.indexOf("</", from); at >= 0; at = text.indexOf("</", at + 2)) {
    if (asciiLower(text.slice(at + 2, at + 2 + name.length)) === name) return at;
  }
  return refuse();
}

for (const helper of [refuse, forbid, codePoint, decode, hostileUrl, skipSpace, word, checked, startTag, comment]) {
  Object.freeze(helper);
}
for (const helper of [endTag, inside, lines, parseFragment, startsSvg, closing]) Object.freeze(helper);
