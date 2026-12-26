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
 * same wherever they happen. `childNodes[i]` walks sibling links from the
 * nearest of three places: the head, the tail, and a **cursor**, the child
 * last read by index.
 *
 * ```text
 *   head ── … ── [cursor, index 20 000] ── … ── tail
 *   childNodes[20 001]: one step from the cursor
 * ```
 *
 * A change next to the cursor or at either end moves the cursor's index with
 * it, so reading and removing in a loop stays linear (CWE-407). A change
 * elsewhere cannot be placed relative to the cursor without a walk, so the
 * cursor is dropped.
 *
 * A cursor cannot help code that jumps between distant places (`[i]`, then
 * `[i + n/2]`). So once the walking since the last change has cost more than
 * the list is long, an array of the children is built and serves every read
 * until the next change drops it.
 *
 * ## Bounded, atomic, and without recursion
 *
 * Every change is checked first and made second, so a refused change leaves
 * the tree as it was. No function here calls itself: a tree at the depth
 * budget, or a hostile budget far above it, cannot overflow the stack
 * (CWE-674).
 */
import { DomBudgetError, DomError, DomRefusedError } from "./errors.js";
import { CONSTRUCT, EventTarget, realmOf, sweep } from "./target.js";
import type { Tally } from "./target.js";
import type { DomEnvBudget } from "./budget.js";
import type { Realm } from "./realm.js";
import type { Watcher } from "./observers.js";
import { LiveList, makeLive } from "./lists.js";
import { utf8LengthUpTo, withinBytes } from "./names.js";

export { CONSTRUCT, EventTarget };

const ELEMENT = 1;
const TEXT = 3;
const COMMENT = 8;
const DOCUMENT = 9;
export type NodeType = typeof ELEMENT | typeof TEXT | typeof COMMENT | typeof DOCUMENT;

/** The children of one node, live. */
export class NodeList extends LiveList<Node> {}

/** The element children of one node, live: what `children` returns. */
export class HTMLCollection extends LiveList<Node> {}
/** The one collection of a node's element children. */
export let childElementsOf: (node: Node) => HTMLCollection;

/** The budget of the environment a node belongs to. */
export let budgetOf: (node: Node) => DomEnvBudget;
/**
 * Add `delta` text or attribute bytes to a node, refusing before anything
 * changes if its tree would pass `maxTreeBytes`.
 */
export let charge: (node: Node, delta: number) => void;
/** Refuse here what {@link charge} would refuse. */
export let roomFor: (node: Node, delta: number) => void;
/** Report work to the meter of a node's environment (see `meter.ts`). */
export let work: (node: Node, amount: number) => void;
/** Remove every child of a node. */
let removeAllChildren: (node: Node) => Node[];
/** A comment's data, or `null` if the node is not a comment. */
export let commentOf: (node: Node) => string | null;
/** The nodes from the root down to this one, itself included. */
export let depthOf: (node: Node) => number;
/**
 * Swap `target`'s children for those of `source`, a detached node, or refuse
 * and change neither.
 */
export let replaceChildren: (target: Node, source: Node) => void;
/** A text node's stored data. */
export let textOf: (node: Node) => string;
/**
 * The node after `node` in document order, staying inside `root`: first
 * child, else next sibling, else an ancestor's next sibling.
 */
export let following: (node: Node, root: Node) => Node | null;
export let parentOf: (node: Node) => Node | null;
/** The top of a node's tree, read from the private links. */
export let rootOf: (node: Node) => Node;
/** Count a listener into or out of a node and everything above it. */
let tallyListeners: Tally;
/** A child of `node` that `find` picks, kept until `node`'s children change. */
export let remembered: (node: Node, find: (node: Node) => Node | null) => Node | null;
/** A node's children now, read from the private links. */
export let childrenOf: (node: Node) => IterableIterator<Node>;
/** Mark a new element as a form control the tree has to watch. */
export let markFormPart: (node: Node, part: "input" | "option" | "select" | "form") => void;
/** Inputs in the subtree rooted at `node`. */
export let markedInputs: (node: Node) => number;
/** A number that changes whenever anything is linked or unlinked below. */
export let versionOf: (node: Node) => number;
/** The observers of this node, `null` if none; `undefined` if not a node. */
export let watchersOf: (node: Node) => readonly Watcher[] | null | undefined;
export let setWatchers: (node: Node, watchers: readonly Watcher[] | null) => void;
/** Observed (observer, node) pairs on the whole tree `node` is in. */
export let watchedIn: (node: Node) => number;
/** What a subtree would keep alive: its nodes, and the bytes they store. */
export let weightOf: (node: Node) => { nodes: number; bytes: number };

export class Node extends EventTarget {
  declare static readonly ELEMENT_NODE: 1;
  declare static readonly TEXT_NODE: 3;
  declare static readonly COMMENT_NODE: 8;
  declare static readonly DOCUMENT_NODE: 9;
  declare static readonly DOCUMENT_FRAGMENT_NODE: 11;
  declare readonly ELEMENT_NODE: 1;
  declare readonly TEXT_NODE: 3;
  declare readonly COMMENT_NODE: 8;
  declare readonly DOCUMENT_NODE: 9;
  declare readonly DOCUMENT_FRAGMENT_NODE: 11;

  readonly #type: NodeType;
  readonly #document: Node;
  readonly #budget: DomEnvBudget;
  readonly #realm: Realm;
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
  /** Listeners registered in the subtree rooted here. */
  #listening = 0;
  /** Those of them that have a signal. */
  #signalled = 0;
  /** Inputs and options in the subtree rooted here. */
  #inputs = 0;
  #options = 0;
  #forms = 0;
  #isSelect = false;
  #version = 0;
  /** What {@link remembered} last found among the children. */
  #remembered: Node | null | undefined;
  /** The child last read by index, and that index. */
  #cursor: Node | null = null;
  #cursorIndex = 0;
  /** Sibling links walked for indexed reads since the children last changed. */
  #walked = 0;
  /** The children as an array, once walking has cost more than building it. */
  #snapshot: Node[] | null = null;
  /** Levels in this subtree when last measured; 0 once anything below changes. */
  #height = 0;
  #list: NodeList | null = null;
  #watchers: readonly Watcher[] | null = null;
  /** Those of the whole subtree rooted here, counted. */
  #watching = 0;
  #elementList: HTMLCollection | null = null;
  /** The element children, listed until the children next change. */
  #elements: Node[] | null = null;

  static {
    watchersOf = (node) => (#watchers in node ? node.#watchers : undefined);
    setWatchers = (node, watchers) => {
      const delta = (watchers?.length ?? 0) - (node.#watchers?.length ?? 0);
      node.#watchers = watchers;
      for (let at: Node | null = node; at !== null; at = at.#parent) at.#watching += delta;
    };
    watchedIn = (node) => Node.#rootOf(node).#watching;
    const listed = (node: Node): Node[] => {
      if (node.#elements !== null) return node.#elements;
      node.#realm.work(node.#count);
      const elements: Node[] = [];
      for (let child = node.#first; child !== null; child = child.#next) {
        if (child.#type === ELEMENT) elements.push(child);
      }
      node.#elements = elements;
      return elements;
    };
    childElementsOf = (node) =>
      (node.#elementList ??= makeLive(new HTMLCollection(), {
        length: () => listed(node).length,
        item: (index: number) => listed(node)[index],
      }));
    weightOf = (node) => ({ nodes: node.#size, bytes: node.#bytes });
    following = (node, root) => {
      if (node.#first !== null) return node.#first;
      for (let at: Node | null = node; at !== null && at !== root; at = at.#parent) {
        if (at.#next !== null) return at.#next;
      }
      return null;
    };
    budgetOf = (node) => node.#budget;
    parentOf = (node) => node.#parent;
    rootOf = (node) => Node.#rootOf(node);
    work = (node, amount) => node.#realm.work(amount);
    tallyListeners = (target, delta, signalled) => {
      const node = target as Node;
      const { maxListeners } = node.#budget;
      if (delta > 0) {
        const root = Node.#rootOf(node);
        if (root.#listening >= maxListeners) Node.#sweepTree(root);
        if (root.#listening >= maxListeners) throw new DomBudgetError("maxListeners", maxListeners);
      }
      for (let at: Node | null = node; at !== null; at = at.#parent) {
        at.#listening += delta;
        if (signalled) at.#signalled += delta;
      }
    };
    childrenOf = function* (node) {
      for (let child = node.#first; child !== null; child = child.#next) yield child;
    };
    markFormPart = (node, part) => {
      if (part === "input") node.#inputs = 1;
      else if (part === "option") node.#options = 1;
      else if (part === "form") node.#forms = 1;
      else node.#isSelect = true;
    };
    markedInputs = (node) => node.#inputs;
    versionOf = (node) => node.#version;
    remembered = (node, find) => {
      if (node.#remembered === undefined) node.#remembered = find(node);
      return node.#remembered;
    };
    charge = (node, delta) => {
      node.#realm.refuseWhileMetering();
      roomFor(node, delta);
      if (delta > 0) node.#realm.mutations.allocate(0, delta);
      node.#own += delta;
      for (let at: Node | null = node; at !== null; at = at.#parent) at.#bytes += delta;
    };
    roomFor = (node, delta) => {
      const { maxTreeBytes } = node.#budget;
      if (delta > 0 && Node.#rootOf(node).#bytes + delta > maxTreeBytes) {
        throw new DomBudgetError("maxTreeBytes", maxTreeBytes);
      }
    };
    depthOf = (node) => {
      let depth = 0;
      for (let at: Node | null = node; at !== null; at = at.#parent) depth++;
      return depth;
    };
    replaceChildren = (target, source) => {
      const realm = target.#realm;
      realm.refuseWhileMetering();
      // Depth needs no check here: the parser counted it from `target`.
      const { maxNodes, maxTreeBytes, maxOptionsPerSelect } = target.#budget;
      const root = Node.#rootOf(target);
      if (root.#size - target.#size + source.#size > maxNodes) throw new DomBudgetError("maxNodes", maxNodes);
      // `target` keeps its own bytes, and `source`'s own are left behind.
      if (root.#bytes - (target.#bytes - target.#own) + (source.#bytes - source.#own) > maxTreeBytes) {
        throw new DomBudgetError("maxTreeBytes", maxTreeBytes);
      }
      const select = target.#isSelect ? target : target.#parent !== null && target.#parent.#isSelect ? target.#parent : null;
      if (select !== null && select.#options - target.#options + source.#options > maxOptionsPerSelect) {
        throw new DomBudgetError("maxOptionsPerSelect", maxOptionsPerSelect);
      }
      const settles =
        target.#inputs + target.#options + source.#inputs + source.#options > 0 ||
        target.#formsMatter(target, root) ||
        target.#formsMatter(source, root);
      if (settles) realm.ready();
      realm.mutations.room(target);
      // From here nothing refuses: not once half way.
      realm.finishing(() => {
        const gone = removeAllChildren(target);
        const arrived: Node[] = [];
        while (source.#first !== null) {
          const child = source.#first;
          source.#detach(child);
          target.#attach(child, null);
          arrived.push(child);
        }
        realm.mutations.childList(target, arrived, gone, null, null);
        // Together: settling after each would survey the tree for each.
        const controls = arrived.filter((child) => child.#inputs + child.#options > 0);
        if (controls.length > 0) realm.behaviour.inserted(realm, controls);
        target.#noteForms(arrived, root);
      });
    };
    removeAllChildren = (node) => {
      const root = Node.#rootOf(node);
      // Not once half way, nor once the task is spent.
      if (node.#options > 0 || node.#formsMatter(node, root)) node.#realm.ready();
      return node.#realm.finishing(() => {
        const withForms: Node[] = [];
        const gone: Node[] = [];
        const options = node.#options;
        while (node.#first !== null) {
          const child = node.#first;
          node.#detach(child, false);
          gone.push(child);
          if (child.#forms > 0) withForms.push(child);
        }
        // Once for them all: settling after each would cost their square.
        if (options > 0) node.#realm.behaviour.removed(node.#realm, node);
        node.#noteForms(withForms, root);
        return gone;
      });
    };
  }

  /** `document` is `null` for the document itself. */
  constructor(key: typeof CONSTRUCT, type: NodeType, document: Node | null, realm: Realm) {
    super(key, realm, undefined, tallyListeners);
    // The document is made before there can be anything to keep.
    if (document !== null) realm.mutations.allocate(1, 0);
    this.#type = type;
    this.#document = document ?? this;
    this.#realm = realm;
    this.#budget = realm.budget;
  }

  // ── Identity ────────────────────────────────────────────────────────────

  get nodeType(): NodeType {
    return this.#type;
  }

  /** `#text`, `#comment`, `#document`, or (overridden by `Element`) the tag name. */
  get nodeName(): string {
    if (this.#type === DOCUMENT) return "#document";
    return this.#type === TEXT ? "#text" : "#comment";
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
      item: (index: number) => (index < this.#count ? this.#seek(index) : undefined),
    });
    return this.#list;
  }

  /** The child at `index`, which the caller has checked is in range. */
  #seek(index: number): Node {
    let node: Node;
    let cost = 0;
    if (this.#snapshot !== null) {
      node = this.#snapshot[index];
    } else {
      let at = 0;
      node = this.#first!;
      if (this.#count - 1 - index < index) {
        node = this.#last!;
        at = this.#count - 1;
      }
      if (this.#cursor !== null && Math.abs(this.#cursorIndex - index) < Math.abs(at - index)) {
        node = this.#cursor;
        at = this.#cursorIndex;
      }
      cost = Math.abs(index - at);
      this.#walked += cost;
      for (; at < index; at++) node = node.#next!;
      for (; at > index; at--) node = node.#previous!;
      if (this.#walked > this.#count) {
        this.#snapshot = [];
        for (let child = this.#first; child !== null; child = child.#next) this.#snapshot.push(child);
        cost += this.#count;
      }
    }
    this.#cursor = node;
    this.#cursorIndex = index;
    work(this, cost);
    return node;
  }

  get firstElementChild(): Node | null {
    return Node.#firstElementOf(this);
  }

  // The rules and budgets below read private fields through these two, never
  // a public getter: an instance can be given its own `getRootNode`, and a
  // limit must not ask the object it limits (CWE-693).

  static #firstElementOf(node: Node): Node | null {
    for (let child = node.#first; child !== null; child = child.#next) {
      if (child.#type === ELEMENT) return child;
    }
    return null;
  }

  static #rootOf(node: Node): Node {
    let at = node;
    while (at.#parent !== null) at = at.#parent;
    return at;
  }

  /**
   * Give back the places of a tree's aborted listeners. Only a tree that would
   * otherwise be refused is walked, and subtrees with no signal are skipped.
   * The nodes are counted here, the listeners asked by {@link sweep}.
   */
  static #sweepTree(root: Node): void {
    if (root.#signalled === 0) return;
    let visited = 0;
    const pending: Node[] = [root];
    for (let node = pending.pop(); node !== undefined; node = pending.pop()) {
      visited++;
      sweep(node);
      for (let child = node.#first; child !== null; child = child.#next) {
        if (child.#signalled > 0) pending.push(child);
      }
    }
    root.#realm.work(visited);
  }

  /** The top of this node's tree: itself, if it has no parent. */
  getRootNode(): Node {
    return Node.#rootOf(this);
  }

  get isConnected(): boolean {
    return Node.#rootOf(this).#type === DOCUMENT;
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
    const root = Node.#rootOf(this);
    // The select settles after, and so may the radios that name a form.
    if (node.#options > 0 || this.#formsMatter(node, root)) this.#realm.ready();
    this.#realm.mutations.room(this);
    this.#realm.finishing(() => {
      const { previousSibling, nextSibling } = node;
      this.#detach(node);
      this.#realm.mutations.childList(this, [], [node], previousSibling, nextSibling);
      this.#noteForms([node], root);
    });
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
    this.#realm.refuseWhileMetering();
    if (before !== null && before.#parent !== this) throw new DomError("NotFoundError", operation);
    if (this.#type === TEXT || this.#type === COMMENT || child.#type === DOCUMENT) throw new DomError("HierarchyRequestError", operation);
    if (child.#document !== this.#document) throw new DomError("WrongDocumentError", operation);
    let depth = 0;
    let root: Node = this;
    for (let node: Node | null = this; node !== null; node = node.#parent) {
      if (node === child) throw new DomError("HierarchyRequestError", operation);
      root = node;
      depth++;
    }
    if (this.#type === DOCUMENT) {
      const element = Node.#firstElementOf(this);
      if (child.#type === TEXT || (element !== null && element !== child)) {
        throw new DomError("HierarchyRequestError", operation);
      }
    }
    const { maxDepth, maxNodes } = this.#budget;
    // Every tree already fits, so a move that goes no deeper needs no check.
    let oldDepth = 0;
    for (let node = child.#parent; node !== null; node = node.#parent) oldDepth++;
    if (depth > oldDepth && !child.#fitsIn(maxDepth - depth)) throw new DomBudgetError("maxDepth", maxDepth);
    if (Node.#rootOf(child) !== root) {
      // Moving within a tree adds nothing to it.
      if (root.#size + child.#size > maxNodes) throw new DomBudgetError("maxNodes", maxNodes);
      const { maxTreeBytes } = this.#budget;
      if (root.#bytes + child.#bytes > maxTreeBytes) throw new DomBudgetError("maxTreeBytes", maxTreeBytes);
      const { maxMutationObservers } = this.#budget;
      if (root.#watching + child.#watching > maxMutationObservers) {
        // Some may be left over from before a reset.
        this.#realm.mutations.prune(root);
        this.#realm.mutations.prune(child);
      }
      if (root.#watching + child.#watching > maxMutationObservers) {
        throw new DomBudgetError("maxMutationObservers", maxMutationObservers);
      }
      const { maxListeners } = this.#budget;
      if (root.#listening + child.#listening > maxListeners) {
        Node.#sweepTree(root);
        Node.#sweepTree(Node.#rootOf(child));
        if (root.#listening + child.#listening > maxListeners) {
          throw new DomBudgetError("maxListeners", maxListeners);
        }
      }
    }

    this.#roomForOptions(child);
    // A form control or form arriving may settle others: not once the task is
    // spent. A form also leaves the tree it came from.
    const settles =
      child.#inputs + child.#options > 0 ||
      this.#formsMatter(child, root) ||
      this.#formsMatter(child, Node.#rootOf(child));
    if (settles) this.#realm.ready();
    this.#realm.mutations.room(this);
    if (child.#parent !== null) this.#realm.mutations.room(child.#parent);

    // Inserting a node before itself means "leave it where it is".
    const next = before === child ? child.#next : before;
    this.#realm.finishing(() => {
      // Settled after the attach, so that a move within a tree changes nothing.
      const from = child.#parent === null ? null : Node.#rootOf(child);
      const left = child.#parent;
      if (left !== null) {
        const previous = child.#previous;
        const after = child.#next;
        left.#detach(child);
        this.#realm.mutations.childList(left, [], [child], previous, after);
      }
      this.#attach(child, next);
      this.#realm.mutations.childList(this, [child], [], child.#previous, child.#next);
      if (child.#inputs + child.#options > 0) this.#realm.behaviour.inserted(this.#realm, [child]);
      this.#noteForms([child], root);
      if (from !== null && from !== root) this.#noteForms([child], from);
    });
  }

  /** A select, directly or through an optgroup, takes only so many options. */
  #roomForOptions(child: Node): void {
    if (child.#options === 0) return;
    const select = this.#isSelect ? this : this.#parent !== null && this.#parent.#isSelect ? this.#parent : null;
    if (select === null) return;
    for (let at: Node | null = child; at !== null; at = at.#parent) {
      if (at === select) return; // already counted
    }
    const { maxOptionsPerSelect } = this.#budget;
    if (select.#options + child.#options > maxOptionsPerSelect) {
      throw new DomBudgetError("maxOptionsPerSelect", maxOptionsPerSelect);
    }
  }

  /**
   * Is this subtree at most `levels` deep? A subtree can be no deeper than it
   * has nodes, which answers most calls without a walk. A walk's answer is
   * kept until something below changes, so moving a large subtree again and
   * again measures it once (CWE-407).
   */
  #fitsIn(levels: number): boolean {
    if (this.#size <= levels) return true;
    if (this.#height !== 0) return this.#height <= levels;
    const { deepest, visited } = this.#measure();
    this.#height = deepest;
    work(this, visited);
    return deepest <= levels;
  }

  /** Levels in this subtree, counted without recursion. */
  #measure(): { deepest: number; visited: number } {
    let level = 1;
    let deepest = 1;
    let visited = 1;
    let node: Node = this;
    for (;;) {
      if (node.#first !== null) {
        node = node.#first;
        deepest = Math.max(deepest, ++level);
      } else {
        while (node !== this && node.#next === null) {
          node = node.#parent!;
          level--;
        }
        if (node === this) break;
        node = node.#next!;
      }
      visited++;
    }
    return { deepest, visited };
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
    this.#shiftCursorForInsert(previous, before);
    this.#changed(1, child);
    this.#countParts(child.#inputs, child.#options, child.#forms);
  }

  /** A child was linked in between `previous` and `before`. */
  #shiftCursorForInsert(previous: Node | null, before: Node | null): void {
    const cursor = this.#cursor;
    if (cursor === null || before === null || previous === cursor) return; // after it
    if (previous === null || before === cursor) this.#cursorIndex++; // before it
    else this.#cursor = null;
  }

  /** `child` is about to be unlinked; its siblings are still in place. */
  #shiftCursorForRemove(child: Node): void {
    const cursor = this.#cursor;
    if (cursor === null) return;
    if (child === cursor) {
      // The next child takes the index; at the tail, step back.
      this.#cursor = child.#next ?? child.#previous;
      if (child.#next === null) this.#cursorIndex--;
    } else if (child.#previous === null || child === cursor.#previous) {
      this.#cursorIndex--;
    } else if (child.#next !== null && child !== cursor.#next) {
      this.#cursor = null;
    }
  }

  /** Would moving `subtree` into or out of `root` re-settle any radio? */
  #formsMatter(subtree: Node, root: Node): boolean {
    return subtree.#forms > 0 && root.#type === DOCUMENT && this.#realm.radios.anyPointing(root);
  }

  /** Radios that name a form by id may gain or lose it with those `moved`. */
  #noteForms(moved: readonly Node[], root: Node): void {
    const forms = moved.filter((node) => node.#forms > 0);
    if (forms.length > 0) this.#realm.behaviour.formsMoved(this.#realm, forms, root);
  }

  /** `settle` is false when the caller settles a select once, afterwards. */
  #detach(child: Node, settle = true): void {
    this.#realm.refuseWhileMetering();
    this.#shiftCursorForRemove(child);
    this.#unfocus(child);
    if (child.#previous === null) this.#first = child.#next;
    else child.#previous.#next = child.#next;
    if (child.#next === null) this.#last = child.#previous;
    else child.#next.#previous = child.#previous;
    child.#parent = child.#previous = child.#next = null;
    this.#changed(-1, child);
    this.#countParts(-child.#inputs, -child.#options, -child.#forms);
    if (child.#inputs > 0) this.#realm.behaviour.detached(this.#realm, child);
    if (settle && child.#options > 0) this.#realm.behaviour.removed(this.#realm, this);
  }

  /**
   * A focused element that leaves the tree, even to move within it, loses
   * focus, silently: browsers fire nothing a library can rely on here.
   */
  #unfocus(removed: Node): void {
    for (let at: Node | null = this.#realm.focused; at !== null; at = at.#parent) {
      if (at !== removed) continue;
      this.#realm.focused = null;
      this.#realm.focusChanges++;
      return;
    }
  }

  /** Carry a subtree's form controls up, and note that something changed. */
  #countParts(inputs: number, options: number, forms: number): void {
    for (let node: Node | null = this; node !== null; node = node.#parent) {
      node.#inputs += inputs;
      node.#options += options;
      node.#forms += forms;
      node.#version++;
    }
  }

  /** `child`'s subtree has joined (`sign` 1) or left (-1) this node. */
  #changed(sign: 1 | -1, child: Node): void {
    this.#count += sign;
    this.#remembered = undefined;
    this.#elements = null;
    this.#walked = 0;
    this.#snapshot = null;
    for (let node: Node | null = this; node !== null; node = node.#parent) {
      node.#height = 0;
      node.#size += sign * child.#size;
      node.#bytes += sign * child.#bytes;
      node.#listening += sign * child.#listening;
      node.#signalled += sign * child.#signalled;
      node.#watching += sign * child.#watching;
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
    if (this.#type === TEXT || this.#type === COMMENT) return this.nodeValue;
    const { maxTextOutputBytes } = this.#budget;
    const parts: string[] = [];
    let bytes = 0;
    for (let node = following(this, this); node !== null; node = following(node, this)) {
      if (node.#type !== TEXT) continue;
      const data = textOf(node);
      bytes += utf8LengthUpTo(data, maxTextOutputBytes - bytes);
      if (bytes > maxTextOutputBytes) throw new DomBudgetError("maxTextOutputBytes", maxTextOutputBytes);
      parts.push(data);
    }
    return parts.join("");
  }

  /** Replace every child with one text node (none, for the empty string). */
  set textContent(value: string | null) {
    if (this.#type === DOCUMENT) return;
    if (this.#type === TEXT || this.#type === COMMENT) {
      this.nodeValue = value;
      return;
    }
    const data = value === null || value === undefined ? "" : `${value}`;
    // Everything that can refuse runs before the old children are dropped.
    const text = data === "" ? null : new Text(CONSTRUCT, this.#document, this.#realm, data);
    if (text !== null) {
      let depth = 1;
      for (let node: Node | null = this; node !== null; node = node.#parent) depth++;
      if (depth > this.#budget.maxDepth) throw new DomBudgetError("maxDepth", this.#budget.maxDepth);
      const root = Node.#rootOf(this);
      if (root.#size - this.#size + 2 > this.#budget.maxNodes) {
        throw new DomBudgetError("maxNodes", this.#budget.maxNodes);
      }
      // The old children go; this node's own bytes (its attributes) stay.
      const { maxTreeBytes } = this.#budget;
      if (root.#bytes - this.#bytes + this.#own + text.#bytes > maxTreeBytes) {
        throw new DomBudgetError("maxTreeBytes", maxTreeBytes);
      }
    }
    this.#realm.mutations.room(this);
    this.#realm.finishing(() => {
      const gone = removeAllChildren(this);
      if (text !== null) this.#attach(text, null);
      this.#realm.mutations.childList(this, text === null ? [] : [text], gone, null, null);
    });
  }
}

// What libraries compare `nodeType` against, on the class and every node.
// Without them `dom-accessibility-api` names nothing.
for (const [name, value] of Object.entries({
  ELEMENT_NODE: ELEMENT,
  TEXT_NODE: TEXT,
  COMMENT_NODE: COMMENT,
  DOCUMENT_NODE: DOCUMENT,
  DOCUMENT_FRAGMENT_NODE: 11,
})) {
  Object.defineProperty(Node, name, { value, enumerable: true });
  Object.defineProperty(Node.prototype, name, { value, enumerable: true });
}

/** What text and comment nodes share: a string, within the limits. */
export class CharacterData extends Node {
  #data = "";

  static {
    textOf = (node) => (node as CharacterData).#data;
    commentOf = (node) => (node.nodeType === COMMENT ? (node as CharacterData).#data : null);
  }

  constructor(key: typeof CONSTRUCT, type: typeof TEXT | typeof COMMENT, document: Node, realm: Realm, data: string) {
    super(key, type, document, realm);
    this.#write(data);
  }

  /** Check the per-node limit, then the tree's, then store. */
  #write(data: string): void {
    const budget = budgetOf(this);
    withinBytes(data, budget, "maxTextBytes");
    const bytes = (text: string): number => utf8LengthUpTo(text, budget.maxTextBytes);
    const { mutations } = realmOf(this);
    mutations.room(this);
    const old = this.#data;
    charge(this, bytes(data) - bytes(old));
    this.#data = data;
    // The constructor writes too, to a node nothing can be watching yet.
    mutations.characterData(this, old);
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

/** A run of characters. Its data is never parsed as markup. */
export class Text extends CharacterData {
  constructor(key: typeof CONSTRUCT, document: Node, realm: Realm, data: string) {
    super(key, TEXT, document, realm, data);
  }
}

/** `<!--data-->`. Only the parser of `innerHTML` makes one (BR05 §6.1). */
export class Comment extends CharacterData {
  constructor(key: typeof CONSTRUCT, document: Node, realm: Realm, data: string) {
    super(key, COMMENT, document, realm, data);
  }
}

/** A comment of `document`'s environment; only the parser makes one. */
export const createComment = (document: Node, data: string): Comment =>
  new Comment(CONSTRUCT, document, realmOf(document), data);
Object.freeze(createComment);

Object.freeze(following);
Object.freeze(charge);
Object.freeze(roomFor);
Object.freeze(work);
Object.freeze(budgetOf);
Object.freeze(parentOf);
Object.freeze(rootOf);
Object.freeze(tallyListeners);
Object.freeze(remembered);
for (const helper of [childrenOf, markFormPart, markedInputs, versionOf, textOf]) Object.freeze(helper);
for (const helper of [commentOf, depthOf, replaceChildren]) Object.freeze(helper);
for (const exported of [NodeList, Node, CharacterData, Text, Comment]) {
  Object.freeze(exported.prototype);
  Object.freeze(exported);
}
