/** Complete serialized data controls; no module, host, provider or limit patches. */
import test from "node:test";
import assert from "node:assert/strict";
import {
  admitReadRequirement,
  CapabilityDataError,
  decodeOperationCatalog,
} from "../src/index.js";

const encode = (value: unknown): Uint8Array => new TextEncoder().encode(JSON.stringify(value));
const text = (value: string): Uint8Array => new TextEncoder().encode(value);
const schema = "https://raw.githubusercontent.com/adhithyan15/coding-adventures/main/code/specs/schemas/required_capabilities.schema.json";
function catalog() {
  return { schema: "capability-operations-v1", version: 1, profiles: [{
    id: "single-snapshot-read-v1", category: "fs", action: "read", methods: ["read", "close"],
    target_form: "single-resource-label-v1", semantics: "snapshot-sequential-reservation-v1",
    ceilings: { read_bytes: 65536, reserved_bytes: 8388608, read_attempts: 4096 },
  }] };
}
function manifest() {
  return { version: 1, package: "rust/wasm-leb128-demo", capabilities: [{
    category: "fs", action: "read", target: "input", justification: "Read the one selected input snapshot.",
  }], justification: "A separate consumer reads one immutable input snapshot." };
}
function refuses(fn: () => unknown, code: "input" | "catalog" | "manifest") {
  assert.throws(fn, (error: unknown) => {
    assert.ok(error instanceof CapabilityDataError);
    assert.equal(error.code, code);
    assert.equal(error.message, "capability data is unsupported");
    assert.equal(error.name, "CapabilityDataError");
    return true;
  });
}

test("complete catalog/requirement projections are frozen data with deterministic canonical strings", () => {
  const bytes = encode(catalog());
  const result = decodeOperationCatalog(bytes);
  assert.equal(result.profile, "single-snapshot-read-v1");
  assert.deepEqual(result.methods, ["read", "close"]);
  assert.deepEqual(result.ceilings, { readBytes: 65536, reservedBytes: 8388608, readAttempts: 4096 });
  assert.equal(result.authorization, "not-evaluated");
  assert.equal(result.eligibility, "not-evaluated");
  const value = manifest();
  const required = admitReadRequirement(encode(value), bytes);
  assert.equal(required.packageName, value.package);
  assert.equal(required.resourceLabel, "input");
  assert.equal(required.authorization, "not-evaluated");
  assert.equal(required.eligibility, "not-evaluated");
  assert.equal(required.catalog.canonical, result.canonical);
  assert.ok(required.canonical.endsWith("\n"));
  assert.equal(required.canonical, admitReadRequirement(text(JSON.stringify(value, null, 2)), text(JSON.stringify(catalog(), null, 2))).canonical);
  for (const object of [result, result.methods, result.ceilings, required, required.catalog, required.catalog.ceilings]) {
    assert.ok(Object.isFrozen(object));
    assert.throws(() => { Object.defineProperty(object, "changed", { value: true }); }, TypeError);
  }
  value.capabilities[0].target = "changed";
  bytes.fill(0);
  assert.equal(required.resourceLabel, "input");
  assert.equal(required.catalog.profile, "single-snapshot-read-v1");
  const lowered = catalog();
  lowered.profiles[0].ceilings = { read_bytes: 1, reserved_bytes: 2, read_attempts: 1 };
  assert.deepEqual(decodeOperationCatalog(encode(lowered)).ceilings, { readBytes: 1, reservedBytes: 2, readAttempts: 1 });
});

test("all catalog fields, ordered methods and ceilings fail closed", () => {
  const original = catalog() as unknown as Record<string, unknown>;
  for (const key of Object.keys(original)) {
    const value = { ...original }; delete value[key];
    refuses(() => decodeOperationCatalog(encode(value)), "catalog");
  }
  for (const replacement of [null, [], true, {}, { ...catalog(), extra: true }, { ...catalog(), schema: "other" },
    { ...catalog(), version: 2 }, { ...catalog(), profiles: [] }, { ...catalog(), profiles: [null] },
    { ...catalog(), profiles: [catalog().profiles[0], catalog().profiles[0]] }]) {
    refuses(() => decodeOperationCatalog(encode(replacement)), "catalog");
  }
  const profile = catalog().profiles[0] as unknown as Record<string, unknown>;
  for (const key of Object.keys(profile)) {
    const value = catalog(); const row = { ...profile }; delete row[key];
    (value as unknown as Record<string, unknown>).profiles = [row];
    refuses(() => decodeOperationCatalog(encode(value)), "catalog");
  }
  for (const [key, replacements] of Object.entries({ id: [null, "other"], category: ["net"], action: ["write"],
    target_form: ["arg:input"], semantics: ["caller"], methods: [[], ["close", "read"], ["read"], ["read", "close", "write"], null],
    ceilings: [null, [], {}, { ...profile.ceilings as object, extra: 1 }], extra: [true] })) {
    for (const replacement of replacements) {
      const value = catalog(); (value.profiles[0] as unknown as Record<string, unknown>)[key] = replacement;
      refuses(() => decodeOperationCatalog(encode(value)), "catalog");
    }
  }
  for (const [key, cap] of Object.entries({ read_bytes: 65536, reserved_bytes: 8388608, read_attempts: 4096 })) {
    for (const bad of [null, true, "1", 0, -1, cap + 1]) {
      const value = catalog(); (value.profiles[0].ceilings as unknown as Record<string, unknown>)[key] = bad;
      refuses(() => decodeOperationCatalog(encode(value)), "catalog");
    }
    const value = catalog(); delete (value.profiles[0].ceilings as unknown as Record<string, unknown>)[key];
    refuses(() => decodeOperationCatalog(encode(value)), "catalog");
  }
  const impossible = catalog(); impossible.profiles[0].ceilings.reserved_bytes = 1;
  refuses(() => decodeOperationCatalog(encode(impossible)), "catalog");
});

test("existing schema-v1 subset keeps requirements separate from grants and rejects wider targets/actions", () => {
  const bytes = encode(catalog()); const original = manifest() as unknown as Record<string, unknown>;
  for (const key of Object.keys(original)) {
    const value = { ...original }; delete value[key];
    refuses(() => admitReadRequirement(encode(value), bytes), "manifest");
  }
  for (const replacement of [null, [], true, {}, { ...original, extra: true }, { ...original, version: 2 },
    { ...original, package: "../package" }, { ...original, package: "rust/" + "a".repeat(124) },
    { ...original, justification: "short" }, { ...original, justification: "x".repeat(1025) },
    { ...original, justification: true }, { ...original, capabilities: [] }, { ...original, capabilities: [null] },
    { ...original, capabilities: {} }, { ...original, capabilities: [manifest().capabilities[0], manifest().capabilities[0]] },
    { ...original, $schema: "other" }, { ...original, banned_construct_exceptions: null },
    { ...original, banned_construct_exceptions: ["eval"] }]) {
    refuses(() => admitReadRequirement(encode(replacement), bytes), "manifest");
  }
  const row = manifest().capabilities[0] as unknown as Record<string, unknown>;
  for (const key of Object.keys(row)) {
    const value = { ...row }; delete value[key];
    refuses(() => admitReadRequirement(encode({ ...original, capabilities: [value] }), bytes), "manifest");
  }
  for (const [key, replacements] of Object.entries({ category: ["net", true], action: ["write", "list"],
    target: [null, "", "../input", "/input", "dir/input", "arg:input", "*", "Input", "a".repeat(65)],
    justification: [null, "short", "x".repeat(1025)], extra: [true] })) {
    for (const replacement of replacements) {
      refuses(() => admitReadRequirement(encode({ ...original, capabilities: [{ ...row, [key]: replacement }] }), bytes), "manifest");
    }
  }
  const positive = { ...manifest(), $schema: schema, banned_construct_exceptions: [], justification: "λ".repeat(1024) };
  assert.equal(admitReadRequirement(encode(positive), bytes).resourceLabel, "input");
  positive.justification = "😀".repeat(1024);
  assert.equal(admitReadRequirement(encode(positive), bytes).resourceLabel, "input");
  const escaped = manifest(); escaped.justification = 'valid "\\/\b\f\n\r\t Unicode 😀 λ';
  assert.equal(admitReadRequirement(encode(escaped), bytes).packageName, escaped.package);
  const reordered = text(JSON.stringify(manifest()).replace('"version":1', '"version": 1\r\n\t'));
  assert.equal(admitReadRequirement(reordered, bytes).resourceLabel, "input");
});

test("raw JSON grammar, duplicate normalization, numbers and Unicode refuse through complete byte APIs", () => {
  const valid = JSON.stringify(catalog());
  const bad = ["", " ", "{", "[", "[1,]", '{"a" 1}', '{"a":1,}', '{1:1}', '{"a":1 "b":2}',
    "[1 2]", "[1", '{"a":1', "tru", "fals", "nul", "+1", "01", "-", "-0", "1.0", "1e1", "NaN", "Infinity",
    "9007199254740993", "9".repeat(18), '"unterminated', '"\\x"', '"\\uqqqq"', '"\\u123"',
    '"a\n"', '"\\ud800"', '"\\udc00"', valid + "true", '\ufeff' + valid,
    valid.replace('"version":1', '"version":1,"version":1'),
    valid.replace('"version":1', '"version":1,"\\u0076ersion":1')];
  for (const raw of bad) {
    refuses(() => decodeOperationCatalog(text(raw)), "input");
    refuses(() => admitReadRequirement(text(raw), encode(catalog())), "input");
  }
  refuses(() => decodeOperationCatalog(Uint8Array.of(0xff)), "input");
  refuses(() => decodeOperationCatalog(Uint8Array.of(0xc0, 0x80)), "input");
  refuses(() => decodeOperationCatalog(text(valid.replace('"version":1', '"__proto__":{"polluted":true},"version":1'))), "catalog");
  assert.equal(Object.hasOwn(Object.prototype, "polluted"), false);
  refuses(() => admitReadRequirement(encode(manifest()), text("[")), "input");
});

test("actual byte/container/node boundaries distinguish valid transport from supported catalog shape", () => {
  const raw = JSON.stringify(catalog());
  assert.equal(decodeOperationCatalog(text(raw + " ".repeat(16384 - text(raw).length))).profile, "single-snapshot-read-v1");
  refuses(() => decodeOperationCatalog(text(raw + " ".repeat(16385 - text(raw).length))), "input");
  refuses(() => decodeOperationCatalog(text("[".repeat(8) + "0" + "]".repeat(8))), "catalog");
  refuses(() => decodeOperationCatalog(text("[".repeat(9) + "0" + "]".repeat(9))), "input");
  refuses(() => decodeOperationCatalog(text("[" + Array(1023).fill("null").join(",") + "]")), "catalog");
  refuses(() => decodeOperationCatalog(text("[" + Array(1024).fill("null").join(",") + "]")), "input");
  const manyKeys = Object.fromEntries(Array.from({ length: 512 }, (_, i) => ["k" + i, 0]));
  refuses(() => decodeOperationCatalog(encode(manyKeys)), "input");
});

test("native byte branding and copy do not invoke caller properties or iterators", () => {
  const bytes = encode(catalog());
  const trap = () => { throw new Error("caller callback executed"); };
  Object.defineProperties(bytes, { length: { get: trap }, byteLength: { get: trap }, buffer: { get: trap },
    [Symbol.iterator]: { value: trap }, [Symbol.toStringTag]: { get: trap } });
  assert.equal(decodeOperationCatalog(bytes).profile, "single-snapshot-read-v1");
  class Subclass extends Uint8Array {}
  for (const value of [null, undefined, [], {}, "text", new DataView(new ArrayBuffer(8)),
    new Subclass(encode(catalog())), new Uint8Array(new SharedArrayBuffer(8)), new Proxy(bytes, { get: trap })]) {
    refuses(() => decodeOperationCatalog(value as Uint8Array), "input");
  }
  const detached = encode(catalog()); structuredClone(detached.buffer, { transfer: [detached.buffer as ArrayBuffer] });
  refuses(() => decodeOperationCatalog(detached), "input");
  const shared = new SharedArrayBuffer(encode(catalog()).length);
  const sharedView = new Uint8Array(shared); sharedView.set(encode(catalog()));
  Object.setPrototypeOf(shared, ArrayBuffer.prototype); // only this test-owned buffer
  refuses(() => decodeOperationCatalog(sharedView), "input");
  const original = encode(catalog());
  const otherViews = [new Uint16Array(original), new Int16Array(original), new Int8Array(original),
    new Uint8ClampedArray(original), new Float32Array(original),
    new BigInt64Array(Array.from(original, value => BigInt(value))),
    new BigUint64Array(Array.from(original, value => BigInt(value))), new DataView(original.buffer)];
  for (const view of otherViews) {
    Object.setPrototypeOf(view, Uint8Array.prototype); // only this test-owned view
    refuses(() => Reflect.apply(decodeOperationCatalog, null, [view]), "input");
  }
  refuses(() => Reflect.apply(decodeOperationCatalog, null, [encode(catalog()), trap]), "input");
  refuses(() => Reflect.apply(admitReadRequirement, null, [encode(manifest()), encode(catalog()), trap]), "input");
  assert.ok(Object.isFrozen(decodeOperationCatalog));
  assert.ok(Object.isFrozen(admitReadRequirement));
  assert.ok(Object.isFrozen(CapabilityDataError));
  assert.ok(Object.isFrozen(CapabilityDataError.prototype));
});
