/**
 * CAS02 reusable verified object-store brick (additive profile).
 *
 * Pure core of `code/specs/CAS02-reusable-verified-object-store.md` beside
 * the legacy SHA-1 facade: content addresses, injected hash algorithms, the
 * narrow backend protocol, the verifying facade and the in-memory backend.
 * This module imports nothing: no filesystem, no legacy adapters, no
 * environment.
 *
 * TypeScript translations of the profile: bytes are `Uint8Array`;
 * `Digest`, `MemoryBackend` and `FileBackend` copy defensively on every
 * boundary crossing, and the facade returns the backend's verified bytes
 * as-is (custom backends must uphold the copy discipline); missing reads
 * throw `MissingObject`; a throwing hash provider propagates as a host
 * bug (never converted into a typed error).
 */

/** Invalid address, algorithm, payload or provider output. */
export class InvalidDigest extends Error {
  constructor(reason: string) {
    super(`cas02: invalid digest: ${reason}`);
    this.name = "InvalidDigest";
  }
}

/** The selected backend reported an absent address. */
export class MissingObject extends Error {
  readonly address: Digest;
  constructor(address: Digest) {
    super(`cas02: missing object: ${address.algorithm}/${address.hex}`);
    this.name = "MissingObject";
    this.address = address;
  }
}

/** Stored bytes failed facade verification. */
export class CorruptObject extends Error {
  readonly address: Digest;
  constructor(address: Digest, detail: string) {
    super(`cas02: corrupt object: ${address.algorithm}/${address.hex}: ${detail}`);
    this.name = "CorruptObject";
    this.address = address;
  }
}

/** A backend failure that is not already a typed error; retains its cause. */
export class BackendError extends Error {
  constructor(op: string, cause: unknown) {
    super(`cas02: backend ${op} failed: ${causeMessage(cause)}`);
    this.name = "BackendError";
    this.cause = cause;
  }
}

function causeMessage(cause: unknown): string {
  return cause instanceof Error ? cause.message : String(cause);
}

/** An object-size refusal (enforced by bounded adapters). */
export class ObjectTooLarge extends Error {
  readonly size: number;
  readonly max: number;
  constructor(size: number, max: number) {
    super(`cas02: object too large: ${size} bytes exceeds ${max}`);
    this.name = "ObjectTooLarge";
    this.size = size;
    this.max = max;
  }
}

function validAlgorithmName(name: string): boolean {
  if (name.length < 1 || name.length > 32) return false;
  const first = name.charCodeAt(0);
  if (first < 0x61 || first > 0x7a) return false;
  for (let i = 1; i < name.length; i++) {
    const c = name.charCodeAt(i);
    const lower = c >= 0x61 && c <= 0x7a;
    const digit = c >= 0x30 && c <= 0x39;
    if (!lower && !digit && c !== 0x5f && c !== 0x2d) return false;
  }
  return true;
}

const HEX_CHARS = "0123456789abcdef";

function toHex(value: Uint8Array): string {
  let out = "";
  for (const byte of value) {
    out += HEX_CHARS[byte >> 4] + HEX_CHARS[byte & 0x0f];
  }
  return out;
}

function fromHex(encoding: string): Uint8Array {
  const value = new Uint8Array(encoding.length / 2);
  for (let i = 0; i < value.length; i++) {
    value[i] =
      (HEX_CHARS.indexOf(encoding[2 * i]) << 4) | HEX_CHARS.indexOf(encoding[2 * i + 1]);
  }
  return value;
}

function isLowerHex(encoding: string): boolean {
  for (let i = 0; i < encoding.length; i++) {
    if (HEX_CHARS.indexOf(encoding[i]) < 0) return false;
  }
  return true;
}

/**
 * An immutable content address: an algorithm name plus exact value bytes.
 * Construct with {@link Digest.create} or {@link Digest.fromHex}.
 */
export class Digest {
  private readonly _algorithm: string;
  private readonly _value: Uint8Array;

  private constructor(algorithm: string, value: Uint8Array) {
    this._algorithm = algorithm;
    this._value = value;
  }

  /**
   * Build a Digest, validating the algorithm name
   * (`[a-z][a-z0-9_-]{0,31}`) and the value length (1 through 64 bytes).
   * The value is copied.
   */
  static create(algorithm: string, value: Uint8Array): Digest {
    if (!validAlgorithmName(algorithm)) {
      throw new InvalidDigest("algorithm must be a canonical lowercase identifier");
    }
    if (value.length < 1 || value.length > 64) {
      throw new InvalidDigest("digest must contain 1 through 64 immutable bytes");
    }
    return new Digest(algorithm, value.slice());
  }

  /**
   * Build a Digest from a canonical lowercase hex encoding. Uppercase,
   * odd-length and invalid encodings are rejected, never repaired.
   */
  static fromHex(algorithm: string, encoding: string): Digest {
    if (!validAlgorithmName(algorithm)) {
      throw new InvalidDigest("algorithm must be a canonical lowercase identifier");
    }
    if (encoding.length < 2 || encoding.length > 128 || encoding.length % 2 !== 0) {
      throw new InvalidDigest("digest encoding must be canonical lowercase hex");
    }
    if (!isLowerHex(encoding)) {
      throw new InvalidDigest("digest encoding must be canonical lowercase hex");
    }
    return new Digest(algorithm, fromHex(encoding));
  }

  get algorithm(): string {
    return this._algorithm;
  }

  /** A defensive copy of the value bytes. */
  get value(): Uint8Array {
    return this._value.slice();
  }

  /** The canonical lowercase hex encoding. */
  get hex(): string {
    return toHex(this._value);
  }

  equals(other: Digest): boolean {
    if (this._algorithm !== other._algorithm) return false;
    if (this._value.length !== other._value.length) return false;
    for (let i = 0; i < this._value.length; i++) {
      if (this._value[i] !== other._value[i]) return false;
    }
    return true;
  }
}

/** A hash callable: pure, deterministic, exact-size output. */
export type HashBytes = (data: Uint8Array) => Uint8Array;

/**
 * An explicitly injected, immutable hash description. No algorithm is
 * ever selected implicitly.
 */
export class HashAlgorithm {
  private readonly _name: string;
  private readonly _digestSize: number;
  private readonly _hashBytes: HashBytes;

  private constructor(name: string, digestSize: number, hashBytes: HashBytes) {
    this._name = name;
    this._digestSize = digestSize;
    this._hashBytes = hashBytes;
  }

  /** Build an algorithm, refusing invalid names, sizes and providers. */
  static create(name: string, digestSize: number, hashBytes: HashBytes): HashAlgorithm {
    if (!validAlgorithmName(name)) {
      throw new InvalidDigest("algorithm must be a canonical lowercase identifier");
    }
    if (!Number.isInteger(digestSize) || digestSize < 1 || digestSize > 64) {
      throw new InvalidDigest("digest size must be an integer from 1 through 64");
    }
    if (typeof hashBytes !== "function") {
      throw new InvalidDigest("a hash provider must be supplied explicitly");
    }
    return new HashAlgorithm(name, digestSize, hashBytes);
  }

  get name(): string {
    return this._name;
  }

  get digestSize(): number {
    return this._digestSize;
  }

  /**
   * Hash data. A wrong-size provider result is an InvalidDigest; a
   * throwing provider propagates.
   */
  sum(data: Uint8Array): Uint8Array {
    const sum = this._hashBytes(data);
    if (!(sum instanceof Uint8Array) || sum.length !== this._digestSize) {
      throw new InvalidDigest("hash provider returned the wrong type or size");
    }
    return sum;
  }
}

/**
 * The narrow storage protocol: read an addressed object, or insert one
 * without replacing an existing entry. `putIfAbsent` returns the actual
 * stored bytes, newly inserted or already present.
 */
export interface ObjectBackend {
  read(address: Digest): Uint8Array;
  putIfAbsent(address: Digest, data: Uint8Array): Uint8Array;
}

/**
 * A public, per-instance, in-memory ObjectBackend. Bytes are copied in
 * and out, isolating stored objects from caller buffers.
 */
export class MemoryBackend implements ObjectBackend {
  private readonly objects = new Map<string, Uint8Array>();

  private static key(address: Digest): string {
    return `${address.algorithm}/${address.hex}`;
  }

  read(address: Digest): Uint8Array {
    const stored = this.objects.get(MemoryBackend.key(address));
    if (stored === undefined) {
      throw new MissingObject(address);
    }
    return stored.slice();
  }

  putIfAbsent(address: Digest, data: Uint8Array): Uint8Array {
    const key = MemoryBackend.key(address);
    const stored = this.objects.get(key);
    if (stored !== undefined) {
      return stored.slice();
    }
    this.objects.set(key, data.slice());
    return data.slice();
  }
}

function isTyped(error: unknown): boolean {
  return (
    error instanceof InvalidDigest ||
    error instanceof MissingObject ||
    error instanceof CorruptObject ||
    error instanceof ObjectTooLarge ||
    error instanceof BackendError
  );
}

/** The verifying facade over an explicitly bound backend and algorithm. */
export class VerifiedCAS {
  private readonly backend: ObjectBackend;
  private readonly algorithm: HashAlgorithm;

  private constructor(backend: ObjectBackend, algorithm: HashAlgorithm) {
    this.backend = backend;
    this.algorithm = algorithm;
  }

  /** Bind a backend and algorithm. There is no default backend. */
  static create(backend: ObjectBackend, algorithm: HashAlgorithm): VerifiedCAS {
    if (backend === null || backend === undefined) {
      throw new BackendError("bind", "backend does not implement the object protocol");
    }
    if (!(algorithm instanceof HashAlgorithm)) {
      throw new InvalidDigest("an explicit HashAlgorithm is required");
    }
    return new VerifiedCAS(backend, algorithm);
  }

  /**
   * Derive the address, insert without replacing, then verify the stored
   * bytes both equal the payload and hash to the address. Existing
   * corrupt objects are errors, never silent cache hits.
   */
  put(data: Uint8Array): Digest {
    const sum = this.algorithm.sum(data);
    const address = Digest.create(this.algorithm.name, sum);
    let stored: Uint8Array;
    try {
      stored = this.backend.putIfAbsent(address, data);
    } catch (error) {
      if (isTyped(error)) throw error;
      throw new BackendError("put_if_absent", error);
    }
    if (!bytesEqual(stored, data)) {
      throw new CorruptObject(address, "stored bytes differ from the requested payload");
    }
    const rehash = this.algorithm.sum(stored);
    if (!bytesEqual(rehash, address.value)) {
      throw new CorruptObject(address, "stored bytes do not hash to the address");
    }
    return address;
  }

  /**
   * Verify the address against the selected algorithm before any backend
   * call, then read and re-verify the returned bytes.
   */
  get(address: Digest): Uint8Array {
    if (!(address instanceof Digest) || address.algorithm !== this.algorithm.name) {
      throw new InvalidDigest("address does not match the selected hash algorithm");
    }
    if (address.value.length !== this.algorithm.digestSize) {
      throw new InvalidDigest("address does not match the selected hash algorithm");
    }
    let data: Uint8Array;
    try {
      data = this.backend.read(address);
    } catch (error) {
      if (isTyped(error)) throw error;
      throw new BackendError("read", error);
    }
    const rehash = this.algorithm.sum(data);
    if (!bytesEqual(rehash, address.value)) {
      throw new CorruptObject(address, "stored bytes do not hash to the address");
    }
    return data;
  }
}

function bytesEqual(a: Uint8Array, b: Uint8Array): boolean {
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i++) {
    if (a[i] !== b[i]) return false;
  }
  return true;
}
