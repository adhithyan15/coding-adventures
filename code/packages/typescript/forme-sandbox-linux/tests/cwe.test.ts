/** Hostile use of the Linux policy the host publishes.  Names carry the CWE. */
import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { linuxSandboxContract } from "../src/index.js";

describe("CWE suite: Linux sandbox policy", () => {
  it("CWE-471: a consumer cannot loosen the published policy", () => {
    const contract = linuxSandboxContract();
    expect(Object.isFrozen(contract)).toBe(true);
    for (const list of [contract.namespaces, contract.deniedProcessSyscalls, contract.deniedNetworkSyscalls]) {
      expect(() => (list as string[]).pop()).toThrow(TypeError);
    }
    expect(() => { (contract as { requiresCgroupV2: boolean }).requiresCgroupV2 = false; }).toThrow(TypeError);
    expect(linuxSandboxContract()).toEqual(contract);
  });
});
