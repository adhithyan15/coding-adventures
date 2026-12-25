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
 * `setDocumentType` (at most one). `adoptAttributes` adds no nodes.
 *
 * parse5 builds three elements of its own for any fragment parse (the context
 * `<template>`, a stand-in document and an `<html>` root). They are allowed on
 * top of the limit, so the limit means "nodes the markup asked for".
 *
 * The count lives in the closure: make one adapter per parse.
 */

import { defaultTreeAdapter, type DefaultTreeAdapterMap, type TreeAdapter } from "parse5";

/** Elements parse5 itself creates to set up a fragment parse. */
const FRAGMENT_SCAFFOLD_ELEMENTS = 3;

/** Thrown from inside the parse, as soon as the node budget is exceeded. */
export class HtmlNodeBudgetExceededError extends Error {
  override readonly name = "HtmlNodeBudgetExceededError";
  constructor() {
    super("forme-render-static: interactive rendered body exceeds the 1000000-node traversal budget");
  }
}

/** Build the adapter for one `parseFragment` call that may create `maxNodes` nodes. */
export function boundedTreeAdapter(maxNodes: number): TreeAdapter<DefaultTreeAdapterMap> {
  let remaining = maxNodes + FRAGMENT_SCAFFOLD_ELEMENTS;
  const charge = (): void => {
    if (--remaining < 0) throw new HtmlNodeBudgetExceededError();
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
