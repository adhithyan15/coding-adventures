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
 * The HTML subclasses exist because libraries test `instanceof`. The form
 * controls are in `controls.ts`, and `registry.ts` puts the set together.
 */
import { AttributeStore, createTokenList } from "./attributes.js";
import type { Attr, DOMTokenList, NamedNodeMap } from "./attributes.js";
import type { EventHandler } from "./handlers.js";
import { asciiUpper, parseInteger, requireArgument } from "./names.js";
import { budgetOf, charge, childElementsOf, CONSTRUCT, Node, work } from "./node.js";
import type { HTMLCollection, NodeList } from "./node.js";
import type { CSSStyleDeclaration } from "./style.js";
import type { Realm } from "./realm.js";
import { realmOf } from "./target.js";

export const HTML_NAMESPACE = "http://www.w3.org/1999/xhtml";
export const SVG_NAMESPACE = "http://www.w3.org/2000/svg";
export type ElementNamespace = typeof HTML_NAMESPACE | typeof SVG_NAMESPACE;

/** A node's HTML local name, or `null` if it is not an HTML element. */
export let localNameOf: (node: Node) => string | null;
/** Is this an HTML element, with this local name if one is given? */
export let isHTML: (node: Node, localName?: string) => node is Element;
export let isElement: (node: Node) => node is Element;
/** An element's local name, whatever its namespace. */
export let tagOf: (element: Element) => string;
/** An attribute as stored, past anything shadowing the public getters. */
export let attributeOf: (element: Element, name: string) => string | null;
/** The attributes of an element, in the order they were first set. */
export let attributesOf: (element: Element) => readonly (readonly [string, string])[];
export let setAttributeOf: (element: Element, name: string, value: string) => void;
export let namespaceOf: (element: Element) => ElementNamespace;
/** The document that made a node. */
export let documentOf: (node: Element) => Node;
/** How many attributes an element has. */
export let attributeCount: (element: Element) => number;

export class Element extends Node {
  readonly #namespace: ElementNamespace;
  readonly #localName: string;
  readonly #tagName: string;
  readonly #attributes: AttributeStore;
  readonly #document: Node;
  #classList: { list: DOMTokenList; forget: () => void } | null = null;

  static {
    localNameOf = (node) =>
      #localName in node && node.#namespace === HTML_NAMESPACE ? node.#localName : null;
    isHTML = (node, localName): node is Element => {
      const found = localNameOf(node);
      return found !== null && (localName === undefined || found === localName);
    };
    isElement = (node): node is Element => #localName in node;
    tagOf = (element) => element.#localName;
    attributeOf = (element, name) => element.#attributes.value(name);
    attributesOf = (element) => element.#attributes.entries();
    setAttributeOf = (element, name, value) => element.#attributes.set(name, value);
    namespaceOf = (element) => element.#namespace;
    documentOf = (element) => element.#document;
    attributeCount = (element) => element.#attributes.map.length;
  }

  constructor(
    key: typeof CONSTRUCT,
    document: Node,
    realm: Realm,
    namespace: ElementNamespace,
    localName: string,
  ) {
    super(key, 1, document, realm);
    this.#document = document;
    this.#namespace = namespace;
    this.#localName = localName;
    this.#tagName = namespace === HTML_NAMESPACE ? asciiUpper(localName) : localName;
    this.#attributes = new AttributeStore(
      budgetOf(this),
      namespace === HTML_NAMESPACE,
      (delta) => charge(this, delta),
      (name, old) => {
        if (name === "class") this.#classList?.forget();
        // The change is committed, so it gets its record first; what a meter
        // throws from here on is heard once both are done (CWE-755).
        realm.finishing(() => {
          realm.mutations.attributes(this, name, old);
          realm.behaviour.attributeChanged(realm, this, name, old);
        });
      },
      (name, data) => {
        realm.mutations.room(this);
        realm.behaviour.attributeChanging(realm, this, name, data);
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

  // ── Markup (BR05 §6.4) ──────────────────────────────────────────────────

  get innerHTML(): string {
    this.#localName;
    const realm = realmOf(this);
    return realm.behaviour.serialize(realm, this, false);
  }

  set innerHTML(value: string) {
    this.#localName;
    const realm = realmOf(this);
    realm.behaviour.setInnerHTML(realm, this, value);
  }

  get outerHTML(): string {
    this.#localName;
    const realm = realmOf(this);
    return realm.behaviour.serialize(realm, this, true);
  }

  // ── Selectors ───────────────────────────────────────────────────────────
  // Each proves its receiver first: these are asked of elements only.

  matches(selectors: string): boolean {
    this.#localName;
    requireArgument(arguments.length, "matches");
    const realm = realmOf(this);
    return realm.behaviour.matches(realm, this, selectors);
  }

  closest(selectors: string): Element | null {
    this.#localName;
    requireArgument(arguments.length, "closest");
    const realm = realmOf(this);
    return realm.behaviour.closest(realm, this, selectors);
  }

  querySelector(selectors: string): Element | null {
    this.#localName;
    requireArgument(arguments.length, "querySelector");
    const realm = realmOf(this);
    return realm.behaviour.querySelector(realm, this, selectors);
  }

  querySelectorAll(selectors: string): NodeList {
    this.#localName;
    requireArgument(arguments.length, "querySelectorAll");
    const realm = realmOf(this);
    return realm.behaviour.querySelectorAll(realm, this, selectors);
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

  /** There is no layout (BR05 §3): geometry reads as zero. */
  get clientWidth(): number {
    this.#localName;
    return 0;
  }

  /**
   * With no layout every box is empty and at the origin. A frozen record, not
   * a `DOMRect`: there is nothing to change in it.
   */
  getBoundingClientRect(): Readonly<Rect> {
    this.#localName;
    return EMPTY_RECT;
  }

  get children(): HTMLCollection {
    return childElementsOf(this);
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

/** The numbers of a `DOMRect`. */
export interface Rect {
  readonly x: number;
  readonly y: number;
  readonly width: number;
  readonly height: number;
  readonly top: number;
  readonly right: number;
  readonly bottom: number;
  readonly left: number;
}

const EMPTY_RECT: Readonly<Rect> = Object.freeze({
  x: 0,
  y: 0,
  width: 0,
  height: 0,
  top: 0,
  right: 0,
  bottom: 0,
  left: 0,
});

/** What HTML and SVG elements share; installed on both by `registry.ts`. */
export interface HTMLOrSVGElement {
  focus(): void;
  blur(): void;
  tabIndex: number;
  onclick: EventHandler;
  [handler: `on${string}`]: EventHandler;
}
export interface HTMLElement extends HTMLOrSVGElement {}
export interface SVGElement extends HTMLOrSVGElement {}

/** Any CSS property name reads and writes as a string. */
export type StyleDeclaration = CSSStyleDeclaration & { [property: string]: any };

export class HTMLElement extends Element {
  #style: CSSStyleDeclaration | null = null;

  /** The `style` attribute, as properties (BR05 §6.5). */
  get style(): StyleDeclaration {
    this.#style ??= realmOf(this).behaviour.style(realmOf(this), this);
    return this.#style as StyleDeclaration;
  }

  // Both prove the receiver first: only an HTML element has `hidden`.
  get hidden(): boolean {
    this.#style;
    return attributeOf(this, "hidden") !== null;
  }

  set hidden(value: boolean) {
    this.#style;
    if (value) this.setAttribute("hidden", "");
    else this.removeAttribute("hidden");
  }

  /** Only HTML elements can be clicked by script. */
  click(): void {
    const realm = realmOf(this);
    realm.behaviour.click(realm, this);
  }
}
export class SVGElement extends Element {
  #style: CSSStyleDeclaration | null = null;

  /** The `style` attribute, as properties (BR05 §6.5). */
  get style(): StyleDeclaration {
    this.#style ??= realmOf(this).behaviour.style(realmOf(this), this);
    return this.#style as StyleDeclaration;
  }
}
export class HTMLAnchorElement extends HTMLElement {}
/**
 * A canvas that draws nothing: `getContext` is `null`, as in jsdom without its
 * canvas package. A component that draws takes a context as a parameter
 * (BR05 §7.5). `width` and `height` are its attributes.
 */
export class HTMLCanvasElement extends HTMLElement {
  readonly #canvas = true;

  getContext(contextId: string): null {
    this.#canvas;
    requireArgument(arguments.length, "getContext");
    `${contextId}`;
    return null;
  }

  get width(): number {
    this.#canvas;
    return dimension(this, "width", 300);
  }

  set width(value: number) {
    this.#canvas;
    setDimension(this, "width", value, 300);
  }

  get height(): number {
    this.#canvas;
    return dimension(this, "height", 150);
  }

  set height(value: number) {
    this.#canvas;
    setDimension(this, "height", value, 150);
  }
}

/** A canvas side, by the HTML rules for a non-negative integer. */
function dimension(element: Element, name: string, fallback: number): number {
  const read = parseInteger(attributeOf(element, name) ?? "");
  return read === null || read < 0 ? fallback : read;
}

function setDimension(element: Element, name: string, value: unknown, fallback: number): void {
  const side = Number(value) >>> 0;
  setAttributeOf(element, name, String(side > 0x7fffffff ? fallback : side));
}
export class HTMLLabelElement extends HTMLElement {}
export class HTMLStyleElement extends HTMLElement {}

/** A frame with no browsing context: there is nothing inside to reach. */
export class HTMLIFrameElement extends HTMLElement {
  get contentDocument(): null {
    return null;
  }

  get contentWindow(): null {
    return null;
  }
}

for (const helper of [localNameOf, isHTML, isElement, tagOf, attributeOf, attributesOf, setAttributeOf, namespaceOf, documentOf, attributeCount, dimension, setDimension]) Object.freeze(helper);
