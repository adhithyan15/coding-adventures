/**
 * A parse5 tree adapter that gives up once a parse has built too many nodes.
 *
 * Why counting after the parse is too late
 * ----------------------------------------
 * HTML5 "reconstructs the active formatting elements": a formatting tag that is
 * never closed (`<b>`, `<i>`, `<a>`, ...) is re-created inside every later
 * paragraph. So a few kilobytes such as
 *
 *     <p><b id=0><b id=1> ... <b id=1999></p>   2,000 openers
 *     <p>x</p><p>x</p> ...                      2,000 paragraphs
 *
 * ask for 2,000 x 2,000 = 4,000,000 elements. A limit checked on the finished
 * tree only fires after all of them have been allocated (CWE-400). The adapter
 * is the one place parse5 asks for new nodes, so the limit is enforced there,
 * while the tree is still being built.
 *
 * Why attributes are budgeted as well
 * -----------------------------------
 * The "adoption agency" repairs misnested formatting tags such as `<b><p></b>`
 * by cloning the formatting element, attributes and all. parse5 then sorts and
 * joins every attribute name and value of the clone to recognise duplicates, so
 * each clone costs as much as its attributes are big:
 *
 *     <b a0 a1 ... a19999> <div> <div> ...   one tag, 20,000 attributes
 *     </b></b></b> ...                       each end tag clones it again
 *
 * 146 KB of that took over 7 seconds, inside both the byte and node limits:
 * the cost is attributes x clones. Every clone is made by `createElement`, so
 * that is where both factors are charged:
 *
 *   attributes      the length of the attribute list
 *   attribute text  the UTF-16 length of every name and value in it, because a
 *                   single 700 KB value cloned 8,000 times is just as slow
 *
 * The charge is made before the element is built, so parse5 never indexes a
 * clone that is over budget. The count is checked first: the text of a list
 * that is already too long is not even added up.
 *
 * What is counted
 * ---------------
 *   createElement      every element, including reconstructed and
 *                      adoption-agency clones, and template elements
 *   createCommentNode  every comment
 *   createTextNode     every text node (only used if a caller asks directly)
 *   insertText,        one, only when the call adds a NEW text node; text that
 *   insertTextBefore   merges into its neighbour allocates no node
 *
 * The default adapter's `insertText` methods build text nodes without going
 * through `this.createTextNode`, which is why they are wrapped separately.
 *
 * Not counted: `createDocument` (one per parse), `createDocumentFragment` (the
 * result, plus one per template element, which is already counted) and
 * `setDocumentType` (at most one). `adoptAttributes` adds no nodes, and parse5
 * merges attributes into the root in linear time.
 *
 * parse5 builds three elements of its own for any fragment parse (the context
 * `<template>`, a stand-in document and an `<html>` root). They are allowed on
 * top of the limit, so the limit means "nodes the markup asked for".
 *
 * The totals live in a `ParseSpend` record. Each call makes a fresh one unless
 * the caller passes its own.
 */

import { defaultTreeAdapter, type DefaultTreeAdapterMap, type TreeAdapter } from "parse5";

/** Elements parse5 itself creates to set up a fragment parse. */
const FRAGMENT_SCAFFOLD_ELEMENTS = 3;

/**
 * Parser-created nodes one rendered body may cost. The largest document measured
 * in this repository builds 39,993. A parse at this limit peaks near 400 MB of
 * resident memory; the earlier 1,000,000 peaked between 1.2 and 1.5 GB.
 */
export const MAX_BODY_NODES = 250_000;

/**
 * Attributes one rendered body may cost, counted once per element created.
 * The largest document measured in this repository creates 4,875.
 */
export const MAX_BODY_ATTRIBUTES = 1_000_000;

/**
 * UTF-16 code units of attribute names and values. Twice the 8 MiB body limit,
 * so only cloning can reach it.
 */
export const MAX_BODY_ATTRIBUTE_CODE_UNITS = 16 * 1024 * 1024;

/** Thrown from inside the parse, as soon as the node budget is exceeded. */
export class HtmlNodeBudgetExceededError extends Error {
  override readonly name = "HtmlNodeBudgetExceededError";
  constructor() {
    super(`forme-render-static: interactive rendered body exceeds the ${MAX_BODY_NODES}-node traversal budget`);
  }
}

/** Thrown from inside the parse, as soon as an attribute budget is exceeded. */
export class HtmlAttributeBudgetExceededError extends Error {
  override readonly name = "HtmlAttributeBudgetExceededError";
  constructor(limit: string) {
    super(`forme-render-static: interactive rendered body exceeds the ${limit} parsing budget`);
  }
}

/** What parsing has cost so far. */
export interface ParseSpend {
  nodes: number;
  attributes: number;
  attributeCodeUnits: number;
}

/** A record with nothing spent yet. */
export function emptyParseSpend(): ParseSpend {
  return { nodes: 0, attributes: 0, attributeCodeUnits: 0 };
}

/**
 * Build the adapter for one `parseFragment` call. `spent.nodes` may not pass
 * `maxNodes`; the attribute totals may not pass the constants above.
 */
export function boundedTreeAdapter(maxNodes: number, spent: ParseSpend = emptyParseSpend()): TreeAdapter<DefaultTreeAdapterMap> {
  let scaffold = FRAGMENT_SCAFFOLD_ELEMENTS;
  const charge = (): void => {
    if (scaffold > 0) scaffold--;
    else if (++spent.nodes > maxNodes) throw new HtmlNodeBudgetExceededError();
  };
  const chargeAttributes = (attrs: readonly { readonly name: string; readonly value: string }[]): void => {
    spent.attributes += attrs.length;
    if (spent.attributes > MAX_BODY_ATTRIBUTES) throw new HtmlAttributeBudgetExceededError(`${MAX_BODY_ATTRIBUTES}-attribute`);
    for (const { name, value } of attrs) spent.attributeCodeUnits += name.length + value.length;
    if (spent.attributeCodeUnits > MAX_BODY_ATTRIBUTE_CODE_UNITS) throw new HtmlAttributeBudgetExceededError(`${MAX_BODY_ATTRIBUTE_CODE_UNITS}-code-unit attribute text`);
  };
  // Run a text insertion, then charge for it if the parent gained a child.
  const chargeIfGrown = (parent: DefaultTreeAdapterMap["parentNode"], insert: () => void): void => {
    const before = parent.childNodes.length;
    insert();
    if (parent.childNodes.length > before) charge();
  };
  return {
    ...defaultTreeAdapter,
    createElement(tagName, namespaceURI, attrs) {
      charge();
      chargeAttributes(attrs);
      return defaultTreeAdapter.createElement(tagName, namespaceURI, attrs);
    },
    createCommentNode(data) {
      charge();
      return defaultTreeAdapter.createCommentNode(data);
    },
    createTextNode(value) {
      charge();
      return defaultTreeAdapter.createTextNode(value);
    },
    insertText(parent, text) {
      chargeIfGrown(parent, () => defaultTreeAdapter.insertText(parent, text));
    },
    insertTextBefore(parent, text, reference) {
      chargeIfGrown(parent, () => defaultTreeAdapter.insertTextBefore(parent, text, reference));
    },
  };
}
