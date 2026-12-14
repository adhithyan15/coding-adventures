/**
 * The probe's layout checks need a real layout engine and are proven by the
 * negative-control fixtures (`responsive-audit.fixtures.test.ts`).  Here we
 * check what can be checked without one: the function is self-contained and
 * serialisable, and the document-level checks work on a DOM implementation.
 */
import { Window } from "happy-dom";
import { describe, expect, it } from "vitest";
import { buildProbeExpression } from "./responsive-audit.js";
import { probe, type ProbeOptions } from "./responsive-probe.js";

const options: ProbeOptions = { minFont: 12, documentChecks: true, maxDetailsPerKind: 5 };

/** Run the serialised probe against happy-dom, exactly as it would be sent to a browser. */
function run(html: string, over: Partial<ProbeOptions> = {}): ReturnType<typeof probe> {
  const window = new Window({ width: 320, height: 800 });
  window.document.write(html);
  const names = ["document", "getComputedStyle", "NodeFilter", "SVGElement", "DOMMatrix"] as const;
  const globals = window as unknown as Record<string, unknown>;
  const expression = buildProbeExpression({ ...options, ...over });
  return new Function(...names, `return ${expression};`)(...names.map((name) => (name === "getComputedStyle" ? window.getComputedStyle.bind(window) : globals[name]))) as ReturnType<typeof probe>;
}

describe("probe source", () => {
  it("serialises to a self-contained function expression", () => {
    const expression = buildProbeExpression(options);
    expect(() => new Function(`return ${expression};`)).not.toThrow();
    expect(expression).toContain("__name");
    expect(expression).toContain('"minFont":12');
    expect(() => buildProbeExpression({ ...options, minFont: Number.NaN })).toThrow(TypeError);
    expect(() => buildProbeExpression({ ...options, maxDetailsPerKind: "</script>" as unknown as number })).toThrow(TypeError);
  });
  it("references no module-level identifier (only the DOM and its parameter)", () => {
    const source = probe.toString();
    for (const forbidden of ["require(", "import(", "AUDIT_", "FINDING_", "process.", "console."]) expect(source).not.toContain(forbidden);
  });
});

describe("document-level checks", () => {
  const page = (head: string) => `<!doctype html><html><head>${head}</head><body><p>hi</p></body></html>`;
  it("flags a missing viewport meta", () => {
    expect(run(page("")).counts["no-viewport-meta"]).toBe(1);
  });
  it("flags a viewport meta without device-width", () => {
    expect(run(page('<meta name="viewport" content="width=980">')).counts["no-viewport-meta"]).toBe(1);
  });
  it("accepts a normal viewport meta", () => {
    const result = run(page('<meta name="viewport" content="width=device-width,initial-scale=1">'));
    expect(result.counts["no-viewport-meta"]).toBeUndefined();
    expect(result.counts["zoom-disabled"]).toBeUndefined();
  });
  it("flags user-scalable=no and a low maximum-scale", () => {
    expect(run(page('<meta name="viewport" content="width=device-width,user-scalable=no">')).counts["zoom-disabled"]).toBe(1);
    expect(run(page('<meta name="viewport" content="width=device-width,maximum-scale=1">')).counts["zoom-disabled"]).toBe(1);
    expect(run(page('<meta name="viewport" content="width=device-width,maximum-scale=5">')).counts["zoom-disabled"]).toBeUndefined();
  });
  it("skips document-level checks when asked", () => {
    expect(run(page(""), { documentChecks: false }).counts["no-viewport-meta"]).toBeUndefined();
  });
  it("flags small rendered text", () => {
    const result = run('<!doctype html><html><head><meta name="viewport" content="width=device-width"></head><body><p style="font-size:9px">tiny</p><p style="font-size:16px">fine</p></body></html>');
    expect(result.counts["small-text"]).toBe(1);
    expect(result.findings[0]).toMatchObject({ kind: "small-text", fontSize: 9 });
  });
  it("keeps diagram captions to 16px without raising the page-wide small-text floor", () => {
    const result = run('<!doctype html><html><head><meta name="viewport" content="width=device-width"></head><body><p style="font-size:14px">ordinary text</p><figure class="diagram"><figcaption style="font-size:12px"><span class="diagram-title">title</span> <a href="#">full size</a></figcaption></figure></body></html>');
    expect(result.counts["small-text"]).toBe(2);
    expect(result.findings).toEqual(expect.arrayContaining([
      expect.objectContaining({ selector: expect.stringContaining("span.diagram-title"), rendered: 12, minimum: 16 }),
      expect.objectContaining({ selector: expect.stringContaining("a"), rendered: 12, minimum: 16 }),
    ]));
  });
  it("preserves a caller font floor above the diagram minimum", () => {
    const result = run('<!doctype html><html><head><meta name="viewport" content="width=device-width"></head><body><p style="font-size:18px">ordinary text</p><figure class="diagram"><figcaption style="font-size:18px"><span class="diagram-title">title</span> <a href="#">full size</a></figcaption></figure></body></html>', { minFont: 20 });
    expect(result.counts["small-text"]).toBe(3);
    expect(result.findings).toEqual(expect.arrayContaining([
      expect.objectContaining({ selector: expect.stringContaining("p"), rendered: 18, minimum: 20 }),
      expect.objectContaining({ selector: expect.stringContaining("span.diagram-title"), rendered: 18, minimum: 20 }),
      expect.objectContaining({ selector: expect.stringContaining("a"), rendered: 18, minimum: 20 }),
    ]));
  });
});
