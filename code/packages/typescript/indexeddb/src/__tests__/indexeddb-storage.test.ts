import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import type { IndexedDBFactory, StorageConfig } from "../browser-types.js";
import { IndexedDBStorage } from "../indexeddb-storage.js";
import { FakeIndexedDBFactory } from "./fake-indexeddb.js";
import { runStorageTests } from "./storage.shared.js";

const config: StorageConfig = {
  dbName: "app",
  version: 1,
  stores: [
    { name: "items", keyPath: "id" },
    { name: "other", keyPath: "id" },
  ],
};

function asFactory(fake: FakeIndexedDBFactory): IndexedDBFactory {
  return fake as unknown as IndexedDBFactory;
}

// The shared KVStorage contract, run against the real wrapper over a fake
// in-memory IDBFactory (the same suite MemoryStorage passes).
runStorageTests("IndexedDBStorage", () => new IndexedDBStorage(config, asFactory(new FakeIndexedDBFactory())));

describe("IndexedDBStorage over a fake factory", () => {
  it("creates declared stores and secondary indexes on first open", async () => {
    const fake = new FakeIndexedDBFactory();
    const storage = new IndexedDBStorage(
      {
        dbName: "idx",
        version: 1,
        stores: [{ name: "posts", keyPath: "id", indexes: [{ name: "author", keyPath: "authorId", unique: true }, { name: "tag", keyPath: "tag" }] }],
      },
      asFactory(fake),
    );
    await storage.open();
    expect(fake.storeNames("idx")).toEqual(["posts"]);
    expect(fake.indexesOf("idx", "posts")).toEqual({
      author: { keyPath: "authorId", unique: true },
      tag: { keyPath: "tag", unique: false },
    });
  });

  it("keeps existing stores and data when reopened at the same version", async () => {
    const fake = new FakeIndexedDBFactory();
    const first = new IndexedDBStorage(config, asFactory(fake));
    await first.open();
    await first.put("items", { id: "a", name: "Alpha" });
    first.close();
    const second = new IndexedDBStorage(config, asFactory(fake));
    await second.open();
    expect(await second.get("items", "a")).toEqual({ id: "a", name: "Alpha" });
  });

  it("adds new stores on a version upgrade without recreating old ones", async () => {
    const fake = new FakeIndexedDBFactory();
    const v1 = new IndexedDBStorage({ dbName: "up", version: 1, stores: [{ name: "a", keyPath: "id" }] }, asFactory(fake));
    await v1.open();
    await v1.put("a", { id: "1" });
    v1.close();
    const v2 = new IndexedDBStorage(
      { dbName: "up", version: 2, stores: [{ name: "a", keyPath: "id" }, { name: "b", keyPath: "id" }] },
      asFactory(fake),
    );
    await v2.open();
    expect(fake.storeNames("up")).toEqual(["a", "b"]);
    expect(await v2.getAll("a")).toEqual([{ id: "1" }]);
  });

  it("copies records from a renamed store and drops the old one", async () => {
    const fake = new FakeIndexedDBFactory();
    const v1 = new IndexedDBStorage({ dbName: "mv", version: 1, stores: [{ name: "old", keyPath: "id" }] }, asFactory(fake));
    await v1.open();
    await v1.put("old", { id: "1", n: 1 });
    await v1.put("old", { id: "2", n: 2 });
    v1.close();
    const v2 = new IndexedDBStorage(
      { dbName: "mv", version: 2, stores: [{ name: "fresh", keyPath: "id", renamedFrom: "old" }] },
      asFactory(fake),
    );
    await v2.open();
    expect(fake.storeNames("mv")).toEqual(["fresh"]);
    expect(await v2.getAll("fresh")).toEqual([{ id: "1", n: 1 }, { id: "2", n: 2 }]);
  });

  it("ignores renamedFrom when the old store no longer exists", async () => {
    const fake = new FakeIndexedDBFactory();
    const storage = new IndexedDBStorage(
      { dbName: "gone", version: 1, stores: [{ name: "fresh", keyPath: "id", renamedFrom: "old" }] },
      asFactory(fake),
    );
    await storage.open();
    expect(fake.storeNames("gone")).toEqual(["fresh"]);
    expect(await storage.getAll("fresh")).toEqual([]);
  });

  it("rejects open() with the database name when the factory fails", async () => {
    const fake = new FakeIndexedDBFactory();
    fake.failures.open = true;
    const storage = new IndexedDBStorage(config, asFactory(fake));
    await expect(storage.open()).rejects.toThrow('Failed to open IndexedDB "app": open refused');
  });

  it("rejects operations before open() is called", async () => {
    const storage = new IndexedDBStorage(config, asFactory(new FakeIndexedDBFactory()));
    await expect(storage.get("items", "a")).rejects.toThrow("Database not opened");
  });

  it("surfaces request and transaction failures as errors", async () => {
    const fake = new FakeIndexedDBFactory();
    const storage = new IndexedDBStorage(config, asFactory(fake));
    await storage.open();
    fake.failures.requests = true;
    await expect(storage.put("items", { id: "a" })).rejects.toThrow("IndexedDB request failed: request refused");
    fake.failures.transactions = true;
    await expect(storage.getAll("items")).rejects.toThrow("IndexedDB transaction failed: transaction aborted");
  });

  it("close() releases the connection and is safe to repeat", async () => {
    const fake = new FakeIndexedDBFactory();
    const storage = new IndexedDBStorage(config, asFactory(fake));
    await storage.open();
    storage.close();
    storage.close();
    expect(fake.connections.map((c) => c.closed)).toEqual([true]);
    await expect(storage.getAll("items")).rejects.toThrow("Database not opened");
  });
});
