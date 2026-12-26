/**
 * Copy native byte slots before judging or retaining data. This adapts the
 * reviewed generator guard, with a zero-length-capable snapshot role. Copying a
 * detached zero-length view throws, unlike copying a genuine empty snapshot.
 * No caller length/buffer/iterator/tag property participates.
 */
import { refuse } from "./errors.js";
const nativeArray = Object.getPrototypeOf(Uint8Array.prototype);
const elementKind = Object.getOwnPropertyDescriptor(nativeArray, Symbol.toStringTag)!.get!;
const nativeLength = Object.getOwnPropertyDescriptor(nativeArray, "byteLength")!.get!;
const nativeBuffer = Object.getOwnPropertyDescriptor(nativeArray, "buffer")!.get!;
const ordinaryLength = Object.getOwnPropertyDescriptor(ArrayBuffer.prototype, "byteLength")!.get!;

function copy(input: unknown, maximum: number): Uint8Array {
  if (!ArrayBuffer.isView(input) || Object.getPrototypeOf(input) !== Uint8Array.prototype) refuse("InvalidRequest");
  if (Reflect.apply(elementKind, input, []) !== "Uint8Array") refuse("InvalidRequest");
  const size: number = Reflect.apply(nativeLength, input, []);
  if (size > maximum) refuse("InvalidRequest");
  const buffer: unknown = Reflect.apply(nativeBuffer, input, []);
  try {
    Reflect.apply(ordinaryLength, buffer, []);
    return new Uint8Array(input as Uint8Array);
  } catch { refuse("InvalidRequest"); }
}
export function copySnapshotBytes(input: unknown): Uint8Array { return copy(input, 8388608); }
/** maximum comes only from the already validated private read reservation. */
export function copyReadBytes(input: unknown, maximum: number): Uint8Array { return copy(input, maximum); }
Object.freeze(copySnapshotBytes);
Object.freeze(copyReadBytes);
