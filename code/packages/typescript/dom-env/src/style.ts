/**
 * # Inline style (BR05 §6.5)
 *
 * There is no CSS engine: no stylesheet, no cascade, no value grammar. The
 * `style` **attribute** is the only store, and `element.style` reads and
 * rewrites it, so `setAttribute`, the serializer and `style` cannot disagree.
 *
 * ```text
 *   style="color: red; margin: 0"  ◄──►  style.color, style.margin
 * ```
 *
 * A value is kept as written (trimmed): nothing turns `#000` into `rgb(…)` or
 * `0` into `0px`. It is refused, silently as a browser refuses an invalid
 * value, when it could end its declaration and start another (`;`, `!`,
 * braces, an unclosed quote or bracket), so one property cannot set a second
 * (CWE-74).
 *
 * The declaration list is read in one pass with no regular expression
 * (CWE-1333), into a `Map` (CWE-1321), and its length is limited (CWE-400).
 */
import { DomBudgetError, DomError } from "./errors.js";
import { asciiLower, isAsciiSpace, requireArgument } from "./names.js";
import { CONSTRUCT } from "./target.js";

/** The properties that have a named accessor; a custom `--x` needs none. */
const NAMES = (
  "align-content align-items align-self all animation animation-delay animation-direction animation-duration " +
  "animation-fill-mode animation-iteration-count animation-name animation-play-state animation-timing-function " +
  "appearance aspect-ratio backdrop-filter backface-visibility background background-attachment " +
  "background-blend-mode background-clip background-color background-image background-origin background-position " +
  "background-position-x background-position-y background-repeat background-size block-size border " +
  "border-block border-block-end border-block-start border-bottom border-bottom-color border-bottom-left-radius " +
  "border-bottom-right-radius border-bottom-style border-bottom-width border-collapse border-color border-image " +
  "border-inline border-inline-end border-inline-start border-left border-left-color border-left-style " +
  "border-left-width border-radius border-right border-right-color border-right-style border-right-width " +
  "border-spacing border-style border-top border-top-color border-top-left-radius border-top-right-radius " +
  "border-top-style border-top-width border-width bottom box-shadow box-sizing break-after break-before " +
  "break-inside caption-side caret-color clear clip clip-path color color-scheme column-count column-fill " +
  "column-gap column-rule column-rule-color column-rule-style column-rule-width column-span column-width columns " +
  "contain container container-name container-type content content-visibility counter-increment counter-reset " +
  "cursor direction display dominant-baseline empty-cells fill fill-opacity fill-rule filter flex flex-basis " +
  "flex-direction flex-flow flex-grow flex-shrink flex-wrap float font font-family font-feature-settings " +
  "font-kerning font-size font-size-adjust font-stretch font-style font-variant font-variant-numeric " +
  "font-variation-settings font-weight gap grid grid-area grid-auto-columns grid-auto-flow grid-auto-rows " +
  "grid-column grid-column-end grid-column-start grid-row grid-row-end grid-row-start grid-template " +
  "grid-template-areas grid-template-columns grid-template-rows height hyphens image-rendering inline-size inset " +
  "inset-block inset-inline isolation justify-content justify-items justify-self left letter-spacing line-break " +
  "line-height list-style list-style-image list-style-position list-style-type margin margin-block " +
  "margin-block-end margin-block-start margin-bottom margin-inline margin-inline-end margin-inline-start " +
  "margin-left margin-right margin-top mask max-block-size max-height max-inline-size max-width min-block-size " +
  "min-height min-inline-size min-width mix-blend-mode object-fit object-position offset opacity order orphans " +
  "outline outline-color outline-offset outline-style outline-width overflow overflow-anchor overflow-wrap " +
  "overflow-x overflow-y overscroll-behavior overscroll-behavior-x overscroll-behavior-y padding padding-block " +
  "padding-block-end padding-block-start padding-bottom padding-inline padding-inline-end padding-inline-start " +
  "padding-left padding-right padding-top page-break-after page-break-before page-break-inside paint-order " +
  "perspective perspective-origin place-content place-items place-self pointer-events position quotes resize " +
  "right rotate row-gap scale scroll-behavior scroll-margin scroll-padding scroll-snap-align scroll-snap-stop " +
  "scroll-snap-type scrollbar-color scrollbar-gutter scrollbar-width shape-rendering stop-color stop-opacity " +
  "stroke stroke-dasharray stroke-dashoffset stroke-linecap stroke-linejoin stroke-miterlimit stroke-opacity " +
  "stroke-width tab-size table-layout text-align text-align-last text-anchor text-decoration " +
  "text-decoration-color text-decoration-line text-decoration-style text-decoration-thickness text-indent " +
  "text-overflow text-rendering text-shadow text-transform text-underline-offset text-wrap top touch-action " +
  "transform transform-box transform-origin transform-style transition transition-delay transition-duration " +
  "transition-property transition-timing-function translate unicode-bidi user-select vector-effect " +
  "vertical-align visibility white-space widows width will-change word-break word-spacing word-wrap " +
  "writing-mode z-index zoom -webkit-appearance -webkit-box-orient -webkit-font-smoothing -webkit-line-clamp " +
  "-webkit-mask -webkit-overflow-scrolling -webkit-tap-highlight-color -webkit-text-fill-color " +
  "-webkit-text-stroke -webkit-transform -webkit-transition -webkit-user-select"
).split(" ");

const KNOWN: ReadonlySet<string> = new Set(NAMES);

/** `border-top-width` as script spells it: `borderTopWidth`. */
function camel(name: string): string {
  const [first, ...rest] = (name.startsWith("-") ? name.slice(1) : name).split("-");
  return first + rest.map((part) => part[0].toUpperCase() + part.slice(1)).join("");
}

export interface Declaration {
  readonly value: string;
  readonly important: boolean;
}

/** The name as stored, or `null` if it names no property. */
export function propertyName(name: string): string | null {
  if (name.startsWith("--")) return isCustom(name) ? name : null;
  const lower = asciiLower(name);
  return KNOWN.has(lower) ? lower : null;
}

/** A custom name may hold nothing that would end it when written out. */
function isCustom(name: string): boolean {
  for (let i = 0; i < name.length; i++) {
    const unit = name.charCodeAt(i);
    if (unit <= 0x20 || ":;!{}()[]\"'\\/".includes(name[i])) return false;
  }
  return true;
}

interface Scan {
  /** The index of the `;` that ends the declaration, or the length. */
  readonly end: number;
  /** The first top-level `!`, or -1. */
  readonly bang: number;
  /** Comments removed. */
  readonly text: string;
  /** Every quote and bracket closed, in order, and no top-level brace. */
  readonly sound: boolean;
}

/** Read from `from` to the end of one declaration. */
function scan(text: string, from: number): Scan {
  let out = "";
  let bang = -1;
  let quote = "";
  let sound = true;
  const closers: string[] = [];
  let i = from;
  for (; i < text.length; i++) {
    const char = text[i];
    if (char === "\\") {
      // Nothing to escape, or a line break, which CSS does not escape.
      const newline = quote === "" && "\n\r\f".includes(text[i + 1] ?? "");
      if (i + 1 >= text.length || newline) sound = false;
      out += char + (text[++i] ?? "");
      continue;
    }
    if (quote !== "") {
      if (char === quote) quote = "";
      else if (char === "\n" || char === "\r" || char === "\f") sound = false;
    } else if (char === "/" && text[i + 1] === "*") {
      const close = text.indexOf("*/", i + 2);
      if (close < 0) sound = false;
      i = close < 0 ? text.length : close + 1;
      out += " ";
      continue;
    } else if (char === '"' || char === "'") quote = char;
    else if (char === "(") closers.push(")");
    else if (char === "[") closers.push("]");
    else if (char === "{") {
      closers.push("}");
      sound = false;
    } else if (closers.length > 0) {
      if (char === closers[closers.length - 1]) closers.pop();
    } else if (char === ";") break;
    else if (char === ")" || char === "]" || char === "}") sound = false;
    else if (char === "!" && bang < 0) bang = out.length;
    out += char;
  }
  return { end: Math.min(i, text.length), bang, text: out, sound: sound && quote === "" && closers.length === 0 };
}

/** Is the character at `at` preceded by an odd number of backslashes? */
function escapes(text: string, at: number): boolean {
  let count = 0;
  while (count < at && text[at - count - 1] === "\\") count++;
  return count % 2 === 1;
}

function trim(text: string): string {
  let from = 0;
  let to = text.length;
  while (from < to && isAsciiSpace(text.charCodeAt(from))) from++;
  // Space after an odd number of backslashes is escaped: it is part of the
  // value, and without it the backslash would escape the `;` written next.
  while (to > from && isAsciiSpace(text.charCodeAt(to - 1)) && !escapes(text, to - 1)) to--;
  return text.slice(from, to);
}

/** The value if it can be one declaration's whole value, else `null`. */
export function propertyValue(value: string): string | null {
  const found = scan(value, 0);
  // A backslash with nothing left to escape is unsound, and `trim` never
  // makes one.
  return found.sound && found.bang < 0 && found.end === value.length ? trim(found.text) : null;
}

/** The two properties whose keywords are read, by `getComputedStyle`. */
const KEYWORDS: ReadonlyMap<string, ReadonlySet<string>> = new Map(
  [
    [
      "display",
      "none block inline inline-block flex inline-flex grid inline-grid table inline-table table-row-group " +
        "table-header-group table-footer-group table-row table-cell table-column-group table-column " +
        "table-caption list-item contents flow-root flow run-in ruby -webkit-box -webkit-inline-box",
    ],
    ["visibility", "visible hidden collapse"],
  ].map(([name, words]) => [name, new Set(`${words} inherit initial unset revert revert-layer`.split(" "))]),
);

/**
 * The value as stored: a `display` or `visibility` keyword in lower case, and
 * `null` for one that is neither a keyword nor a `var(…)`, so that the
 * declaration before it stands, as in a browser.
 */
export function keyword(name: string, value: string): string | null {
  const allowed = KEYWORDS.get(name);
  if (allowed === undefined || value === "") return value;
  const lower = asciiLower(value);
  if (lower.startsWith("var(")) return value;
  if (allowed.has(lower)) return lower;
  return name === "display" ? displayWords(lower) : null;
}

const OUTER: ReadonlySet<string> = new Set("block inline run-in".split(" "));
const INNER: ReadonlySet<string> = new Set("flow flow-root table flex grid ruby".split(" "));

/**
 * `display` written as parts, in any order, each at most once: an outer and an
 * inner type (`inline flow-root`), with `list-item` allowed beside a flowing
 * one. Returned one space apart, or `null`. A keyword spelled with a CSS
 * escape matches nothing here or above, so it is always ignored.
 */
function displayWords(value: string): string | null {
  const words: string[] = [];
  let word = "";
  for (let i = 0; i <= value.length; i++) {
    if (i < value.length && !isAsciiSpace(value.charCodeAt(i))) word += value[i];
    else if (word !== "") {
      words.push(word);
      word = "";
    }
  }
  let outer = 0;
  let inner = 0;
  let item = 0;
  let flowing = true;
  for (const part of words) {
    if (OUTER.has(part)) outer++;
    else if (INNER.has(part)) {
      inner++;
      flowing = part === "flow" || part === "flow-root";
    } else if (part === "list-item") item++;
    else return null;
  }
  const once = words.length > 1 && outer <= 1 && inner <= 1 && item <= 1;
  return once && (item === 0 || flowing) ? words.join(" ") : null;
}

/**
 * A `style` attribute as a map, later declarations winning unless an earlier
 * one is `!important`. Anything malformed is skipped, as CSS does.
 */
export function parseDeclarations(text: string, max: number): Map<string, Declaration> {
  const found = new Map<string, Declaration>();
  for (let from = 0; from < text.length; ) {
    const part = scan(text, from);
    from = part.end + 1;
    const colon = part.text.indexOf(":");
    if (colon < 0 || !part.sound) continue;
    const name = propertyName(trim(part.text.slice(0, colon)));
    if (name === null) continue;
    const important = part.bang > colon;
    if (important && asciiLower(trim(part.text.slice(part.bang + 1))) !== "important") continue;
    const written = trim(part.text.slice(colon + 1, important ? part.bang : part.text.length));
    const value = keyword(name, written);
    if (value === null || value === "" || (!important && found.get(name)?.important === true)) continue;
    if (!found.has(name) && found.size >= max) throw new DomBudgetError("maxStyleDeclarations", max);
    found.set(name, { value, important });
  }
  return found;
}

export function writeDeclarations(declarations: ReadonlyMap<string, Declaration>): string {
  const parts: string[] = [];
  for (const [name, { value, important }] of declarations) {
    parts.push(`${name}: ${value}${important ? " !important" : ""};`);
  }
  return parts.join(" ");
}

/** Where a declaration object reads and writes. */
export interface StyleSource {
  get(name: string): string;
  /** `""` removes. The name and value are already checked. */
  /** `null` for a computed style, which refuses every write. */
  readonly set: ((name: string, value: string, important: boolean) => void) | null;
}

/** `element.style` and what `getComputedStyle` returns. */
export class CSSStyleDeclaration {
  readonly #source: StyleSource;

  static {
    for (const name of NAMES) {
      const accessor: PropertyDescriptor = {
        get: Object.freeze(function (this: CSSStyleDeclaration): string {
          return this.#source.get(name);
        }),
        set: Object.freeze(function (this: CSSStyleDeclaration, value: unknown): void {
          this.#write(name, value, false);
        }),
      };
      Object.defineProperty(CSSStyleDeclaration.prototype, camel(name), accessor);
      // `float` is `cssFloat` too, and a `-webkit-` name has two spellings.
      if (name === "float") Object.defineProperty(CSSStyleDeclaration.prototype, "cssFloat", accessor);
      if (name.startsWith("-")) {
        const capital = camel(name);
        Object.defineProperty(CSSStyleDeclaration.prototype, capital[0].toUpperCase() + capital.slice(1), accessor);
      }
    }
  }

  constructor(key: typeof CONSTRUCT, source: StyleSource) {
    if (key !== CONSTRUCT) throw new TypeError("Illegal constructor");
    this.#source = source;
  }

  /** `null` removes, like `""`; an unusable value changes nothing. */
  #write(name: string | null, value: unknown, important: boolean): void {
    const text = value === null ? "" : `${value}`;
    const { set } = this.#source;
    if (set === null) throw new DomError("NoModificationAllowedError", "style");
    const read = value === undefined ? null : propertyValue(text);
    const checked = read === null || name === null ? null : keyword(name, read);
    if (name !== null && checked !== null) set(name, checked, important);
  }

  getPropertyValue(property: string): string {
    this.#source;
    requireArgument(arguments.length, "getPropertyValue");
    const name = propertyName(`${property}`);
    return name === null ? "" : this.#source.get(name);
  }

  setProperty(property: string, value: unknown, priority: unknown = ""): void {
    this.#source;
    requireArgument(arguments.length < 2 ? 0 : arguments.length, "setProperty");
    const name = propertyName(`${property}`);
    const wanted = priority === null || priority === undefined ? "" : asciiLower(`${priority}`);
    if (wanted === "" || wanted === "important") this.#write(name, value, wanted === "important");
  }
}

for (const helper of [camel, propertyName, isCustom, scan, escapes, trim, propertyValue, keyword, displayWords, parseDeclarations, writeDeclarations]) {
  Object.freeze(helper);
}
Object.freeze(CSSStyleDeclaration.prototype);
Object.freeze(CSSStyleDeclaration);
