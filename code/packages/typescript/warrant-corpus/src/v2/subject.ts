/**
 * # Calling a resolved Warrant v2 subject with a closed scalar ABI
 *
 * The session/S7b loader will eventually resolve source paths and own the
 * corpus run. This module is the smaller call boundary beneath that session:
 * it accepts only a parser-minted binding and a loader-minted corpus, freezes
 * the selected callable set, converts exact canonical values, and counts the
 * actual function entry. It never imports a subject or reads a path.
 */
import { BindingArgumentError, BindingInvalid, validateV2Binding, type ParsedV2Binding, type V2BindingHost } from "./binding.ts";
import { bindingSnapshotForSubject, type V2Corpus } from "./corpus.ts";
import { readOp, type OpSig } from "./ir.ts";
import { fixedRange, type Value, U64_MAX } from "./values.ts";
import type { Ty } from "./types.ts";
import { types as utilTypes } from "node:util";

const MAX_EXPORT_ENTRIES = 65_536;

const MAP_GET = Map.prototype.get;
const MAP_SIZE = Object.getOwnPropertyDescriptor(Map.prototype, "size")?.get;
const ARRAY_BUFFER_LENGTH = Object.getOwnPropertyDescriptor(ArrayBuffer.prototype, "byteLength")?.get;
const ARRAY_BUFFER_RESIZABLE = Object.getOwnPropertyDescriptor(ArrayBuffer.prototype, "resizable")?.get;
const TYPED_ARRAY_PROTO = Object.getPrototypeOf(Uint8Array.prototype) as object;
const TYPED_ARRAY_TAG = Object.getOwnPropertyDescriptor(TYPED_ARRAY_PROTO, Symbol.toStringTag)?.get;
const TYPED_ARRAY_LENGTH = Object.getOwnPropertyDescriptor(TYPED_ARRAY_PROTO, "byteLength")?.get;
const TYPED_ARRAY_BUFFER = Object.getOwnPropertyDescriptor(TYPED_ARRAY_PROTO, "buffer")?.get;
const TYPED_ARRAY_OFFSET = Object.getOwnPropertyDescriptor(TYPED_ARRAY_PROTO, "byteOffset")?.get;
const DATA_VIEW = DataView;
const PROMISE_THEN = Promise.prototype.then;
const REFLECT_APPLY = Reflect.apply;

/** An accepted binding/corpus contract that this bounded call adapter cannot invoke. */
export class SubjectSetupError extends Error {
  readonly code: "unsupported-contract" | "export-resolution";
  constructor(code: "unsupported-contract" | "export-resolution") {
    super(code === "unsupported-contract" ? "subject operation is outside the supported call contract" : "a resolved subject export is missing or not callable");
    this.name = "SubjectSetupError";
    this.code = code;
  }
}

/** The two existing subject-call outcomes from VER04i; not v2 kit error codes. */
export class SubjectCallError extends Error {
  readonly code: "type-mismatch" | "unexpected-error";
  constructor(code: "type-mismatch" | "unexpected-error") {
    super(code === "type-mismatch" ? "the subject returned a value outside its declared host representation" : "the subject threw during invocation");
    this.name = "SubjectCallError";
    this.code = code;
  }
}

export interface V2Subject {
  call(op: string, args: readonly Value[]): Value;
  callsTo(op: string): number;
}

interface Operation {
  readonly sig: OpSig;
  readonly fn: (...args: unknown[]) => unknown;
  readonly supported: boolean;
  calls: number;
}

function ownPlainRecord(value: unknown): value is Record<string, unknown> {
  if (typeof value !== "object" || value === null || Array.isArray(value)) return false;
  try {
    const proto = Object.getPrototypeOf(value);
    return proto === Object.prototype || proto === null;
  } catch { return false; }
}

function canonicalRepresentation(ty: Ty, result: boolean): string | undefined {
  switch (ty.k) {
    case "Bool": return "boolean";
    case "U": return ty.w <= 32 ? "number" : "bigint";
    case "I": return ty.w <= 32 ? "number" : "bigint";
    case "Nat": return "bigint";
    case "Bytes": return !result && ty.n === null ? "Uint8Array" : undefined;
    default: return undefined;
  }
}

function supportedSignature(op: OpSig, raw: Record<string, unknown>, normalized: Record<string, unknown>, normalizedValues: Record<string, unknown>): boolean {
  if (op.widthParams.length > 0 || Object.hasOwn(raw, "ensures")) return false;
  if (Array.isArray(raw["inout"]) && raw["inout"].length > 0) return false;
  if (raw["fresh"] === true || Object.hasOwn(normalized, "fresh") || Object.hasOwn(normalized, "inout") || Object.hasOwn(normalized, "width")) return false;
  const argReprs = op.params.map((param) => canonicalRepresentation(param.ty, false));
  const retRepr = canonicalRepresentation(op.ret, true);
  if (argReprs.some((repr) => repr === undefined) || retRepr === undefined) return false;
  const valueName = (ty: Ty): string | undefined => {
    if (ty.k === "Bool") return "Bool";
    if (ty.k === "Bytes") return "Bytes";
    if (ty.k === "Nat") return "Nat";
    if (ty.k === "U") return `U${ty.w}`;
    if (ty.k === "I") return `I${ty.w}`;
    return undefined;
  };
  for (let index = 0; index < op.params.length; index += 1) {
    const name = valueName(op.params[index]!.ty);
    if (name === undefined || normalizedValues[name] !== argReprs[index]) return false;
  }
  const resultName = valueName(op.ret);
  if (resultName === undefined || normalizedValues[resultName] !== retRepr) return false;
  const argOverride = normalized["args"];
  if (argOverride !== undefined) {
    if (!Array.isArray(argOverride) || argOverride.length !== argReprs.length) return false;
    for (let i = 0; i < argReprs.length; i += 1) if (argOverride[i] !== argReprs[i]) return false;
  }
  return normalized["ret"] === undefined || normalized["ret"] === retRepr;
}

function resolveFunctions(exports: Map<string, unknown>, required: readonly string[]): Map<string, (...args: unknown[]) => unknown> {
  try {
    if (typeof exports !== "object" || exports === null || utilTypes.isProxy(exports) || Object.getPrototypeOf(exports) !== Map.prototype || MAP_SIZE === undefined) {
      throw new BindingArgumentError();
    }
  } catch { throw new BindingArgumentError(); }
  let size: number;
  try { size = MAP_SIZE.call(exports) as number; } catch { throw new BindingArgumentError(); }
  if (!Number.isSafeInteger(size) || size < 0 || size > MAX_EXPORT_ENTRIES) throw new BindingArgumentError();
  if (Object.hasOwn(exports, "get") || Object.hasOwn(exports, "entries") || Object.hasOwn(exports, Symbol.iterator)) {
    throw new BindingArgumentError();
  }

  const resolved = new Map<string, (...args: unknown[]) => unknown>();
  for (const name of required) {
    const value = MAP_GET.call(exports, name) as unknown;
    if (typeof value !== "function") throw new SubjectSetupError("export-resolution");
    resolved.set(name, value as (...args: unknown[]) => unknown);
  }
  return resolved;
}

function denseArguments(input: unknown, arity: number): unknown[] {
  try {
    if (typeof input !== "object" || input === null || utilTypes.isProxy(input)) throw new BindingArgumentError();
    if (!Array.isArray(input)) throw new BindingArgumentError();
    if (Object.getPrototypeOf(input) !== Array.prototype) throw new BindingArgumentError();
    const lengthDescriptor = Object.getOwnPropertyDescriptor(input, "length");
    if (lengthDescriptor === undefined || !Object.hasOwn(lengthDescriptor, "value")) throw new BindingArgumentError();
    const length = lengthDescriptor.value;
    if (!Number.isSafeInteger(length) || length < 0 || length !== arity) throw new BindingArgumentError();
    const keys = Reflect.ownKeys(input);
    if (keys.length !== length + 1 || keys.some((key) => typeof key !== "string")) throw new BindingArgumentError();
    const descriptors = Object.getOwnPropertyDescriptors(input) as Record<string, PropertyDescriptor>;
    const result: unknown[] = [];
    for (let index = 0; index < length; index += 1) {
      const descriptor = descriptors[String(index)];
      if (descriptor === undefined || !Object.hasOwn(descriptor, "value")) throw new BindingArgumentError();
      result.push(descriptor.value);
    }
    return result;
  } catch { throw new BindingArgumentError(); }
}

function copyBytes(input: unknown): Uint8Array {
  if (typeof input !== "object" || input === null || utilTypes.isProxy(input)) throw new BindingArgumentError();
  let length: number;
  let buffer: ArrayBuffer;
  let offset: number;
  try {
    if (Object.getPrototypeOf(input) !== Uint8Array.prototype || TYPED_ARRAY_TAG!.call(input) !== "Uint8Array") throw new BindingArgumentError();
    length = TYPED_ARRAY_LENGTH!.call(input) as number;
    buffer = TYPED_ARRAY_BUFFER!.call(input) as ArrayBuffer;
    offset = TYPED_ARRAY_OFFSET!.call(input) as number;
  } catch { throw new BindingArgumentError(); }
  if (length > 4096) throw new BindingArgumentError();
  try {
    const byteLength = ARRAY_BUFFER_LENGTH!.call(buffer) as number;
    if (!Number.isSafeInteger(offset) || offset < 0 || byteLength < offset + length) throw new BindingArgumentError();
    if (ARRAY_BUFFER_RESIZABLE !== undefined && ARRAY_BUFFER_RESIZABLE.call(buffer) === true) throw new BindingArgumentError();
    new DATA_VIEW(buffer, offset, length);
  } catch { throw new BindingArgumentError(); }
  const copy = new Uint8Array(length);
  const view = input as Uint8Array;
  for (let index = 0; index < length; index += 1) copy[index] = view[index] as number;
  return copy;
}

function checkedInput(ty: Ty, value: unknown): unknown {
  switch (ty.k) {
    case "Bool":
      if (typeof value !== "boolean") throw new BindingArgumentError();
      return value;
    case "U":
    case "I": {
      if (ty.w <= 32) {
        if (typeof value !== "number" || !Number.isInteger(value) || Object.is(value, -0)) throw new BindingArgumentError();
        const [low, high] = fixedRange(ty.k, ty.w);
        if (value < Number(low) || value > Number(high)) throw new BindingArgumentError();
        return value;
      }
      if (typeof value !== "bigint") throw new BindingArgumentError();
      const [low, high] = fixedRange(ty.k, ty.w);
      if (value < low || value > high) throw new BindingArgumentError();
      return value;
    }
    case "Nat":
      if (typeof value !== "bigint" || value < 0n || value > U64_MAX) throw new BindingArgumentError();
      return value;
    case "Bytes":
      if (ty.n !== null) throw new SubjectSetupError("unsupported-contract");
      return copyBytes(value);
    default:
      throw new SubjectSetupError("unsupported-contract");
  }
}

function validHostResult(ty: Ty, value: unknown): Value {
  if (ty.k === "Bool") {
    if (typeof value === "boolean") return value;
  } else if (ty.k === "U" || ty.k === "I") {
    if (ty.w <= 32 && typeof value === "number" && Number.isInteger(value) && !Object.is(value, -0)) {
      const [low, high] = fixedRange(ty.k, ty.w);
      if (value >= Number(low) && value <= Number(high)) return value;
    } else if (ty.w === 64 && typeof value === "bigint") {
      const [low, high] = fixedRange(ty.k, ty.w);
      if (value >= low && value <= high) return value;
    }
  } else if (ty.k === "Nat" && typeof value === "bigint" && value >= 0n && value <= U64_MAX) {
    return value;
  }
  throw new SubjectCallError("type-mismatch");
}

function typeMismatch(): never {
  throw new SubjectCallError("type-mismatch");
}

/** Construct a scalar subject wrapper over an already resolved function map. */
export function makeV2Subject(
  binding: ParsedV2Binding,
  corpus: V2Corpus,
  host: V2BindingHost,
  exports: Map<string, unknown>,
): V2Subject {
  const snapshot = bindingSnapshotForSubject(corpus);
  const normalized = validateV2Binding(binding, { types: snapshot.types, ops: snapshot.ops }, host);
  if (normalized.lane !== "typescript" || normalized.module !== snapshot.module) throw new BindingArgumentError();

  const opRows = snapshot.ops as Record<string, unknown>;
  const normalizedOps = normalized.ops as Record<string, Record<string, unknown>>;
  const exportNames: string[] = [];
  for (const [name, row] of Object.entries(normalizedOps)) {
    if (!ownPlainRecord(row) || typeof row["export"] !== "string") throw new BindingArgumentError();
    exportNames.push(row["export"] as string);
  }
  const functions = resolveFunctions(exports, exportNames);
  const operations = new Map<string, Operation>();
  for (const [name, raw] of Object.entries(opRows)) {
    if (!ownPlainRecord(raw)) throw new BindingArgumentError();
    const sig = readOp(name, raw);
    const normalizedOp = normalizedOps[name];
    if (normalizedOp === undefined) throw new BindingInvalid("op-missing");
    const exportName = normalizedOp["export"] as string;
    const fn = functions.get(exportName);
    if (fn === undefined) throw new SubjectSetupError("export-resolution");
    operations.set(name, {
      sig,
      fn,
      supported: supportedSignature(sig, raw, normalizedOp, normalized.values),
      calls: 0,
    });
  }

  const call = (opName: string, rawArgs: readonly Value[]): Value => {
    if (typeof opName !== "string") throw new BindingArgumentError();
    const op = operations.get(opName);
    if (op === undefined) throw new BindingArgumentError();
    if (!op.supported) throw new SubjectSetupError("unsupported-contract");
    const args = denseArguments(rawArgs, op.sig.params.length);
    const converted: unknown[] = [];
    for (let index = 0; index < op.sig.params.length; index += 1) {
      converted.push(checkedInput(op.sig.params[index]!.ty, args[index]));
    }
    op.calls += 1;
    let result: unknown;
    try { result = REFLECT_APPLY(op.fn, undefined, converted); }
    catch { throw new SubjectCallError("unexpected-error"); }
    try {
      // Calling the captured intrinsic brand-checks without reading an object's
      // `.then` property. Under the trusted-host contract, returned promises are
      // ordinary same-realm promises with standard constructor/species.
      const pending = PROMISE_THEN.call(result as Promise<unknown>, undefined, () => undefined);
      void pending;
      typeMismatch();
    } catch (error) {
      if (error instanceof SubjectCallError) throw error;
      // A non-Promise throws the intrinsic brand-check TypeError here. A native
      // Promise whose species is decorated is outside the trusted-host contract.
      if (error instanceof TypeError) return validHostResult(op.sig.ret, result);
      typeMismatch();
    }
  };

  return Object.freeze({
    call,
    callsTo(op: string): number {
      if (typeof op !== "string") throw new BindingArgumentError();
      const row = operations.get(op);
      if (row === undefined) throw new BindingArgumentError();
      return row.calls;
    },
  });
}
