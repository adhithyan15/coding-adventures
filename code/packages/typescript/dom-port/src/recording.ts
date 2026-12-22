/**
 * # The recording DOM: an in-memory `DomPort` for tests
 *
 * `createRecordingDom` returns two things:
 *
 * - `port`, the {@link DomPort} handed to the code under test, and
 * - `control`, the test's side: it drives the user (`click`, `type`), scripts
 *   geometry, and inspects what happened (`outline`, `calls`, `errors`).
 *
 * The code under test never sees `control`.
 *
 * ## The model
 *
 * ```text
 *   handle (frozen, empty object) ──WeakMap──▶ NodeRecord
 *                                               kind: document | element | text | shadow
 *                                               parent ─▶ NodeRecord | null
 *                                               first, last ─▶ children, linked by prev, next
 *                                               attributes: Map<string, string>
 *                                               form: FormState fields
 *                                               listeners: Map<type, listener[]>
 * ```
 *
 * The `WeakMap` is the brand check: a value is a handle of this port exactly
 * when this port's map has it. A forged object, a primitive or another port's
 * handle is not in the map (CWE-639, CWE-20).
 *
 * ## Departures from the web DOM, on purpose
 *
 * | here | web DOM | why |
 * |---|---|---|
 * | a removed node is retired; its handle is refused afterwards | it can be re-inserted | `maxNodes` stays exact, and use of a stale handle is caught (CWE-416 in spirit) |
 * | a throwing listener is recorded in `control.errors` and the rest still run | reported to the console | tests can assert on it |
 * | `elementAt` and `rect` return only what the test scripted | layout | there is no layout engine |
 *
 * ## Depth, precisely
 *
 * The root element (`documentRoot`, what `document.body` was) is at depth 1,
 * its children at 2, and so on; a text node or shadow root counts as a level
 * like an element. The top of a detached subtree is also at depth 1. A tree
 * may hold a node at depth `maxDepth` and no deeper.
 * Inserting a subtree of height `h` under a node at depth `p` is refused when
 * `p + h > maxDepth`, before anything moves.
 *
 * ## No recursion on input
 *
 * Every walk over the tree (subtree size, height, text, query, retirement)
 * uses an explicit stack. Native stack use does not depend on tree shape.
 */

import { DomBudgetError, DomHandleError, DomInputError } from "./errors.js";
import { apply, own } from "./intrinsics.js";
import { type DomBudget, checkDomBudget, utf8LengthUpTo } from "./budget.js";
import {
  type Charge,
  type Matchable,
  type PathState,
  type SelectorList,
  createPathMatcher,
  parseSelector,
} from "./selector.js";
import {
  type ComponentLifecycle,
  type DomEvent,
  type DomEventInit,
  type DomListener,
  type DomPort,
  type EventTarget,
  type FormState,
  type NodeHandle,
  type Rect,
  ANIMATION_ELEMENTS,
  ANIMATION_VALUE_ATTRIBUTES,
  REFUSED_ELEMENTS,
  URL_ATTRIBUTES,
} from "./port.js";

type Kind = "document" | "element" | "text" | "shadow";

interface NodeRecord {
  readonly handle: NodeHandle;
  readonly kind: Kind;
  readonly name: string;
  parent: NodeRecord | null;
  /** The child list, doubly linked: see "Changing the tree". */
  first: NodeRecord | null;
  last: NodeRecord | null;
  prev: NodeRecord | null;
  next: NodeRecord | null;
  attributes: Map<string, string>;
  text: string;
  /** The UTF-8 length of `text`, stored so reading it back need not measure it. */
  textBytes: number;
  readonly form: Partial<FormState>;
  listeners: Map<string, DomListener[]>;
  shadow: NodeRecord | null;
  /** For a shadow root: its host. */
  host: NodeRecord | null;
  retired: boolean;
}

/*
 * ## Where a lifecycle's hooks come from
 *
 * A lifecycle may be a plain record or an instance of a class, so a hook may
 * sit on the object or up its prototype chain. The walk stops **before** the
 * last prototype, which is `Object.prototype` (of this realm or another):
 *
 * ```text
 *   instance ──▶ Panel.prototype ──▶ Base.prototype ──▶ Object.prototype ──▶ null
 *   └──────────────── searched ───────────────────┘     never searched
 * ```
 *
 * A hook written to `Object.prototype` by some polluting merge elsewhere in
 * the program is therefore never called (CWE-1321), and a class's methods are
 * not lost (CWE-665).
 */

/** How long a prototype chain may be; a proxy can make one that never ends. */
const MAX_PROTOTYPES = 64;

/** The three hooks, each read at most once, each function bound to `lifecycle`. */
function readHooks(lifecycle: object, bad: () => Error): ComponentLifecycle {
  const declaring: object[] = [];
  for (let at: object | null = lifecycle; at !== null; at = Object.getPrototypeOf(at) as object | null) {
    if (at !== lifecycle && Object.getPrototypeOf(at) === null) break;
    if (declaring.length === MAX_PROTOTYPES) throw bad();
    declaring.push(at);
  }
  const read = (name: keyof ComponentLifecycle): unknown =>
    declaring.some((object) => Object.hasOwn(object, name))
      ? (lifecycle as Record<string, unknown>)[name]
      : undefined;
  const method = (name: "connected" | "attributeChanged") => {
    const hook = read(name);
    if (hook === undefined) return undefined;
    if (typeof hook !== "function") throw bad();
    return (...args: unknown[]): void => {
      apply(hook, lifecycle, args);
    };
  };
  return {
    connected: method("connected"),
    attributeChanged: method("attributeChanged"),
    observedAttributes: read("observedAttributes") as readonly string[] | undefined,
  };
}

/** One `connected` call an operation is going to make. */
interface Planned {
  readonly record: NodeRecord;
  readonly lifecycle: ComponentLifecycle;
}

/** One recorded port call: the operation's name only, never its arguments. */
export interface RecordedCall {
  readonly operation: string;
}

/** The test's side of a recording DOM. */
export interface RecordingControl {
  /** Every port operation called, in order (capped at `maxLog`). */
  readonly calls: readonly RecordedCall[];
  /** How many calls were not logged because the log was full. */
  readonly droppedCalls: number;
  /** Errors thrown by listeners and lifecycle callbacks (capped at `maxLog`). */
  readonly errors: readonly unknown[];
  /** How many errors were not kept because `errors` was full. */
  readonly droppedErrors: number;
  /** Pointer captures requested through `geometry.capturePointer` (capped at `maxLog`). */
  readonly captures: readonly { node: NodeHandle; pointerId: number }[];
  /** How many captures were not kept because `captures` was full. */
  readonly droppedCaptures: number;
  /** Live (not retired) nodes, including the document root. */
  liveNodes(): number;
  /** Code units whose UTF-8 length has been measured, so tests can count work. */
  measuredChars(): number;
  /** Steps taken up ancestor chains by depth and cycle checks, so tests can count work. */
  ancestorSteps(): number;
  /** Nodes taken out of child lists, one each, so tests can count work. */
  childListWork(): number;
  /** Nodes visited by the walks a tree change makes, so tests can count work. */
  subtreeVisits(): number;
  /** How many event types on `target` have a live listener. */
  listenerTypes(target: EventTarget): number;
  /** Script the rectangle `geometry.rect` and `elementAt` report for a node. */
  setRect(node: NodeHandle, rect: Rect): void;
  /** A user click: no event at all on a disabled control, as in a browser. */
  click(node: NodeHandle): { readonly dispatched: boolean };
  /** A user typing: set the value, then dispatch a bubbling `input`. */
  type(node: NodeHandle, value: string): void;
  /** A deterministic outline of a subtree, for assertions. */
  outline(node?: NodeHandle): string;
}

export interface RecordingDom {
  readonly port: DomPort;
  readonly control: RecordingControl;
}

export interface RecordingOptions {
  readonly budget: DomBudget;
  /**
   * How many entries `control.calls`, `control.errors` and `control.captures`
   * each keep: a safe integer, 0 or more. Default 10,000.
   */
  readonly maxLog?: number;
}

const ELEMENT_NAME = /^[a-z][a-z0-9]*(?:-[a-z0-9]+)*$/;
const ATTRIBUTE_NAME = /^[a-zA-Z_][a-zA-Z0-9_.:-]*$/;
const EVENT_TYPE = /^[a-zA-Z][a-zA-Z0-9_-]*$/;
const DATA_KEY = /^[a-z][a-zA-Z0-9]*$/;
const FORM_CONTROLS = Object.freeze(["button", "input", "select", "textarea", "fieldset", "option", "optgroup"]);
const REFUSED = new Set(REFUSED_ELEMENTS);
const URL_ATTRS = new Set(URL_ATTRIBUTES);
const ANIMATIONS = new Set(ANIMATION_ELEMENTS);
const ANIMATION_VALUES = new Set(ANIMATION_VALUE_ATTRIBUTES);
const FORM_FIELDS: ReadonlySet<unknown> = new Set<keyof FormState>([
  "value",
  "checked",
  "indeterminate",
  "disabled",
  "readOnly",
  "selectionStart",
  "selectionEnd",
  "selectionDirection",
  "scrollTop",
]);
const SCRIPT_SCHEMES = Object.freeze(["javascript:", "vbscript:", "data:"]);

/**
 * The stored form of an attribute name: ASCII upper case folded to lower, as
 * a browser does for HTML elements (CWE-178). Only ASCII: `toLowerCase` would
 * also turn the Kelvin sign into `k`.
 */
const foldName = (name: string): string => name.replace(/[A-Z]+/g, (upper) => upper.toLowerCase());

/*
 * ## Numbers (CWE-20)
 *
 * Each numeric position has one rule; nothing non-finite is stored, and `-0`
 * is stored as `+0`, which is what `value + 0` gives.
 *
 * | position | accepts |
 * |---|---|
 * | scrollTop, selectionStart, selectionEnd | safe integer >= 0 |
 * | pointerId, button | safe integer |
 * | clientX, clientY, rect x, y | finite number |
 * | rect width, height | finite number >= 0 |
 * | elementAt x, y | any number; a non-finite point finds nothing |
 */
const isInteger = (value: unknown): value is number => typeof value === "number" && Number.isSafeInteger(value);
const isFiniteNumber = (value: unknown): value is number => typeof value === "number" && Number.isFinite(value);

/**
 * Is `value` a URL with a script scheme? Browsers ignore ASCII whitespace and
 * control characters inside a scheme (`java\tscript:` runs), so they are
 * removed before comparing, case-insensitively.
 */
export function isScriptUrl(value: string): boolean {
  if (typeof value !== "string") throw new DomInputError("not-a-string", "isScriptUrl");
  let compact = "";
  for (const c of value) {
    const code = c.codePointAt(0) ?? 0;
    if (code <= 0x20 || code === 0x7f) continue;
    compact += c.toLowerCase();
    if (compact.length > 16) break;
  }
  return SCRIPT_SCHEMES.some((scheme) => compact.startsWith(scheme));
}

export function createRecordingDom(options: RecordingOptions): RecordingDom {
  if (typeof options !== "object" || options === null) throw new DomInputError("options", "createRecordingDom");
  // A checked, frozen copy: the caller keeps no hold on the limits (CWE-1284).
  const budget = checkDomBudget(own(options, "budget"));
  const givenMaxLog = own(options, "maxLog");
  const maxLog = givenMaxLog === undefined ? 10_000 : givenMaxLog;
  if (typeof maxLog !== "number" || !Number.isSafeInteger(maxLog) || maxLog < 0) {
    throw new DomInputError("max-log", "createRecordingDom");
  }
  const records = new WeakMap<object, NodeRecord>();
  const calls: RecordedCall[] = [];
  let droppedCalls = 0;
  const errors: unknown[] = [];
  const captures: { node: NodeHandle; pointerId: number }[] = [];
  let droppedErrors = 0;
  let droppedCaptures = 0;
  const rects = new WeakMap<NodeRecord, Rect>();
  const components = new Map<string, ComponentLifecycle>();
  const hostListeners = new Map<string, DomListener[]>();
  /** Live listeners per table, so `listen` never has to add them up. */
  const listenerCounts = new WeakMap<Map<string, DomListener[]>, number>();
  let live = 0;
  let focused: NodeRecord | null = null;
  /** How deeply listeners and lifecycle callbacks are nested right now. */
  let nesting = 0;
  /** How many public operations are running, one inside another. */
  let running = 0;
  /** Callbacks and listeners called since the outermost operation began. */
  let spent = 0;
  let childListWork = 0;
  let subtreeVisits = 0;
  let ancestorSteps = 0;
  let measuredChars = 0;

  const log = (operation: string) => {
    if (calls.length < maxLog) calls.push(Object.freeze({ operation }));
    else droppedCalls += 1;
  };

  // ── records and handles ──────────────────────────────────────────────────

  /** `counted: false` leaves `live` for a tree change's commit to add. */
  const make = (kind: Kind, name: string, counted = true): NodeRecord => {
    if (live + 1 > budget.maxNodes) throw new DomBudgetError("maxNodes", budget.maxNodes);
    const handle = Object.freeze(Object.create(null)) as NodeHandle;
    const record: NodeRecord = {
      handle,
      kind,
      name,
      parent: null,
      first: null,
      last: null,
      prev: null,
      next: null,
      attributes: new Map(),
      text: "",
      textBytes: 0,
      form: Object.create(null),
      listeners: new Map(),
      shadow: null,
      host: null,
      retired: false,
    };
    records.set(handle, record);
    if (counted) live += 1;
    return record;
  };

  const resolve = (value: unknown, operation: string): NodeRecord => {
    const record = typeof value === "object" && value !== null ? records.get(value) : undefined;
    if (record === undefined) throw new DomHandleError("foreign", operation);
    if (record.retired) throw new DomHandleError("retired", operation);
    return record;
  };

  const element = (value: unknown, operation: string): NodeRecord => {
    const record = resolve(value, operation);
    if (record.kind !== "element") throw new DomHandleError("kind", operation);
    return record;
  };

  /** A node that can have children: the document, an element, a shadow root. */
  const container = (value: unknown, operation: string): NodeRecord => {
    const record = resolve(value, operation);
    if (record.kind === "text") throw new DomHandleError("kind", operation);
    return record;
  };

  const string = (value: unknown, operation: string): string => {
    if (typeof value !== "string") throw new DomInputError("not-a-string", operation);
    return value;
  };

  /** The UTF-8 length of `value`, counted no further than `limit`. */
  const measure = (value: string, limit: number): number => {
    const bytes = utf8LengthUpTo(value, limit);
    measuredChars += Math.min(value.length, bytes);
    return bytes;
  };

  /** Refuse `value` over its limit; otherwise return its length in bytes. */
  const checkBytes = (value: string, limit: "maxNameBytes" | "maxValueBytes" | "maxTextBytes"): number => {
    const bytes = measure(value, budget[limit]);
    if (bytes > budget[limit]) throw new DomBudgetError(limit, budget[limit]);
    return bytes;
  };

  /*
   * ## Bounding what comes back out (CWE-770)
   *
   * Every stored string is bounded, but any number of nodes can hold the same
   * one, so a result that joins them is bounded separately. A meter adds up
   * each piece's size **before** the piece is kept:
   *
   * ```text
   *   limit 16 MiB   node 1: 4 MiB … node 4: 4 MiB   node 5: refused
   * ```
   */
  const outputMeter = () => {
    let used = 0;
    const take = (bytes: number) => {
      used += bytes;
      if (used > budget.maxTextOutputBytes) {
        throw new DomBudgetError("maxTextOutputBytes", budget.maxTextOutputBytes);
      }
    };
    const room = () => budget.maxTextOutputBytes - used;
    return {
      take,
      room,
      /** Measure `piece` and take it; stops counting once it cannot fit. */
      takeString: (piece: string) => take(measure(piece, room())),
      /**
       * Refuse, before it is escaped, a value that cannot fit: it has at least
       * one byte of UTF-8 for each code unit. So escaping never starts on more
       * than the room left.
       */
      fits: (value: string) => {
        if (value.length > room()) take(value.length);
      },
    };
  };

  const documentRecord = make("document", "#document");
  const root = make("element", "body");
  root.parent = documentRecord;
  documentRecord.first = root;
  documentRecord.last = root;

  /**
   * Copy a caller's array into one of our own (CWE-20, CWE-843).
   *
   * A caller's collection is data, never code: its `map`, `includes` and
   * iterator may be replaced, and what they return never passed a handle
   * check. So the value must be an array with the ordinary prototype, its
   * `length` is read once and bounded, and each index is read once. Reading
   * can still run caller code (an index getter, a Proxy trap), which is why
   * this is done **before** anything is checked or changed: the checks that
   * follow run over our copy and the tree as it is then.
   */
  const copyArray = (
    value: unknown,
    limit: "maxNodes" | "maxAttributesPerElement",
    code: "children" | "observed-attributes",
    operation: string,
  ): unknown[] => {
    if (!Array.isArray(value) || Object.getPrototypeOf(value) !== Array.prototype) {
      throw new DomInputError(code, operation);
    }
    const length: unknown = value.length;
    if (typeof length !== "number" || !Number.isSafeInteger(length) || length < 0) {
      throw new DomInputError(code, operation);
    }
    if (length > budget[limit]) throw new DomBudgetError(limit, budget[limit]);
    const copy: unknown[] = [];
    for (let i = 0; i < length; i++) {
      // A hole is not an element: reading it would ask the prototype chain,
      // which any code in the program may have written to (CWE-1321).
      if (!Object.hasOwn(value, i)) throw new DomInputError(code, operation);
      copy.push(value[i]);
    }
    return copy;
  };

  // ── walks, all iterative ─────────────────────────────────────────────────

  /**
   * Every record in `start`'s subtree, `start` first, in document order.
   * A record in `skip` below `start` is left out with all below it: it is
   * going somewhere of its own. `start` is visited even if it is in `skip`,
   * so walking each of a set of nested nodes visits every node once.
   */
  const subtree = (start: NodeRecord, includeShadow: boolean, skip?: ReadonlySet<NodeRecord>): NodeRecord[] => {
    const out: NodeRecord[] = [];
    const stack = [start];
    while (stack.length > 0) {
      const record = stack.pop() as NodeRecord;
      if (record !== start && skip?.has(record)) continue;
      out.push(record);
      subtreeVisits += 1;
      for (let child = record.last; child !== null; child = child.prev) stack.push(child);
      if (includeShadow && record.shadow !== null) stack.push(record.shadow);
    }
    return out;
  };

  /**
   * The depth of `record`: nodes from it up to the top of its tree, crossing
   * shadow roots, not counting the document. The root element is at depth 1,
   * and so is the top of a detached subtree.
   */
  const depthOf = (record: NodeRecord): number => {
    let depth = 0;
    for (let cursor: NodeRecord | null = record; cursor !== null; cursor = cursor.parent ?? cursor.host) {
      if (cursor.kind === "document") break;
      depth += 1;
      ancestorSteps += 1;
      if (depth > budget.maxDepth + 2) break; // the tree is already bounded; this is belt and braces
    }
    return depth;
  };

  /** The children of `record`, as a new array in order. */
  const childrenOf = (record: NodeRecord): NodeRecord[] => {
    const out: NodeRecord[] = [];
    for (let child = record.first; child !== null; child = child.next) out.push(child);
    return out;
  };

  /** The height of `start`'s subtree without what is in `skip`: 1 for a leaf. */
  const heightOf = (start: NodeRecord, skip?: ReadonlySet<NodeRecord>): number => {
    let height = 0;
    const stack: [NodeRecord, number][] = [[start, 1]];
    while (stack.length > 0) {
      const [record, level] = stack.pop() as [NodeRecord, number];
      if (record !== start && skip?.has(record)) continue;
      height = Math.max(height, level);
      subtreeVisits += 1;
      for (let child = record.first; child !== null; child = child.next) stack.push([child, level + 1]);
      if (record.shadow !== null) stack.push([record.shadow, level + 1]);
    }
    return height;
  };

  const isConnected = (record: NodeRecord): boolean => {
    let cursor: NodeRecord | null = record;
    while (cursor !== null) {
      if (cursor === documentRecord) return true;
      cursor = cursor.parent ?? cursor.host;
    }
    return false;
  };

  /*
   * ## Changing the tree: prepare, then commit
   *
   * A change that stops half way (a deep caller stack makes any function call
   * throw `RangeError`) would leave a node in two lists, or in none. So every
   * change is made in two steps (CWE-460):
   *
   * ```text
   *   prepare   list what moves and what will be retired
   *             may throw; nothing has changed
   *   commit    relink and assign pointers in loops
   *             calls no function, so it cannot run out of stack
   * ```
   *
   * Child lists are doubly linked, so taking a node out costs the same however
   * many siblings it has. An array would be copied or shifted for each, which
   * makes removing many children quadratic (CWE-407):
   *
   * ```text
   *   first ─▶ A ⇄ B ⇄ C ◀─ last      take B: A.next = C, C.prev = A
   * ```
   */

  /** What a retired record holds instead of its contents. */
  type Emptied = Pick<NodeRecord, "attributes" | "listeners">;

  /*
   * Made while preparing. The handle stays in `records` so later use is
   * reported as `retired` rather than `foreign`; with its contents gone, a
   * retained handle keeps only an empty record alive (the WeakMap frees it
   * with the handle).
   */
  const emptiedFor = (released: readonly NodeRecord[]): (Emptied | null)[] =>
    released.map((record) =>
      record.attributes.size + record.listeners.size === 0 ? null : { attributes: new Map(), listeners: new Map() },
    );

  /** What one tree change writes. */
  interface TreeChange {
    /** Nodes taken out of whatever list holds them. */
    readonly moving: readonly NodeRecord[];
    /** Where `moving` then goes, at the end and in order; `null` for nowhere. */
    readonly to: NodeRecord | null;
    /** A node whose whole list is dropped first; all left in it are retired. */
    readonly clear?: NodeRecord;
    /** Nodes to retire, and their empty replacements from {@link emptiedFor}. */
    readonly released: readonly NodeRecord[];
    readonly emptied: readonly (Emptied | null)[];
    /** How many of `moving` were made for this change and are not yet counted. */
    readonly created?: number;
  }

  const commit = ({ moving, to, clear, released, emptied, created = 0 }: TreeChange) => {
    // Committing: property reads and writes only, to the end of the function.
    for (let i = 0; i < moving.length; i++) {
      const node = moving[i];
      const from = node.parent;
      if (from !== null) {
        if (node.prev !== null) node.prev.next = node.next;
        else from.first = node.next;
        if (node.next !== null) node.next.prev = node.prev;
        else from.last = node.prev;
        node.parent = null;
        node.prev = null;
        node.next = null;
        childListWork += 1;
      }
    }
    if (clear !== undefined) {
      clear.first = null;
      clear.last = null;
    }
    for (let i = 0; i < released.length; i++) {
      const record = released[i];
      const fresh = emptied[i];
      record.retired = true;
      record.parent = null;
      record.first = null;
      record.last = null;
      record.prev = null;
      record.next = null;
      record.shadow = null;
      record.host = null;
      if (fresh !== null) {
        record.attributes = fresh.attributes;
        record.listeners = fresh.listeners;
      }
      if (focused === record) focused = null;
      live -= 1;
    }
    if (to !== null) {
      for (let i = 0; i < moving.length; i++) {
        const node = moving[i];
        node.parent = to;
        node.prev = to.last;
        if (to.last !== null) to.last.next = node;
        else to.first = node;
        to.last = node;
      }
    }
    live += created;
  };

  /** Retire `start` and its subtree. */
  const retire = (start: NodeRecord) => {
    const released = subtree(start, true);
    commit({ moving: [start], to: null, released, emptied: emptiedFor(released) });
  };

  /**
   * Make `incoming` the whole child list of `target`, retiring what was there.
   * `make` builds any new node last, so nothing is counted for a change that
   * could not be prepared.
   */
  const replaceList = (target: NodeRecord, incoming: readonly NodeRecord[], make?: () => NodeRecord) => {
    const leaving = new Set(incoming);
    const released: NodeRecord[] = [];
    for (let old = target.first; old !== null; old = old.next) {
      if (leaving.has(old)) continue; // it stays alive, with what it takes along
      for (const record of subtree(old, true, leaving)) released.push(record);
    }
    const emptied = emptiedFor(released);
    const moving = incoming.slice();
    if (make !== undefined) moving.push(make());
    commit({ moving, to: target, clear: target, released, emptied, created: make === undefined ? 0 : 1 });
  };

  /**
   * May this node be moved at all? Not the document, not a shadow root (it
   * belongs to its host), and not the root element: moved under a detached
   * element it would be retired with that element, and the port would have
   * no root (CWE-664).
   */
  const movable = (child: NodeRecord, operation: string) => {
    if (child === root || child.kind === "document" || child.kind === "shadow") {
      throw new DomInputError("hierarchy", operation);
    }
  };

  /** Check that `child` may go under `parent`, then move it there. */
  const insert = (parent: NodeRecord, child: NodeRecord, operation: string): Planned[] => {
    movable(child, operation);
    for (let cursor: NodeRecord | null = parent; cursor !== null; cursor = cursor.parent ?? cursor.host) {
      if (cursor === child) throw new DomInputError("hierarchy", operation);
    }
    if (depthOf(parent) + heightOf(child) > budget.maxDepth) {
      throw new DomBudgetError("maxDepth", budget.maxDepth);
    }
    const plan = planConnect(parent, [child]);
    reserve(plan.length);
    commit({ moving: [child], to: parent, released: [], emptied: [] });
    return plan;
  };

  // ── re-entry (CWE-674) ───────────────────────────────────────────────────

  /*
   * A listener may dispatch, and a lifecycle callback may change the tree,
   * which may call a callback again:
   *
   *   attributeChanged -> set the attribute -> attributeChanged -> …
   *   connected -> append another one -> connected -> …
   *
   * Both count against one bound, `maxDispatchDepth`. An operation that would
   * call something one level too deep is refused **before** it changes the
   * tree, so there is never a change whose callback was silently skipped. The
   * refusal is thrown inside the calling callback, and lands in `errors`
   * unless that callback catches it.
   */

  /*
   * Depth alone does not bound work (CWE-834): a callback that makes two
   * re-entrant changes each time makes 2^depth calls. So every callback and
   * listener is also counted against `maxCallbacksPerOperation`, from the
   * outermost public operation until it returns. Operations made by
   * callbacks share that count.
   *
   * ```text
   *   dispatch            running 1   spent reset to 0
   *     listener                      spent 1
   *       dispatch        running 2   no reset
   *         listener                  spent 2
   * ```
   */

  /** Run one public operation; the outermost starts a fresh count. */
  const operate = <R>(body: () => R): R => {
    if (running === 0) spent = 0;
    running += 1;
    try {
      return body();
    } finally {
      running -= 1;
    }
  };

  /** Throw unless `calls` more fit in the operation's total. */
  const requireCalls = (calls: number) => {
    if (spent + calls > budget.maxCallbacksPerOperation) {
      throw new DomBudgetError("maxCallbacksPerOperation", budget.maxCallbacksPerOperation);
    }
  };

  /** Count one call, then make it, recording what it throws. */
  const invoke = (work: () => void) => {
    requireCalls(1);
    spent += 1;
    guard(work);
  };

  /** Throw unless `calls` more, one level deeper, fit. Call before mutating. */
  const requireRoom = (calls = 1) => {
    if (nesting + 1 > budget.maxDispatchDepth) {
      throw new DomBudgetError("maxDispatchDepth", budget.maxDispatchDepth);
    }
    requireCalls(calls);
  };

  /** Run one lifecycle callback, one level deeper. */
  const callback = (work: () => void) => {
    nesting += 1;
    try {
      invoke(work);
    } finally {
      nesting -= 1;
    }
  };

  /*
   * The `connected` calls an operation will make are listed, and their places
   * in the call budget taken, **before** it changes the tree (CWE-460). The
   * list is what runs:
   *
   * ```text
   *   budget 10   plan [A, B]   reserve 2 -> 8 left for whatever A and B do
   * ```
   *
   * So work done by A's callback can never leave B unannounced. It can use
   * only what was left over. An element a callback adds is not on this list:
   * the operation that adds it announces it.
   */

  /**
   * The `connected` calls moving `starts` under `parent` will make, in order:
   * the order of the tree the move makes. Each of `moving` (all the starts)
   * takes its subtree less the others, so an element is listed once. The list
   * is refused as soon as it outgrows the budget, not after it is built.
   */
  const planConnect = (
    parent: NodeRecord,
    starts: readonly NodeRecord[],
    moving?: ReadonlySet<NodeRecord>,
  ): Planned[] => {
    const plan: Planned[] = [];
    if (components.size === 0 || !isConnected(parent)) return plan;
    for (const start of starts) {
      for (const record of subtree(start, false, moving)) {
        const lifecycle = record.kind === "element" ? components.get(record.name) : undefined;
        if (!lifecycle?.connected) continue;
        plan.push({ record, lifecycle });
        requireCalls(plan.length);
      }
    }
    return plan;
  };

  /** Take `calls` places in the operation's budget, or throw. */
  const reserve = (calls: number) => {
    if (calls === 0) return;
    requireRoom(calls);
    spent += calls;
  };

  /** Run a call whose place was reserved, one level deeper. */
  const runReserved = (work: () => void) => {
    nesting += 1;
    try {
      guard(work);
    } finally {
      nesting -= 1;
    }
  };

  /** The callback a change of `name` on `record` would call, if any. */
  const observer = (record: NodeRecord, name: string): ComponentLifecycle | undefined => {
    const lifecycle = components.get(record.name);
    const observes = lifecycle?.attributeChanged && lifecycle.observedAttributes?.includes(name);
    return observes && isConnected(record) ? lifecycle : undefined;
  };

  /*
   * The list of elements to call is taken before the first callback runs, so
   * a callback can remove or move a later one. That one is skipped: calling
   * it would hand out a retired handle, or announce a connection that is
   * not there (CWE-672).
   */

  /** Make the planned `connected` calls. */
  const connect = (plan: readonly Planned[]) => {
    for (const { record, lifecycle } of plan) {
      if (isConnected(record)) runReserved(() => lifecycle.connected?.(record.handle));
    }
  };

  const guard = (work: () => void) => {
    try {
      work();
    } catch (error) {
      if (errors.length < maxLog) errors.push(error);
      else droppedErrors += 1;
    }
  };

  // ── selector matching (CWE-407) ──────────────────────────────────────────

  /**
   * One element as the matcher sees it. The path matcher carries what the
   * ancestors matched, so the view never needs to look up.
   */
  const matchable = (record: NodeRecord): Matchable => ({
    name: record.name,
    attribute: (name: string) => record.attributes.get(name) ?? null,
  });

  /** A fresh step counter: each operation gets `maxSelectorSteps`. */
  const stepCounter = (): Charge => {
    let steps = 0;
    return (cost = 1) => {
      steps += cost;
      if (steps > budget.maxSelectorSteps) {
        throw new DomBudgetError("maxSelectorSteps", budget.maxSelectorSteps);
      }
    };
  };

  /** `record` and its element ancestors, the topmost first. */
  const elementPath = (record: NodeRecord): NodeRecord[] => {
    const path: NodeRecord[] = [];
    for (let cursor: NodeRecord | null = record; cursor !== null; cursor = cursor.parent) {
      if (cursor.kind === "element") path.push(cursor);
    }
    return path.reverse();
  };

  /**
   * The element descendants of `scope` that match, in document order: one
   * depth-first walk that hands each child what its ancestors matched.
   * Ancestors above `scope` count, so its own path is matched first.
   */
  const select = (scope: NodeRecord, list: SelectorList, firstOnly: boolean): NodeHandle[] => {
    const matcher = createPathMatcher(list, stepCounter());
    let above = matcher.start;
    for (const record of elementPath(scope)) above = matcher.advance(above, matchable(record));

    const found: NodeHandle[] = [];
    const stack: [NodeRecord, PathState][] = [];
    const pushChildren = (record: NodeRecord, state: PathState) => {
      for (let child = record.last; child !== null; child = child.prev) stack.push([child, state]);
    };
    pushChildren(scope, above);
    while (stack.length > 0) {
      const [record, state] = stack.pop() as [NodeRecord, PathState];
      if (record.kind !== "element") continue;
      const view = matchable(record);
      if (matcher.matches(state, view)) {
        found.push(record.handle);
        if (firstOnly) break;
      }
      if (record.first !== null) pushChildren(record, matcher.advance(state, view));
    }
    return found;
  };

  /** The nearest of `node` and its element ancestors that matches. */
  const nearest = (node: NodeRecord, list: SelectorList): NodeHandle | null => {
    const matcher = createPathMatcher(list, stepCounter());
    let above = matcher.start;
    let found: NodeHandle | null = null;
    for (const record of elementPath(node)) {
      const view = matchable(record);
      if (matcher.matches(above, view)) found = record.handle; // a deeper one replaces it
      above = matcher.advance(above, view);
    }
    return found;
  };

  const descendants = (scope: NodeRecord): NodeRecord[] =>
    subtree(scope, false).filter((record) => record !== scope && record.kind === "element");

  // ── attributes ───────────────────────────────────────────────────────────

  const checkAttribute = (element: string, name: string, value: string, operation: string) => {
    checkBytes(name, "maxNameBytes");
    if (!ATTRIBUTE_NAME.test(name)) throw new DomInputError("attribute-name", operation);
    if (name.length >= 2 && name.slice(0, 2).toLowerCase() === "on") {
      throw new DomInputError("event-handler-attribute", operation);
    }
    checkBytes(value, "maxValueBytes");
    const key = name.toLowerCase();
    if (URL_ATTRS.has(key) && isScriptUrl(value)) {
      throw new DomInputError("script-url", operation);
    }
    // `split` of a value already held to maxValueBytes, so it is bounded.
    if (ANIMATIONS.has(element) && ANIMATION_VALUES.has(key) && value.split(";").some(isScriptUrl)) {
      throw new DomInputError("script-url", operation);
    }
  };

  const setAttribute = (record: NodeRecord, written: string, value: string, operation: string) => {
    checkAttribute(record.name, written, value, operation);
    const name = foldName(written); // folded only once it is known to be ASCII
    if (!record.attributes.has(name) && record.attributes.size + 1 > budget.maxAttributesPerElement) {
      throw new DomBudgetError("maxAttributesPerElement", budget.maxAttributesPerElement);
    }
    if (observer(record, name)) requireRoom();
    const old = record.attributes.get(name) ?? null;
    record.attributes.set(name, value);
    attributeChanged(record, name, old, value);
  };

  const attributeChanged = (record: NodeRecord, name: string, old: string | null, value: string | null) => {
    const lifecycle = observer(record, name);
    if (lifecycle) callback(() => lifecycle.attributeChanged?.(record.handle, name, old, value));
  };

  const removeAttribute = (record: NodeRecord, name: string) => {
    const old = record.attributes.get(name);
    if (old === undefined) return;
    if (observer(record, name)) requireRoom();
    record.attributes.delete(name);
    attributeChanged(record, name, old, null);
  };

  // ── forms ────────────────────────────────────────────────────────────────

  const formRead = <K extends keyof FormState>(record: NodeRecord, field: K): FormState[K] => {
    // An allowlist: the last branch below indexes `form` with this name.
    if (!FORM_FIELDS.has(field)) throw new DomInputError("form-field", "forms.read");
    switch (field) {
      case "disabled":
        return record.attributes.has("disabled") as FormState[K];
      case "readOnly":
        return record.attributes.has("readonly") as FormState[K];
      case "value":
        return (record.form.value ?? record.attributes.get("value") ?? "") as FormState[K];
      case "checked":
        return (record.form.checked ?? record.attributes.has("checked")) as FormState[K];
      case "selectionDirection":
        return (record.form.selectionDirection ?? "none") as FormState[K];
      case "indeterminate":
        return (record.form.indeterminate ?? false) as FormState[K];
      default:
        return (record.form[field] ?? 0) as FormState[K];
    }
  };

  const formWrite = (record: NodeRecord, field: keyof FormState, value: unknown, operation: string) => {
    const bad = () => new DomInputError("form-value", operation);
    switch (field) {
      case "disabled":
      case "readOnly": {
        if (typeof value !== "boolean") throw bad();
        const name = field === "disabled" ? "disabled" : "readonly";
        if (value) setAttribute(record, name, "", operation);
        else removeAttribute(record, name);
        return;
      }
      case "checked":
      case "indeterminate":
        if (typeof value !== "boolean") throw bad();
        record.form[field] = value;
        return;
      case "value":
        if (typeof value !== "string") throw bad();
        checkBytes(value, "maxValueBytes");
        record.form.value = value;
        return;
      case "selectionDirection":
        if (value !== "forward" && value !== "backward" && value !== "none") throw bad();
        record.form.selectionDirection = value;
        return;
      case "selectionStart":
      case "selectionEnd":
      case "scrollTop":
        if (!isInteger(value) || value < 0) throw bad();
        record.form[field] = value + 0;
        return;
      default:
        throw new DomInputError("form-field", operation);
    }
  };

  // ── events ───────────────────────────────────────────────────────────────

  const listenersFor = (target: EventTarget, operation: string): Map<string, DomListener[]> =>
    target === "host" ? hostListeners : resolve(target, operation).listeners;

  /**
   * The caller's init as plain data: each field read once, checked, and
   * defaulted (CWE-367, CWE-20). Nothing below looks at `init` again, so a
   * getter runs at most once however long the path is, and cannot give two
   * listeners different answers.
   */
  const snapshotInit = (init: DomEventInit, operation: string) => {
    if (typeof init !== "object" || init === null) throw new DomInputError("event", operation);
    const bad = () => new DomInputError("event-init", operation);
    const flag = (value: unknown): boolean => {
      if (value === undefined) return false;
      if (typeof value !== "boolean") throw bad();
      return value;
    };
    const text = (value: unknown): string => {
      if (value === undefined) return "";
      if (typeof value !== "string") throw bad();
      return value;
    };
    const number = (value: unknown, legal: (v: unknown) => v is number): number => {
      if (value === undefined) return 0;
      if (!legal(value)) throw bad();
      return value + 0;
    };
    const type = string(own(init, "type"), operation);
    return {
      type,
      bubbles: flag(own(init, "bubbles")),
      composed: flag(own(init, "composed")),
      key: text(own(init, "key")),
      ctrlKey: flag(own(init, "ctrlKey")),
      metaKey: flag(own(init, "metaKey")),
      shiftKey: flag(own(init, "shiftKey")),
      altKey: flag(own(init, "altKey")),
      isComposing: flag(own(init, "isComposing")),
      button: number(own(init, "button"), isInteger),
      pointerId: number(own(init, "pointerId"), isInteger),
      clientX: number(own(init, "clientX"), isFiniteNumber),
      clientY: number(own(init, "clientY"), isFiniteNumber),
      detail: own(init, "detail") ?? null,
    };
  };

  const dispatch = (target: EventTarget, init: DomEventInit, operation: string) => {
    const fields = snapshotInit(init, operation);
    const { type } = fields;
    checkBytes(type, "maxNameBytes");
    if (!EVENT_TYPE.test(type)) throw new DomInputError("event-type", operation);
    const targetRecord = target === "host" ? null : resolve(target, operation);
    requireRoom(0);

    // The path is fixed before any listener runs, as in the DOM: a listener
    // that moves or removes nodes does not change who hears this event.
    const path: (NodeRecord | null)[] = [];
    if (targetRecord === null) path.push(null);
    else {
      for (let cursor: NodeRecord | null = targetRecord; cursor !== null; ) {
        path.push(cursor);
        if (!fields.bubbles) break;
        if (cursor.kind === "shadow") cursor = fields.composed ? cursor.host : null;
        else cursor = cursor.parent;
      }
    }

    let prevented = false;
    nesting += 1;
    try {
      for (const current of path) {
        const table = current === null ? hostListeners : current.listeners;
        const listeners = [...(table.get(type) ?? [])];
        const event: DomEvent = Object.freeze(
          Object.assign(Object.create(null), fields, {
            target: targetRecord?.handle ?? null,
            currentTarget: current?.handle ?? null,
            preventDefault: Object.freeze(() => {
              prevented = true;
            }),
          }),
        );
        for (const listener of listeners) invoke(() => listener(event));
      }
    } finally {
      nesting -= 1;
    }
    return Object.freeze({ defaultPrevented: prevented });
  };

  // ── the port ─────────────────────────────────────────────────────────────

  // Frozen, so no holder of a method can hang an `apply` of its own on it (CWE-471).
  const withLog = <A extends unknown[], R>(operation: string, body: (...args: A) => R) =>
    Object.freeze((...args: A): R => {
      log(operation);
      return operate(() => body(...args));
    });

  const port: DomPort = Object.freeze({
    tree: Object.freeze({
      documentRoot: withLog("tree.documentRoot", () => root.handle),
      create: withLog("tree.create", (name: string) => {
        string(name, "tree.create");
        checkBytes(name, "maxNameBytes");
        if (!ELEMENT_NAME.test(name)) throw new DomInputError("element-name", "tree.create");
        if (REFUSED.has(name)) throw new DomInputError("refused-element", "tree.create");
        return make("element", name).handle;
      }),
      append: withLog("tree.append", (parent: NodeHandle, child: NodeHandle) => {
        const parentRecord = container(parent, "tree.append");
        const childRecord = resolve(child, "tree.append");
        connect(insert(parentRecord, childRecord, "tree.append"));
      }),
      remove: withLog("tree.remove", (node: NodeHandle) => {
        const record = resolve(node, "tree.remove");
        if (record === root || (record.kind !== "element" && record.kind !== "text")) {
          throw new DomInputError("hierarchy", "tree.remove");
        }
        retire(record);
      }),
      replaceChildren: withLog("tree.replaceChildren", (parent: NodeHandle, children: readonly NodeHandle[]) => {
        // Read the caller's array first; resolving afterwards runs no caller code.
        const handles = copyArray(children, "maxNodes", "children", "tree.replaceChildren");
        const parentRecord = container(parent, "tree.replaceChildren");
        const incoming: NodeRecord[] = [];
        for (let i = 0; i < handles.length; i++) incoming.push(resolve(handles[i], "tree.replaceChildren"));
        const moving = new Set(incoming);
        if (moving.size !== incoming.length) throw new DomInputError("hierarchy", "tree.replaceChildren");
        // The target's ancestors and depth, found once for all children.
        const above = new Set<NodeRecord>();
        for (let cursor: NodeRecord | null = parentRecord; cursor !== null; cursor = cursor.parent ?? cursor.host) {
          ancestorSteps += 1;
          above.add(cursor);
        }
        const depth = depthOf(parentRecord);
        for (const child of incoming) {
          movable(child, "tree.replaceChildren");
          if (above.has(child)) throw new DomInputError("hierarchy", "tree.replaceChildren");
          // Other incoming nodes leave it, to be children of the target.
          if (depth + heightOf(child, moving) > budget.maxDepth) {
            throw new DomBudgetError("maxDepth", budget.maxDepth);
          }
        }
        const plan = planConnect(parentRecord, incoming, moving);
        reserve(plan.length);
        // Every check passed, so nothing below can fail half way.
        replaceList(parentRecord, incoming);
        connect(plan);
      }),
      setText: withLog("tree.setText", (node: NodeHandle, text: string) => {
        const record = container(node, "tree.setText");
        string(text, "tree.setText");
        const textBytes = checkBytes(text, "maxTextBytes");
        // The text node sits one level below `record`.
        if (text !== "" && depthOf(record) + 1 > budget.maxDepth) {
          throw new DomBudgetError("maxDepth", budget.maxDepth);
        }
        replaceList(record, [], text === "" ? undefined : () => {
          const replacement = make("text", "#text", false);
          replacement.text = text;
          replacement.textBytes = textBytes;
          return replacement;
        });
      }),
      text: withLog("tree.text", (node: NodeHandle) => {
        const record = resolve(node, "tree.text");
        const meter = outputMeter();
        const parts: string[] = [];
        for (const each of subtree(record, false)) {
          if (each.kind !== "text") continue;
          meter.take(each.textBytes);
          parts.push(each.text);
        }
        return parts.join("");
      }),
      localName: withLog("tree.localName", (node: NodeHandle) => {
        const record = resolve(node, "tree.localName");
        return record.kind === "element" ? record.name : null;
      }),
      parent: withLog("tree.parent", (node: NodeHandle) => {
        const parent = resolve(node, "tree.parent").parent;
        return parent === null || parent === documentRecord ? null : parent.handle;
      }),
      children: withLog("tree.children", (node: NodeHandle) =>
        Object.freeze(childrenOf(resolve(node, "tree.children")).map((child) => child.handle)),
      ),
      contains: withLog("tree.contains", (ancestor: NodeHandle, node: NodeHandle) => {
        const top = resolve(ancestor, "tree.contains");
        for (let cursor: NodeRecord | null = resolve(node, "tree.contains"); cursor !== null; cursor = cursor.parent) {
          if (cursor === top) return true;
        }
        return false;
      }),
      query: withLog("tree.query", (scope: NodeHandle, selector: string) => {
        const list = parseSelector(selector, budget, "tree.query");
        return select(container(scope, "tree.query"), list, true)[0] ?? null;
      }),
      queryAll: withLog("tree.queryAll", (scope: NodeHandle, selector: string) => {
        const list = parseSelector(selector, budget, "tree.queryAll");
        return Object.freeze(select(container(scope, "tree.queryAll"), list, false));
      }),
      closest: withLog("tree.closest", (node: NodeHandle, selector: string) => {
        const list = parseSelector(selector, budget, "tree.closest");
        return nearest(resolve(node, "tree.closest"), list);
      }),
      byTagName: withLog("tree.byTagName", (scope: NodeHandle, name: string) => {
        const wanted = foldName(string(name, "tree.byTagName")); // ASCII only (CWE-178)
        return Object.freeze(
          descendants(container(scope, "tree.byTagName"))
            .filter((record) => record.name === wanted)
            .map((record) => record.handle),
        );
      }),
    }),

    attributes: Object.freeze({
      get: withLog("attributes.get", (node: NodeHandle, name: string) =>
        element(node, "attributes.get").attributes.get(foldName(string(name, "attributes.get"))) ?? null,
      ),
      set: withLog("attributes.set", (node: NodeHandle, name: string, value: string) => {
        const record = element(node, "attributes.set");
        setAttribute(record, string(name, "attributes.set"), string(value, "attributes.set"), "attributes.set");
      }),
      remove: withLog("attributes.remove", (node: NodeHandle, name: string) => {
        const record = element(node, "attributes.remove");
        const key = string(name, "attributes.remove");
        removeAttribute(record, foldName(key));
      }),
      has: withLog("attributes.has", (node: NodeHandle, name: string) =>
        element(node, "attributes.has").attributes.has(foldName(string(name, "attributes.has"))),
      ),
      data: withLog("attributes.data", (node: NodeHandle, key: string) => {
        const record = element(node, "attributes.data");
        if (!DATA_KEY.test(string(key, "attributes.data"))) throw new DomInputError("data-key", "attributes.data");
        const name = "data-" + key.replace(/[A-Z]/g, (upper) => "-" + upper.toLowerCase());
        return record.attributes.get(name) ?? null;
      }),
      setStyleText: withLog("attributes.setStyleText", (node: NodeHandle, css: string) => {
        setAttribute(element(node, "attributes.setStyleText"), "style", string(css, "attributes.setStyleText"), "attributes.setStyleText");
      }),
    }),

    forms: Object.freeze({
      read: withLog("forms.read", <K extends keyof FormState>(node: NodeHandle, field: K) =>
        formRead(element(node, "forms.read"), field),
      ),
      write: withLog("forms.write", <K extends keyof FormState>(node: NodeHandle, field: K, value: FormState[K]) =>
        formWrite(element(node, "forms.write"), field, value, "forms.write"),
      ),
    }),

    focus: Object.freeze({
      focus: withLog("focus.focus", (node: NodeHandle) => {
        const record = element(node, "focus.focus");
        if (isConnected(record)) focused = record;
      }),
      active: withLog("focus.active", () => focused?.handle ?? null),
    }),

    events: Object.freeze({
      listen: withLog("events.listen", (target: EventTarget, type: string, listener: DomListener) => {
        const table = listenersFor(target, "events.listen");
        string(type, "events.listen");
        checkBytes(type, "maxNameBytes");
        if (!EVENT_TYPE.test(type)) throw new DomInputError("event-type", "events.listen");
        if (typeof listener !== "function") throw new DomInputError("listener", "events.listen");
        const total = listenerCounts.get(table) ?? 0;
        if (total + 1 > budget.maxListenersPerTarget) {
          throw new DomBudgetError("maxListenersPerTarget", budget.maxListenersPerTarget);
        }
        const list = table.get(type) ?? [];
        list.push(listener);
        table.set(type, list);
        listenerCounts.set(table, total + 1);
        let removed = false;
        return Object.freeze(() => {
          if (removed) return;
          removed = true;
          const current = table.get(type);
          if (current === undefined) return; // the node was removed, its lists with it
          current.splice(current.indexOf(listener), 1);
          // An empty list would be memory no budget counts (CWE-770).
          if (current.length === 0) table.delete(type);
          listenerCounts.set(table, (listenerCounts.get(table) ?? 0) - 1);
        });
      }),
      dispatch: withLog("events.dispatch", (target: EventTarget, init: DomEventInit) =>
        dispatch(target, init, "events.dispatch"),
      ),
    }),

    geometry: Object.freeze({
      elementAt: withLog("geometry.elementAt", (x: number, y: number) => {
        if (typeof x !== "number" || typeof y !== "number") throw new DomInputError("point", "geometry.elementAt");
        if (!Number.isFinite(x) || !Number.isFinite(y)) return null;
        let hit: NodeRecord | null = null;
        for (const record of subtree(documentRecord, true)) {
          const rect = rects.get(record);
          if (record.kind === "element" && rect && x >= rect.x && y >= rect.y && x < rect.x + rect.width && y < rect.y + rect.height) {
            hit = record; // later in document order is on top
          }
        }
        return hit?.handle ?? null;
      }),
      rect: withLog("geometry.rect", (node: NodeHandle) =>
        rects.get(element(node, "geometry.rect")) ?? Object.freeze({ x: 0, y: 0, width: 0, height: 0 }),
      ),
      capturePointer: withLog("geometry.capturePointer", (node: NodeHandle, pointerId: number) => {
        const record = element(node, "geometry.capturePointer");
        if (!isInteger(pointerId)) throw new DomInputError("pointer-id", "geometry.capturePointer");
        if (captures.length < maxLog) captures.push(Object.freeze({ node: record.handle, pointerId: pointerId + 0 }));
        else droppedCaptures += 1;
      }),
    }),

    components: Object.freeze({
      define: withLog("components.define", (tag: string, lifecycle: ComponentLifecycle) => {
        string(tag, "components.define");
        checkBytes(tag, "maxNameBytes");
        if (!ELEMENT_NAME.test(tag) || !tag.includes("-")) throw new DomInputError("custom-element-name", "components.define");
        const badLifecycle = () => new DomInputError("lifecycle", "components.define");
        if (typeof lifecycle !== "object" || lifecycle === null || Array.isArray(lifecycle)) throw badLifecycle();
        const hooks = readHooks(lifecycle, badLifecycle);
        const snapshot: { -readonly [K in keyof ComponentLifecycle]: ComponentLifecycle[K] } = Object.create(null);
        if (hooks.connected !== undefined) snapshot.connected = hooks.connected;
        if (hooks.attributeChanged !== undefined) snapshot.attributeChanged = hooks.attributeChanged;
        if (hooks.observedAttributes !== undefined) {
          const names = copyArray(hooks.observedAttributes, "maxAttributesPerElement", "observed-attributes", "components.define");
          for (let i = 0; i < names.length; i++) string(names[i], "components.define");
          snapshot.observedAttributes = Object.freeze(names as string[]);
        }
        const frozen: ComponentLifecycle = Object.freeze(snapshot);
        // Checked after the reads above, which may have run caller code.
        if (components.has(tag)) throw new DomInputError("already-defined", "components.define");
        if (components.size + 1 > budget.maxComponents) {
          throw new DomBudgetError("maxComponents", budget.maxComponents);
        }
        // An upgrade calls `connected`, so it needs room before it defines.
        const upgrading = subtree(documentRecord, true).filter(
          (record) => record.kind === "element" && record.name === tag && frozen.connected,
        );
        reserve(upgrading.length);
        components.set(tag, frozen);
        // Upgrade elements already in the document: each matching element
        // once, not once per matching ancestor.
        for (const record of upgrading) {
          if (isConnected(record)) runReserved(() => frozen.connected?.(record.handle));
        }
      }),
      attachShadow: withLog("components.attachShadow", (host: NodeHandle) => {
        const record = element(host, "components.attachShadow");
        if (record.shadow !== null) throw new DomInputError("shadow-exists", "components.attachShadow");
        // The shadow root sits one level below its host.
        if (depthOf(record) + 1 > budget.maxDepth) throw new DomBudgetError("maxDepth", budget.maxDepth);
        const shadow = make("shadow", "#shadow-root");
        shadow.host = record;
        record.shadow = shadow;
        return shadow.handle;
      }),
      shadowRoot: withLog("components.shadowRoot", (host: NodeHandle) =>
        element(host, "components.shadowRoot").shadow?.handle ?? null,
      ),
    }),
  });

  // ── the test's side ──────────────────────────────────────────────────────

  const isDisabledControl = (record: NodeRecord): boolean =>
    FORM_CONTROLS.includes(record.name) && record.attributes.has("disabled");

  /*
   * Built from descriptors so that every function on it, the getters included,
   * is frozen. The descriptors have no prototype, so nothing can be inherited
   * into them.
   */
  const getter = <T>(get: () => T): TypedPropertyDescriptor<T> =>
    Object.assign(Object.create(null), { get: Object.freeze(get), enumerable: true });
  const method = <T>(value: T): TypedPropertyDescriptor<T> =>
    Object.assign(Object.create(null), { value: Object.freeze(value), enumerable: true });
  const members: { [K in keyof RecordingControl]: TypedPropertyDescriptor<RecordingControl[K]> } = {
    calls: getter(() => Object.freeze([...calls])),
    droppedCalls: getter(() => droppedCalls),
    errors: getter(() => Object.freeze([...errors])),
    droppedErrors: getter(() => droppedErrors),
    captures: getter(() => Object.freeze([...captures])),
    droppedCaptures: getter(() => droppedCaptures),
    liveNodes: method(() => live),
    childListWork: method(() => childListWork),
    subtreeVisits: method(() => subtreeVisits),
    ancestorSteps: method(() => ancestorSteps),
    measuredChars: method(() => measuredChars),
    listenerTypes: method((target: EventTarget) => listenersFor(target, "control.listenerTypes").size),
    setRect: method((node: NodeHandle, rect: Rect) => {
      const record = element(node, "control.setRect");
      const bad = () => new DomInputError("rect", "control.setRect");
      if (typeof rect !== "object" || rect === null || Array.isArray(rect)) throw bad();
      const side = (value: unknown): number => {
        if (!isFiniteNumber(value)) throw bad();
        return value + 0;
      };
      const size = (value: unknown): number => {
        if (!isFiniteNumber(value) || value < 0) throw bad();
        return value + 0;
      };
      const [x, y, width, height] = [own(rect, "x"), own(rect, "y"), own(rect, "width"), own(rect, "height")];
      rects.set(record, Object.freeze({ x: side(x), y: side(y), width: size(width), height: size(height) }));
    }),
    click: method((node: NodeHandle) => operate(() => {
      const record = element(node, "control.click");
      if (isDisabledControl(record)) return Object.freeze({ dispatched: false });
      dispatch(record.handle, { type: "click", bubbles: true, composed: true }, "control.click");
      return Object.freeze({ dispatched: true });
    })),
    type: method((node: NodeHandle, value: string) => operate(() => {
      const record = element(node, "control.type");
      formWrite(record, "value", value, "control.type");
      dispatch(record.handle, { type: "input", bubbles: true, composed: true }, "control.type");
    })),
    outline: method((node?: NodeHandle) => {
      const start = node === undefined ? root : resolve(node, "control.outline");
      const lines: string[] = [];
      const meter = outputMeter();
      const stack: [NodeRecord, number][] = [[start, 0]];
      while (stack.length > 0) {
        const [record, level] = stack.pop() as [NodeRecord, number];
        const pad = "  ".repeat(level);
        meter.take(pad.length + (lines.length > 0 ? 1 : 0)); // the indent and the newline
        let line: string;
        if (record.kind === "text") {
          if (record.textBytes > meter.room()) meter.take(record.textBytes); // before escaping
          line = JSON.stringify(record.text);
          meter.takeString(line);
        } else {
          meter.takeString(`<${record.name}>`);
          let attributes = "";
          for (const [k, v] of record.attributes) {
            meter.fits(v);
            const attribute = ` ${k}=${JSON.stringify(v)}`;
            meter.takeString(attribute);
            attributes += attribute;
          }
          line = `<${record.name}${attributes}>`;
        }
        lines.push(pad + line);
        for (let child = record.last; child !== null; child = child.prev) stack.push([child, level + 1]);
        if (record.shadow !== null) stack.push([record.shadow, level + 1]);
      }
      return lines.join("\n");
    }),
  
  };
  const control = Object.freeze(Object.create(null, members)) as RecordingControl;

  return Object.freeze({ port, control });
}

// And the `.prototype` a function declaration comes with, which every holder of
// the function shares (CWE-471).
for (const exported of [createRecordingDom, isScriptUrl]) {
  Object.freeze(exported.prototype);
  Object.freeze(exported);
}
