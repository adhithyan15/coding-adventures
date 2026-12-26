/**
 * # `innerHTML` and `outerHTML`
 *
 * Setting: parse to tokens, build a **detached** copy, then swap it in. Each
 * step can refuse, and only the last touches the element, so a refused string
 * leaves it as it was.
 *
 * ```text
 *   "<b>hi</b>" ──parse──► tokens ──build──► holder ──replaceChildren──► element
 * ```
 *
 * Getting: the HTML serialization, with text and attribute values escaped
 * (CWE-116). Neither walk recurses (CWE-674).
 *
 * The tree is built through the frozen prototypes' own methods, never through
 * members of an instance, which a page can shadow (CWE-693).
 */
import { Document } from "./document.js";
import {
  attributesOf,
  documentOf,
  Element,
  HTML_NAMESPACE,
  isElement,
  isHTML,
  localNameOf,
  namespaceOf,
  tagOf,
} from "./element.js";
import { DomBudgetError } from "./errors.js";
import { VOID } from "./markup-allow.js";
import { parseFragment } from "./markup-parse.js";
import type { Token } from "./markup-parse.js";
import { utf8LengthUpTo } from "./names.js";
import { childrenOf, commentOf, createComment, depthOf, Node, parentOf, replaceChildren, textOf, work } from "./node.js";
import type { Realm } from "./realm.js";

/** Append what `tokens` describe to `holder`, a detached element. */
function build(document: Document, holder: Element, tokens: readonly Token[]): void {
  /**
   * Where children go. A `select` settles its options on every arrival, so its
   * content is gathered in a `div` and moved in at the end, settled once.
   */
  const open: { into: Node; select: Element | null }[] = [{ into: holder, select: null }];
  const make = (namespace: string, name: string): Element =>
    Document.prototype.createElementNS.call(document, namespace, name);
  for (const token of tokens) {
    const parent = open[open.length - 1];
    if (token.kind === "close") {
      open.pop();
      if (parent.select !== null) replaceChildren(parent.select, parent.into as Element);
    } else if (token.kind === "open") {
      const element = make(token.namespace, token.name);
      for (const [name, value] of token.attributes) Element.prototype.setAttribute.call(element, name, value);
      Node.prototype.appendChild.call(parent.into, element);
      const select = token.namespace === HTML_NAMESPACE && token.name === "select" ? element : null;
      open.push(select === null ? { into: element, select } : { into: make(HTML_NAMESPACE, "div"), select });
    } else {
      const node =
        token.kind === "text"
          ? Document.prototype.createTextNode.call(document, token.data)
          : createComment(document, token.data);
      Node.prototype.appendChild.call(parent.into, node);
    }
  }
}

export function setInnerHTML(realm: Realm, element: Element, value: unknown): void {
  const source = value === null ? "" : `${value}`; // caller's code runs first
  realm.refuseWhileMetering();
  // A spent task is refused here, before anything is built or changed.
  work(element, source.length);
  realm.ready();
  const namespace = namespaceOf(element);
  const ancestors: string[] = [];
  for (let at: Node | null = element; at !== null; at = parentOf(at)) {
    const name = localNameOf(at);
    if (name !== null) ancestors.push(name);
  }
  ancestors.reverse();
  const context = { namespace, localName: tagOf(element), depth: depthOf(element), ancestors };
  const tokens = parseFragment(source, context, realm.budget);
  const document = documentOf(element) as Document;
  // A neutral element: a `select` would settle its options as they were built,
  // and again as they left.
  const holder = Document.prototype.createElementNS.call(document, namespace, namespace === HTML_NAMESPACE ? "div" : "g");
  build(document, holder, tokens);
  replaceChildren(element, holder);
}

/** Text as it may stand between tags, or inside a double-quoted value. */
function escape(text: string, attribute: boolean): string {
  let out = text.split("&").join("&amp;").split("\u00a0").join("&nbsp;");
  out = out.split("<").join("&lt;").split(">").join("&gt;");
  return attribute ? out.split('"').join("&quot;") : out;
}

/** Comment data that cannot end its comment early. */
function commentData(data: string): string {
  const leading = data.startsWith(">") ? "&gt;" + data.slice(1) : data.startsWith("->") ? "-&gt;" + data.slice(2) : data;
  return leading.split("-->").join("--&gt;").split("--!>").join("--!&gt;");
}

/** The serialization of `element`'s children, or of it and them. */
export function serialize(realm: Realm, element: Element, outer: boolean): string {
  const { maxTextOutputBytes } = realm.budget;
  const parts: string[] = [];
  let bytes = 0;
  let steps = 0;
  const put = (part: string): void => {
    steps += 1 + part.length;
    bytes += utf8LengthUpTo(part, maxTextOutputBytes - bytes);
    if (bytes > maxTextOutputBytes) throw new DomBudgetError("maxTextOutputBytes", maxTextOutputBytes);
    parts.push(part);
  };
  /** What is still to write: nodes, and the end tags between them. */
  const pending: (Node | string)[] = outer ? [element] : [...childrenOf(element)].reverse();
  for (let next = pending.pop(); next !== undefined; next = pending.pop()) {
    if (typeof next === "string") put(next);
    else if (isElement(next)) {
      const name = tagOf(next);
      put(`<${name}`);
      for (const [attribute, value] of attributesOf(next)) put(` ${attribute}="${escape(value, true)}"`);
      put(">");
      if (isHTML(next) && VOID.has(name)) continue;
      pending.push(`</${name}>`);
      const children = [...childrenOf(next)];
      for (let i = children.length - 1; i >= 0; i--) pending.push(children[i]);
    } else {
      const comment = commentOf(next);
      put(comment === null ? escape(textOf(next), false) : `<!--${commentData(comment)}-->`);
    }
  }
  work(element, steps);
  return parts.join("");
}

for (const helper of [build, setInnerHTML, escape, commentData, serialize]) Object.freeze(helper);
