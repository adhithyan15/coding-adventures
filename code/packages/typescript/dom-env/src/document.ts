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
import { HTML_NAMESPACE, htmlClassFor, SVG_NAMESPACE, SVGElement, HTMLElement } from "./element.js";
import type { DomEnvBudget } from "./budget.js";
import type { Step } from "./meter.js";
import type { Element } from "./element.js";
import { DomError, DomRefusedError } from "./errors.js";
import { EVENT_HANDLERS, reserve } from "./later.js";
import { asciiLower, elementName } from "./names.js";
import { budgetOf, CONSTRUCT, following, Node, Text } from "./node.js";

/**
 * BR05 §2.1: `script` is refused in both namespaces, comparing the name ASCII
 * case-insensitively. Nothing measured needs it, and an element that could
 * never run is still better not to exist.
 */
function refuseScript(localName: string): void {
  if (asciiLower(localName) === "script") throw new DomRefusedError("a script element");
}

export class Document extends Node {
  readonly #defaultView: object;

  constructor(key: typeof CONSTRUCT, budget: DomEnvBudget, defaultView: object, step: Step) {
    super(key, 9, null, budget, step);
    this.#defaultView = defaultView;
    const html = this.createElement("html");
    html.appendChild(this.createElement("head"));
    html.appendChild(this.createElement("body"));
    this.appendChild(html);
  }

  /** The `window` the environment was given; dom-env only holds it. */
  get defaultView(): object {
    return this.#defaultView;
  }

  createElement(name: string): HTMLElement {
    const localName = asciiLower(elementName(`${name}`, budgetOf(this)));
    refuseScript(localName);
    const Class = htmlClassFor(localName);
    return new Class(CONSTRUCT, this, budgetOf(this), HTML_NAMESPACE, localName);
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
    return new Class(CONSTRUCT, this, budgetOf(this), namespace, localName);
  }

  createTextNode(data: string): Text {
    return new Text(CONSTRUCT, this, budgetOf(this), `${data}`);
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

reserve(Document.prototype, 3, ["activeElement", ...EVENT_HANDLERS]);
reserve(Document.prototype, 5, ["querySelector", "querySelectorAll"]);

Object.freeze(refuseScript);
Object.freeze(Document.prototype);
Object.freeze(Document);
