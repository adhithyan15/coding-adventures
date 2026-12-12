/**
 * The S7b binding parser is checked against the committed language-neutral
 * table, plus bounded wrong-parser controls that name the vectors they break.
 */
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { BindingArgumentError, BindingInvalid, REASONS, parseV2Binding, readV2BindingHost, validateV2Binding } from "../../src/v2/binding.ts";
import { jsonEqual, KNOWN_CATEGORIES, runCase, runKit } from "../../src/v2/kit.ts";
import { readTypeTable } from "../../src/v2/types.ts";
import { KIT_DIR, expectMatchObject, tamperedKit } from "./support.ts";

type FixtureCase = {
  id: string;
  requires: string[];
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

function direct(fixture: FixtureCase, data: Uint8Array = bytes(fixture), corpus = fixture.corpus, host = fixture.host): Record<string, unknown> {
  try {
    return { outcome: "accept", normalized: validateV2Binding(parseV2Binding(data), corpus, host) };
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
    const injected = new BindingArgumentError();
    injected.message = "caller controlled text";
    const hostileArgumentHost = new Proxy({}, { getPrototypeOf: () => { throw injected; } });
    expect(() => validateV2Binding(parsed, fixture.corpus, hostileArgumentHost as never)).toThrow("invalid binding parser or validation argument");
    const sparseHost = structuredClone(fixture.host);
    sparseHost.values.Bool = new Array(2);
    sparseHost.values.Bool[1] = "bool";
    expect(() => validateV2Binding(parsed, fixture.corpus, sparseHost)).toThrow(BindingArgumentError);
    const hugeSparseHost = structuredClone(fixture.host);
    hugeSparseHost.values.Bool = new Array(65_537);
    expect(() => validateV2Binding(parsed, fixture.corpus, hugeSparseHost)).toThrow(BindingArgumentError);
    const longKeyHost = { ...fixture.host, ["k".repeat(1_048_577)]: true };
    expect(() => validateV2Binding(parsed, fixture.corpus, longKeyHost as never)).toThrow(BindingArgumentError);
    let getterCalls = 0;
    const accessorHost = Object.create(null) as Record<string, unknown>;
    Object.defineProperty(accessorHost, "values", { value: fixture.host.values, enumerable: true });
    Object.defineProperty(accessorHost, "exports", { get: () => { getterCalls += 1; return fixture.host.exports; }, enumerable: true });
    Object.defineProperty(accessorHost, "discriminators", { value: fixture.host.discriminators, enumerable: true });
    Object.defineProperty(accessorHost, "immutable", { value: fixture.host.immutable, enumerable: true });
    expect(() => validateV2Binding(parsed, fixture.corpus, accessorHost as never)).toThrow(BindingArgumentError);
    expect(getterCalls).toBe(0);
  });

  it("turns an unknown host value into the same closed immutable projection used by validation", () => {
    const fixture = byId("v2-binding/accept-ct-compare");
    const untrusted = JSON.parse(JSON.stringify(fixture.host)) as Record<string, unknown>;
    const host = readV2BindingHost(untrusted);
    expect(host).toEqual(fixture.host);
    expect(Object.isFrozen(host)).toBe(true);
    expect(Object.isFrozen(host.values)).toBe(true);
    expect(Object.isFrozen(host.values["Bool"])).toBe(true);
    ((untrusted["values"] as Record<string, string[]>)["Bool"] as string[]).push("changed-after-normalization");
    expect(host.values["Bool"]).not.toContain("changed-after-normalization");
    expect(() => readV2BindingHost({ ...fixture.host, unexpected: true })).toThrow(BindingArgumentError);
  });

  it("reports malformed kit contexts as harness errors before classifying bad binding bytes", () => {
    const fixture = byId("v2-binding/accept-ct-compare");
    expect(runCase("v2-binding", { binding_hex: "ff", corpus: fixture.corpus, host: fixture.host })).toEqual({ outcome: "reject", error: "BindingInvalid", reason: "invalid-utf8" });
    expect(() => runCase("v2-binding", { binding_hex: "ff", corpus: null, host: fixture.host } as never)).toThrow(BindingArgumentError);
    expect(() => runCase("v2-binding", { binding_hex: "ff", corpus: fixture.corpus, host: null } as never)).toThrow(BindingArgumentError);
    const unknownType = { types: {}, ops: { op: { params: [], ret: "Missing" } } };
    expect(() => runCase("v2-binding", { binding_hex: "ff", corpus: unknownType, host: fixture.host })).toThrow(BindingArgumentError);
    const unknownParameter = { types: {}, ops: { op: { params: [["value", "Missing"]], ret: "Bool" } } };
    expect(() => runCase("v2-binding", { binding_hex: "ff", corpus: unknownParameter, host: fixture.host })).toThrow(BindingArgumentError);
    const unknownError = { types: {}, ops: { op: { params: [], ret: "Result<Bool,MissingError>" } } };
    expect(() => runCase("v2-binding", { binding_hex: "ff", corpus: unknownError, host: fixture.host })).toThrow(BindingArgumentError);

    const opBinding = [
      "lane python", "package python/ct-compare", "module ct_compare", "import coding_adventures_ct_compare",
      "source src/coding_adventures_ct_compare", "seed 1", "depth full", "levels ir.core",
      "values Bool=bool Bytes=bytes", "op op export=ct_eq args=bytes,bytes ret=bool inout=left:mutable",
    ].join("\n");
    const validHex = Buffer.from(opBinding, "utf8").toString("hex");
    const inoutCorpus = (inout: string[], fresh?: boolean) => ({
      types: {},
      ops: { op: { params: [["left", "Bytes"], ["right", "Bytes"]], ret: "Bool", inout, ...(fresh === undefined ? {} : { fresh }) } },
    });
    expectMatchObject(runCase("v2-binding", { binding_hex: validHex, corpus: inoutCorpus(["left"]), host: fixture.host }), { outcome: "accept" });
    for (const malformed of [inoutCorpus(["missing"]), inoutCorpus(["left", "left"]), inoutCorpus(["right", "left"]), inoutCorpus(["left"], true)]) {
      for (const binding_hex of [validHex, "ff"]) {
        expect(() => runCase("v2-binding", { binding_hex, corpus: malformed, host: fixture.host })).toThrow(BindingArgumentError);
      }
    }
    // A fresh marker by itself is valid corpus metadata; it is only incompatible
    // with a nonempty inout parameter list.
    expect(runCase("v2-binding", { binding_hex: "ff", corpus: inoutCorpus([], true), host: fixture.host })).toEqual({ outcome: "reject", error: "BindingInvalid", reason: "invalid-utf8" });
  });

  it("reports locally decidable R79 bad values in the line phase before missing directives", () => {
    const fixture = byId("v2-binding/accept-ct-compare");
    for (const line of ["lane BAD", "package .hidden", "module 12!", "source ../x", "seed neg", "depth INVALID", "levels ir.core,ir.core"]) {
      const outcome = runCase("v2-binding", { binding_hex: Buffer.from(line, "utf8").toString("hex"), corpus: fixture.corpus, host: fixture.host });
      expectMatchObject(outcome, { outcome: "reject", error: "BindingInvalid", reason: "bad-value" });
    }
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

  it("treats an immutable named record by its host type, not by its field representations", () => {
    const fixture = byId("v2-binding/accept-fresh-immutable-on-a-record-of-an-immutable-host");
    const host = structuredClone(fixture.host);
    host.immutable = host.immutable.filter((name) => name !== "int");
    const actual = direct(fixture, bytes(fixture), fixture.corpus, host);
    expect(jsonEqual(actual, fixture.expect)).toBe(true);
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
    expect(fixture.requires).toEqual(["ir.core"]);
    const text = Buffer.from(bytes(fixture)).toString("utf8");
    const actual = direct(fixture);
    expect(jsonEqual(actual, fixture.expect)).toBe(true);
    const malformed = text.replace("type Point host=Point fields=x,y", "type Point host=Point unknown=x");
    const correct = direct(fixture, new TextEncoder().encode(malformed));
    expectMatchObject(correct, { outcome: "reject", error: "BindingInvalid", reason: "type-shape" });
    const malformedBytes = new TextEncoder().encode(malformed);
    expect(() => parseV2Binding(malformedBytes)).toThrow("BindingInvalid: type-shape");
    // Deliberately faulty line-phase checker: it gates every `type` line on
    // evaluator levels. With only ir.core, it skips the malformed option key;
    // without that filter, the same bytes must fail in the production parser.
    const gatedText = malformed.split("\n").filter((line) => !(line.startsWith("type ") && !fixture.requires.includes("ir.data"))).join("\n");
    expect(() => parseV2Binding(new TextEncoder().encode(gatedText))).not.toThrow();

    // Applying the same mistaken gate to the whole original binding changes
    // the full validator result from the committed accept to missing type data.
    const fullyGatedText = text.split("\n").filter((line) => !(line.startsWith("type ") && !fixture.requires.includes("ir.data"))).join("\n");
    expectMatchObject(direct(fixture, new TextEncoder().encode(fullyGatedText)), { outcome: "reject", error: "BindingInvalid", reason: "type-missing" });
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
