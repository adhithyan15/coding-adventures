#!/usr/bin/env node
// Dependency-free conformance check: every golden envelope's `diagram` must
// satisfy the TypeScript `GraphDiagram` contract from
// code/packages/typescript/diagram-ir/src/index.ts (plus the MD04 additive
// extensions). Run manually:
//
//   node code/packages/rust/mermaid-diagram-ir-json/ts-check/verify-golden.mjs
//
// It is a development aid, not a package test; wiring a real vitest check into
// the TS consumer is part of the next MD04 slice.

import { readdirSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const goldenDir = join(here, "..", "tests", "golden");

const DIRECTIONS = new Set(["tb", "bt", "lr", "rl"]);
const SHAPES = new Set(["rect", "rounded_rect", "ellipse", "diamond"]); // TS DiagramShape
const KINDS = new Set(["directed", "undirected"]); // TS GraphEdge.kind
const STYLE_KEYS = new Set(["fill", "stroke", "strokeWidth", "textColor", "fontSize", "cornerRadius"]);

const problems = [];
const check = (ok, where, msg) => {
  if (!ok) problems.push(`${where}: ${msg}`);
};
const isObj = (v) => v !== null && typeof v === "object" && !Array.isArray(v);

function checkStyle(style, where) {
  if (style === undefined) return;
  check(isObj(style), where, "style must be an object");
  for (const [k, v] of Object.entries(style)) {
    check(STYLE_KEYS.has(k), where, `unexpected TS style key ${k}`);
    check(typeof v === "string" || (typeof v === "number" && Number.isFinite(v)), where, `bad value for ${k}`);
  }
}

function checkLabel(label, where) {
  check(isObj(label) && typeof label.text === "string", where, "label must be { text: string }");
}

function checkDiagram(d, where) {
  check(d.kind === "graph", where, "kind must be 'graph'");
  check(DIRECTIONS.has(d.direction), where, `bad direction ${d.direction}`);
  check(d.title === undefined || typeof d.title === "string", where, "title must be string");
  check(Array.isArray(d.nodes) && Array.isArray(d.edges), where, "nodes and edges must be arrays");
  const ids = new Set();
  for (const n of d.nodes) {
    const w = `${where} node ${n.id}`;
    check(typeof n.id === "string" && n.id.length > 0, w, "id must be non-empty string");
    check(!ids.has(n.id), w, "duplicate node id");
    ids.add(n.id);
    checkLabel(n.label, w);
    check(n.shape === undefined || SHAPES.has(n.shape), w, `shape ${n.shape} is not a TS DiagramShape`);
    check(n.shape === undefined || typeof n.sourceShape === "string", w, "sourceShape missing");
    checkStyle(n.style, w);
  }
  const groupIds = new Set((d.groups ?? []).map((g) => g.id));
  for (const [i, e] of d.edges.entries()) {
    const w = `${where} edge #${i}`;
    for (const end of ["from", "to"]) {
      check(isObj(e[end]) && typeof e[end].node === "string", w, `${end} must be { node: string }`);
      check(ids.has(e[end]?.node) || groupIds.has(e[end]?.node), w, `${end}.node ${e[end]?.node} unknown`);
    }
    check(KINDS.has(e.kind), w, `kind ${e.kind} is not a TS edge kind`);
    check(typeof e.sourceKind === "string", w, "sourceKind missing");
    if (e.label !== undefined) checkLabel(e.label, w);
    checkStyle(e.style, w);
  }
  for (const g of d.groups ?? []) {
    for (const m of g.nodeIds) check(ids.has(m) || groupIds.has(m), `${where} group ${g.id}`, `member ${m} unknown`);
  }
}

let count = 0;
for (const file of readdirSync(goldenDir).filter((f) => f.endsWith(".json")).sort()) {
  const doc = JSON.parse(readFileSync(join(goldenDir, file), "utf8"));
  check(doc.schema_version === 1, file, "schema_version must be 1");
  check(doc.status === "ok", file, "golden must be status ok");
  check(typeof doc.source?.sha256 === "string" && doc.source.sha256.length === 64, file, "sha256");
  checkDiagram(doc.diagram, file);
  count += 1;
}

if (problems.length > 0) {
  console.error(problems.join("\n"));
  process.exit(1);
}
console.log(`ok: ${count} golden documents conform to the TS GraphDiagram contract`);
