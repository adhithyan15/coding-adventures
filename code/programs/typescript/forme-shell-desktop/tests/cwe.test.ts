/**
 * The product worker reads one request from the native host and writes one
 * response back.  Both directions are untrusted-input boundaries.  Each test
 * name carries the CWE class it emulates.
 */
import { assertProperty, describe, expect, Gen, it, mutateSequence } from "@coding-adventures/test-bootstrap";
import { validateAuthoringProject } from "@coding-adventures/forme-authoring-core";
import type { DeployArtifact } from "@coding-adventures/forme-types";
import { runProductWorker, type ProductWorkerDependencies } from "../src/product-worker.js";
import { decodeWorkerRequest, encodeWorkerFailure, encodeWorkerSuccess } from "../src/worker-protocol.js";

const project = validateAuthoringProject({
  schemaVersion: 1,
  projectId: "01952c0d-7e63-7000-8000-000000000068",
  title: "Hostile fixture",
  site: { baseUrl: null, themeId: "forme-classless" },
  workflow: { lastPublication: null },
  activeDocumentId: null,
  documents: [],
});
const encode = (value: unknown): Uint8Array => new TextEncoder().encode(JSON.stringify(value));
const good = { schemaVersion: 1, project, revision: "revision-1", output: "/native/out" };

const artifact = (files: Record<string, unknown>): DeployArtifact => ({
  variant: { kind: "dist-tree" },
  files: files as DeployArtifact["files"],
  manifest: { routes: [], assets: [], buildTime: "1970-01-01T00:00:00.000Z", buildId: "build-1" as never },
});

describe("CWE suite: worker protocol", () => {
  it("CWE-20: a mutated request decodes or is refused with the one closed error", () => {
    const seed = [...encode(good)];
    assertProperty(Gen.u64(), value => {
      try {
        decodeWorkerRequest(Uint8Array.from(mutateSequence(Uint8Array.from(seed), value, 6)));
      } catch (error) {
        return (error as Error).message === "the worker request is invalid";
      }
      return true;
    });
  });

  it("CWE-116/150: refuses control characters, lone surrogates and invalid UTF-8", () => {
    for (const revision of ["a\u0000", "a\n", "\u001b[2J", "\ud800", "\udc00", "x".repeat(10_000)]) {
      expect(() => decodeWorkerRequest(encode({ ...good, revision }))).toThrow(/request is invalid/);
    }
    expect(() => decodeWorkerRequest(Uint8Array.from([0x22, 0xc0, 0xaf, 0x22]))).toThrow(/request is invalid/);
  });

  it("CWE-22: no artifact path that leaves the output tree or aliases a device is encoded", () => {
    for (const path of [
      "", "/etc/passwd", "../x", "a/../../x", "a\\..\\x", "a//b", "./a", "C:/x", "con", "a/NUL.txt",
      "trailing.", "trailing ", "bidi\u202e.html", "nul\u0000",
    ]) {
      expect(() => encodeWorkerSuccess("r", artifact({ [path]: new Uint8Array() }))).toThrow(TypeError);
    }
  });

  it("CWE-178: paths that collide on a case-insensitive filesystem are refused", () => {
    for (const files of [
      { "A.html": new Uint8Array(), "a.html": new Uint8Array() },
      { "a": new Uint8Array(), "A/b": new Uint8Array() },
    ]) {
      expect(() => encodeWorkerSuccess("r", artifact(files))).toThrow(/artifact path is invalid/);
    }
  });

  it("CWE-770: refuses more files, or bytes that are not bytes, than the protocol bounds", () => {
    const many = Object.fromEntries(Array.from({ length: 100_000 }, (_, index) => [`f${index}`, new Uint8Array()]));
    expect(() => encodeWorkerSuccess("r", artifact(many))).toThrow(/response is invalid/);
    expect(() => encodeWorkerSuccess("r", artifact({ "a.html": "text" }))).toThrow(TypeError);
  }, 30_000);
});

describe("CWE suite: product worker faults", () => {
  it("CWE-209/703: every injected build fault becomes the same redacted failure", async () => {
    const secret = "/home/someone/.ssh/id_ed25519";
    const faults: ProductWorkerDependencies["build"][] = [
      async () => { throw new Error(`ENOENT ${secret}`); },
      async () => { throw secret; },
      async () => ({ outcome: "failed", outputs: {}, errors: [secret] }) as never,
      async () => ({ outcome: "success", outputs: {} }) as never,
      async () => ({ outcome: "success", outputs: { site: artifact({ [`..${secret}`]: new Uint8Array() }) } }) as never,
    ];
    for (const build of faults) {
      const response = await runProductWorker(encode(good), { build });
      expect(response).toEqual(encodeWorkerFailure());
      expect(new TextDecoder().decode(response).includes("ssh")).toBe(false);
    }
  });
});
