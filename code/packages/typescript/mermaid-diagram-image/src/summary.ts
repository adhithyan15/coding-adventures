/**
 * summary.ts — the words that stand in for the picture (MD03 §6, MD05 §3.3).
 *
 * An image `alt` cannot explain a graph, so we produce two texts from the IR:
 *
 *   alt        authored alt/title, with count-only text reserved for non-release previews
 *   relations  one plain-text sentence fragment per edge, in IR order, plus a
 *              line for every node with no connections
 *
 * The relations are ordinary document text on the page, not just an attribute,
 * so a screen-reader user, a text-mode browser and a search engine all get the
 * graph's structure.  Every string is *data*: the page renderer escapes it.
 */

import type { GraphDiagram, GraphNode } from "@coding-adventures/diagram-ir";

/** Name shown for a node: its label, else its id, else a placeholder for `[*]`-style pseudo-states. */
function nodeName(node: GraphNode): string {
  const label = node.label.text.trim();
  if (label !== "") return label;
  return node.id.startsWith("__") ? "(start or end marker)" : node.id;
}

/** Singular/plural helper: `plural(1, "node")` is `"1 node"`. */
function plural(count: number, noun: string): string {
  return `${count} ${noun}${count === 1 ? "" : "s"}`;
}

/** The short text alternative for the `<img>`. */
export function describeAlt(family: "flowchart" | "state", diagram: GraphDiagram): string {
  const authoredAlt = diagram.accessibility?.alt?.trim();
  if (authoredAlt) return authoredAlt;
  const authoredTitle = semanticTitle(diagram);
  if (authoredTitle) return authoredTitle;
  const things = family === "state" ? ["state", "transition"] : ["node", "connection"];
  const head = family === "state" ? "State diagram" : "Flowchart";
  const title = diagram.title !== undefined && diagram.title.trim() !== "" ? ` "${diagram.title.trim()}"` : "";
  return `${head}${title}: ${plural(diagram.nodes.length, things[0]!)}, ${plural(diagram.edges.length, things[1]!)}.`;
}

/** Authored accessible title takes precedence over a visible Mermaid title. */
export function semanticTitle(diagram: GraphDiagram): string | null {
  const title = diagram.accessibility?.title?.trim() || diagram.title?.trim();
  return title || null;
}

/**
 * One line per relationship.  Directed edges read "A to B"; undirected edges
 * read "A is connected to B".  An edge label is appended in parentheses.
 * Nodes that no edge touches are listed so nothing visible in the picture is
 * missing from the text.
 */
export function describeRelations(diagram: GraphDiagram): string[] {
  const names = new Map(diagram.nodes.map((node) => [node.id, nodeName(node)]));
  const touched = new Set<string>();
  const lines: string[] = [];
  for (const edge of diagram.edges) {
    touched.add(edge.from.node);
    touched.add(edge.to.node);
    const from = names.get(edge.from.node) ?? edge.from.node;
    const to = names.get(edge.to.node) ?? edge.to.node;
    const verb = edge.kind === "directed" ? "to" : "is connected to";
    const label = edge.label !== undefined && edge.label.text.trim() !== "" ? ` (${edge.label.text.trim()})` : "";
    lines.push(`${from} ${verb} ${to}${label}`);
  }
  for (const node of diagram.nodes) {
    if (!touched.has(node.id)) lines.push(`${nodeName(node)} (no connections)`);
  }
  return lines;
}

/** A short authored description, or a sentence made from every graph relation. */
export function describeDescription(diagram: GraphDiagram, relations = describeRelations(diagram)): string {
  const authored = diagram.accessibility?.description?.trim();
  return authored || `Relationships: ${relations.join(". ")}.`;
}
