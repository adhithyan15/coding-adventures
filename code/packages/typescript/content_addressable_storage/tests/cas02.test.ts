/**
 * Tests for the CAS02 additive profile (core + memory backend).
 *
 * The hash oracle is the repo's own sha1 lane; vectors below pin the
 * profile's validation, verification and error taxonomy, mirroring the
 * Python/Rust/Dart/Go lanes.
 */

import { describe, it, expect } from "@coding-adventures/test-bootstrap";
import { sha1 } from "@coding-adventures/sha1";
import {
  BackendError,
  CorruptObject,
  Digest,
  HashAlgorithm,
  InvalidDigest,
  MemoryBackend,
  MissingObject,
  ObjectBackend,
  VerifiedCAS,
} from "../src/cas02.js";

function sha1Algorithm(): HashAlgorithm {
  return HashAlgorithm.create("sha1", 20, (data) => sha1(data));
}

function bytesOf(...items: number[]): Uint8Array {
  return Uint8Array.from(items);
}

function repeated(byte: number, count: number): Uint8Array {
  return Uint8Array.from({ length: count }, () => byte);
}

function expectThrowType(fn: () => unknown, ctor: new (...args: never[]) => Error): Error {
  try {
    fn();
  } catch (error) {
    expect(error instanceof ctor).toBe(true);
    return error as Error;
  }
  throw new Error(`expected ${ctor.name}, nothing thrown`);
}

describe("Digest", () => {
  it("round-trips through hex", () => {
    const digest = Digest.create("sha1", repeated(0xab, 20));
    expect(digest.algorithm).toBe("sha1");
    expect(digest.hex).toBe("ab".repeat(20));
    expect(Digest.fromHex("sha1", digest.hex).equals(digest)).toBe(true);
  });

  it("rejects uppercase hex", () => {
    expectThrowType(() => Digest.fromHex("sha1", "AB".repeat(20)), InvalidDigest);
  });

  it("rejects odd, invalid and empty encodings", () => {
    for (const encoding of ["abc", "zz", "0".repeat(129), "", "0"]) {
      expectThrowType(() => Digest.fromHex("sha1", encoding), InvalidDigest);
    }
  });

  it("rejects bad value lengths and pins the 1..64 boundary", () => {
    expectThrowType(() => Digest.create("sha1", new Uint8Array(0)), InvalidDigest);
    expectThrowType(() => Digest.create("sha1", new Uint8Array(65)), InvalidDigest);
    expect(Digest.create("sha1", new Uint8Array(1)).value.length).toBe(1);
    expect(Digest.create("sha1", new Uint8Array(64)).value.length).toBe(64);
  });

  it("rejects bad algorithm names and pins the 32-char boundary", () => {
    for (const name of ["", "SHA1", "sha1/", "../x", "0abc", "a".repeat(33), "has space", "sha1!"]) {
      expectThrowType(() => Digest.create(name, bytesOf(0x00)), InvalidDigest);
      expectThrowType(() => Digest.fromHex(name, "00".repeat(20)), InvalidDigest);
    }
    for (const name of ["a", "sha1", "sha-256", "my_algo2", "a".repeat(32)]) {
      expect(Digest.create(name, bytesOf(0x00)).algorithm).toBe(name);
    }
  });

  it("copies the value in and out", () => {
    const raw = bytesOf(0x01, 0x02);
    const digest = Digest.create("sha1", raw);
    raw[0] = 0xff;
    expect(digest.value[0]).toBe(0x01);
    digest.value[0] = 0xff;
    expect(digest.hex.slice(0, 2)).toBe("01");
  });
});

describe("HashAlgorithm", () => {
  it("validates name, size and provider", () => {
    expectThrowType(() => HashAlgorithm.create("SHA1", 20, (b) => b), InvalidDigest);
    for (const size of [0, 65, -1, 20.5]) {
      expectThrowType(() => HashAlgorithm.create("sha1", size, (b) => b), InvalidDigest);
    }
    expectThrowType(
      () => HashAlgorithm.create("sha1", 20, undefined as unknown as (b: Uint8Array) => Uint8Array),
      InvalidDigest,
    );
  });
});

describe("MemoryBackend", () => {
  it("round-trips through the facade", () => {
    const facade = VerifiedCAS.create(new MemoryBackend(), sha1Algorithm());
    const payload = new TextEncoder().encode("hello cas");
    const address = facade.put(payload);
    expect(address.algorithm).toBe("sha1");
    expect(address.value.length).toBe(20);
    expect(facade.get(address)).toEqual(payload);
  });

  it("deduplicates identical payloads to one address", () => {
    const facade = VerifiedCAS.create(new MemoryBackend(), sha1Algorithm());
    const payload = new TextEncoder().encode("same");
    expect(facade.put(payload).equals(facade.put(payload))).toBe(true);
  });

  it("putIfAbsent never overwrites", () => {
    const backend = new MemoryBackend();
    const address = Digest.create("sha1", repeated(0x01, 20));
    const first = backend.putIfAbsent(address, new TextEncoder().encode("first"));
    const second = backend.putIfAbsent(address, new TextEncoder().encode("second"));
    expect(new TextDecoder().decode(first)).toBe("first");
    expect(new TextDecoder().decode(second)).toBe("first");
  });

  it("copies bytes on store and return", () => {
    const backend = new MemoryBackend();
    const address = Digest.create("sha1", repeated(0x02, 20));
    const payload = new TextEncoder().encode("mutable");
    backend.putIfAbsent(address, payload);
    payload[0] = 0x58;
    expect(backend.read(address)[0]).toBe(0x6d);
    backend.read(address)[0] = 0x58;
    expect(backend.read(address)[0]).toBe(0x6d);
  });

  it("reports absence as MissingObject", () => {
    const facade = VerifiedCAS.create(new MemoryBackend(), sha1Algorithm());
    const address = Digest.create("sha1", repeated(0x03, 20));
    expectThrowType(() => facade.get(address), MissingObject);
  });
});

describe("verification", () => {
  it("refuses corrupt existing bytes on put and get", () => {
    // A hostile backend double: stores under every address the same wrong
    // bytes, so the facade's re-hash must refuse both directions.
    class LyingBackend implements ObjectBackend {
      read(): Uint8Array {
        return new TextEncoder().encode("forged!");
      }
      putIfAbsent(): Uint8Array {
        return new TextEncoder().encode("forged!");
      }
    }
    const facade = VerifiedCAS.create(new LyingBackend(), sha1Algorithm());
    const payload = new TextEncoder().encode("genuine");
    expectThrowType(() => facade.put(payload), CorruptObject);
    const address = Digest.create("sha1", repeated(0x04, 20));
    expectThrowType(() => facade.get(address), CorruptObject);
  });

  it("refuses a hash provider that disagrees with itself", () => {
    // A flapping provider: well-shaped output, but every call differs, so
    // the put-time re-hash cannot match the derived address. The backend
    // is honest — the provider alone is at fault.
    let calls = 0;
    const flap = (): Uint8Array => {
      calls++;
      const out = new Uint8Array(20);
      out[0] = calls;
      return out;
    };
    const algo = HashAlgorithm.create("sha1", 20, flap);
    const facade = VerifiedCAS.create(new MemoryBackend(), algo);
    expectThrowType(() => facade.put(new TextEncoder().encode("x")), CorruptObject);
    expect(calls).toBe(2);
  });

  it("fails wrong algorithm and length before any backend call", () => {
    let reads = 0;
    class SpyBackend extends MemoryBackend {
      override read(address: Digest): Uint8Array {
        reads++;
        return super.read(address);
      }
    }
    const facade = VerifiedCAS.create(new SpyBackend(), sha1Algorithm());
    const other = Digest.create("sha256", repeated(0x04, 32));
    expectThrowType(() => facade.get(other), InvalidDigest);
    const short = Digest.create("sha1", repeated(0x05, 19));
    expectThrowType(() => facade.get(short), InvalidDigest);
    expect(reads).toBe(0);
  });

  it("refuses malformed provider output", () => {
    const bad = HashAlgorithm.create("sha1", 20, () => new TextEncoder().encode("short"));
    const facade = VerifiedCAS.create(new MemoryBackend(), bad);
    expectThrowType(() => facade.put(new TextEncoder().encode("x")), InvalidDigest);
  });

  it("wraps backend failures retaining the cause", () => {
    const cause = new Error("disk exploded");
    class FailingBackend implements ObjectBackend {
      read(): Uint8Array {
        throw cause;
      }
      putIfAbsent(): Uint8Array {
        throw cause;
      }
    }
    const facade = VerifiedCAS.create(new FailingBackend(), sha1Algorithm());
    const putError = expectThrowType(() => facade.put(new TextEncoder().encode("x")), BackendError);
    expect((putError as BackendError).cause).toBe(cause);
    const address = Digest.create("sha1", repeated(0x06, 20));
    expectThrowType(() => facade.get(address), BackendError);
  });

  it("refuses a missing backend or algorithm", () => {
    expectThrowType(
      () => VerifiedCAS.create(null as unknown as ObjectBackend, sha1Algorithm()),
      BackendError,
    );
    expectThrowType(
      () =>
        VerifiedCAS.create(
          new MemoryBackend(),
          null as unknown as HashAlgorithm,
        ),
      InvalidDigest,
    );
  });

  it("stores git-shaped opaque objects", () => {
    const facade = VerifiedCAS.create(new MemoryBackend(), sha1Algorithm());
    const blob = new TextEncoder().encode("blob 5\x00hello");
    expect(facade.get(facade.put(blob))).toEqual(blob);
  });

  it("distinguishes injected algorithms", () => {
    const zeros = HashAlgorithm.create("zeros", 4, () => new Uint8Array(4));
    const a = VerifiedCAS.create(new MemoryBackend(), sha1Algorithm());
    const b = VerifiedCAS.create(new MemoryBackend(), zeros);
    const payload = new TextEncoder().encode("data");
    expect(a.put(payload).algorithm).toBe("sha1");
    expect(b.put(payload).algorithm).toBe("zeros");
    expectThrowType(() => a.get(b.put(payload)), InvalidDigest);
  });
});
