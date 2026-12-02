/**
 * forme-stage — denied capability-API wrapper tests
 *
 * The denied wrappers are the security boundary.  Each method must
 * throw `CapabilityError` with the right capability string embedded.
 */

import { describe, it, expect } from "@coding-adventures/test-bootstrap";
import { CapabilityError } from "@coding-adventures/forme-errors";
import {
  deniedEnvApi,
  deniedFilesystemApi,
  deniedNetworkApi,
  deniedShellApi,
  deniedStorageApi,
} from "../src/index.js";

async function expectRejectsCapability(
  promise: Promise<unknown>,
  capability?: string,
): Promise<void> {
  let caught: unknown;
  let threw = false;
  try {
    await promise;
  } catch (err) {
    threw = true;
    caught = err;
  }
  expect(threw).toBe(true);
  expect(caught).toBeInstanceOf(CapabilityError);
  if (capability !== undefined) {
    expect((caught as CapabilityError).capability).toBe(capability);
  }
}

describe("deniedStorageApi", () => {
  const api = deniedStorageApi();

  it("read denies with storage:read", async () => {
    await expectRejectsCapability(api.read("foo"), "storage:read");
    await expectRejectsCapability(api.readBounded("foo", 1024), "storage:read");
  });

  it("write denies with storage:write", async () => {
    await expectRejectsCapability(api.write("foo", new Uint8Array()), "storage:write");
  });

  it("exists/list/watch/stat all deny with storage:read", async () => {
    await expectRejectsCapability(api.exists("foo"), "storage:read");
    await expectRejectsCapability(api.stat("foo"), "storage:read");

    const listIter = api.list("foo")[Symbol.asyncIterator]();
    await expectRejectsCapability(listIter.next(), "storage:read");

    const watchIter = api.watch("foo")[Symbol.asyncIterator]();
    await expectRejectsCapability(watchIter.next(), "storage:read");
  });

  it("remove denies with storage:write", async () => {
    await expectRejectsCapability(api.remove("foo"), "storage:write");
  });

  it("error message names the operation and the missing capability", async () => {
    try {
      await api.read("posts/draft.md");
    } catch (e) {
      const ce = e as CapabilityError;
      expect(ce).toBeInstanceOf(CapabilityError);
      expect(ce.message).toContain("storage:read");
      expect(ce.message).toContain("posts/draft.md");
    }
  });
});

describe("deniedNetworkApi", () => {
  const api = deniedNetworkApi();

  it("fetch denies with network:*", async () => {
    await expectRejectsCapability(api.fetch("https://example.com"), "network:*");
  });

  it("error message includes the requested URL", async () => {
    try { await api.fetch("https://example.com/api"); }
    catch (e) {
      expect((e as CapabilityError).message).toContain("https://example.com/api");
    }
  });

  it("accepts Request objects", async () => {
    await expectRejectsCapability(api.fetch(new Request("https://example.com")));
  });
});

describe("deniedEnvApi", () => {
  const api = deniedEnvApi();

  it("get rejects with env:<NAME>", async () => {
    await expectRejectsCapability(api.get("GITHUB_TOKEN"), "env:GITHUB_TOKEN");
  });

  it("getOrThrow also rejects with CapabilityError (not the missing-var error)", async () => {
    await expectRejectsCapability(api.getOrThrow("ANY"));
  });
});

describe("deniedFilesystemApi", () => {
  const api = deniedFilesystemApi();

  it("readAbsolute denies with filesystem:user", async () => {
    await expectRejectsCapability(api.readAbsolute("/etc/passwd"), "filesystem:user");
    await expectRejectsCapability(api.readAbsoluteBounded("/etc/passwd", 1024), "filesystem:user");
  });

  it("writeAbsolute denies with filesystem:user", async () => {
    await expectRejectsCapability(api.writeAbsolute("/tmp/x", new Uint8Array()), "filesystem:user");
  });

  it("homeDir/tempDir reject with filesystem:user", async () => {
    await expectRejectsCapability(api.homeDir());
    await expectRejectsCapability(api.tempDir());
  });
});

describe("deniedShellApi", () => {
  const api = deniedShellApi();

  it("run denies with system:shell", async () => {
    await expectRejectsCapability(api.run("ls", ["-la"]), "system:shell");
  });

  it("error message names the command and args", async () => {
    try { await api.run("rm", ["-rf", "/"]); }
    catch (e) {
      const msg = (e as CapabilityError).message;
      expect(msg).toContain("rm");
      expect(msg).toContain("rf");
      expect(msg).toContain("system:shell");
    }
  });
});
