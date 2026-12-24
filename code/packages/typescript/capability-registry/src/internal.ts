/**
 * # One private registry instance, separate issuer authority
 *
 * This module owns both registration and verification. The root package
 * exports verify only; the privileged host entry constructs selected memory.
 * Private source factories are trusted composition, never a public backend
 * option or a claim of isolation from arbitrary same-realm code. Export-map
 * discipline still needs the independent closure/effect checks before a
 * generated library guard can be activated.
 */
import { copyReadBytes, copySnapshotBytes } from "./bytes.js";
import { refuse } from "./errors.js";

type ReadError = "InvalidRequest" | "Denied" | "Closed" | "BudgetExceeded" | "Busy" | "Interrupted" | "Io" | "Unsupported";
type Failure = Readonly<{ kind: "error"; error: ReadError }>;
type ReadOutcome = Readonly<{ kind: "data"; bytes: Uint8Array; eof: boolean }> | Failure;
type CloseOutcome = Readonly<{ kind: "closed" }> | Failure;
export interface Limits { readonly readBytes: number; readonly reservedBytes: number; readonly readAttempts: number; }
export interface SnapshotGrantRecord {
  readonly kind: "snapshot-read-grant-v1"; readonly profile: "single-snapshot-read-v1";
  readonly category: "fs"; readonly actions: readonly ["read"]; readonly resourceLabel: string;
  readonly origin: "sim"; readonly limits: Readonly<Limits>;
}
export interface IssuedSnapshot { readonly binding: object; readonly handle: unknown; }
export interface MemorySnapshotIssuer {
  issue(readBytes: number, reservedBytes: number, readAttempts: number): Readonly<IssuedSnapshot>;
}
export interface TrustedSnapshotReader {
  read(cursor: number, requested: number): Promise<unknown>;
  close(): Promise<unknown>;
}
export interface TrustedSnapshotSource { newReader(): TrustedSnapshotReader; }
type SourceFactory = (ownedSnapshot: Uint8Array) => TrustedSnapshotSource;
interface ReaderRecord {
  issuer: IssuerRecord; context?: object;
  metadata: SnapshotGrantRecord; snapshot: Uint8Array; cursor: number; eof: boolean;
  remainingBytes: number; remainingAttempts: number; pending: boolean; terminal: boolean; closed: boolean;
  provider: object; sourceRead: Function; sourceClose: Function; closePromise?: Promise<CloseOutcome>;
}
interface IssuerRecord {
  label: string; limits: Limits; bytes: number; attempts: number; slots: number;
  snapshot: Uint8Array; source: object; newReader: Function;
}
const issuers = new WeakMap<object, IssuerRecord>();
const handles = new WeakMap<object, ReaderRecord>();
const bindings = new WeakMap<object, ReaderRecord>();
const contexts = new WeakMap<object, ReaderRecord>();

function frozenRecord<T extends object>(value: T): Readonly<T> {
  return Object.freeze(Object.assign(Object.create(null), value)) as Readonly<T>;
}
function failure(error: ReadError): Failure { return Object.freeze({ kind: "error", error }); }
function data(bytes: Uint8Array, eof: boolean): ReadOutcome { return Object.freeze({ kind: "data", bytes, eof }); }
function closed(): CloseOutcome { return Object.freeze({ kind: "closed" }); }
function object(value: unknown): value is object { return typeof value === "object" && value !== null; }
function positive(value: unknown, maximum: number): value is number {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 1 && value <= maximum;
}

/**
 * Inspect owned data descriptors without invoking result getters. Source
 * objects are still trusted composition: this is not a detector of arbitrary
 * hostile Proxy traps or a sandbox for provider code.
 */
function fields(value: unknown, keys: readonly string[]): Record<string, unknown> | undefined {
  if (!object(value)) return undefined;
  const prototype = Object.getPrototypeOf(value);
  if (prototype !== null && prototype !== Object.prototype) return undefined;
  const descriptors = Object.getOwnPropertyDescriptors(value);
  if (Reflect.ownKeys(descriptors).length !== keys.length) return undefined;
  const result = Object.create(null) as Record<string, unknown>;
  for (const key of keys) {
    const descriptor = descriptors[key];
    if (!descriptor || !Object.hasOwn(descriptor, "value")) return undefined;
    result[key] = descriptor.value;
  }
  return result;
}

/** This helper exposes identity/scope metadata, not a caller-selectable guard. */
export function verifySnapshotReadHandle(handle: unknown, expectedBinding: unknown): SnapshotGrantRecord | undefined {
  if (arguments.length !== 2 || !object(handle) || !object(expectedBinding)) return undefined;
  const record = handles.get(handle);
  if (!record || bindings.get(expectedBinding) !== record || record.closed || record.terminal) return undefined;
  return record.metadata;
}

/**
 * A context is only an opaque identity, intentionally constructible by anyone.
 * Trusted issuer possession plus a fresh private pair authorizes registration;
 * no shape, property access or proxy inspection participates in this decision.
 * Checks precede both writes, with no callback/reentrancy point between them.
 */
export function registerSnapshotContext(issuer: unknown, context: unknown, handle: unknown, binding: unknown): void {
  if (arguments.length !== 4) refuse("InvalidRequest");
  const root = object(issuer) ? issuers.get(issuer) : undefined;
  if (!root) refuse("Denied");
  if (!object(context)) refuse("InvalidRequest");
  if (!object(handle) || !object(binding)) refuse("Denied");
  const record = handles.get(handle);
  if (!record || record.issuer !== root || bindings.get(binding) !== record) refuse("Denied");
  if (contexts.has(context) || record.context !== undefined || record.pending || record.terminal || record.closed
      || record.closePromise !== undefined || record.eof || record.cursor !== 0
      || record.remainingBytes !== record.metadata.limits.reservedBytes
      || record.remainingAttempts !== record.metadata.limits.readAttempts) refuse("Denied");
  contexts.set(context, record);
  record.context = context;
}

/** Read-only lookup never delegates to a caller-selected expected binding. */
export function verifySnapshotReadContext(handle: unknown, context: unknown): SnapshotGrantRecord | undefined {
  if (arguments.length !== 2 || !object(handle) || !object(context)) return undefined;
  const record = handles.get(handle);
  if (!record || contexts.get(context) !== record || record.context !== context || record.closed || record.terminal) return undefined;
  return record.metadata;
}

function inspectRead(record: ReaderRecord, requested: number, result: unknown): ReadOutcome {
  const error = fields(result, ["kind", "error"]);
  if (error?.kind === "error") {
    if (error.error === "Denied" || error.error === "Interrupted" || error.error === "Unsupported" || error.error === "Io") {
      return failure(error.error);
    }
    return failure("Io");
  }
  const row = fields(result, ["kind", "bytes", "eof"]);
  if (!row || row.kind !== "data" || typeof row.eof !== "boolean") return failure("Io");
  const bytes = copyReadBytes(row.bytes, requested);
  if ((bytes.length === 0 && !row.eof) || bytes.length > record.snapshot.length - record.cursor
      || (row.eof && record.cursor + bytes.length !== record.snapshot.length)) return failure("Io");
  for (let i = 0; i < bytes.length; i++) {
    if (bytes[i] !== record.snapshot[record.cursor + i]) return failure("Io");
  }
  record.cursor += bytes.length;
  record.eof = row.eof;
  return data(bytes, row.eof);
}

function makeHandle(record: ReaderRecord): object {
  let handle: object;
  function read(this: unknown, requested: number): Promise<ReadOutcome> {
    if (this !== handle || handles.get(handle) !== record) return Promise.resolve(failure("Denied"));
    if (record.closed || record.terminal) return Promise.resolve(failure("Closed"));
    // D21c v1 puts request validation BEFORE Busy. No coercion or provider work.
    if (arguments.length !== 1 || !positive(requested, record.metadata.limits.readBytes)) {
      return Promise.resolve(failure("InvalidRequest"));
    }
    if (record.pending) return Promise.resolve(failure("Busy"));
    if (record.remainingAttempts < 1 || record.remainingBytes < requested) return Promise.resolve(failure("BudgetExceeded"));
    record.remainingAttempts--;
    record.remainingBytes -= requested;
    record.pending = true;
    const operation = record.eof
      ? Promise.resolve(data(new Uint8Array(), true))
      : Promise.resolve().then(() => Reflect.apply(record.sourceRead, record.provider, [record.cursor, requested]))
        .then(result => inspectRead(record, requested, result), () => failure("Io"));
    return operation.then(outcome => {
      record.pending = false;
      if (outcome.kind === "error") record.terminal = true;
      return outcome;
    }, () => {
      record.pending = false; record.terminal = true;
      return failure("Io");
    });
  }
  function close(this: unknown): Promise<CloseOutcome> {
    if (this !== handle || handles.get(handle) !== record) return Promise.resolve(failure("Denied"));
    if (arguments.length !== 0) return Promise.resolve(failure("InvalidRequest"));
    if (record.pending) return Promise.resolve(failure("Busy"));
    if (record.closePromise) return record.closePromise;
    record.closed = true;
    // Assign the stored Promise before cleanup runs, including any reentrancy.
    record.closePromise = Promise.resolve().then(() => Reflect.apply(record.sourceClose, record.provider, []))
      .then(result => fields(result, ["kind"])?.kind === "closed" ? closed() : failure("Io"), () => failure("Io"))
      .then(outcome => outcome, () => failure("Io"));
    return record.closePromise;
  }
  Object.freeze(read); Object.freeze(close);
  handle = frozenRecord({ read, close });
  handles.set(handle, record);
  return handle;
}

/**
 * Private composition seam. Public host code supplies only the fixed memory
 * implementation; owned tests supply closed-mode sources. Snapshot bytes and
 * provider bytes have different owned copies, so even an altered source copy
 * cannot silently change the captured memory resource.
 */
export function createTrustedSnapshotIssuer(snapshotBytes: Uint8Array, resourceLabel: string, readBytes: number,
  reservedBytes: number, readAttempts: number, factory: SourceFactory): MemorySnapshotIssuer {
  if (arguments.length !== 6 || typeof resourceLabel !== "string" || !/^[a-z][a-z0-9_-]{0,63}$/.test(resourceLabel)
      || !positive(readBytes, 65536) || !positive(reservedBytes, 8388608) || !positive(readAttempts, 4096)
      || readBytes > reservedBytes) refuse("InvalidRequest");
  const snapshot = copySnapshotBytes(snapshotBytes);
  let source: object, newReader: Function;
  try {
    const produced: unknown = factory(new Uint8Array(snapshot));
    const row = fields(produced, ["newReader"]);
    if (!row || typeof row.newReader !== "function") refuse("Io");
    source = produced as object; newReader = row.newReader;
  } catch { refuse("Io"); }
  const root: IssuerRecord = { label: resourceLabel, limits: { readBytes, reservedBytes, readAttempts },
    bytes: reservedBytes, attempts: readAttempts, slots: 0, snapshot, source, newReader };
  let authority: MemorySnapshotIssuer;
  function issue(this: unknown, childRead: number, childBytes: number, childAttempts: number): Readonly<IssuedSnapshot> {
    if (this !== authority || issuers.get(authority) !== root) refuse("Denied");
    if (arguments.length !== 3 || !positive(childRead, root.limits.readBytes)
        || !positive(childBytes, root.limits.reservedBytes) || !positive(childAttempts, root.limits.readAttempts)
        || childRead > childBytes) refuse("InvalidRequest");
    if (root.slots >= 64 || root.bytes < childBytes || root.attempts < childAttempts) refuse("BudgetExceeded");
    root.bytes -= childBytes; root.attempts -= childAttempts; root.slots++;
    let provider: object, sourceRead: Function, sourceClose: Function;
    try {
      const produced: unknown = Reflect.apply(root.newReader, root.source, []);
      const row = fields(produced, ["read", "close"]);
      if (!row || typeof row.read !== "function" || typeof row.close !== "function") refuse("Io");
      provider = produced as object; sourceRead = row.read; sourceClose = row.close;
    } catch { refuse("Io"); }
    const metadata = frozenRecord<SnapshotGrantRecord>({
      kind: "snapshot-read-grant-v1", profile: "single-snapshot-read-v1", category: "fs",
      actions: Object.freeze(["read"] as const), resourceLabel: root.label, origin: "sim",
      limits: frozenRecord({ readBytes: childRead, reservedBytes: childBytes, readAttempts: childAttempts }),
    });
    const record: ReaderRecord = { issuer: root, metadata, snapshot: root.snapshot, cursor: 0, eof: false,
      remainingBytes: childBytes, remainingAttempts: childAttempts, pending: false, terminal: false, closed: false,
      provider, sourceRead, sourceClose };
    const handle = makeHandle(record);
    const binding = frozenRecord({});
    bindings.set(binding, record);
    return frozenRecord({ binding, handle });
  }
  Object.freeze(issue);
  authority = frozenRecord({ issue });
  issuers.set(authority, root);
  return authority;
}
Object.freeze(verifySnapshotReadHandle);
Object.freeze(verifySnapshotReadContext);
Object.freeze(registerSnapshotContext);
Object.freeze(createTrustedSnapshotIssuer);
