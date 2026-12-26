/**
 * # The node tree
 *
 * A DOM is a tree of nodes. Each node has at most one parent and an ordered
 * list of children:
 *
 * ```text
 *   #document
 *   └── html
 *       ├── head
 *       └── body
 *           └── div
 *               ├── "Hello, "      (text)
 *               └── b
 *                   └── "world"    (text)
 * ```
 *
 * Libraries use real `instanceof`, expando properties and prototype
 * descriptors, so nodes are real objects with real prototype chains (BR05
 * §6.1): `HTMLInputElement → HTMLElement → Element → Node → EventTarget`.
 * Prototypes are frozen; instances stay extensible, because React stores
 * `__reactFiber$…` on them.
 *
 * ## How the links are stored
 *
 * Children form a doubly linked list, so inserting and removing cost the
 * same wherever they happen. `childNodes[i]` needs an array, which is built
 * when first asked for and dropped on the next change.
 *
 * ## Bounded, atomic, and without recursion
 *
 * Every change is checked first and made second, so a refused change leaves
 * the tree as it was. No function here calls itself: a tree at the depth
 * budget, or a hostile budget far above it, cannot overflow the stack
 * (CWE-674).
 */
import { DomBudgetError, DomError } from "./errors.js";
import { reserve } from "./later.js";
import type { DomEnvBudget } from "./budget.js";
import { LiveList, makeLive } from "./lists.js";
import { utf8LengthUpTo, withinBytes } from "./names.js";

/**
 * Only this package holds this key, so only it can construct a node
 * (BR05 §2: nodes come from the document's factories, as in a browser).
 */
export const CONSTRUCT: unique symbol = Symbol("dom-env construct");

const ELEMENT = 1;
const TEXT = 3;
const DOCUMENT = 9;
export type NodeType = typeof ELEMENT | typeof TEXT | typeof DOCUMENT;

/**
 * The base of the chain. Listeners and dispatch are BR05 slice 3; until then
 * the class has no members, so calling one fails loudly.
 */
export class EventTarget {
  constructor(key: typeof CONSTRUCT) {
    if (key !== CONSTRUCT) throw new TypeError("Illegal constructor");
  }
}

/** The children of one node, live. */
export class NodeList extends LiveList<Node> {}

/** The budget of the environment a node belongs to. */
export let budgetOf: (node: Node) => DomEnvBudget;
/**
 * Add `delta` text or attribute bytes to a node, refusing before anything
 * changes if its tree would pass `maxTreeBytes`.
 */
export let charge: (node: Node, delta: number) => void;
/** Remove every child of a node. */
let removeAllChildren: (node: Node) => void;
/**
 * The node after `node` in document order, staying inside `root`: first
 * child, else next sibling, else an ancestor's next sibling.
 */
export let following: (node: Node, root: Node) => Node | null;

export class Node extends EventTarget {
  readonly #type: NodeType;
  readonly #document: Node;
  readonly #budget: DomEnvBudget;
  #parent: Node | null = null;
  #previous: Node | null = null;
  #next: Node | null = null;
  #first: Node | null = null;
  #last: Node | null = null;
  #count = 0;
  /** Nodes in the subtree rooted here, this one included. */
  #size = 1;
  /** Text and attribute bytes this node stores itself. */
  #own = 0;
  /** Those bytes for the whole subtree rooted here. */
  #bytes = 0;
  #array: Node[] | null = null;
  #list: NodeList | null = null;

  static {
    following = (node, root) => {
      if (node.#first !== null) return node.#first;
      for (let at: Node | null = node; at !== null && at !== root; at = at.#parent) {
        if (at.#next !== null) return at.#next;
      }
      return null;
    };
    budgetOf = (node) => node.#budget;
    charge = (node, delta) => {
      const { maxTreeBytes } = node.#budget;
      if (delta > 0 && node.getRootNode().#bytes + delta > maxTreeBytes) {
        throw new DomBudgetError("maxTreeBytes", maxTreeBytes);
      }
      node.#own += delta;
      for (let at: Node | null = node; at !== null; at = at.#parent) at.#bytes += delta;
    };
    removeAllChildren = (node) => {
      while (node.#first !== null) node.#detach(node.#first);
    };
  }

  /** `document` is `null` for the document itself. */
  constructor(key: typeof CONSTRUCT, type: NodeType, document: Node | null, budget: DomEnvBudget) {
    super(key);
    this.#type = type;
    this.#document = document ?? this;
    this.#budget = budget;
  }

  // ── Identity ────────────────────────────────────────────────────────────

  get nodeType(): NodeType {
    return this.#type;
  }

  /** `#text`, `#document`, or (overridden by `Element`) the tag name. */
  get nodeName(): string {
    return this.#type === DOCUMENT ? "#document" : "#text";
  }

  get ownerDocument(): Node | null {
    return this.#type === DOCUMENT ? null : this.#document;
  }

  // ── Looking around ──────────────────────────────────────────────────────

  get parentNode(): Node | null {
    return this.#parent;
  }

  get parentElement(): Node | null {
    return this.#parent !== null && this.#parent.#type === ELEMENT ? this.#parent : null;
  }

  get nextSibling(): Node | null {
    return this.#next;
  }

  get previousSibling(): Node | null {
    return this.#previous;
  }

  get firstChild(): Node | null {
    return this.#first;
  }

  get lastChild(): Node | null {
    return this.#last;
  }

  get childNodes(): NodeList {
    this.#list ??= makeLive(new NodeList(), {
      length: () => this.#count,
      item: (index: number) => {
        if (index >= this.#count) return undefined;
        // The two ends need no array: `childNodes[0]` in a removal loop
        // would otherwise rebuild it on every turn (CWE-407).
        if (index === 0) return this.#first!;
        if (index === this.#count - 1) return this.#last!;
        return this.#children()[index];
      },
    });
    return this.#list;
  }

  #children(): Node[] {
    if (this.#array === null) {
      this.#array = [];
      for (let child = this.#first; child !== null; child = child.#next) this.#array.push(child);
    }
    return this.#array;
  }

  get firstElementChild(): Node | null {
    for (let child = this.#first; child !== null; child = child.#next) {
      if (child.#type === ELEMENT) return child;
    }
    return null;
  }

  /** The top of this node's tree: itself, if it has no parent. */
  getRootNode(): Node {
    let node: Node = this;
    while (node.#parent !== null) node = node.#parent;
    return node;
  }

  get isConnected(): boolean {
    return this.getRootNode().#type === DOCUMENT;
  }

  /** Is `other` this node, or somewhere below it? */
  contains(other: Node | null | undefined): boolean {
    if (other === null || other === undefined) return false;
    for (let node: Node | null = Node.#check(other, "contains"); node !== null; node = node.#parent) {
      if (node === this) return true;
    }
    return false;
  }

  // ── Changing the tree ───────────────────────────────────────────────────

  /** A real node of this package, or a `TypeError` (CWE-20, CWE-843). */
  static #check(value: unknown, operation: string): Node {
    if (typeof value !== "object" || value === null || !(#type in value)) {
      throw new TypeError(`${operation}: not a dom-env node`);
    }
    return value;
  }

  appendChild<T extends Node>(child: T): T {
    this.#insert(Node.#check(child, "appendChild"), null, "appendChild");
    return child;
  }

  insertBefore<T extends Node>(child: T, reference: Node | null): T {
    const node = Node.#check(child, "insertBefore");
    const before = reference === null || reference === undefined ? null : Node.#check(reference, "insertBefore");
    this.#insert(node, before, "insertBefore");
    return child;
  }

  removeChild<T extends Node>(child: T): T {
    const node = Node.#check(child, "removeChild");
    if (node.#parent !== this) throw new DomError("NotFoundError", "removeChild");
    this.#detach(node);
    return child;
  }

  /**
   * Every rule is checked before anything moves:
   *
   * | refused | because |
   * |---|---|
   * | a child under a text node | text has no children |
   * | a document as a child, or a node inside its own subtree | the tree would get a cycle |
   * | a node of another environment | it carries another budget |
   * | a text child, or a second element, under the document | DOM standard |
   * | a result deeper than `maxDepth` or larger than `maxNodes` | BR05 §3 |
   */
  #insert(child: Node, before: Node | null, operation: string): void {
    if (before !== null && before.#parent !== this) throw new DomError("NotFoundError", operation);
    if (this.#type === TEXT || child.#type === DOCUMENT) throw new DomError("HierarchyRequestError", operation);
    if (child.#document !== this.#document) throw new DomError("WrongDocumentError", operation);
    let depth = 0;
    let root: Node = this;
    for (let node: Node | null = this; node !== null; node = node.#parent) {
      if (node === child) throw new DomError("HierarchyRequestError", operation);
      root = node;
      depth++;
    }
    if (this.#type === DOCUMENT) {
      const element = this.firstElementChild;
      if (child.#type === TEXT || (element !== null && element !== child)) {
        throw new DomError("HierarchyRequestError", operation);
      }
    }
    const { maxDepth, maxNodes } = this.#budget;
    if (!child.#fitsIn(maxDepth - depth)) throw new DomBudgetError("maxDepth", maxDepth);
    if (child.getRootNode() !== root) {
      // Moving within a tree adds nothing to it.
      if (root.#size + child.#size > maxNodes) throw new DomBudgetError("maxNodes", maxNodes);
      const { maxTreeBytes } = this.#budget;
      if (root.#bytes + child.#bytes > maxTreeBytes) throw new DomBudgetError("maxTreeBytes", maxTreeBytes);
    }

    // Inserting a node before itself means "leave it where it is".
    const next = before === child ? child.#next : before;
    if (child.#parent !== null) child.#parent.#detach(child);
    this.#attach(child, next);
  }

  /**
   * Is this subtree at most `levels` deep? A subtree can be no deeper than it
   * has nodes, which answers almost every call without a walk.
   */
  #fitsIn(levels: number): boolean {
    if (this.#size <= levels) return true;
    let level = 1;
    let node: Node = this;
    for (;;) {
      if (level > levels) return false;
      if (node.#first !== null) {
        node = node.#first;
        level++;
        continue;
      }
      while (node !== this && node.#next === null) {
        node = node.#parent!;
        level--;
      }
      if (node === this) return true;
      node = node.#next!;
    }
  }

  #attach(child: Node, before: Node | null): void {
    const previous = before === null ? this.#last : before.#previous;
    child.#parent = this;
    child.#previous = previous;
    child.#next = before;
    if (previous === null) this.#first = child;
    else previous.#next = child;
    if (before === null) this.#last = child;
    else before.#previous = child;
    this.#changed(1, child.#size, child.#bytes);
  }

  #detach(child: Node): void {
    if (child.#previous === null) this.#first = child.#next;
    else child.#previous.#next = child.#next;
    if (child.#next === null) this.#last = child.#previous;
    else child.#next.#previous = child.#previous;
    child.#parent = child.#previous = child.#next = null;
    this.#changed(-1, -child.#size, -child.#bytes);
  }

  #changed(children: number, nodes: number, bytes: number): void {
    this.#count += children;
    this.#array = null;
    for (let node: Node | null = this; node !== null; node = node.#parent) {
      node.#size += nodes;
      node.#bytes += bytes;
    }
  }

  // ── Text ────────────────────────────────────────────────────────────────

  /** `null` for elements and the document; `Text` overrides it. */
  get nodeValue(): string | null {
    return null;
  }

  /** As the DOM standard says, assigning to a node with no value does nothing. */
  set nodeValue(_value: string | null) {}

  /**
   * All the text below this node, in document order. Many text nodes can share
   * one stored string, so the joined result has its own limit (CWE-400).
   */
  get textContent(): string | null {
    if (this.#type === DOCUMENT) return null;
    if (this.#type === TEXT) return this.nodeValue;
    const { maxTextOutputBytes } = this.#budget;
    const parts: string[] = [];
    let bytes = 0;
    for (let node = following(this, this); node !== null; node = following(node, this)) {
      if (node.#type !== TEXT) continue;
      const data = node.nodeValue!;
      bytes += utf8LengthUpTo(data, maxTextOutputBytes - bytes);
      if (bytes > maxTextOutputBytes) throw new DomBudgetError("maxTextOutputBytes", maxTextOutputBytes);
      parts.push(data);
    }
    return parts.join("");
  }

  /** Replace every child with one text node (none, for the empty string). */
  set textContent(value: string | null) {
    if (this.#type === DOCUMENT) return;
    if (this.#type === TEXT) {
      this.nodeValue = value;
      return;
    }
    const data = value === null || value === undefined ? "" : `${value}`;
    // Everything that can refuse runs before the old children are dropped.
    const text = data === "" ? null : new Text(CONSTRUCT, this.#document, this.#budget, data);
    if (text !== null) {
      let depth = 1;
      for (let node: Node | null = this; node !== null; node = node.#parent) depth++;
      if (depth > this.#budget.maxDepth) throw new DomBudgetError("maxDepth", this.#budget.maxDepth);
      const root = this.getRootNode();
      if (root.#size - this.#size + 2 > this.#budget.maxNodes) {
        throw new DomBudgetError("maxNodes", this.#budget.maxNodes);
      }
      // The old children go; this node's own bytes (its attributes) stay.
      const { maxTreeBytes } = this.#budget;
      if (root.#bytes - this.#bytes + this.#own + text.#bytes > maxTreeBytes) {
        throw new DomBudgetError("maxTreeBytes", maxTreeBytes);
      }
    }
    removeAllChildren(this);
    if (text !== null) this.#attach(text, null);
  }
}

/** A run of characters. Its data is never parsed as markup. */
export class Text extends Node {
  #data = "";

  constructor(key: typeof CONSTRUCT, document: Node, budget: DomEnvBudget, data: string) {
    super(key, TEXT, document, budget);
    this.#write(data);
  }

  /** Check the per-node limit, then the tree's, then store. */
  #write(data: string): void {
    const budget = budgetOf(this);
    withinBytes(data, budget, "maxTextBytes");
    const bytes = (text: string): number => utf8LengthUpTo(text, budget.maxTextBytes);
    charge(this, bytes(data) - bytes(this.#data));
    this.#data = data;
  }

  get data(): string {
    return this.#data;
  }

  /** `null` empties the node, as the DOM standard's `data` does. */
  set data(value: string) {
    this.#write(value === null ? "" : `${value}`);
  }

  override get nodeValue(): string {
    return this.#data;
  }

  override set nodeValue(value: string | null) {
    this.#write(value === null || value === undefined ? "" : `${value}`);
  }
}

// Events are slice 3. Calling or assigning one of these says so.
reserve(EventTarget.prototype, 3, ["addEventListener", "removeEventListener", "dispatchEvent"]);

Object.freeze(following);
Object.freeze(charge);
Object.freeze(budgetOf);
for (const exported of [EventTarget, NodeList, Node, Text]) {
  Object.freeze(exported.prototype);
  Object.freeze(exported);
}
