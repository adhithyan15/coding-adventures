/** Fixed consumer byte bounds share the same reviewed native brand/ownership rules. */
import { refuse } from "./errors.js";

// Read native slots, never caller-defined .length/.buffer/iteration properties.
// isView rejects Proxy wrappers before getPrototypeOf is reached. The byte cap
// is checked before the owned copy is allocated; shared buffers are refused.
const nativeArray = Object.getPrototypeOf(Uint8Array.prototype);
const nativeElementKind = Object.getOwnPropertyDescriptor(nativeArray, Symbol.toStringTag)!.get!;
const nativeLength = Object.getOwnPropertyDescriptor(nativeArray, "byteLength")!.get!;
const nativeBuffer = Object.getOwnPropertyDescriptor(nativeArray, "buffer")!.get!;
const ordinaryBufferLength = Object.getOwnPropertyDescriptor(ArrayBuffer.prototype, "byteLength")!.get!;

function ownBytes(input: Uint8Array, cap: number): Uint8Array {
  if (!ArrayBuffer.isView(input) || Object.getPrototypeOf(input) !== Uint8Array.prototype) refuse("input");
  // A different view can adopt this prototype. The native tag getter reads
  // internal element kind without invoking a caller-owned Symbol.toStringTag.
  // Check it BEFORE any getter that rejects DataView, or conversion that would
  // reinterpret Number elements / throw on BigInt-content views.
  if (Reflect.apply(nativeElementKind, input, []) !== "Uint8Array") refuse("input");
  const size: number = Reflect.apply(nativeLength, input, []);
  if (size < 1 || size > cap) refuse("input");
  const buffer: unknown = Reflect.apply(nativeBuffer, input, []);
  // instanceof follows a mutable prototype chain. The ordinary-buffer getter
  // checks the internal brand even if a caller has changed its own buffer's
  // prototype; a SharedArrayBuffer must remain unsupported.
  try { Reflect.apply(ordinaryBufferLength, buffer, []); }
  catch { refuse("input"); }
  // The typed-array constructor's typed-array branch copies internal slots,
  // including when the input owns deceptive property/iterator callbacks.
  return new Uint8Array(input);
}

/** The document reader retains its original fixed 16 KiB profile. */
export function copyDocumentBytes(input: Uint8Array): Uint8Array { return ownBytes(input, 16384); }
/** Only generated artifact bytes use the separate fixed 64 KiB profile. */
export function copyGeneratedBytes(input: Uint8Array): Uint8Array { return ownBytes(input, 65536); }
/** Binding metadata has a separate fixed 4 KiB acquisition role. */
export function copyBindingBytes(input: Uint8Array): Uint8Array { return ownBytes(input, 4096); }
Object.freeze(copyDocumentBytes);
Object.freeze(copyGeneratedBytes);
Object.freeze(copyBindingBytes);
