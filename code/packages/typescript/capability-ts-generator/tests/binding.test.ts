/** Binding metadata is DATA; controls never issue a handle or patch a host. */
import test from "node:test";
import assert from "node:assert/strict";
import { admitReadRequirement, admitSnapshotReadBinding, CapabilityDataError } from "../src/index.js";
import { parseBindingBytes } from "../src/json.js";

const text = (value: string): Uint8Array => new TextEncoder().encode(value);
const encode = (value: unknown): Uint8Array => text(JSON.stringify(value));
function catalog() {
  return { schema: "capability-operations-v1", version: 1, profiles: [{
    id: "single-snapshot-read-v1", category: "fs", action: "read", methods: ["read", "close"],
    target_form: "single-resource-label-v1", semantics: "snapshot-sequential-reservation-v1",
    ceilings: { read_bytes: 65536, reserved_bytes: 8388608, read_attempts: 4096 },
  }] };
}
function manifest() {
  return { version: 1, package: "rust/wasm-leb128-demo", capabilities: [{
    category: "fs", action: "read", target: "input", justification: "Read only the selected input snapshot.",
  }], justification: "An explicit boundary selects one immutable snapshot." };
}
function binding() {
  return { schema: "snapshot-read-binding-v1", version: 1, profile: "single-snapshot-read-v1",
    category: "fs", actions: ["read"], resource: "input",
    limits: { read_bytes: 65536, reserved_bytes: 8388608, read_attempts: 4096 } };
}
function admit(value: unknown = binding()) {
  return admitSnapshotReadBinding(encode(manifest()), encode(catalog()), encode(value));
}
function refuses(fn: () => unknown, code: "input" | "catalog" | "manifest" | "binding") {
  assert.throws(fn, (error: unknown) => {
    assert.ok(error instanceof CapabilityDataError);
    assert.equal(error.code, code);
    assert.equal(error.message, "capability data is unsupported");
    assert.equal(error.name, "CapabilityDataError");
    return true;
  });
}

test("binding DATA normalizes exact fields and freezes owned unevaluated metadata", () => {
  const m = encode(manifest()), c = encode(catalog()), b = encode(binding());
  const value = admitSnapshotReadBinding(m, c, b);
  assert.deepEqual(Object.keys(value).sort(), ["authorization", "bindingFormat", "canonicalBinding",
    "canonicalCatalog", "canonicalManifest", "eligibility", "kind", "limits", "resourceLabel"].sort());
  assert.equal(value.kind, "binding-data");
  assert.equal(value.bindingFormat, "snapshot-read-binding-v1");
  assert.equal(value.authorization, "not-evaluated");
  assert.equal(value.eligibility, "not-evaluated");
  assert.equal(value.resourceLabel, "input");
  assert.equal(value.canonicalBinding, JSON.stringify(binding()) + "\n");
  const required = admitReadRequirement(m, c);
  assert.equal(value.canonicalManifest, required.canonical);
  assert.equal(value.canonicalCatalog, required.catalog.canonical);
  assert.deepEqual(value.limits, { readBytes: 65536, reservedBytes: 8388608, readAttempts: 4096 });
  const reversed = Object.fromEntries(Object.entries(binding()).reverse());
  assert.equal(admit(reversed).canonicalBinding, value.canonicalBinding);
  const escaped = JSON.stringify(binding()).replace('"input"', '"\\u0069nput"');
  assert.equal(admitSnapshotReadBinding(m, c, text(escaped)).canonicalBinding, value.canonicalBinding);
  for (const object of [value, value.limits]) {
    assert.ok(Object.isFrozen(object));
    assert.throws(() => Object.defineProperty(object, "changed", { value: true }), TypeError);
  }
  m.fill(0); c.fill(0); b.fill(0);
  assert.equal(value.resourceLabel, "input");
  assert.equal(value.canonicalBinding, JSON.stringify(binding()) + "\n");
});

test("every binding field is required and unsupported broader shapes refuse", () => {
  const original: Record<string, unknown> = binding();
  for (const key of Object.keys(original)) {
    const value = { ...original }; delete value[key];
    refuses(() => admit(value), "binding");
  }
  for (const value of [null, [], true, 1, "input", {}, { ...binding(), extra: true },
    { ...binding(), schema: "other" }, { ...binding(), version: 2 },
    { ...binding(), profile: "directory-read-v1" }, { ...binding(), category: "net" },
    { ...binding(), actions: [] }, { ...binding(), actions: ["read", "write"] },
    { ...binding(), actions: ["read", "close"] }, { ...binding(), actions: "read" },
    { ...binding(), actions: ["write"] }, { ...binding(), actions: [null] },
    { ...binding(), actions: ["read", "read"] }, { ...binding(), resource: "sibling" },
    { ...binding(), resource: "../input" }, { ...binding(), resource: "*" },
    { ...binding(), resource: "arg:input" }, { ...binding(), resource: null },
    { ...binding(), origin: "host" }, { ...binding(), parent: {} },
    { ...binding(), limits: null }, { ...binding(), limits: [] },
    { ...binding(), limits: { ...binding().limits, extra: 1 } }]) {
    refuses(() => admit(value), "binding");
  }
  for (const key of Object.keys(binding().limits)) {
    const limits: Record<string, unknown> = { ...binding().limits }; delete limits[key];
    refuses(() => admit({ ...binding(), limits }), "binding");
  }
});

test("all three limits follow actual and lowered catalog ceilings without authority", () => {
  const caps = { read_bytes: 65536, reserved_bytes: 8388608, read_attempts: 4096 };
  for (const key of Object.keys(caps) as (keyof typeof caps)[]) {
    for (const invalid of [0, -1, null, false, "1", caps[key] + 1, Number.MAX_SAFE_INTEGER]) {
      refuses(() => admit({ ...binding(), limits: { ...caps, [key]: invalid } }), "binding");
    }
  }
  refuses(() => admit({ ...binding(), limits: { read_bytes: 2, reserved_bytes: 1, read_attempts: 1 } }), "binding");
  const low = catalog();
  low.profiles[0].ceilings = { read_bytes: 1, reserved_bytes: 2, read_attempts: 1 };
  const lower = { ...binding(), limits: { ...low.profiles[0].ceilings } };
  const result = admitSnapshotReadBinding(encode(manifest()), encode(low), encode(lower));
  assert.deepEqual(result.limits, { readBytes: 1, reservedBytes: 2, readAttempts: 1 });
  for (const key of Object.keys(lower.limits) as (keyof typeof lower.limits)[]) {
    const changed = { ...lower, limits: { ...lower.limits, [key]: lower.limits[key] + 1 } };
    refuses(() => admitSnapshotReadBinding(encode(manifest()), encode(low), encode(changed)), "binding");
  }
  const m = manifest(); m.capabilities[0].target = "other";
  refuses(() => admitSnapshotReadBinding(encode(m), encode(catalog()), encode(binding())), "binding");
});

test("raw syntax, encoding, duplicate and integer failures retain fixed input diagnostics", () => {
  const raw = JSON.stringify(binding());
  const documents = ["", "\ufeff" + raw, raw + "x", raw.slice(0, -1) + ",}",
    raw.replace('"version":1', '"version":1,"version":1'),
    raw.replace('"version":1', '"version":1,"\\u0076ersion":1'),
    raw.replace('"version":1', '"version":-0'), raw.replace('"version":1', '"version":1.0'),
    raw.replace('"version":1', '"version":1e0'), raw.replace('"version":1', '"version":9007199254740992'),
    raw.replace('"input"', '"\\ud800"'), raw.replace('"input"', '"\\q"'),
    raw.replace('"input"', '"in\u0000put"'), raw.replace('"input"', '"\\u00xx"')];
  for (const value of documents) {
    refuses(() => admitSnapshotReadBinding(encode(manifest()), encode(catalog()), text(value)), "input");
  }
  refuses(() => admitSnapshotReadBinding(encode(manifest()), encode(catalog()), new Uint8Array([0xff])), "input");
});

test("real binding byte and shared-parser node/depth boundaries are enforced before additions", () => {
  const raw = JSON.stringify(binding());
  const padded = raw + " ".repeat(4096 - text(raw).length);
  assert.equal(admitSnapshotReadBinding(encode(manifest()), encode(catalog()), text(padded)).resourceLabel, "input");
  refuses(() => admitSnapshotReadBinding(encode(manifest()), encode(catalog()), text(padded + " ")), "input");
  // These are complete valid JSON syntax controls, not valid maximum-schema grants.
  assert.deepEqual(parseBindingBytes(text("[" + "null,".repeat(254) + "null]")), Array(255).fill(null));
  refuses(() => parseBindingBytes(text("[" + "null,".repeat(255) + "null]")), "input");
  assert.ok(Array.isArray(parseBindingBytes(text("[".repeat(8) + "0" + "]".repeat(8)))));
  refuses(() => parseBindingBytes(text("[".repeat(9) + "0" + "]".repeat(9))), "input");
});

test("binding byte roles use native slots and reject proxies and disguised non-byte views", () => {
  const raw = encode(binding());
  const decorated = new Uint8Array(raw);
  let callbacks = 0;
  for (const key of ["length", "buffer", Symbol.iterator, Symbol.toStringTag]) {
    Object.defineProperty(decorated, key, { get() { callbacks++; throw new Error("caller property"); } });
  }
  assert.equal(admitSnapshotReadBinding(encode(manifest()), encode(catalog()), decorated).resourceLabel, "input");
  assert.equal(callbacks, 0);
  const proxy = new Proxy(raw, { getPrototypeOf() { callbacks++; throw new Error("proxy trap"); } });
  refuses(() => admitSnapshotReadBinding(encode(manifest()), encode(catalog()), proxy), "input");
  assert.equal(callbacks, 0);
  for (const view of [new Uint16Array(8), new Float64Array(8), new BigInt64Array(8), new DataView(new ArrayBuffer(8))]) {
    Object.setPrototypeOf(view, Uint8Array.prototype);
    refuses(() => Reflect.apply(admitSnapshotReadBinding, undefined, [encode(manifest()), encode(catalog()), view]), "input");
  }
  const shared = new Uint8Array(new SharedArrayBuffer(raw.length)); shared.set(raw);
  refuses(() => admitSnapshotReadBinding(encode(manifest()), encode(catalog()), shared), "input");
  const detached = new Uint8Array(raw);
  structuredClone(detached.buffer, { transfer: [detached.buffer] });
  refuses(() => admitSnapshotReadBinding(encode(manifest()), encode(catalog()), detached), "input");
});

test("fixed arity and catalog-before-manifest-before-binding precedence remain explicit", () => {
  for (const args of [[], [encode(manifest())], [encode(manifest()), encode(catalog())],
    [encode(manifest()), encode(catalog()), encode(binding()), true]]) {
    refuses(() => Reflect.apply(admitSnapshotReadBinding, undefined, args), "input");
  }
  const badCatalog = { ...catalog(), version: 2 };
  const badManifest = { ...manifest(), version: 2 };
  refuses(() => admitSnapshotReadBinding(encode(badManifest), encode(badCatalog), text("bad")), "catalog");
  refuses(() => admitSnapshotReadBinding(encode(badManifest), encode(catalog()), text("bad")), "manifest");
  refuses(() => admitSnapshotReadBinding(encode(manifest()), encode(catalog()), text("bad")), "input");
});
