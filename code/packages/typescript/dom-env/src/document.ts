/**
 * # The document
 *
 * The document is the root of the connected tree and the only factory for
 * its nodes. It starts as a browser's empty page does:
 *
 * ```text
 *   #document ── html ─┬─ head
 *                      └─ body
 * ```
 */
import { installHandlers } from "./handlers.js";
import type { EventHandler } from "./handlers.js";
import type { Realm } from "./realm.js";
import { realmOf } from "./target.js";
import { HTML_NAMESPACE, SVG_NAMESPACE, SVGElement, HTMLElement } from "./element.js";
import { htmlClassFor } from "./registry.js";
import type { Element } from "./element.js";
import { DomError, DomRefusedError } from "./errors.js";
import { asciiLower, elementName, requireArgument } from "./names.js";
import { budgetOf, childElementsOf, CONSTRUCT, following, Node, Text } from "./node.js";
import type { HTMLCollection, NodeList } from "./node.js";

/**
 * BR05 §2.1: `script` is refused in both namespaces, comparing the name ASCII
 * case-insensitively. Nothing measured needs it, and an element that could
 * never run is still better not to exist.
 */
function refuseScript(localName: string): void {
  if (asciiLower(localName) === "script") throw new DomRefusedError("a script element");
}

export interface Document {
  onclick: EventHandler;
  [handler: `on${string}`]: EventHandler;
}

export class Document extends Node {
  constructor(key: typeof CONSTRUCT, realm: Realm) {
    super(key, 9, null, realm);
    const html = this.createElement("html");
    html.appendChild(this.createElement("head"));
    html.appendChild(this.createElement("body"));
    this.appendChild(html);
  }

  /** The `window` the environment was given; dom-env only holds it. */
  get defaultView(): object {
    return realmOf(this).window;
  }

  /** The focused element, or else `body`, as browsers report it. */
  get activeElement(): Element | null {
    return realmOf(this).focused ?? this.body ?? this.documentElement;
  }

  createElement(name: string): HTMLElement {
    const localName = asciiLower(elementName(`${name}`, budgetOf(this)));
    refuseScript(localName);
    const Class = htmlClassFor(localName);
    return new Class(CONSTRUCT, this, realmOf(this), HTML_NAMESPACE, localName);
  }

  /**
   * HTML or SVG only. A prefixed name (`svg:rect`) is refused: nothing needs
   * one, and a prefix is a second spelling of a name for checks to miss.
   */
  createElementNS(namespace: string | null, qualifiedName: string): Element {
    if (namespace !== HTML_NAMESPACE && namespace !== SVG_NAMESPACE) {
      throw new DomError("NamespaceError", "createElementNS");
    }
    const localName = elementName(`${qualifiedName}`, budgetOf(this));
    if (localName.includes(":")) throw new DomError("NamespaceError", "createElementNS");
    refuseScript(localName);
    const Class = namespace === SVG_NAMESPACE ? SVGElement : htmlClassFor(localName);
    return new Class(CONSTRUCT, this, realmOf(this), namespace, localName);
  }

  createTextNode(data: string): Text {
    return new Text(CONSTRUCT, this, realmOf(this), `${data}`);
  }

  get children(): HTMLCollection {
    return childElementsOf(this);
  }

  get documentElement(): HTMLElement | null {
    return this.firstElementChild as HTMLElement | null;
  }

  get head(): HTMLElement | null {
    return this.#section("head");
  }

  get body(): HTMLElement | null {
    return this.#section("body");
  }

  /** The first child of the document element with this tag name. */
  #section(tagName: "head" | "body"): HTMLElement | null {
    const children = this.documentElement?.childNodes ?? [];
    for (const child of children) {
      if (child instanceof HTMLElement && child.localName === tagName) return child;
    }
    return null;
  }

  querySelector(selectors: string): Element | null {
    this.#section; // the brand: only a document may ask
    requireArgument(arguments.length, "querySelector");
    const realm = realmOf(this);
    return realm.behaviour.querySelector(realm, this, selectors);
  }

  querySelectorAll(selectors: string): NodeList {
    this.#section;
    requireArgument(arguments.length, "querySelectorAll");
    const realm = realmOf(this);
    return realm.behaviour.querySelectorAll(realm, this, selectors);
  }

  /**
   * The first element with this id, in document order. A walk, not an index:
   * there is then no second structure to keep in step with the tree.
   */
  getElementById(id: string): Element | null {
    const wanted = `${id}`;
    if (wanted === "") return null;
    for (let node = following(this, this); node !== null; node = following(node, this)) {
      if (node.nodeType === 1 && (node as Element).id === wanted) return node as Element;
    }
    return null;
  }
}

installHandlers(Document.prototype);

/**
 * For use between tests in one file (BR05 §7.4): empties `head` and `body`,
 * clears focus, forgets every observation with its queued records, and
 * withdraws pending frames, all silently. It is not stopped by a budget half
 * way. Listeners on the document and the window stay, because React registers
 * some once and never again; so do those on `head` and `body`, which are the
 * same elements afterwards.
 */
export function resetDocument(document: Document): void {
  if (!(document instanceof Document)) throw new TypeError("resetDocument: not a dom-env document");
  const realm = realmOf(document);
  realm.refuseWhileMetering();
  realm.unbounded(() => {
    // Looked up before anything changes.
    const sections = [document.head, document.body];
    realm.finishing(() => {
      realm.focused = null;
      realm.focusChanges++;
      realm.mutations.reset(document);
      realm.frames.reset();
      for (const section of sections) {
        if (section !== null) section.textContent = "";
      }
    });
  });
}

Object.freeze(resetDocument.prototype);
Object.freeze(resetDocument);
Object.freeze(refuseScript);
Object.freeze(Document.prototype);
Object.freeze(Document);
