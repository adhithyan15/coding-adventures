/** Actual grants, finite original bounds and owned sources; no host/state patches. */
import test from "node:test";
import assert from "node:assert/strict";
import { verifySnapshotReadHandle } from "../src/index.js";
import { createMemorySnapshotIssuer } from "../src/host.js";
import { createTrustedSnapshotIssuer, type IssuedSnapshot } from "../src/internal.js";
import { controlled, type Mode } from "./fixtures/source.js";

type Failure = Readonly<{ kind: "error"; error: string }>;
type ReadOutcome = Readonly<{ kind: "data"; bytes: Uint8Array; eof: boolean }> | Failure;
interface Port { read(n: number): Promise<ReadOutcome>; close(): Promise<Readonly<{ kind: "closed" }> | Failure>; }
function port(pair: IssuedSnapshot): Port {
  assert.ok(verifySnapshotReadHandle(pair.handle, pair.binding));
  // Only this trusted fixture narrows its actually verified own issued object.
  return pair.handle as Port;
}
const bytes = (...values: number[]) => new Uint8Array(values);
function refuses(fn: () => unknown, code: string) {
  assert.throws(fn, (error: unknown) => {
    assert.ok(error instanceof Error);
    assert.equal(error.name, "SnapshotRegistryError");
    assert.equal(error.message, "snapshot registry input is unsupported");
    assert.equal(Object.getOwnPropertyDescriptor(error, "code")?.value, code);
    return true;
  });
}
async function data(outcome: Promise<ReadOutcome>, expected: number[], eof: boolean) {
  const value = await outcome; assert.ok(value.kind === "data");
  assert.deepEqual([...value.bytes], expected); assert.equal(value.eof, eof);
  assert.ok(Object.isFrozen(value)); return value.bytes;
}
function fixture(mode: Mode, reserved = 32, attempts = 16) {
  const source = controlled(mode);
  const issuer = createTrustedSnapshotIssuer(bytes(1, 2, 3, 4, 5), "input", 8, reserved, attempts, source.factory);
  const pair = issuer.issue(8, reserved, attempts);
  return { ...source, issuer, pair, reader: port(pair) };
}

test("one exact sealed pair verifies frozen metadata without exposing parent/source", async () => {
  const original = bytes(1, 2, 3);
  const issuer = createMemorySnapshotIssuer(original, "input", 8, 16, 4);
  const pair = issuer.issue(8, 16, 4);
  const record = verifySnapshotReadHandle(pair.handle, pair.binding);
  assert.ok(record);
  assert.deepEqual(Object.keys(record).sort(), ["kind", "profile", "category", "actions", "resourceLabel", "origin", "limits"].sort());
  assert.equal(record.kind, "snapshot-read-grant-v1"); assert.equal(record.origin, "sim");
  assert.equal(record.resourceLabel, "input"); assert.deepEqual(record.actions, ["read"]);
  assert.deepEqual({ ...record.limits }, { readBytes: 8, reservedBytes: 16, readAttempts: 4 });
  for (const item of [issuer, pair, pair.binding, pair.handle, record, record.limits]) {
    assert.ok(Object.isFrozen(item)); assert.equal(Object.getPrototypeOf(item), null);
  }
  assert.ok(Object.isFrozen(record.actions));
  assert.deepEqual(Object.keys(issuer), ["issue"]); assert.deepEqual(Object.keys(pair.binding), []);
  assert.deepEqual(Object.keys(pair.handle as object), ["read", "close"]);
  original.fill(99);
  const reader = port(pair);
  const returned = await data(reader.read(2), [1, 2], false); returned.fill(99);
  await data(reader.read(2), [3], true);
  assert.deepEqual(await reader.close(), { kind: "closed" });
  assert.equal(verifySnapshotReadHandle(pair.handle, pair.binding), undefined);
});

test("real snapshot8MiB and request64KiB ceilings plus zero snapshots stay distinct from detached storage", async () => {
  const maximum = new Uint8Array(8388608); maximum[0] = 7; maximum[65535] = 9;
  const issuer = createMemorySnapshotIssuer(maximum, "input", 65536, 8388608, 4096);
  const reader = port(issuer.issue(65536, 8388608, 4096));
  const value = await reader.read(65536); assert.ok(value.kind === "data");
  assert.equal(value.bytes.length, 65536); assert.equal(value.bytes[0], 7); assert.equal(value.bytes[65535], 9);
  assert.equal(value.eof, false);
  assert.deepEqual(await reader.read(65537), { kind: "error", error: "InvalidRequest" });
  refuses(() => createMemorySnapshotIssuer(new Uint8Array(8388609), "input", 1, 1, 1), "InvalidRequest");
  const empty = port(createMemorySnapshotIssuer(new Uint8Array(), "empty", 1, 2, 2).issue(1, 2, 2));
  await data(empty.read(1), [], true); await data(empty.read(1), [], true);
  assert.deepEqual(await empty.read(1), { kind: "error", error: "BudgetExceeded" });
  const detached = bytes(); structuredClone(detached.buffer, { transfer: [detached.buffer] });
  refuses(() => createMemorySnapshotIssuer(detached, "input", 1, 1, 1), "InvalidRequest");
});

test("constructor and issuer require primitive exact arguments and supported native storage", () => {
  const good: unknown[] = [bytes(1), "input", 1, 2, 2];
  for (const args of [[], good.slice(0, 4), [...good, true]]) {
    refuses(() => Reflect.apply(createMemorySnapshotIssuer, undefined, args), "InvalidRequest");
  }
  for (const label of ["", "*", "../input", "arg:input", "Input", "a".repeat(65), null, {}]) {
    refuses(() => Reflect.apply(createMemorySnapshotIssuer, undefined, [bytes(1), label, 1, 2, 2]), "InvalidRequest");
  }
  for (const [index, cap] of [[2, 65536], [3, 8388608], [4, 4096]]) {
    for (const value of [0, -0, -1, 1.5, Infinity, Number.MAX_SAFE_INTEGER, "1", null, cap + 1]) {
      const args = [...good]; args[index] = value;
      refuses(() => Reflect.apply(createMemorySnapshotIssuer, undefined, args), "InvalidRequest");
    }
  }
  refuses(() => createMemorySnapshotIssuer(bytes(1), "input", 2, 1, 2), "InvalidRequest");
  let callbacks = 0;
  const decorated = bytes(1);
  for (const key of ["buffer", "length", Symbol.iterator, Symbol.toStringTag]) {
    Object.defineProperty(decorated, key, { get() { callbacks++; throw new Error("owned byte getter"); } });
  }
  createMemorySnapshotIssuer(decorated, "input", 1, 1, 1);
  const proxy = new Proxy(bytes(1), { getPrototypeOf() { callbacks++; throw new Error("owned proxy"); } });
  refuses(() => createMemorySnapshotIssuer(proxy, "input", 1, 1, 1), "InvalidRequest");
  assert.equal(callbacks, 0);
  for (const view of [new Uint16Array(4), new BigInt64Array(4), new DataView(new ArrayBuffer(8))]) {
    Object.setPrototypeOf(view, Uint8Array.prototype);
    refuses(() => Reflect.apply(createMemorySnapshotIssuer, undefined, [view, "input", 1, 1, 1]), "InvalidRequest");
  }
  refuses(() => createMemorySnapshotIssuer(new Uint8Array(new SharedArrayBuffer(1)), "input", 1, 1, 1), "InvalidRequest");
  const root = createMemorySnapshotIssuer(bytes(1), "input", 1, 2, 2);
  for (const args of [[], [1, 2], [1, 2, 2, true], [2, 2, 2], [1, 0, 2], [1, 2, 0]]) {
    refuses(() => Reflect.apply(root.issue, root, args), "InvalidRequest");
  }
  refuses(() => Reflect.apply(root.issue, {}, [1, 1, 1]), "Denied");
});

test("aggregate reservations are never refunded and actual64 lifetime issuance is bounded", async () => {
  const root = createMemorySnapshotIssuer(bytes(1), "input", 1, 2, 2);
  const first = port(root.issue(1, 1, 1)); await data(first.read(1), [1], true); await first.close();
  const second = port(root.issue(1, 1, 1)); await second.close();
  refuses(() => root.issue(1, 1, 1), "BudgetExceeded");
  const sixtyFour = createMemorySnapshotIssuer(bytes(1), "input", 1, 128, 128);
  for (let i = 0; i < 64; i++) await port(sixtyFour.issue(1, 1, 1)).close();
  refuses(() => sixtyFour.issue(1, 1, 1), "BudgetExceeded");
  const attempts = createMemorySnapshotIssuer(bytes(1), "input", 1, 8, 1);
  attempts.issue(1, 1, 1); refuses(() => attempts.issue(1, 1, 1), "BudgetExceeded");
});

test("bindings, receiver identity and independent cursors cannot be cloned or widened", async () => {
  const root = createMemorySnapshotIssuer(bytes(1, 2, 3), "input", 1, 8, 8);
  const a = root.issue(1, 4, 4), b = root.issue(1, 4, 4);
  const ar = port(a), br = port(b);
  await data(ar.read(1), [1], false); await data(ar.read(1), [2], false); await data(br.read(1), [1], false);
  assert.equal(verifySnapshotReadHandle(a.handle, b.binding), undefined);
  const foreign = createMemorySnapshotIssuer(bytes(1, 2, 3), "input", 1, 1, 1).issue(1, 1, 1);
  assert.equal(verifySnapshotReadHandle(a.handle, foreign.binding), undefined);
  let calls = 0;
  const lookalike = Object.create(null, { read: { get() { calls++; throw new Error("forged"); } } });
  for (const handle of [null, 1, "input", {}, lookalike, Object.assign({}, a.handle),
    Object.create(a.handle as object), new Proxy(a.handle as object, { get() { calls++; throw new Error("proxy"); } })]) {
    assert.equal(verifySnapshotReadHandle(handle, a.binding), undefined);
  }
  for (const binding of [null, {}, Object.assign({}, a.binding), new Proxy(a.binding, {})]) {
    assert.equal(verifySnapshotReadHandle(a.handle, binding), undefined);
  }
  assert.equal(calls, 0);
  for (const args of [[], [a.handle], [a.handle, a.binding, true]]) {
    assert.equal(Reflect.apply(verifySnapshotReadHandle, undefined, args), undefined);
  }
  assert.deepEqual(await Reflect.apply(ar.read, b.handle, [1]), { kind: "error", error: "Denied" });
  assert.deepEqual(await Reflect.apply(ar.close, {}, []), { kind: "error", error: "Denied" });
  await ar.close(); await data(br.read(1), [2], false);
});

test("actual4096 attempts and byte balances debit sticky EOF without repeated provider work", async () => {
  const calls = controlled("normal");
  const issuer = createTrustedSnapshotIssuer(bytes(), "empty", 1, 4097, 4096, calls.factory);
  const reader = port(issuer.issue(1, 4097, 4096));
  for (let i = 0; i < 4096; i++) await data(reader.read(1), [], true);
  assert.deepEqual(await reader.read(1), { kind: "error", error: "BudgetExceeded" });
  assert.equal(calls.calls.reads.length, 1);
  const oneByte = port(createMemorySnapshotIssuer(bytes(), "empty", 1, 1, 2).issue(1, 1, 2));
  await data(oneByte.read(1), [], true);
  assert.deepEqual(await oneByte.read(1), { kind: "error", error: "BudgetExceeded" });
});

test("post-allocation reader construction failure retains allocations and fixed diagnostics", () => {
  let constructions = 0;
  const issuer = createTrustedSnapshotIssuer(bytes(1), "input", 1, 1, 1, () => ({
    newReader() { constructions++; throw new Error("owned construction failure"); },
  }));
  refuses(() => issuer.issue(1, 1, 1), "Io");
  refuses(() => issuer.issue(1, 1, 1), "BudgetExceeded");
  assert.equal(constructions, 1);
});

test("invalid method arguments refuse before source work or budget changes", async () => {
  const f = fixture("normal", 8, 1);
  for (const args of [[], [0], [-0], [1.5], [Infinity], ["1"], [new Number(1)], [9], [1, 2]]) {
    assert.deepEqual(await Reflect.apply(f.reader.read, f.pair.handle, args), { kind: "error", error: "InvalidRequest" });
  }
  assert.equal(f.calls.reads.length, 0);
  await data(f.reader.read(8), [1, 2, 3, 4, 5], true);
  assert.deepEqual(await f.reader.read(1), { kind: "error", error: "BudgetExceeded" });
});

test("positive short reads reserve requested work, EOF is explicit and provider errors are terminal", async () => {
  const short = fixture("short", 8, 4);
  await data(short.reader.read(4), [1, 2], false); await data(short.reader.read(4), [3, 4], false);
  assert.deepEqual(await short.reader.read(1), { kind: "error", error: "BudgetExceeded" });
  assert.deepEqual(short.calls.reads, [{ cursor: 0, requested: 4 }, { cursor: 2, requested: 4 }]);
  for (const mode of ["denied", "interrupted", "unsupported", "io", "throw", "reject", "no-progress",
    "oversize", "wrong-bytes", "wrong-eof", "malformed", "getter"] as Mode[]) {
    const f = fixture(mode);
    const expected = mode === "denied" ? "Denied" : mode === "interrupted" ? "Interrupted" : mode === "unsupported" ? "Unsupported" : "Io";
    assert.deepEqual(await f.reader.read(2), { kind: "error", error: expected });
    assert.deepEqual(await f.reader.read(1), { kind: "error", error: "Closed" });
    assert.equal(f.calls.reads.length, 1); assert.equal(f.calls.getters, 0); assert.equal(f.calls.cleanup, 0);
    assert.deepEqual(await f.reader.close(), { kind: "closed" }); assert.equal(f.calls.cleanup, 1);
  }
});

test("request validation precedes Busy and concurrent close preserves the actual held read", async () => {
  const f = fixture("hold-read", 16, 2);
  const pending = f.reader.read(2);
  assert.deepEqual(await f.reader.read(0), { kind: "error", error: "InvalidRequest" });
  assert.deepEqual(await f.reader.read(1), { kind: "error", error: "Busy" });
  assert.deepEqual(await f.reader.close(), { kind: "error", error: "Busy" });
  assert.equal(f.calls.cleanup, 0); assert.equal(f.calls.reads.length, 1);
  f.releaseReads(); await data(pending, [1, 2], false);
  assert.deepEqual(await f.reader.close(), { kind: "closed" }); assert.equal(f.calls.cleanup, 1);
  assert.deepEqual(await f.reader.read(0), { kind: "error", error: "Closed" });
});

test("idle close invalidates before one cleanup and repeated close preserves success or Io", async () => {
  for (const mode of ["normal", "cleanup-io", "cleanup-malformed", "hold-cleanup"] as Mode[]) {
    const f = fixture(mode);
    const first = f.reader.close(), repeated = f.reader.close();
    assert.equal(first, repeated);
    assert.deepEqual(await f.reader.read(1), { kind: "error", error: "Closed" });
    assert.deepEqual(await Reflect.apply(f.reader.close, f.pair.handle, [true]), { kind: "error", error: "InvalidRequest" });
    assert.equal(f.calls.cleanup, 1);
    f.releaseCleanup();
    const expected = mode === "cleanup-io" || mode === "cleanup-malformed" ? { kind: "error", error: "Io" } : { kind: "closed" };
    assert.deepEqual(await first, expected); assert.equal(f.reader.close(), first);
    assert.deepEqual(await f.reader.close(), expected); assert.equal(f.calls.cleanup, 1);
  }
});
