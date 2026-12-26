/**
 * # Where an element's style comes from
 *
 * `element.style` is the `style` attribute. `getComputedStyle` is that plus a
 * small table for `display` and `visibility`, which Testing Library asks about
 * to decide what a user could see:
 *
 * ```text
 *   display:    the inline value, else none if [hidden] or never rendered,
 *               else the usual one for the tag
 *   visibility: the inline value, else the nearest ancestor's, else visible
 * ```
 *
 * No stylesheet and no cascade (BR05 §6.5).
 */
import { attributeOf, isElement, isHTML, setAttributeOf, tagOf } from "./element.js";
import type { Element } from "./element.js";
import { parentOf, work } from "./node.js";
import type { Realm } from "./realm.js";
import { CSSStyleDeclaration, parseDeclarations, writeDeclarations } from "./style.js";
import type { Declaration } from "./style.js";
import { CONSTRUCT } from "./target.js";

/** HTML elements a browser gives `display: none`. */
const NOT_RENDERED: ReadonlySet<string> = new Set(
  "area base datalist head link meta noembed noframes param script source style template title track".split(" "),
);

/** HTML elements whose usual `display` is not `inline`. */
const DISPLAY: ReadonlyMap<string, string> = new Map([
  ...(
    "address article aside blockquote body center dd details dialog dir div dl dt fieldset figcaption figure " +
    "footer form h1 h2 h3 h4 h5 h6 header hgroup hr html legend main menu nav ol p pre search section summary ul"
  )
    .split(" ")
    .map((tag): [string, string] => [tag, "block"]),
  ...["button", "input", "select", "textarea"].map((tag): [string, string] => [tag, "inline-block"]),
  ["li", "list-item"],
  ["table", "table"],
  ["caption", "table-caption"],
  ["colgroup", "table-column-group"],
  ["col", "table-column"],
  ["thead", "table-header-group"],
  ["tbody", "table-row-group"],
  ["tfoot", "table-footer-group"],
  ["tr", "table-row"],
  ["td", "table-cell"],
  ["th", "table-cell"],
]);

type Read = () => Map<string, Declaration>;

/** An element's declarations, parsed again only when the attribute changes. */
function reader(realm: Realm, element: Element): Read {
  let text: string | null = null;
  let parsed = new Map<string, Declaration>();
  return () => {
    const now = attributeOf(element, "style") ?? "";
    if (now !== text) {
      work(element, now.length);
      parsed = parseDeclarations(now, realm.budget.maxStyleDeclarations);
      text = now;
    }
    return parsed;
  };
}

/** `element.style`. */
export function inlineStyle(realm: Realm, element: Element): CSSStyleDeclaration {
  const read = reader(realm, element);
  return new CSSStyleDeclaration(
    CONSTRUCT,
    Object.freeze({
      get: (name: string) => read().get(name)?.value ?? "",
      set(name: string, value: string, important: boolean): void {
        const declarations = new Map(read());
        const old = declarations.get(name);
        if (value === "") {
          if (old === undefined) return;
          declarations.delete(name);
        } else {
          if (old?.value === value && old.important === important) return;
          declarations.set(name, { value, important });
          const max = realm.budget.maxStyleDeclarations;
          // Read it back before storing it: the next read must not refuse.
          parseDeclarations(writeDeclarations(declarations), max);
        }
        const text = writeDeclarations(declarations);
        work(element, text.length);
        setAttributeOf(element, "style", text);
      },
    }),
  );
}

const inline = (realm: Realm, element: Element, name: string): string =>
  reader(realm, element)().get(name)?.value ?? "";

/** Keywords that ask for the value an element would have had anyway. */
const WIDE: ReadonlySet<string> = new Set(["", "inherit", "initial", "unset", "revert", "revert-layer"]);

function display(realm: Realm, element: Element): string {
  const own = inline(realm, element, "display");
  if (!WIDE.has(own)) return own;
  if (!isHTML(element)) return "inline";
  if (attributeOf(element, "hidden") !== null || NOT_RENDERED.has(tagOf(element))) return "none";
  return DISPLAY.get(tagOf(element)) ?? "inline";
}

function visibility(realm: Realm, element: Element): string {
  let steps = 0;
  let found = "visible";
  for (let at = element as ReturnType<typeof parentOf>; at !== null && isElement(at); at = parentOf(at)) {
    steps++;
    const own = inline(realm, at, "visibility");
    if (own === "visible" || own === "hidden" || own === "collapse") {
      found = own;
      break;
    }
  }
  work(element, steps);
  return found;
}

/** `window.getComputedStyle`: read-only, and read again at each question. */
export function computedStyle(realm: Realm, element: Element, pseudo: unknown): CSSStyleDeclaration {
  // A pseudo-element has no inline style, and nothing else is known of it.
  const ofPseudo = pseudo !== null && pseudo !== undefined && `${pseudo}`.startsWith(":");
  return new CSSStyleDeclaration(
    CONSTRUCT,
    Object.freeze({
      set: null,
      get(name: string): string {
        if (ofPseudo) return "";
        if (name === "display") return display(realm, element);
        if (name === "visibility") return visibility(realm, element);
        return inline(realm, element, name);
      },
    }),
  );
}

for (const helper of [reader, inlineStyle, inline, display, visibility, computedStyle]) Object.freeze(helper);
