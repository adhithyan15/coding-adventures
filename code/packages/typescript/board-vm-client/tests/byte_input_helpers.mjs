const typedArrayPrototype = Object.getPrototypeOf(Uint8Array.prototype);
const lengthGetter = Object.getOwnPropertyDescriptor(typedArrayPrototype, "length").get;
const byteOffsetGetter = Object.getOwnPropertyDescriptor(typedArrayPrototype, "byteOffset").get;
const bufferGetter = Object.getOwnPropertyDescriptor(typedArrayPrototype, "buffer").get;

export const zeroByteInputHooks = () => ({
  constructor: 0,
  length: 0,
  byteOffset: 0,
  buffer: 0,
  species: 0,
});

export function hookedByteView(backing, offset, length) {
  const hooks = zeroByteInputHooks();
  class HookedBytes extends Uint8Array {
    static get [Symbol.species]() {
      hooks.species += 1;
      return Uint8Array;
    }
  }

  const view = new HookedBytes(backing, offset, length);
  Object.defineProperties(view, {
    constructor: {
      configurable: true,
      get() {
        hooks.constructor += 1;
        return HookedBytes;
      },
    },
    length: {
      configurable: true,
      get() {
        hooks.length += 1;
        return lengthGetter.call(this);
      },
    },
    byteOffset: {
      configurable: true,
      get() {
        hooks.byteOffset += 1;
        return byteOffsetGetter.call(this);
      },
    },
    buffer: {
      configurable: true,
      get() {
        hooks.buffer += 1;
        return bufferGetter.call(this);
      },
    },
  });
  return { view, hooks };
}
