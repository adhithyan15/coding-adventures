/** Fixed identity/lifetime controls; contexts have no structural authority. */
import test from "node:test";
import assert from "node:assert/strict";
import { verifySnapshotReadContext, verifySnapshotReadHandle } from "../src/index.js";
import { createMemorySnapshotIssuer, registerSnapshotContext } from "../src/host.js";
import { createTrustedSnapshotIssuer, type IssuedSnapshot } from "../src/internal.js";
import { controlled, type Mode } from "./fixtures/source.js";

const context = () => Object.freeze(Object.create(null)) as object;
function refuses(fn: () => unknown, code = "Denied") {
  assert.throws(fn, (error: unknown) => {
    assert.ok(error instanceof Error);
    assert.equal(error.name, "SnapshotRegistryError");
    assert.equal(error.message, "snapshot registry input is unsupported");
    assert.equal(Object.getOwnPropertyDescriptor(error, "code")?.value, code); return true;
  });
}
interface Port { read(n: number): Promise<{ kind: string; error?: string }>; close(): Promise<{ kind: string; error?: string }>; }
function port(pair: IssuedSnapshot): Port {
  assert.ok(verifySnapshotReadHandle(pair.handle, pair.binding)); return pair.handle as Port;
}
function fixture(mode: Mode = "normal") {
  const source = controlled(mode);
  const issuer = createTrustedSnapshotIssuer(new Uint8Array([1, 2, 3]), "input", 2, 32, 16, source.factory);
  const pair = issuer.issue(2, 8, 4);
  return { ...source, issuer, pair, reader: port(pair) };
}

test("registration verifies exactly one fresh pair and does no source work", () => {
  const f = fixture(), c = context(), other = context();
  const before = verifySnapshotReadHandle(f.pair.handle, f.pair.binding);
  assert.equal(verifySnapshotReadContext(f.pair.handle, c), undefined);
  assert.equal(registerSnapshotContext(f.issuer, c, f.pair.handle, f.pair.binding), undefined);
  assert.equal(verifySnapshotReadContext(f.pair.handle, c), before);
  assert.equal(verifySnapshotReadContext(f.pair.handle, other), undefined);
  assert.deepEqual(Object.keys(c), []); assert.ok(Object.isFrozen(before));
  assert.equal(f.calls.reads.length, 0); assert.equal(f.calls.cleanup, 0);
  const second = f.issuer.issue(2, 8, 4);
  registerSnapshotContext(f.issuer, other, second.handle, second.binding);
  assert.equal(verifySnapshotReadContext(second.handle, c), undefined);
  assert.equal(verifySnapshotReadContext(f.pair.handle, other), undefined);
  assert.ok(verifySnapshotReadContext(second.handle, other));
});

test("fixed arity, error order and unknown identities never inspect supplied objects", () => {
  const f = fixture(), c = context(); let callbacks = 0;
  const lookalike = Object.create(null, { read: { get() { callbacks++; throw new Error("owned getter"); } } });
  const traps = { get() { callbacks++; throw new Error("owned get"); }, getPrototypeOf() { callbacks++; throw new Error("owned prototype"); } };
  const proxy = new Proxy(lookalike, traps);
  const revoked = Proxy.revocable({}, {}); revoked.revoke();
  const args = [f.issuer, c, f.pair.handle, f.pair.binding];
  for (const bad of [[], args.slice(0, 3), [...args, true]]) refuses(() => Reflect.apply(registerSnapshotContext, undefined, bad), "InvalidRequest");
  for (const issuer of [undefined, null, 0, "issuer", {}, proxy, revoked.proxy]) {
    refuses(() => registerSnapshotContext(issuer, null, null, null));
  }
  for (const bad of [undefined, null, 0, "input", true, () => undefined]) {
    refuses(() => registerSnapshotContext(f.issuer, bad, f.pair.handle, f.pair.binding), "InvalidRequest");
  }
  for (const bad of [undefined, null, 0, "handle", {}, lookalike, proxy, revoked.proxy, Object.create(f.pair.handle as object)]) {
    refuses(() => registerSnapshotContext(f.issuer, c, bad, f.pair.binding));
    refuses(() => registerSnapshotContext(f.issuer, c, f.pair.handle, bad));
    assert.equal(verifySnapshotReadContext(bad, c), undefined);
    assert.equal(verifySnapshotReadContext(f.pair.handle, bad), undefined);
  }
  for (const bad of [[], [f.pair.handle], [f.pair.handle, c, true]]) {
    assert.equal(Reflect.apply(verifySnapshotReadContext, undefined, bad), undefined);
  }
  assert.equal(callbacks, 0);
  registerSnapshotContext(f.issuer, c, f.pair.handle, f.pair.binding);
  assert.ok(verifySnapshotReadContext(f.pair.handle, c));
  // Even a revoked Proxy is an opaque key, not a structural authority claim.
  const next = f.issuer.issue(2, 8, 4);
  registerSnapshotContext(f.issuer, revoked.proxy, next.handle, next.binding);
  assert.ok(verifySnapshotReadContext(next.handle, revoked.proxy));
  assert.equal(callbacks, 0);
});

test("wrong issuer/binding and replay leave both associations available or unchanged", async () => {
  const f = fixture(), foreign = fixture(), c = context(), other = context();
  const next = f.issuer.issue(2, 8, 4);
  refuses(() => registerSnapshotContext(foreign.issuer, c, f.pair.handle, f.pair.binding));
  refuses(() => registerSnapshotContext(f.issuer, c, f.pair.handle, next.binding));
  refuses(() => registerSnapshotContext(f.issuer, c, foreign.pair.handle, foreign.pair.binding));
  registerSnapshotContext(f.issuer, c, f.pair.handle, f.pair.binding);
  refuses(() => registerSnapshotContext(f.issuer, c, f.pair.handle, f.pair.binding));
  refuses(() => registerSnapshotContext(f.issuer, other, f.pair.handle, f.pair.binding));
  refuses(() => registerSnapshotContext(f.issuer, c, next.handle, next.binding));
  assert.equal(verifySnapshotReadContext(next.handle, other), undefined);
  registerSnapshotContext(f.issuer, other, next.handle, next.binding);
  assert.ok(verifySnapshotReadContext(f.pair.handle, c));
  assert.ok(verifySnapshotReadContext(next.handle, other));
  await f.reader.close();
  assert.equal(verifySnapshotReadContext(f.pair.handle, c), undefined);
  const fresh = f.issuer.issue(2, 8, 4);
  refuses(() => registerSnapshotContext(f.issuer, c, fresh.handle, fresh.binding));
  const freshContext = context(); registerSnapshotContext(f.issuer, freshContext, fresh.handle, fresh.binding);
  assert.ok(verifySnapshotReadContext(fresh.handle, freshContext));
  assert.equal(f.calls.reads.length, 0); assert.equal(f.calls.cleanup, 1);
});

test("clones and context proxies are independent identities without callbacks", () => {
  const f = fixture(), c = context(); let callbacks = 0;
  const proxy = new Proxy(c, { get() { callbacks++; throw new Error("owned trap"); } });
  registerSnapshotContext(f.issuer, c, f.pair.handle, f.pair.binding);
  for (const other of [context(), Object.create(c), proxy]) assert.equal(verifySnapshotReadContext(f.pair.handle, other), undefined);
  const next = f.issuer.issue(2, 8, 4);
  registerSnapshotContext(f.issuer, proxy, next.handle, next.binding);
  assert.ok(verifySnapshotReadContext(next.handle, proxy));
  assert.equal(verifySnapshotReadContext(next.handle, c), undefined); assert.equal(callbacks, 0);
});

test("invalid pre-debit reads stay fresh; every accepted read makes later registration refuse", async () => {
  const fresh = fixture(), c = context();
  assert.deepEqual(await fresh.reader.read(0), { kind: "error", error: "InvalidRequest" });
  registerSnapshotContext(fresh.issuer, c, fresh.pair.handle, fresh.pair.binding);
  for (const mode of ["normal", "io", "hold-read"] as Mode[]) {
    const f = fixture(mode), candidate = context();
    const pending = f.reader.read(2);
    refuses(() => registerSnapshotContext(f.issuer, candidate, f.pair.handle, f.pair.binding));
    await Promise.resolve(); f.releaseReads(); await pending;
    refuses(() => registerSnapshotContext(f.issuer, candidate, f.pair.handle, f.pair.binding));
    assert.equal(verifySnapshotReadContext(f.pair.handle, candidate), undefined);
    // Failed registration did not occupy the candidate context.
    const next = f.issuer.issue(2, 8, 4);
    registerSnapshotContext(f.issuer, candidate, next.handle, next.binding);
    assert.ok(verifySnapshotReadContext(next.handle, candidate));
  }
  const eof = createMemorySnapshotIssuer(new Uint8Array(), "empty", 1, 2, 2), pair = eof.issue(1, 2, 2);
  await port(pair).read(1);
  refuses(() => registerSnapshotContext(eof, context(), pair.handle, pair.binding));
});

test("logical close and pending or failed cleanup cannot be newly registered", async () => {
  for (const mode of ["normal", "cleanup-io", "hold-cleanup"] as Mode[]) {
    const f = fixture(mode), c = context(), pending = f.reader.close();
    refuses(() => registerSnapshotContext(f.issuer, c, f.pair.handle, f.pair.binding));
    await Promise.resolve(); f.releaseCleanup(); await pending;
    refuses(() => registerSnapshotContext(f.issuer, c, f.pair.handle, f.pair.binding));
    assert.equal(verifySnapshotReadContext(f.pair.handle, c), undefined);
    assert.equal(f.calls.cleanup, 1);
  }
});

test("registered verification follows existing pending, EOF, budget and terminal liveness", async () => {
  const held = fixture("hold-read"), c = context();
  registerSnapshotContext(held.issuer, c, held.pair.handle, held.pair.binding);
  const pending = held.reader.read(2);
  assert.ok(verifySnapshotReadContext(held.pair.handle, c));
  await Promise.resolve(); held.releaseReads(); await pending;
  assert.ok(verifySnapshotReadContext(held.pair.handle, c));
  await held.reader.close(); assert.equal(verifySnapshotReadContext(held.pair.handle, c), undefined);
  const root = createMemorySnapshotIssuer(new Uint8Array(), "empty", 1, 1, 1), pair = root.issue(1, 1, 1), ec = context();
  registerSnapshotContext(root, ec, pair.handle, pair.binding);
  const reader = port(pair); await reader.read(1); await reader.read(1);
  assert.ok(verifySnapshotReadContext(pair.handle, ec));
  const failed = fixture("io"), fc = context();
  registerSnapshotContext(failed.issuer, fc, failed.pair.handle, failed.pair.binding);
  await failed.reader.read(1); assert.equal(verifySnapshotReadContext(failed.pair.handle, fc), undefined);
  const next = failed.issuer.issue(2, 8, 4);
  refuses(() => registerSnapshotContext(failed.issuer, fc, next.handle, next.binding));
});

test("registration consumes no extra root reservation and closing refunds no lifetime slot", async () => {
  const root = createMemorySnapshotIssuer(new Uint8Array(), "empty", 1, 64, 64);
  for (let i = 0; i < 64; i++) {
    const pair = root.issue(1, 1, 1), c = context();
    registerSnapshotContext(root, c, pair.handle, pair.binding);
    assert.ok(verifySnapshotReadContext(pair.handle, c)); await port(pair).close();
    refuses(() => registerSnapshotContext(root, context(), pair.handle, pair.binding));
  }
  refuses(() => root.issue(1, 1, 1), "BudgetExceeded");
});
