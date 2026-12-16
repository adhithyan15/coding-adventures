/**
 * Tests for the CAS02 file adapter and backend factory, plus the
 * cas-addresses-v1 cross-language conformance vectors.
 */

import { describe, it, expect } from "@coding-adventures/test-bootstrap";
import { sha256 } from "@coding-adventures/sha256";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";
import {
  BackendError,
  CorruptObject,
  Digest,
  HashAlgorithm,
  MemoryBackend,
  MissingObject,
  ObjectBackend,
  ObjectTooLarge,
  VerifiedCAS,
} from "../src/cas02.js";
import {
  FileBackend,
  OpenBindFailed,
  OpenError,
  OpenMissingArg,
  OpenUnknownProfile,
  openBackend,
} from "../src/cas02_file.js";

function sha256Algorithm(): HashAlgorithm {
  return HashAlgorithm.create("sha256", 32, (data) => sha256(data));
}

function fileFacade(root: string, maxBytes: number): { facade: VerifiedCAS; backend: FileBackend } {
  const backend = FileBackend.create(root, maxBytes);
  return { facade: VerifiedCAS.create(backend, sha256Algorithm()), backend };
}

function scratch(): string {
  return fs.mkdtempSync(path.join(os.tmpdir(), "ts-cas02-"));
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

const enc = new TextEncoder();
const dec = new TextDecoder();

describe("FileBackend", () => {
  it("round-trips through the facade", () => {
    const { facade } = fileFacade(scratch(), 1 << 20);
    const payload = enc.encode("file-backed bytes");
    const address = facade.put(payload);
    expect(facade.get(address)).toEqual(payload);
  });

  it("uses the shared <root>/<algorithm>/<hex> layout", () => {
    const root = scratch();
    const { facade } = fileFacade(root, 1 << 20);
    const address = facade.put(enc.encode("layout"));
    expect(fs.statSync(path.join(root, "sha256", address.hex)).isFile()).toBe(true);
  });

  it("deduplicates identical payloads to one address", () => {
    const { facade } = fileFacade(scratch(), 1 << 20);
    const payload = enc.encode("same");
    expect(facade.put(payload).equals(facade.put(payload))).toBe(true);
  });

  it("reports absence as MissingObject", () => {
    const { facade } = fileFacade(scratch(), 1 << 20);
    const address = Digest.create("sha256", new Uint8Array(32).fill(0x07));
    expectThrowType(() => facade.get(address), MissingObject);
  });

  it("refuses corrupt existing bytes on get and put", () => {
    const root = scratch();
    const { facade } = fileFacade(root, 1 << 20);
    const address = facade.put(enc.encode("genuine"));
    fs.writeFileSync(path.join(root, "sha256", address.hex), enc.encode("forged!"));
    expectThrowType(() => facade.get(address), CorruptObject);
    expectThrowType(() => facade.put(enc.encode("genuine")), CorruptObject);
  });

  it("putIfAbsent never overwrites", () => {
    const backend = FileBackend.create(scratch(), 1 << 20);
    const address = Digest.create("sha256", new Uint8Array(32).fill(0x08));
    const first = backend.putIfAbsent(address, enc.encode("first"));
    const second = backend.putIfAbsent(address, enc.encode("second"));
    expect(dec.decode(first)).toBe("first");
    expect(dec.decode(second)).toBe("first");
  });

  it("requires the root to exist as a directory", () => {
    const base = scratch();
    expectThrowType(() => FileBackend.create(path.join(base, "absent"), 1024), BackendError);
    const plain = path.join(base, "file");
    fs.writeFileSync(plain, enc.encode("x"));
    expectThrowType(() => FileBackend.create(plain, 1024), BackendError);
    const link = path.join(base, "link");
    fs.symlinkSync(base, link);
    expectThrowType(() => FileBackend.create(link, 1024), BackendError);
  });

  it("requires a positive bound", () => {
    for (const max of [0, -1]) {
      expectThrowType(() => FileBackend.create(scratch(), max), BackendError);
    }
  });

  it("refuses oversize puts with the witnessed size", () => {
    const { facade } = fileFacade(scratch(), 4);
    const error = expectThrowType(() => facade.put(enc.encode("five!")), ObjectTooLarge) as ObjectTooLarge;
    expect(error.size).toBe(5);
    expect(error.max).toBe(4);
  });

  it("refuses oversize reads", () => {
    const root = scratch();
    const planted = FileBackend.create(root, 1 << 20);
    const address = Digest.create("sha256", new Uint8Array(32).fill(0x09));
    planted.putIfAbsent(address, enc.encode("way too long for the small bound"));
    const small = FileBackend.create(root, 4);
    expectThrowType(() => small.read(address), ObjectTooLarge);
  });

  it("refuses symlinked objects without following them", () => {
    const root = scratch();
    const victim = path.join(scratch(), "victim");
    fs.writeFileSync(victim, enc.encode("secret"));
    const backend = FileBackend.create(root, 1 << 20);
    const address = Digest.create("sha256", new Uint8Array(32).fill(0x0a));
    fs.mkdirSync(path.join(root, "sha256"));
    fs.symlinkSync(victim, path.join(root, "sha256", address.hex));
    expectThrowType(() => backend.read(address), BackendError);
  });

  it("refuses symlinked namespaces", () => {
    const root = scratch();
    const backend = FileBackend.create(root, 1 << 20);
    fs.symlinkSync(scratch(), path.join(root, "sha256"));
    const address = Digest.create("sha256", new Uint8Array(32).fill(0x0b));
    expectThrowType(() => backend.putIfAbsent(address, enc.encode("x")), BackendError);
  });

  it("refuses operations after close", () => {
    const { facade, backend } = fileFacade(scratch(), 1 << 20);
    const address = facade.put(enc.encode("before close"));
    backend.close();
    backend.close();
    expect(backend.isClosed()).toBe(true);
    expectThrowType(() => facade.get(address), BackendError);
    expectThrowType(() => facade.put(enc.encode("after close")), BackendError);
  });

  it("leaves no staging temporaries behind", () => {
    const root = scratch();
    const { facade } = fileFacade(root, 1 << 20);
    facade.put(enc.encode("clean"));
    const entries = fs.readdirSync(path.join(root, "sha256"));
    expect(entries.length).toBe(1);
    expect(entries[0].startsWith(".pending-")).toBe(false);
  });

  it("refuses puts when the namespace cannot be created", () => {
    if (process.platform === "win32") {
      // Untestable on Windows: CI runs as admin so chmod cannot fail the
      // mkdir, and ESM forbids patching the fs namespace (verified: the
      // namespace neither accepts assignment nor observes export mutation).
      // The arm is pinned on POSIX below; see the node:coverage note there.
      console.log("SKIP chmod-based failure injection on win32");
      return;
    }
    const root = scratch();
    fs.chmodSync(root, 0o555);
    try {
      const backend = FileBackend.create(root, 1 << 20);
      const address = Digest.create("sha256", new Uint8Array(32).fill(0x0e));
      const error = expectThrowType(
        () => backend.putIfAbsent(address, enc.encode("x")),
        BackendError,
      );
      expect(error.message.includes("namespace creation failed")).toBe(true);
    } finally {
      fs.chmodSync(root, 0o777);
    }
  });

  it("refuses puts when staging cannot be written", () => {
    if (process.platform === "win32") {
      // Untestable on Windows: CI runs as admin so chmod cannot fail
      // staging, and ESM forbids patching the fs namespace (verified: the
      // namespace neither accepts assignment nor observes export mutation).
      // The arm is pinned on POSIX below; see the node:coverage note there.
      console.log("SKIP chmod-based failure injection on win32");
      return;
    }
    const root = scratch();
    const namespace = path.join(root, "sha256");
    fs.mkdirSync(namespace);
    fs.chmodSync(namespace, 0o555);
    try {
      const backend = FileBackend.create(root, 1 << 20);
      const address = Digest.create("sha256", new Uint8Array(32).fill(0x0f));
      const error = expectThrowType(
        () => backend.putIfAbsent(address, enc.encode("x")),
        BackendError,
      );
      expect(error.message.includes("object staging failed")).toBe(true);
    } finally {
      fs.chmodSync(namespace, 0o777);
    }
  });

  it("refuses puts when all staging names collide", () => {
    const root = scratch();
    const namespace = path.join(root, "sha256");
    fs.mkdirSync(namespace);
    for (let i = 1; i <= 64; i++) {
      fs.writeFileSync(path.join(namespace, `.pending-${i}`), enc.encode("squat"));
    }
    const backend = FileBackend.create(root, 1 << 20);
    const address = Digest.create("sha256", new Uint8Array(32).fill(0x10));
    const error = expectThrowType(
      () => backend.putIfAbsent(address, enc.encode("x")),
      BackendError,
    );
    expect(error.message).toContain("64 attempts");
  });

  it("round-trips objects larger than one read chunk", () => {
    // 200 KiB varying per 64 KiB chunk: chunk views aliased to one reused
    // buffer corrupt exactly this shape. (The pattern must NOT repeat
    // every 64 KiB — a 64 KiB-periodic payload reads back identical even
    // when corrupted, hiding the bug.)
    const size = 200 * 1024;
    const payload = new Uint8Array(size);
    for (let i = 0; i < size; i++) {
      payload[i] = ((i >> 16) ^ i) & 0xff;
    }
    const { facade } = fileFacade(scratch(), 1 << 20);
    const address = facade.put(payload);
    expect(facade.get(address)).toEqual(payload);
  });

  it("refuses symlinked namespaces on reads too", () => {
    const root = scratch();
    const backend = FileBackend.create(root, 1 << 20);
    const outside = scratch();
    fs.writeFileSync(path.join(outside, "planted"), enc.encode("OUTSIDE-BYTES"));
    fs.symlinkSync(outside, path.join(root, "sha256"));
    const address = Digest.create("sha256", new Uint8Array(32).fill(0x11));
    expectThrowType(() => backend.read(address), BackendError);
  });

  it("reads small objects under a huge bound", () => {
    const backend = FileBackend.create(scratch(), Number.MAX_SAFE_INTEGER);
    const address = Digest.create("sha256", new Uint8Array(32).fill(0x0d));
    backend.putIfAbsent(address, enc.encode("tiny"));
    expect(backend.read(address)).toEqual(enc.encode("tiny"));
  });

  it("reads of absent objects in a present namespace report MissingObject", () => {
    // The namespace directory exists but holds no such object: reads map
    // that to absence without creating anything.
    const root = scratch();
    fs.mkdirSync(path.join(root, "sha256"));
    const backend = FileBackend.create(root, 1 << 20);
    const address = Digest.create("sha256", new Uint8Array(32).fill(0x12));
    expectThrowType(() => backend.read(address), MissingObject);
  });
});

describe("openBackend", () => {
  it("selects memory, file and auto profiles", () => {
    expect(openBackend("memory") instanceof MemoryBackend).toBe(true);
    const root = scratch();
    expect(openBackend("file", root, 1024) instanceof FileBackend).toBe(true);
    expect(openBackend("auto", root, 1024) instanceof FileBackend).toBe(true);
  });

  it("requires explicit root and bound for file", () => {
    const root = scratch();
    for (const args of [[undefined, 1024], ["", 1024], [root, undefined], [root, 0]] as const) {
      const error = expectThrowType(
        () => openBackend("file", args[0], args[1]),
        OpenError,
      ) as OpenError;
      expect(error.code).toBe(OpenMissingArg);
    }
  });

  it("rejects unknown and host profiles with direction", () => {
    const root = scratch();
    for (const profile of ["linux", "macos", "bogus"]) {
      const error = expectThrowType(
        () => openBackend(profile, root, 1024),
        OpenError,
      ) as OpenError;
      expect(error.code).toBe(OpenUnknownProfile);
    }
  });

  it("wraps bind failures retaining the cause", () => {
    const error = expectThrowType(
      () => openBackend("file", path.join(scratch(), "absent"), 1024),
      OpenError,
    ) as OpenError;
    expect(error.code).toBe(OpenBindFailed);
    expect(error.cause instanceof BackendError).toBe(true);
  });
});

interface AddressVector {
  id: string;
  sha256: string;
  input_utf8?: string;
  input_base64?: string;
}

function loadAddressVectors(): AddressVector[] {
  // Five levels up from dist-test/tests/ to the repo root (the sha512
  // lane's convention); the count log below proves the gate really ran.
  const url = new URL(
    "../../../../../specs/fixtures/cas-addresses-v1/vectors.json",
    import.meta.url,
  );
  let raw: string;
  try {
    raw = fs.readFileSync(url, "utf8");
  } catch (error) {
    // Loud skip, not a silent pass: the family lands via the Rust CAS PR,
    // which merges before the TypeScript CAS PR.
    console.log(
      `SKIP conformance: cas-addresses-v1 family not on this checkout (${(error as Error).message})`,
    );
    return [];
  }
  const family = JSON.parse(raw) as { vectors: AddressVector[] };
  if (family.vectors.length === 0) throw new Error("no vectors in family");
  console.log(`conformance: ${family.vectors.length} vectors`);
  return family.vectors;
}

function vectorInput(vector: AddressVector): Uint8Array {
  if (vector.input_base64 !== undefined && vector.input_base64 !== "") {
    return Uint8Array.from(Buffer.from(vector.input_base64, "base64"));
  }
  return enc.encode(vector.input_utf8 ?? "");
}

describe("cas-addresses-v1 conformance", () => {
  it("hashes every vector identically on both backends", () => {
    const vectors = loadAddressVectors();
    if (vectors.length === 0) return; // skipped loudly above
    const backends: Record<string, () => ObjectBackend> = {
      memory: () => new MemoryBackend(),
      file: () => FileBackend.create(scratch(), 1 << 20),
    };
    for (const open of Object.values(backends)) {
      const facade = VerifiedCAS.create(open(), sha256Algorithm());
      for (const vector of vectors) {
        const input = vectorInput(vector);
        const address = facade.put(input);
        expect(address.hex).toBe(vector.sha256);
        expect(facade.get(address)).toEqual(input);
      }
    }
  });
});
