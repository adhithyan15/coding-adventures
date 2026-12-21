/** Fixed trusted fixture, not a shipped module or an untrusted code launcher. */
import assert from "node:assert/strict";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

const [a, b] = process.argv.slice(2);
assert.ok(a && b && a !== b);
const aRoot = await import(pathToFileURL(join(a, "dist/index.js")).href);
const aHost = await import(pathToFileURL(join(a, "dist/host.js")).href);
const bRoot = await import(pathToFileURL(join(b, "dist/index.js")).href);
const bHost = await import(pathToFileURL(join(b, "dist/host.js")).href);
assert.deepEqual(Object.keys(aRoot), ["verifySnapshotReadHandle"]);
assert.deepEqual(Object.keys(aHost), ["createMemorySnapshotIssuer"]);
const make = host => host.createMemorySnapshotIssuer(new Uint8Array([1, 2, 3]), "input", 2, 8, 4).issue(2, 8, 4);
const av = make(aHost), bv = make(bHost);
assert.ok(aRoot.verifySnapshotReadHandle(av.handle, av.binding));
assert.ok(bRoot.verifySnapshotReadHandle(bv.handle, bv.binding));
assert.equal(bRoot.verifySnapshotReadHandle(av.handle, av.binding), undefined);
assert.equal(aRoot.verifySnapshotReadHandle(bv.handle, bv.binding), undefined);
assert.equal(aRoot.verifySnapshotReadHandle(av.handle, bv.binding), undefined);
assert.deepEqual(await Reflect.apply(av.handle.read, bv.handle, [1]), { kind: "error", error: "Denied" });
const read = await av.handle.read(1);
assert.equal(read.kind, "data"); assert.deepEqual([...read.bytes], [1]); assert.equal(read.eof, false);
assert.deepEqual(await av.handle.close(), { kind: "closed" });
assert.equal(aRoot.verifySnapshotReadHandle(av.handle, av.binding), undefined);
assert.deepEqual([...(await bv.handle.read(1)).bytes], [1]);
assert.deepEqual(await bv.handle.close(), { kind: "closed" });
process.stdout.write("packed-copy-controls: passed\n");
