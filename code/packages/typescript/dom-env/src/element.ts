/**
 * # Elements
 *
 * An element is a node with a name, a namespace and attributes. HTML and SVG
 * only (BR05 §6.3). HTML reports `tagName` in upper case; SVG keeps the case
 * it was given.
 *
 * Safety comes from **inertness** (BR05 §2.1): an `iframe` has no browsing
 * context and loads nothing, a `style` holds text that nothing parses, an
 * `img` fetches nothing. The one refusal is `script`, at creation.
 *
 * The HTML subclasses below have no working members of their own yet. They
 * exist now because libraries test `instanceof`, and because a control's
 * accessors live on its *immediate* prototype (BR05 §6.2): the reservations
 * at the end of this file sit exactly where the accessors will.
 */
import { AttributeStore, createTokenList } from "./attributes.js";
import type { Attr, DOMTokenList, NamedNodeMap } from "./attributes.js";
import type { DomEnvBudget } from "./budget.js";
import { EVENT_HANDLERS, reserve } from "./later.js";
import { asciiUpper } from "./names.js";
import { budgetOf, charge, CONSTRUCT, Node, work } from "./node.js";

export const HTML_NAMESPACE = "http://www.w3.org/1999/xhtml";
export const SVG_NAMESPACE = "http://www.w3.org/2000/svg";
export type ElementNamespace = typeof HTML_NAMESPACE | typeof SVG_NAMESPACE;

export class Element extends Node {
  readonly #namespace: ElementNamespace;
  readonly #localName: string;
  readonly #tagName: string;
  readonly #attributes: AttributeStore;
  #classList: { list: DOMTokenList; forget: () => void } | null = null;

  constructor(
    key: typeof CONSTRUCT,
    document: Node,
    budget: DomEnvBudget,
    namespace: ElementNamespace,
    localName: string,
  ) {
    super(key, 1, document, budget);
    this.#namespace = namespace;
    this.#localName = localName;
    this.#tagName = namespace === HTML_NAMESPACE ? asciiUpper(localName) : localName;
    this.#attributes = new AttributeStore(
      budgetOf(this),
      namespace === HTML_NAMESPACE,
      (delta) => charge(this, delta),
      (name) => {
        if (name === "class") this.#classList?.forget();
      },
    );
  }

  get namespaceURI(): ElementNamespace {
    return this.#namespace;
  }

  get localName(): string {
    return this.#localName;
  }

  get tagName(): string {
    return this.#tagName;
  }

  override get nodeName(): string {
    return this.#tagName;
  }

  // ── Attributes ──────────────────────────────────────────────────────────

  getAttribute(name: string): string | null {
    return this.#attributes.find(name)?.value ?? null;
  }

  setAttribute(name: string, value: string): void {
    this.#attributes.set(name, value);
  }

  removeAttribute(name: string): void {
    this.#attributes.remove(name);
  }

  hasAttribute(name: string): boolean {
    return this.#attributes.find(name) !== null;
  }

  getAttributeNode(name: string): Attr | null {
    return this.#attributes.find(name);
  }

  get attributes(): NamedNodeMap {
    return this.#attributes.map;
  }

  get id(): string {
    return this.getAttribute("id") ?? "";
  }

  set id(value: string) {
    this.setAttribute("id", value);
  }

  get className(): string {
    return this.getAttribute("class") ?? "";
  }

  set className(value: string) {
    this.setAttribute("class", value);
  }

  get classList(): DOMTokenList {
    this.#classList ??= createTokenList(
      Object.freeze({
        // The stored value itself: what is cached must be what is counted.
        read: () => this.#attributes.find("class")?.value ?? null,
        write: (value: string) => this.setAttribute("class", value),
        worked: (characters: number) => work(this, characters),
      }),
    );
    return this.#classList.list;
  }
}

export class HTMLElement extends Element {}
export class SVGElement extends Element {}
export class HTMLAnchorElement extends HTMLElement {}
export class HTMLButtonElement extends HTMLElement {}
export class HTMLCanvasElement extends HTMLElement {}
export class HTMLFormElement extends HTMLElement {}
export class HTMLInputElement extends HTMLElement {}
export class HTMLLabelElement extends HTMLElement {}
export class HTMLOptionElement extends HTMLElement {}
export class HTMLSelectElement extends HTMLElement {}
export class HTMLStyleElement extends HTMLElement {}
export class HTMLTextAreaElement extends HTMLElement {}

/** A frame with no browsing context: there is nothing inside to reach. */
export class HTMLIFrameElement extends HTMLElement {
  get contentDocument(): null {
    return null;
  }

  get contentWindow(): null {
    return null;
  }
}

/** Every element class, under the name it has on a browser's `window`. */
export const ELEMENT_CLASSES = Object.freeze({
  Element,
  HTMLElement,
  HTMLAnchorElement,
  HTMLButtonElement,
  HTMLCanvasElement,
  HTMLFormElement,
  HTMLIFrameElement,
  HTMLInputElement,
  HTMLLabelElement,
  HTMLOptionElement,
  HTMLSelectElement,
  HTMLStyleElement,
  HTMLTextAreaElement,
  SVGElement,
});

/**
 * Which class an HTML tag gets. A `Map`, so that `createElement("constructor")`
 * finds nothing instead of `Object.prototype.constructor` (CWE-1321).
 */
const BY_TAG: ReadonlyMap<string, typeof HTMLElement> = new Map<string, typeof HTMLElement>([
  ["a", HTMLAnchorElement],
  ["button", HTMLButtonElement],
  ["canvas", HTMLCanvasElement],
  ["form", HTMLFormElement],
  ["iframe", HTMLIFrameElement],
  ["input", HTMLInputElement],
  ["label", HTMLLabelElement],
  ["option", HTMLOptionElement],
  ["select", HTMLSelectElement],
  ["style", HTMLStyleElement],
  ["textarea", HTMLTextAreaElement],
]);

export function htmlClassFor(localName: string): typeof HTMLElement {
  return BY_TAG.get(localName) ?? HTMLElement;
}

// ── Reserved for later slices (see `later.ts`) ─────────────────────────────

reserve(Element.prototype, 5, ["matches", "closest", "querySelector", "querySelectorAll"]);
reserve(Element.prototype, 6, ["innerHTML", "outerHTML"]);
reserve(Element.prototype, 7, ["clientWidth"]);

// What HTML and SVG elements share in a browser.
for (const prototype of [HTMLElement.prototype, SVGElement.prototype]) {
  reserve(prototype, 3, ["focus", "blur", "tabIndex", ...EVENT_HANDLERS]);
  reserve(prototype, 6, ["style"]);
}
reserve(HTMLElement.prototype, 4, ["click"]);
reserve(HTMLElement.prototype, 6, ["hidden"]);

// Form controls (BR05 §4, the "Form controls" row).
const CONTROL = Object.freeze(["value", "type", "name", "disabled", "form", "labels"]);
reserve(HTMLInputElement.prototype, 4, [
  ...CONTROL,
  "defaultValue",
  "checked",
  "defaultChecked",
  "multiple",
  "min",
  "max",
  "step",
]);
reserve(HTMLTextAreaElement.prototype, 4, [...CONTROL, "defaultValue"]);
reserve(HTMLSelectElement.prototype, 4, [...CONTROL, "multiple", "options"]);
reserve(HTMLButtonElement.prototype, 4, CONTROL);
reserve(HTMLOptionElement.prototype, 4, ["value", "disabled", "form", "selected", "defaultSelected"]);
reserve(HTMLFormElement.prototype, 4, ["name", "reset"]);

reserve(HTMLCanvasElement.prototype, 7, ["getContext", "width", "height"]);

for (const exported of Object.values(ELEMENT_CLASSES)) {
  Object.freeze(exported.prototype);
  Object.freeze(exported);
}
Object.freeze(htmlClassFor);
