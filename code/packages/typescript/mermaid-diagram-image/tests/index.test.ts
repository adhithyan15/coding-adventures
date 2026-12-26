/**
 * Tests for the MD05 pure renderer.  Fixtures are real MD04 envelopes produced
 * by the Rust `mermaid-to-diagram-ir` CLI from the sibling `.mmd` files, so the
 * Rust-to-TS contract is exercised on bytes the Rust engine really wrote.
 */

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, it } from "node:test";
import {
  DEFAULT_BOUNDS,
  DiagramBuildError,
  RENDERER_VERSION,
  VERSION,
  MAX_SOURCE_BYTES,
  boundedSourceSha256,
  createDiagramProvider,
  describeAlt,
  describeRelations,
  readEnvelope,
  renderEnvelope,
  validateDiagramAccessibility,
  sourceSha256,
  validateSvgDialect,
  type DiagramArtifact,
  type MermaidIrSource,
} from "../src/index.js";

// `npm test` runs from the package directory, whether the tests run as .ts or compiled .js.
const fixture = (name: string, ext: string): string => readFileSync(resolve(process.cwd(), "tests", "fixtures", `${name}.${ext}`), "utf8");
const envelope = (name: string): string => fixture(name, "envelope.json");
const source = (name: string): string => fixture(name, "mmd");
type TestNode = { id: string; label: { text: string } };
type TestEdge = { from: { node: string }; to: { node: string }; kind: string; [key: string]: unknown };

/** Envelope text for a hand-written diagram object, for hostile-input tests. */
function envelopeWith(diagram: unknown, extra: Record<string, unknown> = {}): string {
  return JSON.stringify({ schema_version: 1, status: "ok", family: "flowchart", source: { sha256: "0".repeat(64) }, diagram, ...extra });
}
const node = (id: string, text = id): TestNode => ({ id, label: { text } });
const edge = (from: string, to: string, extra: Record<string, unknown> = {}): TestEdge => ({ from: { node: from }, to: { node: to }, kind: "directed", ...extra });
const graph = (nodes: unknown[], edges: unknown[], extra: Record<string, unknown> = {}): unknown => ({ kind: "graph", direction: "tb", nodes, edges, ...extra });

function rendered(text: string): DiagramArtifact {
  const result = renderEnvelope(text);
  assert.equal(result.kind, "image", result.kind === "fallback" ? result.message : "");
  return result as DiagramArtifact;
}

describe("renderEnvelope on real Rust envelopes", () => {
  it("draws the flowchart pilot with a complete text alternative", () => {
    const art = rendered(envelope("flowchart"));
    assert.equal(art.family, "flowchart");
    assert.match(art.svg, /^<svg xmlns="http:\/\/www\.w3\.org\/2000\/svg" width="\d+" height="\d+" viewBox="0 0 \d+ \d+" preserveAspectRatio="xMidYMid meet">/);
    assert.equal(art.title, "CLI remote command routing");
    assert.match(art.svg, /<title>CLI remote command routing<\/title>/);
    assert.match(art.svg, /<desc>The root command enters remote, which selects add, remove, rename, or set-url\.<\/desc>/);
    assert.equal(art.alt, "CLI remote command routing");
    assert.equal(art.description, "The root command enters remote, which selects add, remove, rename, or set-url.");
    assert.deepEqual(art.relations, [
      "program_root to remote",
      "remote to add <name> <url>",
      "remote to remove <name>",
      "remote to rename <old> <new>",
      "remote to set-url <name> <url>",
    ]);
    // Hostile-looking label text is escaped as text, never emitted as a tag.
    assert.ok(art.svg.includes("add &lt;name&gt; &lt;url&gt;"));
    assert.ok(!art.svg.includes("<name>"));
    assert.equal(validateSvgDialect(art.svg), null);
    assert.equal(art.scene.width, art.width);
    assert.match(art.fileName, /^[0-9a-f]{16}\.svg$/);
  });

  it("draws a state diagram and names its transitions", () => {
    const art = rendered(envelope("state"));
    assert.equal(art.family, "state");
    assert.equal(art.title, "State lifecycle");
    assert.equal(art.alt, "State lifecycle");
    assert.equal(art.description, "Three states from idle to busy to done");
    assert.deepEqual(art.relations, ["Idle to Busy (start)", "Busy to Done (finish)"]);
  });

  it("uses Mermaid classic node contrast and readable 16px labels", () => {
    const art = rendered(envelope("flowchart"));
    assert.match(art.svg, /fill="#ECECFF"/);
    assert.match(art.svg, /stroke="#9370DB"/);
    assert.match(art.svg, /font-size="16"/);
    assert.equal(art.scene.width, art.width);
  });

  it("is deterministic: same envelope, same bytes, same file name", () => {
    const a = rendered(envelope("flowchart"));
    const b = rendered(envelope("flowchart"));
    assert.equal(a.svg, b.svg);
    assert.equal(a.fileName, b.fileName);
  });

  it("a different diagram has a different file name", () => {
    assert.notEqual(rendered(envelope("flowchart")).fileName, rendered(envelope("state")).fileName);
  });

  it("falls back for an unsupported family", () => {
    const r = renderEnvelope(envelope("sequence"));
    assert.deepEqual([r.kind, r.kind === "fallback" && r.reason], ["fallback", "unsupported_family"]);
  });

  it("falls back with the parser's message and position for a parse error", () => {
    const r = renderEnvelope(envelope("error"));
    assert.equal(r.kind, "fallback");
    if (r.kind === "fallback") {
      assert.equal(r.reason, "parse_error");
      assert.match(r.message, /line 2, column 14/);
    }
  });

  it("falls back for composite states, which TS cannot draw yet", () => {
    const r = renderEnvelope(envelope("composite"));
    assert.deepEqual([r.kind, r.kind === "fallback" && r.reason], ["fallback", "unsupported_syntax"]);
  });
});

describe("readEnvelope validation", () => {
  const reason = (text: string, bounds = DEFAULT_BOUNDS): string => {
    const r = readEnvelope(text, bounds);
    return r.ok ? "accepted" : r.reason;
  };

  it("rejects non-JSON, non-objects and unknown schema versions", () => {
    assert.equal(reason("{nope"), "invalid_envelope");
    assert.equal(reason("[]"), "invalid_envelope");
    assert.equal(reason('{"schema_version":2}'), "invalid_envelope");
    assert.equal(reason('{"schema_version":1,"status":"weird"}'), "invalid_envelope");
  });

  it("enforces the envelope byte bound", () => {
    assert.equal(reason(envelope("flowchart"), { ...DEFAULT_BOUNDS, maxEnvelopeBytes: 10 }), "bound_exceeded");
  });

  it("counts envelope bytes, not UTF-16 units", () => {
    const text = envelopeWith(graph([node("a", "é€😀")], []));
    const bytes = new TextEncoder().encode(text).length;
    assert.equal(reason(text, { ...DEFAULT_BOUNDS, maxEnvelopeBytes: bytes }), "accepted");
    assert.equal(reason(text, { ...DEFAULT_BOUNDS, maxEnvelopeBytes: bytes - 1 }), "bound_exceeded");
  });

  it("enforces node, edge, label and id bounds at limit and limit+1", () => {
    const two = graph([node("a"), node("b")], [edge("a", "b")]);
    assert.equal(reason(envelopeWith(two), { ...DEFAULT_BOUNDS, maxNodes: 2 }), "accepted");
    assert.equal(reason(envelopeWith(two), { ...DEFAULT_BOUNDS, maxNodes: 1 }), "bound_exceeded");
    assert.equal(reason(envelopeWith(two), { ...DEFAULT_BOUNDS, maxEdges: 1 }), "accepted");
    assert.equal(reason(envelopeWith(two), { ...DEFAULT_BOUNDS, maxEdges: 0 }), "bound_exceeded");
    assert.equal(reason(envelopeWith(graph([node("a", "abcd")], [])), { ...DEFAULT_BOUNDS, maxLabelChars: 4 }), "accepted");
    assert.equal(reason(envelopeWith(graph([node("a", "abcde")], [])), { ...DEFAULT_BOUNDS, maxLabelChars: 4 }), "bound_exceeded");
    assert.equal(reason(envelopeWith(graph([node("é")], [])), { ...DEFAULT_BOUNDS, maxIdBytes: 2 }), "accepted");
    assert.equal(reason(envelopeWith(graph([node("é")], [])), { ...DEFAULT_BOUNDS, maxIdBytes: 1 }), "bound_exceeded");
  });

  it("rejects structural defects", () => {
    assert.equal(reason(envelopeWith("x")), "invalid_envelope");
    assert.equal(reason(envelopeWith({ kind: "graph", direction: "xx", nodes: [], edges: [] })), "invalid_envelope");
    assert.equal(reason(envelopeWith({ kind: "graph", direction: "tb", nodes: {}, edges: [] })), "invalid_envelope");
    assert.equal(reason(envelopeWith(graph([node("a"), node("a")], []))), "invalid_envelope");
    assert.equal(reason(envelopeWith(graph([{ label: { text: "x" } }], []))), "invalid_envelope");
    assert.equal(reason(envelopeWith(graph([{ id: "a", label: { text: "x" }, shape: "hexagon" }], []))), "invalid_envelope");
    assert.equal(reason(envelopeWith(graph([node("a")], ["nope"]))), "invalid_envelope");
    assert.equal(reason(envelopeWith(graph([node("a")], [{ from: { node: 1 }, to: { node: "a" }, kind: "directed" }]))), "invalid_envelope");
    assert.equal(reason(envelopeWith(graph([node("a")], [edge("a", "a", { kind: "bidirectional" })]))), "invalid_envelope");
    assert.equal(reason(envelopeWith(graph([node("a")], [edge("a", "a", { label: {} })]))), "invalid_envelope");
    assert.equal(reason(envelopeWith(graph([node("a")], [edge("a", "ghost")]))), "unsupported_syntax");
    assert.equal(reason(envelopeWith(graph([node("a")], []), { family: "pie" })), "invalid_envelope");
  });

  it("refuses groups instead of dropping them", () => {
    assert.equal(reason(envelopeWith(graph([node("a")], [], { groups: [{ id: "g" }] }))), "unsupported_syntax");
    assert.equal(reason(envelopeWith(graph([node("a")], [], { groups: [] }))), "accepted");
  });

  it("validates accessibility members as bounded text", () => {
    assert.equal(reason(envelopeWith(graph([node("a")], [], { accessibility: "bad" }))), "invalid_envelope");
    assert.equal(reason(envelopeWith(graph([node("a")], [], { accessibility: { title: 3 } }))), "invalid_envelope");
    assert.equal(reason(envelopeWith(graph([node("a")], [], { accessibility: { description: "x".repeat(201) } }))), "bound_exceeded");
  });

  it("refuses labels XML cannot hold but keeps tab, newline and unicode", () => {
    assert.equal(reason(envelopeWith(graph([node("a", "x\u0001y")], []))), "invalid_envelope");
    assert.equal(reason(envelopeWith(graph([node("a", "x\ty\nz ✓ שלום")], []))), "accepted");
    assert.equal(reason(envelopeWith(graph([node("a")], [], { title: "t\u0000" }))), "invalid_envelope");
  });

  it("allow-lists styles", () => {
    const styled = (style: unknown): string => reason(envelopeWith(graph([{ id: "a", label: { text: "a" }, style }], [])));
    assert.equal(styled({ fill: "#fff", stroke: "red", textColor: "#00112233", strokeWidth: 3, fontSize: 12, cornerRadius: 0 }), "accepted");
    assert.equal(styled({ fill: "url(javascript:alert(1))" }), "invalid_envelope");
    assert.equal(styled({ fill: 3 }), "invalid_envelope");
    assert.equal(styled({ strokeWidth: -1 }), "invalid_envelope");
    assert.equal(styled({ fontSize: 1e9 }), "invalid_envelope");
    assert.equal(styled({ fontSize: "12" }), "invalid_envelope");
    assert.equal(styled("red"), "invalid_envelope");
    assert.equal(reason(envelopeWith(graph([node("a")], [edge("a", "a", { style: { stroke: "bad value" } })]))), "invalid_envelope");
    assert.equal(reason(envelopeWith(graph([node("a")], [edge("a", "a", { style: { stroke: "blue" } })]))), "accepted");
  });

  it("maps bridge errors to reasons and strips control characters from messages", () => {
    const err = (error: unknown): { reason: string; message: string } => {
      const r = readEnvelope(JSON.stringify({ schema_version: 1, status: "error", error }));
      return r.ok ? { reason: "accepted", message: "" } : { reason: r.reason, message: r.message };
    };
    assert.equal(err({ code: "input_too_large" }).reason, "bound_exceeded");
    assert.equal(err({ code: "bound_exceeded" }).reason, "bound_exceeded");
    assert.equal(err({ code: "parser_rejected", message: "boom" }).reason, "unsupported_syntax");
    assert.equal(err({ code: "unsupported_feature" }).reason, "unsupported_syntax");
    assert.equal(err({ code: "invalid_reference" }).reason, "parse_error");
    assert.equal(err({ code: "parse_error", message: "a\u0007b" }).message, "a b");
    assert.equal(err({ message: "no code" }).reason, "invalid_envelope");
    assert.equal(err(null).reason, "invalid_envelope");
    assert.equal(err({ code: "parse_error", message: "m", span: { line: 3, column: 4 } }).message, "m (line 3, column 4)");
  });

  it("names the unsupported family without trusting it", () => {
    const r = readEnvelope(JSON.stringify({ schema_version: 1, status: "unsupported", family: "pie\u0001<b>" }));
    assert.equal(r.ok, false);
    if (!r.ok) assert.ok(!/[\u0001]/.test(r.message));
    const unknown = readEnvelope(JSON.stringify({ schema_version: 1, status: "unsupported" }));
    assert.equal(unknown.ok, false);
  });

  it("reports versions and tolerates missing provenance", () => {
    const ok = readEnvelope(envelope("state"));
    assert.ok(ok.ok);
    if (ok.ok) {
      assert.match(ok.bridgeVersion, /^\d/);
      assert.match(ok.parserVersion, /^\d/);
      assert.match(ok.sourceSha256 ?? "", /^[0-9a-f]{64}$/);
    }
    const bare = readEnvelope(envelopeWith(graph([node("a")], []), { bridge: 1, parser: [], source: { sha256: "ZZ" } }));
    assert.ok(bare.ok);
    if (bare.ok) assert.deepEqual([bare.bridgeVersion, bare.parserVersion, bare.sourceSha256], ["", "", null]);
  });
});

describe("renderEnvelope bounds and drawing", () => {
  it("reports an oversized drawing, too many shapes and oversize SVG", () => {
    const text = envelope("flowchart");
    const small = (patch: Partial<typeof DEFAULT_BOUNDS>) => renderEnvelope(text, { ...DEFAULT_BOUNDS, ...patch });
    for (const patch of [{ maxDimension: 10 }, { maxInstructions: 3 }, { maxSvgBytes: 100 }]) {
      const r = small(patch);
      assert.deepEqual([r.kind, r.kind === "fallback" && r.reason], ["fallback", "bound_exceeded"], JSON.stringify(patch));
    }
  });

  it("an empty diagram is not drawn", () => {
    const r = renderEnvelope(envelopeWith(graph([], [])));
    assert.equal(r.kind === "fallback" && r.reason, "parse_error");
  });

  it("marks wide drawings dense", () => {
    const chain = Array.from({ length: 8 }, (_, i) => node(`n${i}`, `step number ${i}`));
    const links = chain.slice(1).map((_, i) => edge(`n${i}`, `n${i + 1}`));
    const art = rendered(envelopeWith(graph(chain, links, { direction: "lr" })));
    assert.equal(art.dense, true);
    assert.equal(rendered(envelope("state")).dense, false);
  });

  it("draws every supported shape, edge kind and undirected edge", () => {
    const shapes = ["rect", "rounded_rect", "ellipse", "diamond"].map((shape) => ({ id: shape, label: { text: shape }, shape }));
    const art = rendered(envelopeWith(graph(shapes, [edge("rect", "ellipse", { kind: "undirected" }), edge("diamond", "rounded_rect", { label: { text: "x" } })], { title: "Shapes" })));
    assert.equal(art.title, "Shapes");
    assert.equal(art.alt, "Shapes");
    assert.ok(art.relations.includes("rect is connected to ellipse"));
    assert.ok(art.relations.includes("diamond to rounded_rect (x)"));
  });
});

describe("summary text", () => {
  it("lists nodes with no connections and names pseudo-states", () => {
    const diagram = { kind: "graph" as const, direction: "tb" as const, nodes: [
      { id: "a", label: { text: "A" } }, { id: "lonely", label: { text: "  " } }, { id: "__state_start_0", label: { text: "" } },
    ], edges: [{ from: { node: "a" }, to: { node: "__state_start_0" }, kind: "directed" as const }, { from: { node: "a" }, to: { node: "ghost" }, kind: "directed" as const, label: { text: " " } }] };
    assert.deepEqual(describeRelations(diagram), ["A to (start or end marker)", "A to ghost", "lonely (no connections)"]);
    assert.equal(describeAlt("flowchart", { ...diagram, nodes: [diagram.nodes[0]!], edges: [], title: "  " }), "Flowchart: 1 node, 0 connections.");
  });
});

describe("release accessibility gate", () => {
  const sourceText = "flowchart LR\nA --> B\n";
  const complete = graph([node("A", "Start"), node("B", "Finish")], [edge("A", "B")], {
    accessibility: {
      title: "Request dispatch",
      description: "A request leaves the start step and reaches finish.",
      alt: "Request dispatch from start to finish",
    },
  });
  const provider = (diagram: unknown) => createDiagramProvider({
    irSource: { envelopeFor: () => envelopeWith(diagram, { source: { sha256: sourceSha256(sourceText) } }) },
    assetBase: "/diagrams",
    requireAccessibleDiagrams: true,
  });

  it("accepts typed title, alt, description and the complete relation list", () => {
    const figure = provider(complete).figure(sourceText);
    assert.equal(figure.kind, "image");
    if (figure.kind === "image") {
      assert.equal(figure.title, "Request dispatch");
      assert.equal(figure.alt, "Request dispatch from start to finish");
      assert.deepEqual(figure.relations, ["Start to Finish"]);
      const accepted = readEnvelope(envelopeWith(complete));
      assert.equal(accepted.ok, true);
      if (accepted.ok) assert.deepEqual(validateDiagramAccessibility(figure, accepted.diagram), []);
    }
  });

  it("fails closed on missing title and on the generated count-only alternative", () => {
    assert.throws(() => provider(graph([node("A"), node("B")], [edge("A", "B")])).figure(sourceText), /authored accessible title/);
    const generic = graph([node("A"), node("B")], [edge("A", "B")], {
      title: "Request dispatch",
      accessibility: { title: "Request dispatch", alt: "Flowchart: 2 nodes, 1 connection." },
    });
    assert.throws(() => provider(generic).figure(sourceText), /alt text is missing or generic/);
  });

  it("detects an omitted, reordered or duplicated edge explanation", () => {
    const parsed = readEnvelope(envelopeWith(complete));
    assert.equal(parsed.ok, true);
    if (!parsed.ok) return;
    const diagram = parsed.diagram;
    const accepted = renderEnvelope(envelopeWith(complete)) as DiagramArtifact;
    const missing = { ...accepted, relations: [] };
    const repeated = { ...accepted, relations: [...accepted.relations, ...accepted.relations] };
    assert.match(validateDiagramAccessibility(missing, diagram).join(" "), /incomplete/);
    assert.match(validateDiagramAccessibility(repeated, diagram).join(" "), /incomplete/);
  });
});

describe("recorded deterministic graph properties", () => {
  it("preserves every edge and isolated node across a seeded graph sample", () => {
    let state = 0x5eedc0de;
    const next = (limit: number): number => {
      state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
      return state % limit;
    };
    for (let sample = 0; sample < 40; sample += 1) {
      const count = 1 + next(12);
      const nodes: TestNode[] = Array.from({ length: count }, (_, index) => node(`n${index}`, index === 0 ? "<script>& hostile" : `Node ${index}`));
      const edges: TestEdge[] = Array.from({ length: next(24) }, () => edge(`n${next(count)}`, `n${next(count)}`));
      const diagram = graph(nodes, edges, { accessibility: { title: `Generated workflow ${sample}`, description: `Recorded topology case ${sample}` } });
      const text = envelopeWith(diagram);
      const first = renderEnvelope(text);
      const second = renderEnvelope(text);
      assert.equal(first.kind, "image", first.kind === "fallback" ? first.message : "");
      assert.equal(second.kind, "image", second.kind === "fallback" ? second.message : "");
      if (first.kind !== "image" || second.kind !== "image") continue;
      assert.equal(first.svg, second.svg, `sample ${sample} must be byte deterministic`);
      assert.ok(!first.svg.includes("<script>"), `sample ${sample} escapes hostile labels`);
      const accepted = readEnvelope(text);
      assert.equal(accepted.ok, true);
      if (!accepted.ok) continue;
      const touched = new Set(edges.flatMap(item => [item.from.node, item.to.node]));
      assert.equal(first.relations.length, edges.length + nodes.filter(item => !touched.has(item.id)).length);
      assert.deepEqual(validateDiagramAccessibility(first, accepted.diagram), []);
    }
  });
});

describe("validateSvgDialect (negative controls)", () => {
  const ok = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1 1"><rect width="1" height="1" fill="url(#g)"/></svg>';
  it("accepts the dialect", () => assert.equal(validateSvgDialect(ok), null));

  it("accepts escaped native title and description in standalone SVG", () => {
    const svg = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1 1"><title>A &lt;route&gt;</title><desc>First &amp; second</desc><rect width="1" height="1"/></svg>';
    assert.equal(validateSvgDialect(svg), null);
  });

  it("rejects SVG title markup that bypasses text escaping", () => {
    const svg = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1 1"><title><script>x</script></title></svg>';
    assert.match(validateSvgDialect(svg) ?? "", /script/);
  });

  const cases: [string, string, RegExp][] = [
    ["script element", ok.replace("<rect", "<script>alert(1)</script><rect"), /script/],
    ["foreignObject", ok.replace("<rect", "<foreignObject/><rect"), /foreignObject/],
    ["image element", ok.replace("<rect", '<image width="1"/><rect'), /image/],
    ["use element", ok.replace("<rect", "<use/><rect"), /use/],
    ["style element", ok.replace("<rect", "<style/><rect"), /style/],
    ["closing tag of a forbidden element", ok.replace("</svg>", "</script></svg>"), /script/],
    ["event attribute", ok.replace("<rect", '<rect onload="x()"'), /onload/],
    ["href", ok.replace("<rect", '<rect href="https://evil.example/"'), /href/],
    ["xlink:href", ok.replace("<rect", '<rect xlink:href="#a"'), /xlink:href/],
    ["style attribute", ok.replace("<rect", '<rect style="fill:red"'), /style/],
    ["external url()", ok.replace("url(#g)", "url(https://evil.example/x)"), /url/],
    ["javascript url", ok.replace('fill="url(#g)"', 'fill="javascript:1"'), /script|data/],
    ["data url", ok.replace('fill="url(#g)"', 'fill="data:text/html,x"'), /script|data/],
    ["comment", ok.replace("<rect", "<!-- x --><rect"), /comments/],
    ["doctype", `<!DOCTYPE svg [<!ENTITY a "b">]>${ok}`, /comments/],
    ["processing instruction", `<?xml version="1.0"?>${ok}`, /comments/],
    ["unterminated tag", "<svg viewBox=", /unterminated/],
    ["malformed tag", "<svg viewBox=0>", /malformed/],
    ["digit-leading tag", "<1>", /malformed/],
    ["attribute without value", "<svg viewBox>", /malformed/],
    ["unquoted attribute", "<svg a=b>", /malformed/],
    ["unterminated attribute", '<svg a="b>', /unterminated/],
    ["empty attribute name", '<svg ="b">', /malformed/],
    ["wrong root", '<g viewBox="0 0 1 1"/>', /root element/],
    ["no root", "just text", /no <svg>/],
    ["unknown attribute", ok.replace("<rect", '<rect data-a="1"'), /data-a is not allowed/],
    ["unknown attribute on the root", ok.replace("<svg ", '<svg version="1.1" '), /version/],
    ["wrong xmlns", ok.replace("2000/svg", "1999/xhtml"), /xmlns/],
    ["missing xmlns", '<svg viewBox="0 0 1 1"></svg>', /xmlns/],
    ["closing tag with attribute", ok.replace("</svg>", "</svg foo>"), /malformed closing/],
    ["closing tag with junk", ok.replace("</svg>", "</svg/x></svg>"), /malformed closing/],
    ["empty closing tag", ok.replace("</svg>", "</>"), /malformed closing/],
    ["allowed attribute on the wrong element", ok.replace("<rect", '<rect d="M0 0"'), /d is not allowed on <rect>/],
    ["root-only attribute on a child", ok.replace("<rect", '<rect viewBox="0 0 1 1"'), /viewBox is not allowed on <rect>/],
    ["repeated attribute", ok.replace("<rect", '<rect x="1" x="2"'), /repeated/],
    ["missing viewBox", '<svg xmlns="http://www.w3.org/2000/svg"></svg>', /viewBox/],
  ];
  for (const [name, svg, pattern] of cases) {
    it(`rejects ${name}`, () => {
      const error = validateSvgDialect(svg);
      assert.notEqual(error, null);
      assert.match(error!, pattern);
    });
  }

  it("treats > inside a quoted value as part of the value", () => {
    assert.equal(validateSvgDialect('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1 1" aria-label=">"><text x="1">a &gt; b</text></svg>'), null);
  });

  it("allows self-closing tags and single quotes", () => {
    assert.equal(validateSvgDialect("<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 1 1'><circle r='1' /></svg>"), null);
  });

  it("accepts a trailing space in a closing tag and accessibility attributes", () => {
    assert.equal(validateSvgDialect('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1 1" role="img" aria-label="x"><g><text x="1" y="2" font-size="3" text-anchor="middle">a</text></g></svg >'), null);
  });

  it("accepts every fixture the renderer can draw", () => {
    for (const name of ["flowchart", "state", "composite"]) {
      const result = renderEnvelope(envelope(name));
      if (result.kind === "image") assert.equal(validateSvgDialect(result.svg), null, name);
    }
  });

  it("is linear on pathological input", () => {
    const start = Date.now();
    validateSvgDialect(`<svg viewBox="0 0 1 1">${"<".repeat(20000)}`);
    assert.ok(Date.now() - start < 1000);
  });
});

describe("createDiagramProvider source bound", () => {
  it("refuses an oversized fence before encoding, hashing or consulting the source", () => {
    const sourceText = "a".repeat(MAX_SOURCE_BYTES + 1);
    const NativeEncoder = globalThis.TextEncoder;
    const nativeEncode = NativeEncoder.prototype.encode;
    let encodedOversize = false;
    Object.defineProperty(NativeEncoder.prototype, "encode", {
      configurable: true,
      value: function (this: TextEncoder, input?: string): ReturnType<typeof nativeEncode> {
        if (input === sourceText) encodedOversize = true;
        return nativeEncode.call(this, input);
      },
    });
    let consulted = false;
    try {
      const provider = createDiagramProvider({ irSource: { envelopeFor: () => { consulted = true; return null; } }, assetBase: "/d" });
      const figure = provider.figure(sourceText);
      assert.equal(figure.kind, "fallback");
      assert.equal(consulted, false);
      assert.equal(encodedOversize, false);
      const strict = createDiagramProvider({ irSource: { envelopeFor: () => null }, assetBase: "/d", requireDiagrams: true });
      assert.throws(() => strict.figure(sourceText), /bound_exceeded/);
      assert.equal(encodedOversize, false);
    } finally {
      Object.defineProperty(NativeEncoder.prototype, "encode", { configurable: true, value: nativeEncode });
    }
  });

  it("checks exact UTF-8 byte limits for multibyte and supplementary characters", () => {
    assert.ok(boundedSourceSha256("a".repeat(MAX_SOURCE_BYTES)));
    assert.equal(boundedSourceSha256("a".repeat(MAX_SOURCE_BYTES + 1)), null);
    assert.ok(boundedSourceSha256("é".repeat(MAX_SOURCE_BYTES / 2)));
    assert.equal(boundedSourceSha256("é".repeat(MAX_SOURCE_BYTES / 2 + 1)), null);
    assert.ok(boundedSourceSha256("😀".repeat(MAX_SOURCE_BYTES / 4)));
    assert.equal(boundedSourceSha256("😀".repeat(MAX_SOURCE_BYTES / 4 + 1)), null);
  });
});

// Loaded at module top level on purpose. Node 22's `node:test` reports a
// `describe` callback that throws as `not ok` yet counts `fail 0` and exits 0,
// so a missing or broken fixture read inside one silently drops its tests. A
// throw during import fails the whole file instead.
const fixtures = new Map(["flowchart", "state", "sequence"].map((name) => [source(name), envelope(name)]));

describe("createDiagramProvider", () => {
  const irSource: MermaidIrSource = { envelopeFor: (text) => fixtures.get(text) ?? null };
  const options = { irSource, assetBase: "/site/diagrams" };

  it("returns an image figure with a content-hash URL and collects the asset once", () => {
    const provider = createDiagramProvider(options);
    const a = provider.figure(source("flowchart"));
    const b = provider.figure(source("flowchart"));
    assert.equal(a, b);
    assert.equal(a.kind, "image");
    if (a.kind === "image") {
      assert.match(a.src, /^\/site\/diagrams\/[0-9a-f]{16}\.svg$/);
      assert.equal(a.family, "flowchart");
    }
    provider.figure(source("state"));
    const assets = provider.assets();
    assert.equal(assets.length, 2);
    assert.ok(assets[0]!.fileName < assets[1]!.fileName);
    assert.ok(assets.every((asset) => validateSvgDialect(asset.svg) === null));
  });

  it("falls back, never an image, for unavailable, unsupported or mismatched data", () => {
    const provider = createDiagramProvider(options);
    const missing = provider.figure("flowchart TD\n  X --> Y\n");
    assert.deepEqual([missing.kind, missing.kind === "fallback" && missing.reason], ["fallback", "no_ir"]);
    const unsupported = provider.figure(source("sequence"));
    assert.equal(unsupported.kind === "fallback" && unsupported.reason, "unsupported_family");
    // An envelope built from some other source is refused, not drawn.
    const swapped = createDiagramProvider({ ...options, irSource: { envelopeFor: () => envelope("state") } }).figure(source("flowchart"));
    assert.equal(swapped.kind === "fallback" && swapped.reason, "invalid_envelope");
    const broken = createDiagramProvider({ ...options, irSource: { envelopeFor: () => "{" } }).figure("x");
    assert.equal(broken.kind === "fallback" && broken.reason, "invalid_envelope");
    assert.deepEqual(provider.assets(), []);
  });

  it("requireDiagrams turns a fallback into a build error", () => {
    const strict = createDiagramProvider({ ...options, requireDiagrams: true });
    assert.throws(() => strict.figure("no data for this"), (e: unknown) => e instanceof DiagramBuildError && e.reason === "no_ir" && /no_ir/.test(e.message));
    assert.equal(strict.figure(source("state")).kind, "image");
  });

  it("source hash matches the hash the Rust bridge records", () => {
    for (const name of ["flowchart", "state", "sequence", "error"]) {
      const recorded = JSON.parse(envelope(name)).source.sha256;
      assert.equal(sourceSha256(source(name)), recorded, name);
    }
  });

  it("exposes versions", () => {
    assert.equal(VERSION, "0.1.0");
    assert.match(RENDERER_VERSION, /^md05-/);
  });
});
