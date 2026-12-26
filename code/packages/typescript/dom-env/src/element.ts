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
 * The HTML subclasses exist because libraries test `instanceof`, and because a
 * control's accessors live on its *immediate* prototype (BR05 §6.2): the
 * reservations at the end of this file sit exactly where the accessors will.
 * Slice 3 built focus, the `on…` handlers, `checked` and `form.reset()`.
 */
import { AttributeStore, createTokenList } from "./attributes.js";
import type { Attr, DOMTokenList, NamedNodeMap } from "./attributes.js";
import { installHandlers } from "./handlers.js";
import type { EventHandler } from "./handlers.js";
import { reserve } from "./later.js";
import { asciiUpper } from "./names.js";
import { budgetOf, charge, CONSTRUCT, Node, work } from "./node.js";
import type { Realm } from "./realm.js";
import { realmOf } from "./target.js";

export const HTML_NAMESPACE = "http://www.w3.org/1999/xhtml";
export const SVG_NAMESPACE = "http://www.w3.org/2000/svg";
export type ElementNamespace = typeof HTML_NAMESPACE | typeof SVG_NAMESPACE;

/** A node's HTML local name, or `null` if it is not an HTML element. */
export let localNameOf: (node: Node) => string | null;
/** Is this an HTML element, with this local name if one is given? */
export let isHTML: (node: Node, localName?: string) => node is Element;
/** An attribute as stored, past anything shadowing the public getters. */
export let attributeOf: (element: Element, name: string) => string | null;

export class Element extends Node {
  readonly #namespace: ElementNamespace;
  readonly #localName: string;
  readonly #tagName: string;
  readonly #attributes: AttributeStore;
  #classList: { list: DOMTokenList; forget: () => void } | null = null;

  static {
    localNameOf = (node) =>
      #localName in node && node.#namespace === HTML_NAMESPACE ? node.#localName : null;
    isHTML = (node, localName): node is Element => {
      const found = localNameOf(node);
      return found !== null && (localName === undefined || found === localName);
    };
    attributeOf = (element, name) => element.#attributes.value(name);
  }

  constructor(
    key: typeof CONSTRUCT,
    document: Node,
    realm: Realm,
    namespace: ElementNamespace,
    localName: string,
  ) {
    super(key, 1, document, realm);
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
    return this.#attributes.value(name);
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
        read: () => this.#attributes.value("class"),
        write: (value: string) => this.setAttribute("class", value),
        worked: (characters: number) => work(this, characters),
      }),
    );
    return this.#classList.list;
  }
}

/** What HTML and SVG elements share; installed on both prototypes below. */
export interface HTMLOrSVGElement {
  focus(): void;
  blur(): void;
  tabIndex: number;
  onclick: EventHandler;
  [handler: `on${string}`]: EventHandler;
}
export interface HTMLElement extends HTMLOrSVGElement {}
export interface SVGElement extends HTMLOrSVGElement {}

export class HTMLElement extends Element {}
export class SVGElement extends Element {}
export class HTMLAnchorElement extends HTMLElement {}
export class HTMLButtonElement extends HTMLElement {}
export class HTMLCanvasElement extends HTMLElement {}
export class HTMLFormElement extends HTMLElement {
  /** Fires `reset`, then restores defaults unless it was cancelled. */
  reset(): void {
    const realm = realmOf(this);
    realm.behaviour.reset(realm, this);
  }
}

/** An input's checkedness, and whether it still follows the attribute. */
export let checkedState: (input: Element) => { checked: boolean; dirty: boolean | null };
/** `null` makes the input follow its `checked` attribute again. */
export let setCheckedState: (input: Element, dirty: boolean | null) => void;

/**
 * ```text
 *   checked attribute ──► defaultChecked
 *                    └──► checked, until something sets `checked` (dirty)
 * ```
 *
 * The accessors sit on this prototype, where React's value tracker looks for
 * them (BR05 §6.2).
 */
export class HTMLInputElement extends HTMLElement {
  /** `null` while checkedness follows the attribute. */
  #checked: boolean | null = null;

  static {
    checkedState = (input) => {
      const dirty = (input as HTMLInputElement).#checked;
      return { dirty, checked: dirty ?? attributeOf(input, "checked") !== null };
    };
    setCheckedState = (input, dirty) => {
      (input as HTMLInputElement).#checked = dirty;
    };
  }

  get checked(): boolean {
    return checkedState(this).checked;
  }

  set checked(value: boolean) {
    checkedState(this); // the brand: nothing is touched for a forged input
    const realm = realmOf(this);
    realm.behaviour.setChecked(realm, this, Boolean(value));
  }

  get defaultChecked(): boolean {
    return attributeOf(this, "checked") !== null;
  }

  set defaultChecked(value: boolean) {
    if (value) this.setAttribute("checked", "");
    else this.removeAttribute("checked");
  }
}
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
  installHandlers(prototype);
  Object.defineProperties(prototype, {
    focus: {
      value: Object.freeze(function (this: HTMLElement) {
        const realm = realmOf(this);
        realm.behaviour.focus(realm, this);
      }),
    },
    blur: {
      value: Object.freeze(function (this: HTMLElement) {
        const realm = realmOf(this);
        realm.behaviour.blur(realm, this);
      }),
    },
    tabIndex: {
      get: Object.freeze(function (this: HTMLElement) {
        return realmOf(this).behaviour.tabIndex(this);
      }),
      set: Object.freeze(function (this: HTMLElement, value: number) {
        this.setAttribute("tabindex", `${Number(value) | 0}`);
      }),
    },
  });
  reserve(prototype, 6, ["style"]);
}
reserve(HTMLElement.prototype, 4, ["click"]);
reserve(HTMLElement.prototype, 6, ["hidden"]);

// Form controls (BR05 §4, the "Form controls" row).
const CONTROL = Object.freeze(["value", "type", "name", "disabled", "form", "labels"]);
reserve(HTMLInputElement.prototype, 4, [
  ...CONTROL,
  "defaultValue",
  "multiple",
  "min",
  "max",
  "step",
]);
reserve(HTMLTextAreaElement.prototype, 4, [...CONTROL, "defaultValue"]);
reserve(HTMLSelectElement.prototype, 4, [...CONTROL, "multiple", "options"]);
reserve(HTMLButtonElement.prototype, 4, CONTROL);
reserve(HTMLOptionElement.prototype, 4, ["value", "disabled", "form", "selected", "defaultSelected"]);
reserve(HTMLFormElement.prototype, 4, ["name"]);

reserve(HTMLCanvasElement.prototype, 7, ["getContext", "width", "height"]);

for (const exported of Object.values(ELEMENT_CLASSES)) {
  Object.freeze(exported.prototype);
  Object.freeze(exported);
}
for (const helper of [localNameOf, isHTML, attributeOf, checkedState, setCheckedState, htmlClassFor]) {
  Object.freeze(helper);
}
