/** The install-tree verifier must say no whenever it cannot say yes. */
import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { createWindowsInstallAclVerifier, windowsSandboxContract } from "../src/index.js";

describe("CWE suite: Windows sandbox policy", () => {
  it("CWE-636: fails closed for relative, unknown, unbounded or unlaunchable input", async () => {
    const verify = createWindowsInstallAclVerifier({ launcherPath: "relative.exe" });
    await expect(verify("relative", "install-root")).resolves.toBe(false);
    await expect(verify(process.cwd(), "install-root")).resolves.toBe(false);
    await expect(verify(process.cwd(), "everything" as "install-root")).resolves.toBe(false);
    await expect(createWindowsInstallAclVerifier({ timeoutMs: 0 })(process.cwd(), "install-root"))
      .resolves.toBe(false);
    await expect(createWindowsInstallAclVerifier({ launcherPath: process.cwd() })(process.cwd(), "install-root"))
      .resolves.toBe(false);
  });

  it("CWE-471: a consumer cannot loosen the published policy", () => {
    const contract = windowsSandboxContract();
    expect(() => (contract.appContainerCapabilities as string[]).push("internetClient")).toThrow(TypeError);
    expect(() => (contract.inheritedHandles as string[]).push("fd9")).toThrow(TypeError);
    expect(() => { (contract.token as { restricted: boolean }).restricted = false; }).toThrow(TypeError);
  });
});
