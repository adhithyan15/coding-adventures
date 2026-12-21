/**
 * fake-indexeddb.ts — a tiny in-memory IDBFactory for tests.
 *
 * IndexedDBStorage takes its factory as a constructor argument, so tests hand
 * it this fake instead of the browser's real database. Only the slice of the
 * IndexedDB API that IndexedDBStorage touches is modelled:
 *
 *   factory.open(name, version)      -> open request
 *     onupgradeneeded / onsuccess / onerror, request.result, .transaction
 *   db.objectStoreNames.contains(), createObjectStore(), deleteObjectStore()
 *   db.transaction(store, mode).objectStore(store)
 *   store.get / getAll / put / delete / openCursor / createIndex
 *
 * Callbacks fire from microtasks (never timers) so a test awaits them with
 * ordinary promises. Failure injection lets tests reach the error paths:
 *   - factory.failOpen: the next open() reports an error
 *   - factory.failRequests: the next store request reports an error
 *   - factory.failTransactions: the next store request fails its transaction
 */

/* eslint-disable @typescript-eslint/no-explicit-any */

interface FakeStoreData {
  keyPath: string;
  rows: Map<unknown, unknown>;
  indexes: Map<string, { keyPath: string; unique: boolean }>;
}

interface FakeDatabaseData {
  version: number;
  stores: Map<string, FakeStoreData>;
}

class FakeRequest {
  result: any = undefined;
  error: { message: string } | null = null;
  transaction: FakeTransaction | null = null;
  onsuccess: ((event: any) => void) | null = null;
  onerror: ((event: any) => void) | null = null;
  onupgradeneeded: ((event: any) => void) | null = null;
}

class FakeTransaction {
  pending = 0;
  error: { message: string } | null = null;
  onerror: ((event: any) => void) | null = null;
  constructor(private readonly database: FakeDatabaseData, private readonly failures: FakeFactoryFailures) {}

  objectStore(name: string): FakeObjectStore {
    const data = this.database.stores.get(name);
    if (!data) throw new Error(`NotFoundError: no object store "${name}"`);
    return new FakeObjectStore(data, this, this.failures);
  }

  /** Resolves once every outstanding cursor request has finished. */
  async settled(): Promise<void> {
    while (this.pending > 0) await Promise.resolve();
  }
}

class FakeObjectStore {
  constructor(
    private readonly data: FakeStoreData,
    private readonly tx: FakeTransaction,
    private readonly failures: FakeFactoryFailures,
  ) {}

  createIndex(name: string, keyPath: string, options: { unique: boolean }): void {
    this.data.indexes.set(name, { keyPath, unique: options.unique });
  }

  /** Runs `work` in a microtask so callers can attach handlers first. */
  private request(work: () => any): FakeRequest {
    const req = new FakeRequest();
    queueMicrotask(() => {
      if (this.failures.transactions) {
        this.failures.transactions = false;
        this.tx.error = { message: "transaction aborted" };
        this.tx.onerror?.({ target: this.tx });
      } else if (this.failures.requests) {
        this.failures.requests = false;
        req.error = { message: "request refused" };
        req.onerror?.({ target: req });
      } else {
        req.result = work();
        req.onsuccess?.({ target: req });
      }
    });
    return req;
  }

  get(key: unknown): FakeRequest {
    return this.request(() => this.data.rows.get(key));
  }

  getAll(): FakeRequest {
    return this.request(() => [...this.data.rows.values()]);
  }

  put(record: any): FakeRequest {
    return this.request(() => {
      this.data.rows.set(record[this.data.keyPath], record);
    });
  }

  delete(key: unknown): FakeRequest {
    return this.request(() => {
      this.data.rows.delete(key);
    });
  }

  /** Delivers each row to onsuccess in turn, then a final null cursor. */
  openCursor(): FakeRequest {
    const req = new FakeRequest();
    const rows = [...this.data.rows.values()];
    let index = 0;
    this.tx.pending += 1;
    const deliver = (): void => {
      queueMicrotask(() => {
        if (index < rows.length) {
          req.result = { value: rows[index++], continue: deliver };
        } else {
          req.result = null;
        }
        req.onsuccess?.({ target: req });
        if (req.result === null) this.tx.pending -= 1;
      });
    };
    deliver();
    return req;
  }
}

class FakeDatabase {
  closed = false;
  readonly objectStoreNames = {
    contains: (name: string): boolean => this.data.stores.has(name),
  };
  constructor(private readonly data: FakeDatabaseData, private readonly failures: FakeFactoryFailures) {}

  createObjectStore(name: string, options: { keyPath: string }): FakeObjectStore {
    const store: FakeStoreData = { keyPath: options.keyPath, rows: new Map(), indexes: new Map() };
    this.data.stores.set(name, store);
    return new FakeObjectStore(store, new FakeTransaction(this.data, this.failures), this.failures);
  }

  deleteObjectStore(name: string): void {
    this.data.stores.delete(name);
  }

  transaction(storeName: string, _mode: string): FakeTransaction {
    if (!this.data.stores.has(storeName)) throw new Error(`NotFoundError: no object store "${storeName}"`);
    return new FakeTransaction(this.data, this.failures);
  }

  close(): void {
    this.closed = true;
  }
}

interface FakeFactoryFailures {
  open: boolean;
  requests: boolean;
  transactions: boolean;
}

export class FakeIndexedDBFactory {
  private readonly databases = new Map<string, FakeDatabaseData>();
  readonly failures: FakeFactoryFailures = { open: false, requests: false, transactions: false };
  /** Every connection handed out, so tests can check close() was called. */
  readonly connections: FakeDatabase[] = [];

  /** The names of the object stores currently in a database. */
  storeNames(dbName: string): string[] {
    return [...(this.databases.get(dbName)?.stores.keys() ?? [])];
  }

  /** The schema of one store, for index assertions. */
  indexesOf(dbName: string, storeName: string): Record<string, { keyPath: string; unique: boolean }> {
    return Object.fromEntries(this.databases.get(dbName)?.stores.get(storeName)?.indexes ?? []);
  }

  open(name: string, version?: number): any {
    const req = new FakeRequest();
    const wanted = version ?? 1;
    queueMicrotask(async () => {
      if (this.failures.open) {
        this.failures.open = false;
        req.error = { message: "open refused" };
        req.onerror?.({ target: req });
        return;
      }
      let data = this.databases.get(name);
      const needsUpgrade = !data || data.version < wanted;
      if (!data) {
        data = { version: wanted, stores: new Map() };
        this.databases.set(name, data);
      }
      const db = new FakeDatabase(data, this.failures);
      this.connections.push(db);
      req.result = db;
      if (needsUpgrade) {
        data.version = wanted;
        const tx = new FakeTransaction(data, this.failures);
        req.transaction = tx;
        req.onupgradeneeded?.({ target: req });
        await tx.settled();
      }
      req.onsuccess?.({ target: req });
    });
    return req;
  }
}
