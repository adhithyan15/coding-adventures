/**
 * parse-product.ts — Forme stage: `.product` JSON → Content IR.
 *
 * One ContentSource per `data/<slug>.product` file becomes one ContentNode.
 * The validated model rides in `frontmatter.product`; the router reads
 * `frontmatter.slug` to derive `/products/<slug>/index.html`.  The document
 * body is a plain outline (title, pitch, section headings) so generic Forme
 * tooling that only understands Document IR still sees a sensible page.
 *
 * The slug must equal the file name, so a renamed file cannot silently move a
 * published URL.
 */

import { basename } from "node:path";
import type { BlockNode, DocumentNode } from "@coding-adventures/document-ast";
import {
  KERNEL_API_VERSION,
  Kinds,
  streamOf,
  type ContentNode,
  type ContentSource,
  type JsonValue,
} from "@coding-adventures/forme-types";
import { defineStage } from "@coding-adventures/forme-stage";
import { DATA_ROOT, parseProductModel, type ProductModel } from "./model.ts";

const decoder = new TextDecoder("utf-8", { fatal: true });

const parseProduct = defineStage({
  name: "@coding-adventures/site-products-parse",
  version: "0.1.0",
  apiVersion: KERNEL_API_VERSION,
  description: "Parse declarative product records into Content IR.",
  consumes: streamOf(Kinds.ContentSource),
  produces: streamOf(Kinds.ContentNode),
  capabilities: [],
  configSchema: { type: "object", properties: {} },
  async *run(rawInput, _config, ctx) {
    for await (const source of rawInput as AsyncIterable<ContentSource>) {
      ctx.cancellation.throwIfCancelled();
      let raw: unknown;
      try {
        raw = JSON.parse(decoder.decode(source.bytes));
      } catch (error) {
        throw new Error(`site-products-parse: ${source.path} is not valid UTF-8 JSON: ${String(error)}`);
      }
      const model = parseProductModel(raw, source.path);
      const stem = basename(source.path).replace(/\.product$/, "");
      if (model.slug !== stem) {
        throw new Error(`site-products-parse: ${source.path} declares slug ${JSON.stringify(model.slug)}, expected ${JSON.stringify(stem)}`);
      }
      const node: ContentNode = {
        identity: source.identity,
        revision: source.revision,
        document: modelToDocument(model),
        frontmatter: {
          title: model.name,
          excerpt: model.pitch,
          // The router's template is `/{slug}/index.html`, so the slug carries
          // the section: products live under products/.
          slug: `products/${model.slug}`,
          product: raw as JsonValue,
        },
        route: null,
        assetRefs: [],
        sourcePath: source.path,
      };
      yield node as never;
    }
  },
});

/**
 * The Forme storage-root-relative URL of a screenshot, e.g.
 * `/screenshots/venture/grid.png`.  The leading slash makes Forme's resolver
 * treat it as relative to the storage root (`data`), not to the `.product`
 * file, so the result cannot depend on where the record sits.
 */
export function screenshotDestination(src: string): string {
  return `/${src.slice(DATA_ROOT.length + 1)}`;
}

function modelToDocument(model: ProductModel): DocumentNode {
  const heading = (level: 1 | 2, value: string): BlockNode => ({
    type: "heading", level, children: [{ type: "text", value }],
  });
  const children: BlockNode[] = [
    heading(1, model.name),
    { type: "paragraph", children: [{ type: "text", value: model.pitch }] },
    heading(2, "Why we built it"),
    heading(2, "How it works"),
    heading(2, "Evidence"),
  ];
  // Screenshots are real Image nodes so that Forme's resolve-assets stage
  // finds them, gives each a logical id and records an AssetRef.
  if (model.screenshots.length > 0) {
    children.push(heading(2, "Screenshots"));
    for (const shot of model.screenshots) {
      children.push({
        type: "paragraph",
        children: [{ type: "image", destination: screenshotDestination(shot.src), title: null, alt: shot.alt }],
      });
    }
  }
  return { type: "document", children };
}

export default parseProduct;
export { parseProduct, modelToDocument };
