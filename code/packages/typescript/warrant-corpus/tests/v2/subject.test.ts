/**
 * The subject adapter is called only through its public wrapper. The fixture
 * supplies real corpus metadata; deterministic test exports and export-side
 * counters act as independent observers of actual function entry.
 */
import assert from "node:assert/strict";
import { cpSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import test from "node:test";
import { runInNewContext } from "node:vm";
import { REPO_ROOT } from "../helpers.ts";
import { BindingArgumentError, parseV2Binding } from "../../src/v2/binding.ts";
import { bindingSnapshotForSubject, loadV2Corpus, type V2Corpus } from "../../src/v2/corpus.ts";
import { KitError } from "../../src/v2/errors.ts";
import { makeV2Subject, type V2Subject } from "../../src/v2/subject.ts";
import { U64_MAX, type Value } from "../../src/v2/values.ts";
import type { V2BindingHost } from "../../src/v2/binding.ts";
import { tempDir } from "./support.ts";

const CORPUS_DIR = join(REPO_ROOT, "code", "specs", "fixtures", "ct-compare-warrant-v2");
const BINDING_FILE = join(REPO_ROOT, "code", "packages", "typescript", "ct-compare", "evidence.bindings");
const BASE_BINDING = readFileSync(BINDING_FILE, "utf8").trimEnd();
const INTEGER_TYPES = ["U8", "U16", "U32", "U64", "I8", "I16", "I32", "I64", "Nat"] as const;
const HOST: V2BindingHost = {
  values: {
    Bool: ["boolean"], U8: ["number"], U16: ["number"], U32: ["number"], U64: ["bigint"],
    I8: ["number"], I16: ["number"], I32: ["number"], I64: ["bigint"], Nat: ["bigint"],
    Bytes: ["Uint8Array"], List: ["unknown[]"], Option: ["unknown"], Tuple: ["unknown[]"],
  },
  exports: ["ctEq", "ctEqFixed", "ctEqU64", "ctSelectBytes"],
  discriminators: ["RangeError"],
  immutable: [],
};

function addDirectives(text: string, values: string[], extraOps: string[] = []): Uint8Array {
  const lines = text.split("\n");
  const valueAt = lines.findIndex((line) => line.startsWith("values "));
  assert.notEqual(valueAt, -1);
  const existing = lines[valueAt]!.slice("values ".length).split(" ");
  const names = new Set(existing.map((item) => item.slice(0, item.indexOf("="))));
  lines[valueAt] = `values ${[...existing, ...values.filter((item) => !names.has(item.slice(0, item.indexOf("="))))].join(" ")}`;
  lines.push("depth full", "levels ir.core", ...extraOps);
  return new TextEncoder().encode(lines.join("\n"));
}

function loadedCorpus(extraOps: Array<{ name: string; type: string; ret?: string; exportName?: string; metadata?: Record<string, unknown>; inout?: string }>): { corpus: V2Corpus; binding: Uint8Array; host: V2BindingHost; exports: Map<string, unknown> } {
  const dir = tempDir("warrant-v2-subject-");
  cpSync(CORPUS_DIR, dir, { recursive: true });
  const corpusPath = join(dir, "corpus.json");
  const raw = JSON.parse(readFileSync(corpusPath, "utf8")) as { ops: Record<string, Record<string, unknown>> };
  const directives: string[] = [];
  const values: string[] = [];
  const hosts = { ...HOST, values: { ...HOST.values }, exports: [...HOST.exports] };
  const functions = new Map<string, unknown>([
    ["ctEq", (left: Uint8Array, right: Uint8Array) => left.length === right.length && left.every((byte, index) => byte === right[index])],
    ["ctEqFixed", (left: Uint8Array, right: Uint8Array) => left.length === right.length && left.every((byte, index) => byte === right[index])],
    ["ctEqU64", (left: bigint, right: bigint) => left === right],
    ["ctSelectBytes", (left: Uint8Array, right: Uint8Array, choice: boolean) => choice ? left : right],
  ]);
  const missingValueNames = new Set<string>();
  for (const item of extraOps) {
    const exportName = item.exportName ?? `return_${item.name}`;
    const ret = item.ret ?? item.type;
    const params = item.type === "Bytes" && ret === "U16" ? [["bytes", "Bytes"]] : [["value", item.type]];
    raw.ops[item.name] = { params, ret, requires: ["ir.core"], ...(item.inout === undefined ? {} : { inout: ["value"] }), ...item.metadata };
    directives.push(`op ${item.name} export=${exportName}${item.inout === undefined ? "" : " inout=value:cell"}`);
    hosts.exports.push(exportName);
    for (const valueName of new Set([item.type, ret])) {
      if (!missingValueNames.has(valueName)) {
        const representation = valueName === "Bool" ? "boolean" : valueName === "Bytes" ? "Uint8Array"
          : valueName === "Nat" || valueName === "U64" || valueName === "I64" ? "bigint"
          : "number";
        values.push(`${valueName}=${representation}`);
        missingValueNames.add(valueName);
      }
    }
    functions.set(exportName, (...args: unknown[]) => args[0]);
  }
  writeFileSync(corpusPath, `${JSON.stringify(raw)}\n`);
  const binding = addDirectives(BASE_BINDING, values, directives);
  return {
    corpus: loadV2Corpus(dir),
    binding,
    host: hosts,
    exports: functions,
  };
}

function base(): ReturnType<typeof loadedCorpus> {
  const corpus = loadV2Corpus(CORPUS_DIR);
  const exports = new Map<string, unknown>();
  exports.set("ctEq", (left: Uint8Array, right: Uint8Array) => left.length === right.length && left.every((byte, index) => byte === right[index]));
  exports.set("ctEqFixed", (left: Uint8Array, right: Uint8Array) => left.length === right.length && left.every((byte, index) => byte === right[index]));
  exports.set("ctEqU64", (left: bigint, right: bigint) => left === right);
  exports.set("ctSelectBytes", (left: Uint8Array, right: Uint8Array, choice: boolean) => choice ? left : right);
  return { corpus, binding: addDirectives(BASE_BINDING, []), host: HOST, exports };
}

async function isolatedSubject(mutant: "no-copy" | "skip-call" | "coerce-bool"): Promise<{ make: (hostFn: (...args: unknown[]) => unknown) => { subject: V2Subject; observed: () => number } }> {
  const isolated = tempDir("warrant-v2-subject-mutant-");
  const sourceRoot = join(REPO_ROOT, "code", "packages", "typescript", "warrant-corpus", "src");
  cpSync(sourceRoot, join(isolated, "src"), { recursive: true });
  writeFileSync(join(isolated, "package.json"), '{"type":"module"}\n');
  const subjectPath = join(isolated, "src", "v2", "subject.ts");
  let source = readFileSync(subjectPath, "utf8");
  if (mutant === "no-copy") {
    const correct = "for (let index = 0; index < length; index += 1) copy[index] = view[index] as number;\n  return copy;";
    assert.ok(source.includes(correct));
    source = source.replace(correct, "return input as Uint8Array;");
  } else if (mutant === "skip-call") {
    const correct = "try { result = REFLECT_APPLY(op.fn, undefined, converted); }";
    assert.ok(source.includes(correct));
    source = source.replace(correct, "try { result = true; }");
  } else {
    const correct = 'if (typeof value === "boolean") return value;';
    assert.ok(source.includes(correct));
    source = source.replace(correct, "return Boolean(value);");
  }
  writeFileSync(subjectPath, source);
  const subjectUrl = pathToFileURL(subjectPath).href;
  const bindingUrl = pathToFileURL(join(isolated, "src", "v2", "binding.ts")).href;
  const corpusUrl = pathToFileURL(join(isolated, "src", "v2", "corpus.ts")).href;
  const [subjectModule, bindingModule, corpusModule] = await Promise.all([import(subjectUrl), import(bindingUrl), import(corpusUrl)]) as [
    typeof import("../../src/v2/subject.ts"),
    typeof import("../../src/v2/binding.ts"),
    typeof import("../../src/v2/corpus.ts"),
  ];
  let observed = 0;
  return {
    make(hostFn) {
      const corpus = corpusModule.loadV2Corpus(CORPUS_DIR);
      const binding = bindingModule.parseV2Binding(addDirectives(BASE_BINDING, []));
      const functions = new Map<string, unknown>([
        ["ctEq", (...args: unknown[]) => { observed += 1; return hostFn(...args); }],
        ["ctEqFixed", () => true], ["ctEqU64", () => true], ["ctSelectBytes", () => new Uint8Array()],
      ]);
      return { subject: subjectModule.makeV2Subject(binding, corpus, HOST, functions), observed: () => observed };
    },
  };
}

function errorCode(action: () => unknown): string {
  try { action(); } catch (error) { return (error as { code?: string }).code ?? (error as Error).name; }
  throw new Error("expected the operation to throw");
}

test("subject adapter calls only the normalized export and counts actual invocation", () => {
  const fixture = base();
  let observedCalls = 0;
  let observedReceiver: unknown = "unset";
  const log: unknown[][] = [];
  const overriddenMap = new Map(fixture.exports);
  Object.defineProperty(overriddenMap, "get", { value: () => undefined });
  assert.equal(errorCode(() => makeV2Subject(parseV2Binding(fixture.binding), fixture.corpus, fixture.host, overriddenMap)), "BindingArgumentError");
  const exports = new Map(fixture.exports);
  exports.set("ctEq", function (this: unknown, ...args: unknown[]) {
    observedCalls += 1;
    observedReceiver = this;
    log.push(args);
    const left = args[0] as Uint8Array;
    const right = args[1] as Uint8Array;
    return left.length === right.length && left.every((byte, index) => byte === right[index]);
  });
  exports.set("eq", () => false); // A wrong key is deliberately present.
  const subject = makeV2Subject(parseV2Binding(fixture.binding), fixture.corpus, fixture.host, exports);
  const left = Uint8Array.of(1, 2, 3);
  const right = Uint8Array.of(1, 2, 3);
  assert.equal(subject.callsTo("eq"), 0);
  assert.equal(subject.call("eq", [left, right]), true);
  assert.equal(subject.callsTo("eq"), 1);
  assert.equal(observedCalls, 1);
  assert.equal(observedReceiver, undefined);
  assert.equal(log.length, 1);
  assert.notEqual(log[0]![0], left);
  exports.set("ctEq", () => false);
  assert.equal(subject.call("eq", [left, right]), true); // Map mutation does not replace the captured function.
  assert.equal(subject.callsTo("eq"), 2);
  assert.equal(observedCalls, 2);
  assert.throws(() => subject.call("missing", []), BindingArgumentError);
  assert.throws(() => subject.callsTo("missing"), BindingArgumentError);

  const overriddenText = new TextDecoder().decode(fixture.binding)
    .replace("op eq export=ctEq", "op eq export=ctEq args=Uint8Array,Uint8Array ret=boolean");
  exports.set("ctEq", () => true);
  const overridden = makeV2Subject(parseV2Binding(new TextEncoder().encode(overriddenText)), fixture.corpus, fixture.host, exports);
  assert.equal(overridden.call("eq", [left, right]), true);
  assert.equal(overridden.callsTo("eq"), 1);
  assert.equal(errorCode(() => makeV2Subject(parseV2Binding(fixture.binding), fixture.corpus, fixture.host, {} as never)), "BindingArgumentError");
});

test("a test-local inverted subject disagrees with the independently pinned equality", () => {
  const fixture = base();
  let observed = 0;
  fixture.exports.set("ctEq", (left: Uint8Array, right: Uint8Array) => {
    observed += 1;
    const equal = left.length === right.length && left.every((byte, index) => byte === right[index]);
    return !equal;
  });
  const wrongSubject = makeV2Subject(parseV2Binding(fixture.binding), fixture.corpus, fixture.host, fixture.exports);
  const expected = true; // The two literal byte vectors below are independently equal.
  const actual = wrongSubject.call("eq", [Uint8Array.of(1, 2), Uint8Array.of(1, 2)]);
  assert.equal(actual, false);
  assert.notEqual(actual, expected);
  assert.equal(observed, 1);
  assert.equal(wrongSubject.callsTo("eq"), 1);
});

test("subject snapshots bytes before independent host mutation and rejects malformed argument arrays", () => {
  const fixture = base();
  let received: unknown[] = [];
  fixture.exports.set("ctEq", (left: Uint8Array, right: Uint8Array) => {
    received = [left, right];
    left[0] = 99;
    return left !== right;
  });
  const subject = makeV2Subject(parseV2Binding(fixture.binding), fixture.corpus, fixture.host, fixture.exports);
  const shared = Uint8Array.of(1);
  assert.equal(subject.call("eq", [shared, shared]), true);
  assert.equal(received[0] === received[1], false);
  assert.deepEqual([...shared], [1]);
  assert.equal(subject.callsTo("eq"), 1);

  const sparse = new Array(2);
  sparse[1] = shared;
  assert.equal(errorCode(() => subject.call("eq", sparse as Value[])), "BindingArgumentError");
  const accessor: unknown[] = [shared, shared];
  let getterCalls = 0;
  Object.defineProperty(accessor, "0", { enumerable: true, configurable: true, get() { getterCalls += 1; return shared; } });
  assert.equal(errorCode(() => subject.call("eq", accessor as Value[])), "BindingArgumentError");
  assert.equal(getterCalls, 0);
  const proxied = Proxy.revocable([shared, shared], { getPrototypeOf() { throw "opaque proxy failure"; } });
  assert.equal(errorCode(() => subject.call("eq", proxied.proxy as Value[])), "BindingArgumentError");
  proxied.revoke();
  let proxyTraps = 0;
  const transparent = new Proxy([shared, shared], {
    getPrototypeOf(target) { proxyTraps += 1; return Reflect.getPrototypeOf(target); },
    ownKeys(target) { proxyTraps += 1; return Reflect.ownKeys(target); },
    getOwnPropertyDescriptor(target, key) { proxyTraps += 1; return Reflect.getOwnPropertyDescriptor(target, key); },
  });
  assert.equal(errorCode(() => subject.call("eq", transparent as Value[])), "BindingArgumentError");
  assert.equal(proxyTraps, 0);
  assert.equal(subject.callsTo("eq"), 1);
  assert.equal(errorCode(() => subject.call("eq", [new Uint8Array(4097), shared])), "BindingArgumentError");
  assert.equal(errorCode(() => subject.call("eq", [new Uint16Array(1) as never, shared])), "BindingArgumentError");
  assert.equal(errorCode(() => subject.call("eq", [1 as never, shared])), "BindingArgumentError");
  assert.equal(errorCode(() => subject.call("eq", {} as never)), "BindingArgumentError");
  assert.equal(errorCode(() => subject.call("eq", [shared] as Value[])), "BindingArgumentError");
  assert.equal(subject.callsTo("eq"), 1);
});

test("subject rejects resizable, shared, detached, proxied and wrong-realm byte views before allocation", () => {
  const fixture = base();
  const subject = makeV2Subject(parseV2Binding(fixture.binding), fixture.corpus, fixture.host, fixture.exports);
  const empty = new Uint8Array();
  const resizable = new Uint8Array(Reflect.construct(ArrayBuffer, [1, { maxByteLength: 2 }]) as ArrayBuffer);
  const shared = new Uint8Array(new SharedArrayBuffer(1));
  const detachedBuffer = new ArrayBuffer(1);
  const detached = new Uint8Array(detachedBuffer);
  structuredClone(detachedBuffer, { transfer: [detachedBuffer] });
  const revoked = Proxy.revocable(Uint8Array.of(1), {});
  revoked.revoke();
  const wrongRealm = runInNewContext("new Uint8Array([1])") as Uint8Array;
  for (const bad of [resizable, shared, detached, revoked.proxy, wrongRealm]) {
    assert.equal(errorCode(() => subject.call("eq", [bad as Value, empty])), "BindingArgumentError");
  }
  let byteProxyTraps = 0;
  const transparentBytes = new Proxy(Uint8Array.of(1), {
    getPrototypeOf(target) { byteProxyTraps += 1; return Reflect.getPrototypeOf(target); },
  });
  assert.equal(errorCode(() => subject.call("eq", [transparentBytes as never, empty])), "BindingArgumentError");
  assert.equal(byteProxyTraps, 0);
  assert.equal(subject.callsTo("eq"), 0);
});

test("unsupported contracts refuse before invocation; host throws and invalid returns count once", () => {
  const fixture = base();
  let observed = 0;
  fixture.exports.set("ctEq", () => { observed += 1; return 1; });
  const subject = makeV2Subject(parseV2Binding(fixture.binding), fixture.corpus, fixture.host, fixture.exports);
  assert.equal(errorCode(() => subject.call("eq_fixed", [new Uint8Array(), new Uint8Array()])), "unsupported-contract");
  assert.equal(errorCode(() => subject.call("select_bytes", [new Uint8Array(), new Uint8Array(), true])), "unsupported-contract");
  assert.equal(subject.callsTo("eq_fixed"), 0);
  assert.equal(subject.callsTo("select_bytes"), 0);
  assert.equal(errorCode(() => subject.call("eq", [new Uint8Array(), new Uint8Array()])), "type-mismatch");
  assert.equal(subject.callsTo("eq"), 1);
  assert.equal(observed, 1);

  fixture.exports.set("ctEq", () => { observed += 1; throw "hidden host failure"; });
  const throwing = makeV2Subject(parseV2Binding(fixture.binding), fixture.corpus, fixture.host, fixture.exports);
  assert.equal(errorCode(() => throwing.call("eq", [new Uint8Array(), new Uint8Array()])), "unexpected-error");
  assert.equal(throwing.callsTo("eq"), 1);
  assert.equal(observed, 2);
});

test("binding overrides and ignored metadata outside the scalar subset refuse per operation", () => {
  const fixture = loadedCorpus([
    { name: "with_ensures", type: "Bool", metadata: { ensures: { ignored: true } } },
    { name: "with_inout", type: "U8", inout: "value" },
  ]);
  const subject = makeV2Subject(parseV2Binding(fixture.binding), fixture.corpus, fixture.host, fixture.exports);
  assert.equal(errorCode(() => subject.call("with_ensures", [true])), "unsupported-contract");
  assert.equal(errorCode(() => subject.call("with_inout", [1])), "unsupported-contract");
  assert.equal(subject.callsTo("with_ensures"), 0);
  assert.equal(subject.callsTo("with_inout"), 0);

  const canonical = base();
  const noncanonicalArgs = new TextDecoder().decode(canonical.binding).replace("op eq export=ctEq", "op eq export=ctEq args=ByteView,Uint8Array");
  const altArgsHost = { ...HOST, values: { ...HOST.values, Bytes: ["Uint8Array", "ByteView"] } };
  const argsSubject = makeV2Subject(parseV2Binding(new TextEncoder().encode(noncanonicalArgs)), canonical.corpus, altArgsHost, canonical.exports);
  assert.equal(errorCode(() => argsSubject.call("eq", [new Uint8Array(), new Uint8Array()])), "unsupported-contract");
  assert.equal(argsSubject.callsTo("eq"), 0);

  const noncanonicalRet = new TextDecoder().decode(canonical.binding).replace("op eq export=ctEq", "op eq export=ctEq ret=BoolBox");
  const altRetHost = { ...HOST, values: { ...HOST.values, Bool: ["boolean", "BoolBox"] } };
  const retSubject = makeV2Subject(parseV2Binding(new TextEncoder().encode(noncanonicalRet)), canonical.corpus, altRetHost, canonical.exports);
  assert.equal(errorCode(() => retSubject.call("eq", [new Uint8Array(), new Uint8Array()])), "unsupported-contract");
  assert.equal(retSubject.callsTo("eq"), 0);
});

test("subject validates loader identity, private metadata, export resolution and shared export aliases", () => {
  const fixture = base();
  const parsed = parseV2Binding(fixture.binding);
  const copied = { ...fixture.corpus } as V2Corpus;
  assert.equal(errorCode(() => makeV2Subject(parsed, copied, fixture.host, fixture.exports)), "BindingArgumentError");
  assert.equal(errorCode(() => makeV2Subject({} as never, fixture.corpus, fixture.host, fixture.exports)), "BindingArgumentError");
  const missing = new Map(fixture.exports);
  missing.delete("ctEqU64");
  assert.equal(errorCode(() => makeV2Subject(parsed, fixture.corpus, fixture.host, missing)), "export-resolution");
  assert.equal(errorCode(() => makeV2Subject(parsed, fixture.corpus, fixture.host, new Map() as never)), "export-resolution");
  const oversized = new Map<string, unknown>();
  for (let index = 0; index <= 65_536; index += 1) oversized.set(`unused_${index}`, true);
  assert.equal(errorCode(() => makeV2Subject(parsed, fixture.corpus, fixture.host, oversized)), "BindingArgumentError");
  const proxyMap = Proxy.revocable(new Map(fixture.exports), {});
  proxyMap.revoke();
  assert.equal(errorCode(() => makeV2Subject(parsed, fixture.corpus, fixture.host, proxyMap.proxy as never)), "BindingArgumentError");
  let mapProxyTraps = 0;
  const transparentMap = new Proxy(new Map(fixture.exports), {
    getPrototypeOf(target) { mapProxyTraps += 1; return Reflect.getPrototypeOf(target); },
  });
  assert.equal(errorCode(() => makeV2Subject(parsed, fixture.corpus, fixture.host, transparentMap)), "BindingArgumentError");
  assert.equal(mapProxyTraps, 0);

  const bindingText = new TextDecoder().decode(fixture.binding).replace("op eq_u64 export=ctEqU64", "op eq_u64 export=ctEq");
  fixture.exports.set("ctEq", () => true);
  const alias = makeV2Subject(parseV2Binding(new TextEncoder().encode(bindingText)), fixture.corpus, fixture.host, fixture.exports);
  assert.equal(alias.call("eq_u64", [7n, 7n]), true);
  assert.equal(alias.callsTo("eq_u64"), 1);

  const otherLaneText = new TextDecoder().decode(fixture.binding).replace("lane typescript", "lane python").replace("package typescript/ct-compare", "package python/ct-compare");
  assert.equal(errorCode(() => makeV2Subject(parseV2Binding(new TextEncoder().encode(otherLaneText)), fixture.corpus, fixture.host, fixture.exports)), "BindingArgumentError");
  const otherModuleText = new TextDecoder().decode(fixture.binding).replace("module ct_compare", "module another_module");
  assert.equal(errorCode(() => makeV2Subject(parseV2Binding(new TextEncoder().encode(otherModuleText)), fixture.corpus, fixture.host, fixture.exports)), "BindingArgumentError");

  (fixture.corpus as unknown as { module: string }).module = "spoofed";
  const publicEq = fixture.corpus.part.program.ops.get("eq");
  assert.ok(publicEq);
  (publicEq.params as unknown as Array<{ name: string }>)[0]!.name = "caller-mutated";
  const snapshot = bindingSnapshotForSubject(fixture.corpus);
  const rawEq = (snapshot.ops as Record<string, Record<string, unknown>>)["eq"]!;
  const publicRequires = publicEq.requires as string[];
  assert.notEqual(publicRequires, rawEq["requires"]);
  assert.equal(Object.isFrozen(publicRequires), false);
  publicRequires.push("ir.fixed");
  assert.deepEqual(rawEq["requires"], ["ir.core"]);
  fixture.corpus.part.program.ops.clear();
  const afterMutation = makeV2Subject(parsed, fixture.corpus, fixture.host, fixture.exports);
  assert.equal(afterMutation.call("eq", [Uint8Array.of(3), Uint8Array.of(3)]), true);
});

test("public OpSig Ty mutations do not poison private or future subject schemas", () => {
  const fixture = base();
  const eq = fixture.corpus.part.program.ops.get("eq");
  const eqU64 = fixture.corpus.part.program.ops.get("eq_u64");
  assert.ok(eq && eqU64);
  const mutableByte = eq.params[0]!.ty as unknown as Record<string, unknown>;
  const mutableBool = eq.ret as unknown as Record<string, unknown>;
  const mutableU64 = eqU64.params[0]!.ty as unknown as Record<string, unknown>;
  assert.equal(Object.isFrozen(mutableByte), false);
  assert.equal(Object.isFrozen(mutableBool), false);
  assert.equal(Object.isFrozen(mutableU64), false);

  // Mutate public Program types before the adapter reparses its private raw
  // snapshot. These public objects must be fresh projections, not SCALARS.
  mutableByte["n"] = 2;
  mutableBool["k"] = "Nat";
  mutableU64["w"] = 8;
  const subject = makeV2Subject(parseV2Binding(fixture.binding), fixture.corpus, fixture.host, fixture.exports);
  assert.equal(subject.call("eq", [Uint8Array.of(1, 2, 3), Uint8Array.of(1, 2, 3)]), true);
  assert.equal(subject.call("eq_u64", [1n << 63n, 1n << 63n]), true);

  // Existing and future wrappers remain tied to the private snapshot after
  // further mutation of the publicly reachable OpSig records.
  mutableByte["n"] = 1;
  mutableBool["k"] = "U";
  mutableU64["w"] = 16;
  const second = makeV2Subject(parseV2Binding(fixture.binding), fixture.corpus, fixture.host, fixture.exports);
  for (const wrapped of [subject, second]) {
    assert.equal(wrapped.call("eq", [Uint8Array.of(4, 5, 6), Uint8Array.of(4, 5, 6)]), true);
    assert.equal(wrapped.call("eq_u64", [1n << 63n, 1n << 63n]), true);
  }
});

test("loader metadata snapshot freezes ignored fields and applies bounded traversal", () => {
  const corpus = loadV2Corpus(CORPUS_DIR);
  const snapshot = bindingSnapshotForSubject(corpus);
  assert.equal(Object.isFrozen(snapshot), true);
  assert.equal(Object.isFrozen(snapshot.types), true);
  assert.equal(Object.isFrozen(snapshot.ops), true);
  assert.equal(Object.isFrozen((snapshot.ops as Record<string, Record<string, unknown>>)["eq"]), true);
  assert.equal(Object.isFrozen(((snapshot.ops as Record<string, Record<string, unknown>>)["eq"]!["params"])), true);
  assert.throws(() => { (snapshot.ops as Record<string, unknown>)["added"] = {}; }, TypeError);

  const rejectedMetadata = (metadata: unknown): void => {
    const dir = tempDir("warrant-v2-subject-bounds-");
    cpSync(CORPUS_DIR, dir, { recursive: true });
    const corpusPath = join(dir, "corpus.json");
    const raw = JSON.parse(readFileSync(corpusPath, "utf8")) as { ops: Record<string, Record<string, unknown>> };
    raw.ops["eq"]!["ensures"] = metadata;
    writeFileSync(corpusPath, `${JSON.stringify(raw)}\n`);
    assert.throws(() => loadV2Corpus(dir), (error: unknown) => error instanceof KitError && error.code === "corpus");
  };
  rejectedMetadata("x".repeat(1_048_577));
  rejectedMetadata(new Array(65_536).fill(null));
  let nested: unknown = null;
  for (let index = 0; index < 65; index += 1) nested = [nested];
  rejectedMetadata(nested);
});

test("every supported scalar identity representation checks input and output boundaries", () => {
  const extra = [...INTEGER_TYPES.map((type) => ({ name: `identity_${type}`, type })),
    { name: "identity_Bool", type: "Bool" }, { name: "crc16_shape", type: "Bytes", ret: "U16" }];
  const fixture = loadedCorpus(extra);
  fixture.exports.set("return_crc16_shape", (bytes: Uint8Array) => bytes.length === 1 ? 0x29b1 : 0);
  const subject = makeV2Subject(parseV2Binding(fixture.binding), fixture.corpus, fixture.host, fixture.exports);
  assert.equal(subject.call("crc16_shape", [Uint8Array.of(0)]), 0x29b1);
  assert.equal(subject.callsTo("crc16_shape"), 1);
  assert.equal(subject.call("identity_Bool", [true]), true);
  assert.equal(errorCode(() => subject.call("identity_Bool", [1 as never])), "BindingArgumentError");
  assert.equal(subject.callsTo("identity_Bool"), 1);
  for (const type of INTEGER_TYPES) {
    const name = `identity_${type}`;
    const [minimum, maximum] = type === "Nat" || type === "U64"
      ? [0n, U64_MAX]
      : type === "I64" ? [-(1n << 63n), (1n << 63n) - 1n]
      : type.startsWith("U") ? [0, 2 ** Number(type.slice(1)) - 1]
      : [-(2 ** (Number(type.slice(1)) - 1)), 2 ** (Number(type.slice(1)) - 1) - 1];
    for (const boundary of [minimum, maximum]) {
      assert.equal(subject.call(name, [boundary as Value]), boundary);
      assert.equal(subject.callsTo(name), (boundary === minimum ? 1 : 2));
    }
    const outside = type === "Nat" || type === "U64" ? U64_MAX + 1n
      : type === "I64" ? (1n << 63n)
      : type.startsWith("U") ? 2 ** Number(type.slice(1))
      : 2 ** (Number(type.slice(1)) - 1);
    const before = subject.callsTo(name);
    assert.equal(errorCode(() => subject.call(name, [outside as Value])), "BindingArgumentError");
    assert.equal(subject.callsTo(name), before);

    if (type === "U8") {
      for (const invalid of [-0, 1.5, Number.NaN, Number.POSITIVE_INFINITY]) {
        assert.equal(errorCode(() => subject.call(name, [invalid])), "BindingArgumentError");
        assert.equal(subject.callsTo(name), before);
      }
    }

    fixture.exports.set(`return_${name}`, () => outside);
    const wrongReturn = makeV2Subject(parseV2Binding(fixture.binding), fixture.corpus, fixture.host, fixture.exports);
    assert.equal(errorCode(() => wrongReturn.call(name, [minimum as Value])), "type-mismatch");
    assert.equal(wrongReturn.callsTo(name), 1);
  }
});

test("ordinary native promises are rejected as values without reading hostile then getters", async () => {
  const fixture = base();
  let getterCalls = 0;
  fixture.exports.set("ctEq", () => Promise.reject("ignored rejection"));
  const subject = makeV2Subject(parseV2Binding(fixture.binding), fixture.corpus, fixture.host, fixture.exports);
  assert.equal(errorCode(() => subject.call("eq", [new Uint8Array(), new Uint8Array()])), "type-mismatch");
  await new Promise((resolve) => setImmediate(resolve));
  assert.equal(subject.callsTo("eq"), 1);

  fixture.exports.set("ctEq", () => Object.defineProperty({}, "then", { get() { getterCalls += 1; throw new Error("not read"); } }));
  const hostile = makeV2Subject(parseV2Binding(fixture.binding), fixture.corpus, fixture.host, fixture.exports);
  assert.equal(errorCode(() => hostile.call("eq", [new Uint8Array(), new Uint8Array()])), "type-mismatch");
  assert.equal(getterCalls, 0);
  assert.equal(hostile.callsTo("eq"), 1);

  fixture.exports.set("ctEq", () => {
    const decorated = Promise.resolve(false);
    Object.defineProperty(decorated, "constructor", { get() { throw "decorated promise species"; } });
    return decorated;
  });
  const decorated = makeV2Subject(parseV2Binding(fixture.binding), fixture.corpus, fixture.host, fixture.exports);
  assert.equal(errorCode(() => decorated.call("eq", [new Uint8Array(), new Uint8Array()])), "type-mismatch");
  assert.equal(decorated.callsTo("eq"), 1);
});

test("isolated no-copy mutant is killed by the canonical input observer", async () => {
  const mutant = await isolatedSubject("no-copy");
  const original = Uint8Array.of(1);
  const { subject } = mutant.make((...args: unknown[]) => { (args[0] as Uint8Array)[0] = 99; return true; });
  assert.equal(subject.call("eq", [original, original]), true);
  assert.deepEqual([...original], [99]); // The public invariant assertion fails under this actual mutant.
  assert.throws(() => assert.deepEqual([...original], [1]));
});

test("isolated skipped-call mutant is killed by a separate export-side witness", async () => {
  const mutant = await isolatedSubject("skip-call");
  const { subject, observed } = mutant.make(() => true);
  assert.equal(subject.call("eq", [new Uint8Array(), new Uint8Array()]), true);
  assert.equal(subject.callsTo("eq"), 1); // The wrapper's own counter can be fooled.
  assert.equal(observed(), 0);
  assert.throws(() => assert.equal(observed(), 1)); // This independent assertion detects the skipped call.
});

test("isolated Boolean-coercion mutant is killed at the real return boundary", async () => {
  const mutant = await isolatedSubject("coerce-bool");
  const { subject } = mutant.make(() => 1);
  // Apply the same public expectation as the ordinary return-boundary test.
  // The mutant returns true, so the expected mismatch assertion itself fails.
  assert.throws(() => assert.equal(errorCode(() => subject.call("eq", [new Uint8Array(), new Uint8Array()])), "type-mismatch"));
  assert.equal(subject.callsTo("eq"), 1);
});

