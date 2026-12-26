/**
 * # The strict fragment parser (BR05 §6.4)
 *
 * `innerHTML` turns a string into structure, which is where markup injection
 * happens (CWE-79). So this reads a **small, exact subset** of HTML and SVG,
 * the names and shapes listed in `markup-allow.ts`, and refuses everything
 * else. It never repairs.
 *
 * ```text
 *   fragment = (text | element | comment)*
 *   element  = "<" name (SPACE name (= "value" | = 'value')?)* "/"? ">"
 *              fragment "</" name ">"
 *   text     = no "<"; "&" only as &amp; &lt; &gt; &quot; &apos; &nbsp;
 *              &#123; or &#x1F600;
 * ```
 *
 * The aim is that what is accepted reads the same in a browser. Tests compare
 * it with `parse5` on generated strings; that is evidence, not a proof.
 *
 * The result is a flat list of tokens, so nothing here touches a tree: a
 * refused string changes nothing. One pass, no regular expression, no
 * recursion (CWE-1333, CWE-674); length, depth and node count are limited
 * (CWE-400, CWE-770). Errors never quote the input (CWE-117).
 */
import { DomBudgetError, DomRefusedError, DomSyntaxError } from "./errors.js";
import type { DomEnvBudget } from "./budget.js";
import {
  allowedAttribute,
  EATS_NEWLINE,
  holdsText,
  htmlHolds,
  htmlNests,
  isHtmlElement,
  SVG_ELEMENTS,
  TEXT_ONLY,
  VOID,
} from "./markup-allow.js";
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
  /** The HTML elements from the root down to it, itself included if it is one. */
  readonly ancestors: readonly string[];
}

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
  // NUL, surrogates, the controls a browser would read as something else, and
  // CR, which would not survive being written out and read again.
  if (code === 0 || code === 13 || (code >= 0xd800 && code <= 0xdfff) || (code >= 0x7f && code <= 0x9f)) {
    return refuse();
  }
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

/** After `<`: a start tag. Only its form is read here. */
function startTag(cursor: Cursor): Tag {
  const { text, budget } = cursor;
  const name = checked(elementName, word(cursor), budget);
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
    // A browser lower-cases first, so two spellings are one attribute.
    if (seen.has(asciiLower(called))) return refuse();
    seen.add(asciiLower(called));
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

/** The namespace and name a start tag makes inside `parent`, or a refusal. */
function place(tag: Tag, parent: Open, chain: readonly string[]): Open {
  const svg = parent.namespace === SVG || asciiLower(tag.name) === "svg";
  if (!svg) {
    const name = asciiLower(tag.name);
    if (!isHtmlElement(name)) return forbid("an element");
    if (!htmlNests(name, chain)) return forbid("nesting a browser would rearrange");
    return { name, namespace: HTML };
  }
  // `<SVG>` opens SVG content as `<svg>` does; within it, case is exact.
  const name = parent.namespace === SVG ? tag.name : "svg";
  if (!SVG_ELEMENTS.has(name)) return forbid("an element");
  // `title` and `desc` are read as HTML by a browser: they hold text only.
  if (parent.namespace === SVG && (parent.name === "title" || parent.name === "desc")) {
    return forbid("an element");
  }
  if (parent.namespace === HTML && !htmlNests("svg", chain)) return forbid("nesting a browser would rearrange");
  return { name, namespace: SVG };
}

/** Refuse an attribute the element may not have. */
function permit(element: Open, attributes: Tag["attributes"]): void {
  const svg = element.namespace === SVG;
  for (const [called, value] of attributes) {
    const name = svg ? called : asciiLower(called);
    if (!allowedAttribute(svg, element.name, name, value)) forbid("an attribute or its value");
  }
}

/** Line breaks as a browser reads them: CR LF and CR are LF. */
function lines(text: string): string {
  return text.split("\r\n").join("\n").split("\r").join("\n");
}

export function parseFragment(source: string, context: Context, budget: DomEnvBudget): Token[] {
  const { maxMarkupBytes, maxDepth, maxNodes, maxMarkupFormReferences } = budget;
  // UTF-16 length first: no string is shorter in bytes than in units.
  if (source.length > maxMarkupBytes || utf8LengthUpTo(source, maxMarkupBytes) > maxMarkupBytes) {
    throw new DomBudgetError("maxMarkupBytes", maxMarkupBytes);
  }
  if (source === "") return [];
  // The target must itself be one whose content a browser reads as written.
  const holds =
    context.namespace === SVG ? SVG_ELEMENTS.has(context.localName) : htmlHolds(context.localName);
  if (!holds) forbid("children of this element");
  if (source.includes("\0")) refuse();

  const cursor: Cursor = { text: lines(source), budget, at: 0 };
  const { text } = cursor;
  const root: Open = { name: context.localName, namespace: context.namespace };
  const open: Open[] = [];
  /** The HTML element names above, kept beside `open`. */
  const chain: string[] = [...context.ancestors];
  const tokens: Token[] = [];
  let nodes = 0;
  let references = 0;
  const add = (token: Token): void => {
    if (++nodes > maxNodes) throw new DomBudgetError("maxNodes", maxNodes);
    if (context.depth + open.length + 1 > maxDepth) throw new DomBudgetError("maxDepth", maxDepth);
    tokens.push(token);
  };
  const addText = (data: string, parent: Open): void => {
    if (parent.namespace === HTML && !holdsText(parent.name) && !isSpace(data)) {
      forbid("text a browser would move");
    }
    add({ kind: "text", data });
  };
  while (cursor.at < text.length) {
    const parent = open[open.length - 1] ?? root;
    if (text[cursor.at] !== "<") {
      const found = text.indexOf("<", cursor.at);
      const end = found < 0 ? text.length : found;
      addText(decode(text.slice(cursor.at, end)), parent);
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
      const closed = open.pop() ?? refuse();
      endTag(cursor, closed.name);
      if (closed.namespace === HTML) chain.pop();
      tokens.push({ kind: "close" });
      continue;
    }
    const tag = startTag(cursor);
    const element = place(tag, parent, chain);
    const { name, namespace } = element;
    const svg = namespace === SVG;
    permit(element, tag.attributes);
    // Radios that name a form are compared with each other (CWE-407).
    if (!svg && tag.attributes.some(([called]) => asciiLower(called) === "form")) {
      if (++references > maxMarkupFormReferences) {
        throw new DomBudgetError("maxMarkupFormReferences", maxMarkupFormReferences);
      }
    }
    add({ kind: "open", namespace, name, attributes: tag.attributes });
    if ((!svg && VOID.has(name)) || (svg && tag.selfClosing)) {
      tokens.push({ kind: "close" });
      continue;
    }
    if (tag.selfClosing) refuse(); // `<div/>` opens an element in a browser
    open.push(element);
    if (!svg) chain.push(name);
    if (!svg && EATS_NEWLINE.has(name)) {
      if (text[cursor.at] === "\n") cursor.at++;
      // A second one would be lost when what is written out is read again.
      if (text[cursor.at] === "\n" || text.startsWith("&#10;", cursor.at)) refuse();
    }
    if (!svg && TEXT_ONLY.has(name)) {
      const end = closing(text, cursor.at, name);
      if (end > cursor.at) {
        const data = decode(text.slice(cursor.at, end));
        if (data.startsWith("\n")) refuse();
        add({ kind: "text", data });
      }
      cursor.at = end;
    }
  }
  if (open.length > 0) refuse();
  return tokens;
}

/** Only the characters HTML counts as space. */
function isSpace(text: string): boolean {
  for (let i = 0; i < text.length; i++) if (!isAsciiSpace(text.charCodeAt(i))) return false;
  return true;
}

/** Where the `</name` that ends a text-only element starts. */
function closing(text: string, from: number, name: string): number {
  for (let at = text.indexOf("</", from); at >= 0; at = text.indexOf("</", at + 2)) {
    if (asciiLower(text.slice(at + 2, at + 2 + name.length)) === name) return at;
  }
  return refuse();
}

for (const helper of [refuse, forbid, codePoint, decode, skipSpace, word, checked, startTag, comment]) {
  Object.freeze(helper);
}
for (const helper of [endTag, place, permit, lines, parseFragment, isSpace, closing]) Object.freeze(helper);
