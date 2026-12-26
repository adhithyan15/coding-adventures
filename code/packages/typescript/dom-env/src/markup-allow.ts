/**
 * # What `innerHTML` may build
 *
 * An **allow-list**: what is not named here is refused. A deny-list has to
 * foresee every way a browser reads something differently; an allow-list only
 * has to be right about what it names.
 *
 * ```text
 *   elements     HTML_ELEMENTS, and SVG_ELEMENTS inside <svg>
 *   attributes   global, data-*, aria-*, then those of the one element
 *   URLs         http, https, mailto, tel, or relative
 *   nesting      only what a browser would not rearrange
 * ```
 *
 * A browser rearranges markup that breaks its content rules: `<p><div>` closes
 * the paragraph, a `<tr>` gets a `<tbody>`, and text in a `<select>` or a
 * foreign element can change how what follows is read. That difference is how
 * markup that looked harmless here runs there (mutation XSS, CWE-79, CWE-116),
 * so those shapes are refused rather than repaired.
 */

import { asciiLower } from "./names.js";

/** A `Set` of the words of `text`; no name finds a prototype member. */
const set = (text: string): ReadonlySet<string> => new Set(text.split(" "));

/** HTML elements that may also stand inside a paragraph. */
const PHRASING = set(
  "a abbr b bdi bdo br button canvas cite code data datalist del dfn em i img input ins kbd label mark meter " +
    "optgroup option output progress q s samp select small span strong sub sup svg textarea time u var wbr",
);

const HTML_ELEMENTS: ReadonlySet<string> = new Set([
  ...PHRASING,
  ...set(
    "address article aside blockquote caption col colgroup dd details dialog div dl dt fieldset figcaption figure " +
      "footer form h1 h2 h3 h4 h5 h6 header hgroup hr legend li main menu nav ol p pre search section summary " +
      "table tbody td tfoot th thead tr ul",
  ),
]);

export const SVG_ELEMENTS = set(
  "svg g path rect circle ellipse line polyline polygon text tspan title desc defs use symbol linearGradient " +
    "radialGradient stop clipPath mask a marker pattern filter " +
    // Filter primitives, without `feImage`, which fetches what it names, and
    // `feDropShadow`, whose capitals the HTML standard's parser does not restore.
    "feBlend feColorMatrix feComponentTransfer feComposite feConvolveMatrix feDiffuseLighting feDisplacementMap " +
    "feDistantLight feFlood feFuncA feFuncB feFuncG feFuncR feGaussianBlur feMerge feMergeNode " +
    "feMorphology feOffset fePointLight feSpecularLighting feSpotLight feTile feTurbulence",
);

/** Elements with no content and no end tag. */
export const VOID = set("area base br col embed hr img input link meta source track wbr");

/** Content that is text, whatever it looks like. */
export const TEXT_ONLY = set("textarea");

/** A browser drops one newline right after these. */
export const EATS_NEWLINE = set("pre textarea");

/** A parent that takes only these elements, and no text but space. */
const ONLY_CHILDREN: ReadonlyMap<string, ReadonlySet<string>> = new Map([
  ["table", set("caption colgroup thead tbody tfoot")],
  ["thead", set("tr")],
  ["tbody", set("tr")],
  ["tfoot", set("tr")],
  ["tr", set("td th")],
  ["colgroup", set("col")],
  ["select", set("option optgroup hr")],
  ["optgroup", set("option")],
]);

/** An element that may stand only in these parents. */
const ONLY_PARENTS: ReadonlyMap<string, ReadonlySet<string>> = new Map([
  ["caption", set("table")],
  ["colgroup", set("table")],
  ["thead", set("table")],
  ["tbody", set("table")],
  ["tfoot", set("table")],
  ["tr", set("thead tbody tfoot")],
  ["td", set("tr")],
  ["th", set("tr")],
  ["col", set("colgroup")],
  ["option", set("select optgroup datalist")],
  ["optgroup", set("select")],
]);

/** A browser closes the first of these when it meets the second inside it. */
const HEADINGS = set("h1 h2 h3 h4 h5 h6");
const NOT_WITHIN_ITSELF = set("a button form");

/** `li`, `dd` and `dt` close an earlier one unless a new list is between. */
const LIST_ITEMS: ReadonlyMap<string, { readonly closes: ReadonlySet<string>; readonly lists: ReadonlySet<string> }> =
  new Map([
    ["li", { closes: set("li"), lists: set("ul ol menu") }],
    ["dd", { closes: set("dd dt"), lists: set("dl") }],
    ["dt", { closes: set("dd dt"), lists: set("dl") }],
  ]);

/**
 * May the HTML element `name` stand here? `chain` holds the HTML elements
 * above it, outermost first, so the last is its parent.
 */
export function htmlNests(name: string, chain: readonly string[]): boolean {
  const parent = chain[chain.length - 1];
  if (parent === "option" || TEXT_ONLY.has(parent)) return false;
  const children = ONLY_CHILDREN.get(parent);
  if (children !== undefined && !children.has(name)) return false;
  const parents = ONLY_PARENTS.get(name);
  if (parents !== undefined && !parents.has(parent)) return false;
  const item = LIST_ITEMS.get(name);
  let listed = false;
  for (let i = chain.length - 1; i >= 0; i--) {
    const above = chain[i];
    if (above === "p" && !PHRASING.has(name)) return false;
    if (above === name && NOT_WITHIN_ITSELF.has(name)) return false;
    if (HEADINGS.has(above) && HEADINGS.has(name)) return false;
    if (item !== undefined && !listed) {
      if (item.lists.has(above)) listed = true;
      else if (item.closes.has(above)) return false;
    }
  }
  return true;
}

/** May text other than space stand directly in `parent`? */
export const holdsText = (parent: string): boolean => !ONLY_CHILDREN.has(parent);

/** May `innerHTML` put anything into the HTML element `name`? */
export const htmlHolds = (name: string): boolean =>
  name === "body" ||
  // An HTML element named `svg` would be read back as SVG, which holds no `<p>`.
  (name !== "svg" && HTML_ELEMENTS.has(name) && !VOID.has(name) && !TEXT_ONLY.has(name));

export const isHtmlElement = (name: string): boolean => HTML_ELEMENTS.has(name);

// ── Attributes ─────────────────────────────────────────────────────────────

const GLOBAL = set(
  "accesskey autocapitalize autofocus class contenteditable dir draggable enterkeyhint hidden id inert lang " +
    "part popover role slot spellcheck style tabindex title translate",
);

const BY_ELEMENT: ReadonlyMap<string, ReadonlySet<string>> = new Map([
  ["a", set("href target rel download hreflang type referrerpolicy")],
  ["img", set("src alt width height loading decoding referrerpolicy sizes")],
  [
    "input",
    set(
      "type name value checked disabled readonly required placeholder min max step maxlength minlength pattern " +
        "size multiple accept autocomplete list form src alt inputmode formaction formmethod " +
        "formtarget formnovalidate formenctype",
    ),
  ],
  [
    "button",
    set(
      "type name value disabled form formaction formmethod formtarget formnovalidate formenctype popovertarget " +
        "popovertargetaction",
    ),
  ],
  ["form", set("action method target enctype novalidate autocomplete name accept-charset rel")],
  ["select", set("name disabled required multiple size form autocomplete")],
  ["option", set("value selected disabled label")],
  ["optgroup", set("label disabled")],
  ["textarea", set("name rows cols placeholder disabled readonly required maxlength minlength wrap form autocomplete inputmode")],
  ["label", set("for form")],
  ["fieldset", set("disabled name form")],
  ["output", set("for name form")],
  ["progress", set("value max")],
  ["meter", set("value min max low high optimum")],
  ["ol", set("start type reversed")],
  ["li", set("value")],
  // `align` is what Markdown tables write.
  ["td", set("colspan rowspan headers align")],
  ["th", set("colspan rowspan headers scope abbr align")],
  ["col", set("span")],
  ["colgroup", set("span")],
  ["time", set("datetime")],
  ["data", set("value")],
  ["del", set("datetime cite")],
  ["ins", set("datetime cite")],
  ["blockquote", set("cite")],
  ["q", set("cite")],
  ["details", set("open name")],
  ["dialog", set("open")],
  ["canvas", set("width height")],
]);

/** SVG names keep their case: a browser would rewrite any other spelling. */
const SVG_GLOBAL = set("class id lang role style tabindex");

const SVG_ATTRIBUTES = set(
  "alignment-baseline clip-path clip-rule color cursor display dominant-baseline fill fill-opacity fill-rule " +
    "font-family font-size font-style font-weight letter-spacing mask opacity overflow paint-order pointer-events " +
    "shape-rendering stop-color stop-opacity stroke stroke-dasharray stroke-dashoffset stroke-linecap " +
    "stroke-linejoin stroke-miterlimit stroke-opacity stroke-width text-anchor transform vector-effect visibility " +
    "x y x1 y1 x2 y2 cx cy r rx ry fx fy fr d points dx dy rotate width height offset version focusable " +
    "textLength lengthAdjust viewBox preserveAspectRatio pathLength gradientUnits gradientTransform spreadMethod " +
    "clipPathUnits maskUnits maskContentUnits " +
    // Markers, patterns and filters.
    "marker-start marker-mid marker-end markerWidth markerHeight markerUnits refX refY orient patternUnits " +
    "patternContentUnits patternTransform filter filterUnits primitiveUnits in in2 result mode type values " +
    "tableValues slope intercept amplitude exponent operator k1 k2 k3 k4 order kernelMatrix divisor bias targetX " +
    "targetY edgeMode kernelUnitLength preserveAlpha surfaceScale diffuseConstant specularConstant " +
    "specularExponent scale xChannelSelector yChannelSelector azimuth elevation flood-color flood-opacity " +
    "lighting-color color-interpolation color-interpolation-filters stdDeviation radius baseFrequency numOctaves " +
    "seed stitchTiles z pointsAtX pointsAtY pointsAtZ limitingConeAngle",
);

/** A namespace declaration may only say what is already so. */
const DECLARATIONS: ReadonlyMap<string, string> = new Map([
  ["xmlns", "http://www.w3.org/2000/svg"],
  ["xmlns:xlink", "http://www.w3.org/1999/xlink"],
]);

const URL_ATTRIBUTES = set("action cite formaction href src xlink:href");
const SCHEMES = set("http https mailto tel");

/** `data-…` or `aria-…`, with something after the dash. */
const isPrefixed = (name: string): boolean =>
  name.length > 5 && (name.startsWith("data-") || name.startsWith("aria-"));

/**
 * A relative URL, or one of the four schemes. Spaces and controls are ignored
 * wherever a browser might ignore them, which is stricter than it is.
 */
export function allowedUrl(value: string): boolean {
  let scheme = "";
  for (let i = 0; i < value.length; i++) {
    const unit = value.charCodeAt(i);
    if (unit <= 0x20) continue;
    if (unit === 0x3a) return scheme === "" || SCHEMES.has(scheme);
    const letter = (unit | 0x20) >= 0x61 && (unit | 0x20) <= 0x7a;
    const later = (unit >= 0x30 && unit <= 0x39) || unit === 0x2b || unit === 0x2d || unit === 0x2e;
    if (!letter && !(later && scheme !== "")) return true; // no scheme: relative
    scheme += letter ? String.fromCharCode(unit | 0x20) : value[i];
  }
  return true;
}

/**
 * May `element` carry this attribute with this (decoded) value? HTML names are
 * given in lower case; SVG names as written.
 */
export function allowedAttribute(svg: boolean, element: string, name: string, value: string): boolean {
  if (svg) {
    // A reference within this document only: nothing else is fetched.
    const href = name === "href" || name === "xlink:href";
    if (element === "use" && href) return value.startsWith("#");
    if (element === "a" && (href || name === "target" || name === "rel")) return !href || allowedUrl(value);
    if (element === "svg" && DECLARATIONS.has(name)) return DECLARATIONS.get(name) === value;
    // A browser lower-cases `data-X` here as everywhere.
    return SVG_GLOBAL.has(name) || SVG_ATTRIBUTES.has(name) || (isPrefixed(name) && name === asciiLower(name));
  }
  if (!GLOBAL.has(name) && !isPrefixed(name) && BY_ELEMENT.get(element)?.has(name) !== true) return false;
  return !URL_ATTRIBUTES.has(name) || allowedUrl(value);
}

for (const helper of [set, htmlNests, holdsText, htmlHolds, isHtmlElement, isPrefixed, allowedUrl, allowedAttribute]) {
  Object.freeze(helper);
}
