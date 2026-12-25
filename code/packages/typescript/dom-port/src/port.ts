/**
 * # The `DomPort` contract (BR04 §5)
 *
 * Generated Mosaic runtimes, and any library that needs a DOM, receive a
 * `DomPort` as a parameter. They never name `document`, `window`,
 * `customElements` or `HTMLElement`. The application boundary (a page's
 * bootstrap, a test, a host shell) builds the port and passes it in, and
 * there is no default implementation to fall back on (UI92 §7.2).
 *
 * ```text
 *   runtime ──calls only──▶ DomPort { tree, attributes, forms, focus,
 *                                     events, geometry, components }
 *                                 ▲             ▲              ▲
 *                        browser adapter   recording fake   hostile fake
 * ```
 *
 * The operations were measured from what the generated runtimes use (BR04
 * §2) and split into seven sub-ports, so a consumer that only reads
 * attributes is handed `attributes` and nothing else (rule 18).
 *
 * ## Handles
 *
 * A node is a {@link NodeHandle}: an opaque, frozen object with no
 * properties. Only the port that made it can resolve it, so a handle cannot
 * be forged, used with another port, or used to reach a real DOM node
 * (VER00 §8.6.4). Once a node is removed it is retired, and its handle is
 * refused from then on.
 *
 * ## What the contract refuses, in every implementation
 *
 * | refusal | why | CWE |
 * |---|---|---|
 * | element names outside `[a-z][a-z0-9]*(-[a-z0-9]+)*` | no namespaces, no case games | 20 |
 * | `script`, `iframe`, `object`, `embed`, `style` and the other {@link REFUSED_ELEMENTS} | no element that runs or loads code | 79 |
 * | attribute names starting with `on` | no inline event handlers | 79 |
 * | `javascript:`, `vbscript:` and `data:` in URL attributes | no script URLs | 79 |
 * | appending a node into itself or a descendant | no cycles | 674, 835 |
 * | anything past the budget | bounded work | 400, 770 |
 */

declare const nodeHandleBrand: unique symbol;

/** An opaque node handle. It has no readable properties. */
export interface NodeHandle {
  readonly [nodeHandleBrand]: true;
}

/**
 * Elements the contract refuses to create. A frozen array, not a `Set`:
 * `Object.freeze` does not stop `Set.prototype.add`, so an exported `Set`
 * would let any importer widen the policy at run time.
 */
export const REFUSED_ELEMENTS: readonly string[] = Object.freeze([
  "base",
  "embed",
  "frame",
  "frameset",
  "iframe",
  "link",
  "meta",
  "noscript",
  "object",
  "script",
  "style",
  "template",
]);

/**
 * Attributes whose value is a URL, checked for script schemes. The list
 * includes legacy names (`background`, `lowsrc`, …) because a browser
 * adapter may meet old markup. `srcset` is not here: it is a list of URLs
 * and browsers never run a script scheme from it; a later brick that
 * accepts it must check each candidate. Every element this port creates is
 * in the HTML namespace, so SVG animation tricks (`<animate
 * attributeName=href>`) cannot reach an SVG element through it.
 */
export const URL_ATTRIBUTES: readonly string[] = Object.freeze([
  "action",
  "background",
  "cite",
  "codebase",
  "data",
  "dynsrc",
  "formaction",
  "href",
  "icon",
  "longdesc",
  "lowsrc",
  "manifest",
  "ping",
  "poster",
  "src",
  "xlink:href",
]);

/**
 * SVG's animation elements copy a value into another attribute, `href`
 * included: `<set attributeName="href" to="javascript:…">` (CWE-79). On these
 * elements the {@link ANIMATION_VALUE_ATTRIBUTES} are checked like URL
 * attributes. `values` is a `;`-separated list and each entry is checked.
 * Elsewhere `to` and `from` are ordinary words and are left alone.
 */
export const ANIMATION_ELEMENTS: readonly string[] = Object.freeze([
  "animate",
  "animatecolor",
  "animatemotion",
  "animatetransform",
  "set",
]);

/** See {@link ANIMATION_ELEMENTS}. */
export const ANIMATION_VALUE_ATTRIBUTES: readonly string[] = Object.freeze(["by", "from", "to", "values"]);

export interface TreePort {
  /** The document's root element (what `document.body` was). */
  documentRoot(): NodeHandle;
  /** A new, detached element. */
  create(name: string): NodeHandle;
  /** Move `child` (and its subtree) to the end of `parent`'s children. */
  append(parent: NodeHandle, child: NodeHandle): void;
  /** Remove and retire `node` and its subtree. */
  remove(node: NodeHandle): void;
  /** Retire every child of `parent`, then append `children` in order. */
  replaceChildren(parent: NodeHandle, children: readonly NodeHandle[]): void;
  /** Replace `node`'s children with one text node (none for ""). */
  setText(node: NodeHandle, text: string): void;
  /** The concatenated text of `node`'s subtree (`textContent`). */
  text(node: NodeHandle): string;
  /** The element's name, or `null` for a text node or shadow root. */
  localName(node: NodeHandle): string | null;
  parent(node: NodeHandle): NodeHandle | null;
  children(node: NodeHandle): readonly NodeHandle[];
  /** Is `node` `ancestor` itself or inside it? */
  contains(ancestor: NodeHandle, node: NodeHandle): boolean;
  /** First descendant of `scope` matching `selector`, in document order. */
  query(scope: NodeHandle, selector: string): NodeHandle | null;
  queryAll(scope: NodeHandle, selector: string): readonly NodeHandle[];
  /** `node` or its nearest ancestor matching `selector`. */
  closest(node: NodeHandle, selector: string): NodeHandle | null;
  /** Descendants of `scope` with this element name, in document order. */
  byTagName(scope: NodeHandle, name: string): readonly NodeHandle[];
}

export interface AttributePort {
  get(node: NodeHandle, name: string): string | null;
  set(node: NodeHandle, name: string, value: string): void;
  remove(node: NodeHandle, name: string): void;
  has(node: NodeHandle, name: string): boolean;
  /** `node.dataset[key]`: the `data-*` attribute for a camelCase key. */
  data(node: NodeHandle, key: string): string | null;
  /** Replace the inline style (`style.cssText`). */
  setStyleText(node: NodeHandle, css: string): void;
}

/** Form-control state the runtimes read and write, with its value type. */
export interface FormState {
  value: string;
  checked: boolean;
  indeterminate: boolean;
  disabled: boolean;
  readOnly: boolean;
  selectionStart: number;
  selectionEnd: number;
  selectionDirection: "forward" | "backward" | "none";
  scrollTop: number;
}

export interface FormPort {
  read<K extends keyof FormState>(node: NodeHandle, field: K): FormState[K];
  write<K extends keyof FormState>(node: NodeHandle, field: K, value: FormState[K]): void;
}

export interface FocusPort {
  focus(node: NodeHandle): void;
  /** The focused element, or `null`. */
  active(): NodeHandle | null;
}

/** What a dispatcher may say about an event. All optional except `type`. */
export interface DomEventInit {
  readonly type: string;
  readonly bubbles?: boolean;
  /** Does the event leave a shadow root for its host? */
  readonly composed?: boolean;
  readonly key?: string;
  readonly ctrlKey?: boolean;
  readonly metaKey?: boolean;
  readonly shiftKey?: boolean;
  readonly altKey?: boolean;
  readonly isComposing?: boolean;
  readonly button?: number;
  readonly pointerId?: number;
  readonly clientX?: number;
  readonly clientY?: number;
  readonly detail?: unknown;
}

/** What a listener receives: a frozen record with a null prototype. */
export interface DomEvent extends Required<Omit<DomEventInit, "detail">> {
  readonly detail: unknown;
  /** The node the event was dispatched to, or `null` for host events. */
  readonly target: NodeHandle | null;
  /** The node whose listener is running, or `null` for host events. */
  readonly currentTarget: NodeHandle | null;
  preventDefault(): void;
}

export type DomListener = (event: DomEvent) => void;

/** Where a listener sits: a node, or the host (what `window` was). */
export type EventTarget = NodeHandle | "host";

export interface EventPort {
  /** Add a listener; the result removes it. */
  listen(target: EventTarget, type: string, listener: DomListener): () => void;
  /** Dispatch synchronously. Says whether a listener called preventDefault. */
  dispatch(target: EventTarget, init: DomEventInit): { readonly defaultPrevented: boolean };
}

export interface Rect {
  readonly x: number;
  readonly y: number;
  readonly width: number;
  readonly height: number;
}

export interface GeometryPort {
  /** The topmost element under a viewport point, or `null`. */
  elementAt(x: number, y: number): NodeHandle | null;
  rect(node: NodeHandle): Rect;
  capturePointer(node: NodeHandle, pointerId: number): void;
}

/** A custom element's lifecycle, as plain callbacks: no `HTMLElement` subclass. */
export interface ComponentLifecycle {
  readonly observedAttributes?: readonly string[];
  connected?(host: NodeHandle): void;
  attributeChanged?(host: NodeHandle, name: string, oldValue: string | null, newValue: string | null): void;
}

export interface ComponentPort {
  define(tag: string, lifecycle: ComponentLifecycle): void;
  /** Attach an open shadow root (once per host) and return it. */
  attachShadow(host: NodeHandle): NodeHandle;
  shadowRoot(host: NodeHandle): NodeHandle | null;
}

/** The whole port. Each consumer should be handed only the parts it uses. */
export interface DomPort {
  readonly tree: TreePort;
  readonly attributes: AttributePort;
  readonly forms: FormPort;
  readonly focus: FocusPort;
  readonly events: EventPort;
  readonly geometry: GeometryPort;
  readonly components: ComponentPort;
}

/** The sub-port names, in a fixed order. */
export const SUB_PORTS = Object.freeze([
  "tree",
  "attributes",
  "forms",
  "focus",
  "events",
  "geometry",
  "components",
] as const);
