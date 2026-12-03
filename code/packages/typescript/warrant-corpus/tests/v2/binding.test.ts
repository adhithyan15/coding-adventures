/**
 * The S7b binding parser is checked against the committed language-neutral
 * table, plus bounded wrong-parser controls that name the vectors they break.
 */
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { BindingArgumentError, BindingInvalid, REASONS, parseV2Binding, validateV2Binding } from "../../src/v2/binding.ts";
import { jsonEqual, KNOWN_CATEGORIES, runKit } from "../../src/v2/kit.ts";
import { readTypeTable } from "../../src/v2/types.ts";
import { KIT_DIR, expectMatchObject, tamperedKit } from "./support.ts";

type FixtureCase = {
  id: string;
  binding_hex: string;
  corpus: { types: Record<string, unknown>; ops: Record<string, unknown> };
  host: {
    values: Record<string, string[]>;
    exports: string[];
    discriminators: string[];
    immutable: string[];
  };
  expect: Record<string, unknown>;
};
const kit = JSON.parse(readFileSync(join(KIT_DIR, "v2-binding.json"), "utf8")) as { cases: FixtureCase[] };
const byId = (id: string): FixtureCase => {
  const found = kit.cases.find((item) => item.id === id);
  if (found === undefined) throw new Error(`missing committed binding case ${id}`);
  return found;
};
const bytes = (fixture: FixtureCase): Uint8Array => Uint8Array.from(Buffer.from(fixture.binding_hex, "hex"));
const expectedReasons = [
  "too-large", "invalid-utf8", "bom", "cr", "control-character", "syntax", "unknown-directive", "duplicate-directive", "bad-value", "op-key",
  "missing-directive", "level-unknown", "level-implication", "values-name", "values-representation", "values-missing", "type-unknown", "type-shape", "type-missing",
  "op-unknown", "op-missing", "export-missing", "export-unknown", "args", "ret", "width", "errors-form", "errors-missing", "errors-unexpected", "errors-case",
  "errors-incomplete", "discriminator-shared", "discriminator-bare", "discriminator-unknown", "err-any-multi", "panics-form", "inout-param", "inout-form", "fresh",
] as const;

function direct(fixture: FixtureCase, data: Uint8Array = bytes(fixture), corpus = fixture.corpus): Record<string, unknown> {
  try {
    return { outcome: "accept", normalized: validateV2Binding(parseV2Binding(data), corpus, fixture.host) };
  } catch (error) {
    if (error instanceof BindingInvalid) return { outcome: "reject", error: error.code, reason: error.reason };
    throw error;
  }
}

describe("Warrant v2 binding parser and validator", () => {
  it("keeps the 39 reasons closed and runs all 176 committed ir.core cases", { timeout: 120_000 }, () => {
    expect(REASONS).toEqual(expectedReasons);
    expect(KNOWN_CATEGORIES).toContain("v2-binding");
    expect(kit.cases).toHaveLength(176);
    expect(new Set(kit.cases.map((item) => item.id)).size).toBe(176);
    const report = runKit(KIT_DIR, { sequential: false, only: ["v2-binding"] });
    const category = report.categories.find((row) => row.category === "v2-binding");
    expectMatchObject(category, { indexed: 176, run: 176, skipped: 0, passed: 176, failed: [], unrunnable: 0 });
    expect(report.failed).toBe(0);
  });

  it("returns an opaque parser-owned handle and rejects malformed JavaScript API arguments separately", () => {
    const fixture = byId("v2-binding/accept-ct-compare");
    const source = bytes(fixture);
    const parsed = parseV2Binding(source);
    source.fill(0);
    expect(Object.isFrozen(parsed)).toBe(true);
    expect(Reflect.ownKeys(parsed)).toEqual([]);
    const actual = validateV2Binding(parsed, fixture.corpus, fixture.host);
    expect(jsonEqual({ outcome: "accept", normalized: actual }, fixture.expect)).toBe(true);
    expect(() => parseV2Binding({} as Uint8Array)).toThrow(BindingArgumentError);
    expect(() => validateV2Binding({} as never, fixture.corpus, fixture.host)).toThrow(BindingArgumentError);
    expect(() => validateV2Binding(parsed, {} as never, fixture.host)).toThrow(BindingArgumentError);
    expect(() => validateV2Binding(parsed, fixture.corpus, {} as never)).toThrow(BindingArgumentError);
    const revokedCorpus = Proxy.revocable({}, {});
    revokedCorpus.revoke();
    expect(() => validateV2Binding(parsed, revokedCorpus.proxy as never, fixture.host)).toThrow(BindingArgumentError);
    const revokedHost = Proxy.revocable({}, {});
    revokedHost.revoke();
    expect(() => validateV2Binding(parsed, fixture.corpus, revokedHost.proxy as never)).toThrow(BindingArgumentError);
    const hostileHost = new Proxy({}, { getPrototypeOf: () => { throw new Error("hostile proxy trap"); } });
    expect(() => validateV2Binding(parsed, fixture.corpus, hostileHost as never)).toThrow(BindingArgumentError);
    const sparseHost = structuredClone(fixture.host);
    sparseHost.values.Bool = new Array(2);
    sparseHost.values.Bool[1] = "bool";
    expect(() => validateV2Binding(parsed, fixture.corpus, sparseHost)).toThrow(BindingArgumentError);
    let getterCalls = 0;
    const accessorHost = Object.create(null) as Record<string, unknown>;
    Object.defineProperty(accessorHost, "values", { value: fixture.host.values, enumerable: true });
    Object.defineProperty(accessorHost, "exports", { get: () => { getterCalls += 1; return fixture.host.exports; }, enumerable: true });
    Object.defineProperty(accessorHost, "discriminators", { value: fixture.host.discriminators, enumerable: true });
    Object.defineProperty(accessorHost, "immutable", { value: fixture.host.immutable, enumerable: true });
    expect(() => validateV2Binding(parsed, fixture.corpus, accessorHost as never)).toThrow(BindingArgumentError);
    expect(getterCalls).toBe(0);
  });

  it("bounds before allocating and distinguishes oversized input from bad API types", () => {
    const over = new Uint8Array(65_537);
    const reason = (action: () => unknown): unknown => {
      let caught: unknown;
      try { action(); } catch (error) { caught = error; }
      return caught instanceof BindingInvalid ? caught.reason : caught;
    };
    expect(reason(() => parseV2Binding(over))).toBe("too-large");
    const atLimit = new Uint8Array(65_536);
    atLimit.fill(0x20);
    expect(reason(() => parseV2Binding(atLimit))).toBe("syntax");
    expect(reason(() => parseV2Binding(new Uint8Array([0xff])))).toBe("invalid-utf8");
    expect(reason(() => parseV2Binding(new Uint8Array([0xef, 0xbb, 0xbf])))).toBe("bom");
    expect(reason(() => parseV2Binding(new Uint8Array([0x0d])))).toBe("cr");
    expect(reason(() => parseV2Binding(new Uint8Array([0x09])))).toBe("control-character");
    const Original = globalThis.Uint8Array;
    let allocations = 0;
    const counting = new Proxy(Original, {
      construct(target, args, newTarget) {
        allocations += 1;
        return Reflect.construct(target, args, newTarget);
      },
    });
    Object.defineProperty(globalThis, "Uint8Array", { value: counting, configurable: true, writable: true });
    try {
      expect(reason(() => parseV2Binding(over))).toBe("too-large");
      expect(allocations).toBe(0);
    } finally {
      Object.defineProperty(globalThis, "Uint8Array", { value: Original, configurable: true, writable: true });
    }
  });

  it("rejects detached, resizable and shared backings as API misuse", () => {
    const buffer = new ArrayBuffer(1);
    const detached = new Uint8Array(buffer);
    structuredClone(buffer, { transfer: [buffer] });
    expect(() => parseV2Binding(detached)).toThrow(BindingArgumentError);
    const ResizableArrayBuffer = ArrayBuffer as unknown as new (length: number, options: { maxByteLength: number }) => ArrayBuffer;
    const growable = new ResizableArrayBuffer(1, { maxByteLength: 2 });
    expect(() => parseV2Binding(new Uint8Array(growable))).toThrow(BindingArgumentError);
    if (typeof SharedArrayBuffer === "function") {
      const shared = new SharedArrayBuffer(1);
      expect(() => parseV2Binding(new Uint8Array(shared))).toThrow(BindingArgumentError);
    }
  });

  it("keeps TypeTable metadata isolated from caller mutations and runtime casts", () => {
    const raw = {
      Fault: { kind: "error", cases: ["BAD"] },
      Point: { kind: "record", fields: [["x", "U8"], ["y", "U8"]] },
      Shape: { kind: "variant", ctors: [["Circle", ["U8"]], ["Empty", []]] },
    };
    const table = readTypeTable(raw);
    const original = table.records.get("Point");
    expect(original?.map((field) => field.name)).toEqual(["x", "y"]);
    expect(table.variants.get("Shape")?.map((ctor) => ctor.name)).toEqual(["Circle", "Empty"]);
    raw.Point.fields[0]![0] = "changed";
    (raw.Shape.ctors[0]![1] as string[])[0] = "Bool";
    expect(table.records.get("Point")?.[0]?.name).toBe("x");
    expect(table.variants.get("Shape")?.[0]?.payload).toEqual(["U8"]);
    for (const map of [table.errors, table.data, table.records, table.variants]) {
      expect((map as unknown as { set?: unknown }).set).toBeUndefined();
      expect(() => (map as unknown as Map<string, unknown>).set("changed", [])).toThrow();
    }
    expect(Object.isFrozen(original)).toBe(true);
    expect(Object.isFrozen(original?.[0])).toBe(true);
    expect(Object.isFrozen(table.variants.get("Shape")?.[0]?.payload)).toBe(true);
  });

  it("detects CR/BOM stripping on the committed byte vectors", () => {
    for (const [id, sanitizer] of [
      ["v2-binding/cr-in-a-line-ending", (text: string) => text.replaceAll("\r", "")],
      ["v2-binding/bom-at-the-start", (text: string) => text.replace(/^\uFEFF/, "")],
    ] as const) {
      const fixture = byId(id);
      const wrong = direct(fixture, new TextEncoder().encode(sanitizer(Buffer.from(bytes(fixture)).toString("utf8"))));
      expectMatchObject(wrong, { outcome: "accept" });
      expect(jsonEqual(wrong, fixture.expect)).toBe(false);
    }
  });

  it("detects whitespace normalization on all three named committed controls", () => {
    for (const id of ["v2-binding/syntax-double-space", "v2-binding/syntax-leading-space", "v2-binding/syntax-trailing-space"]) {
      const fixture = byId(id);
      const text = Buffer.from(bytes(fixture)).toString("utf8");
      const wrong = direct(fixture, new TextEncoder().encode(text.split("\n").map((line) => line.trim().replace(/ +/g, " ")).join("\n")));
      expectMatchObject(wrong, { outcome: "accept" });
      expect(jsonEqual(wrong, fixture.expect)).toBe(false);
    }
  });

  it("detects omitted op-totality validation by dropping the omitted corpus op", () => {
    const fixture = byId("v2-binding/op-missing-binding-is-total");
    const text = Buffer.from(bytes(fixture)).toString("utf8");
    const bound = new Set(text.split("\n").filter((line) => line.startsWith("op ")).map((line) => line.split(" ")[1] as string));
    const ops = Object.fromEntries(Object.entries(fixture.corpus.ops).filter(([name]) => bound.has(name)));
    const wrong = direct(fixture, bytes(fixture), { ...fixture.corpus, ops });
    expectMatchObject(wrong, { outcome: "accept" });
    expect(jsonEqual(wrong, fixture.expect)).toBe(false);
  });

  it("detects level-gating type directives at the named ir.core record/variant/tuple case", () => {
    const fixture = byId("v2-binding/accept-record-variant-and-tuple");
    const actual = direct(fixture);
    expectMatchObject(actual, { outcome: "accept" });
    const normalized = actual["normalized"] as Record<string, unknown>;
    const wrong = { ...actual, normalized: { ...normalized, types: {} } };
    expect(jsonEqual(wrong, fixture.expect)).toBe(false);
  });

  it("reports a corrupted binding expectation against its committed case ID", () => {
    const dir = tamperedKit("v2-binding", (cases) => {
      const selected = cases.find((item: { id: string }) => item.id === "v2-binding/accept-ct-compare") as { expect: { normalized: { package: string } } };
      selected.expect.normalized.package = "wrong/package";
    });
    const report = runKit(dir, { sequential: false, only: ["v2-binding"] });
    expect(report.categories.find((row) => row.category === "v2-binding")?.failed.map((failure) => failure.id)).toEqual(["v2-binding/accept-ct-compare"]);
  });
});
