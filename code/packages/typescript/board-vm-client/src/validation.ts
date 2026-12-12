import { BoardVmError } from "./errors.js";
import { types as utilTypes } from "node:util";

const typedArrayLengthGetter = Object.getOwnPropertyDescriptor(
  Object.getPrototypeOf(Uint8Array.prototype),
  "length",
)?.get;
const typedArrayBufferGetter = Object.getOwnPropertyDescriptor(
  Object.getPrototypeOf(Uint8Array.prototype),
  "buffer",
)?.get;
const typedArrayByteOffsetGetter = Object.getOwnPropertyDescriptor(
  Object.getPrototypeOf(Uint8Array.prototype),
  "byteOffset",
)?.get;
const arrayBufferResizableGetter = Object.getOwnPropertyDescriptor(ArrayBuffer.prototype, "resizable")?.get;
const arrayBufferDetachedGetter = Object.getOwnPropertyDescriptor(ArrayBuffer.prototype, "detached")?.get;
const sharedArrayBufferGrowableGetter = typeof SharedArrayBuffer === "undefined"
  ? undefined
  : Object.getOwnPropertyDescriptor(SharedArrayBuffer.prototype, "growable")?.get;
const defineOwnProperty = Object.defineProperty;

export const PROTOCOL_VERSION = 1;
export const MAX_U8 = 0xff;
export const MAX_U16 = 0xffff;
export const MAX_U32 = 0xffff_ffff;
export const DEFAULT_MAX_FRAME_PAYLOAD = 4096;
export const SESSION_MAX_FRAME_PAYLOAD = 4096;
export const MAX_FRAME_PAYLOAD = MAX_U16;
export const RAW_HEADER_MAX_BYTES = 5 + 5;
export const FRAME_CRC_BYTES = 2;

export function requireInteger(value: unknown, min: number, max: number, label: string): number {
  if (typeof value !== "number" || !Number.isInteger(value) || value < min || value > max) {
    throw new BoardVmError("InvalidField", `${label} must be an integer from ${min} through ${max}`);
  }
  return value;
}

export function requireByte(value: unknown, label: string): number {
  return requireInteger(value, 0, MAX_U8, label);
}

export function requireU16(value: unknown, label: string): number {
  return requireInteger(value, 0, MAX_U16, label);
}

export function requireU32(value: unknown, label: string): number {
  return requireInteger(value, 0, MAX_U32, label);
}

export function requireFrameLimit(value: unknown, label = "maxFramePayload"): number {
  return requireInteger(value, 1, MAX_FRAME_PAYLOAD, label);
}

export function requireSessionFrameLimit(value: unknown, label = "maxFramePayload"): number {
  return requireInteger(value, 1, SESSION_MAX_FRAME_PAYLOAD, label);
}

export function requireString(value: unknown, label: string): string {
  if (typeof value !== "string") throw new BoardVmError("InvalidField", `${label} must be a string`);
  for (let i = 0; i < value.length; i += 1) {
    const unit = value.charCodeAt(i);
    if (unit >= 0xd800 && unit <= 0xdbff) {
      const next = value.charCodeAt(i + 1);
      if (!(next >= 0xdc00 && next <= 0xdfff)) {
        throw new BoardVmError("InvalidField", `${label} contains an unpaired UTF-16 surrogate`);
      }
      i += 1;
    } else if (unit >= 0xdc00 && unit <= 0xdfff) {
      throw new BoardVmError("InvalidField", `${label} contains an unpaired UTF-16 surrogate`);
    }
  }
  return value;
}

export function assertUint8Array(value: unknown, label: string): asserts value is Uint8Array {
  if (!isUint8Array(value)) {
    throw new BoardVmError("InvalidField", `${label} must be a fixed-size Uint8Array, Buffer, or fixed-size shared view`);
  }
}

export function isUint8Array(value: unknown): value is Uint8Array {
  if (!utilTypes.isUint8Array(value)) return false;
  if (!typedArrayBufferGetter) return false;
  try {
    const backing = typedArrayBufferGetter.call(value) as ArrayBufferLike;
    if (utilTypes.isSharedArrayBuffer(backing)) {
      return sharedArrayBufferGrowableGetter !== undefined
        && sharedArrayBufferGrowableGetter.call(backing) === false;
    }
    return utilTypes.isArrayBuffer(backing)
      && arrayBufferResizableGetter !== undefined
      && arrayBufferResizableGetter.call(backing) === false
      && arrayBufferDetachedGetter !== undefined
      && arrayBufferDetachedGetter.call(backing) === false;
  } catch {
    return false;
  }
}

export function uint8ArrayLength(value: Uint8Array): number {
  if (!typedArrayLengthGetter) throw new BoardVmError("InvalidField", "Uint8Array length intrinsic is unavailable");
  return typedArrayLengthGetter.call(value) as number;
}

export function copyUint8Array(value: Uint8Array, length?: number): Uint8Array {
  assertUint8Array(value, "input");
  const actualLength = uint8ArrayLength(value);
  const copyLength = length === undefined ? actualLength : length;
  if (!Number.isSafeInteger(copyLength) || copyLength < 0 || copyLength > actualLength) {
    throw new BoardVmError("InvalidField", "copy length is outside the input view");
  }
  if (!typedArrayBufferGetter || !typedArrayByteOffsetGetter) {
    throw new BoardVmError("InvalidField", "Uint8Array backing-store intrinsics are unavailable");
  }
  const backing = typedArrayBufferGetter.call(value) as ArrayBufferLike;
  const byteOffset = typedArrayByteOffsetGetter.call(value) as number;
  const copy = new Uint8Array(copyLength);
  const boundedView = new Uint8Array(backing, byteOffset, copyLength);
  Uint8Array.prototype.set.call(copy, boundedView);
  return copy;
}

export function requireObjectFields(
  value: unknown,
  requiredFields: readonly string[],
  label: string,
  allowedFields: readonly string[] = requiredFields,
): Record<string, unknown> {
  if (value === null || typeof value !== "object") {
    throw new BoardVmError("InvalidField", `${label} must be a plain record`);
  }
  try {
    if (utilTypes.isProxy(value)) {
      throw new BoardVmError("InvalidField", `${label} must not be a Proxy`);
    }
    if (Array.isArray(value)) throw new BoardVmError("InvalidField", `${label} must be a plain record`);
    const prototype = Object.getPrototypeOf(value);
    if (prototype !== Object.prototype && prototype !== null) {
      throw new BoardVmError("InvalidField", `${label} must not inherit fields`);
    }
    const keys = Reflect.ownKeys(value);
    if (keys.some((key) => typeof key !== "string" || !allowedFields.includes(key))) {
      throw new BoardVmError("InvalidField", `${label} contains an unknown field`);
    }
    const result = Object.create(null) as Record<string, unknown>;
    for (const field of allowedFields) {
      const descriptor = Object.getOwnPropertyDescriptor(value, field);
      if (!descriptor) {
        if (requiredFields.includes(field)) throw new BoardVmError("InvalidField", `${label}.${field} is required`);
        continue;
      }
      if (!("value" in descriptor)) {
        throw new BoardVmError("InvalidField", `${label}.${field} must be an own data field`);
      }
      defineOwnProperty(result, field, {
        value: descriptor.value as unknown,
        writable: true,
        enumerable: true,
        configurable: true,
      });
    }
    return result;
  } catch (error) {
    if (error instanceof BoardVmError) throw error;
    throw new BoardVmError("InvalidField", `${label} could not be inspected`, undefined, { cause: error });
  }
}
