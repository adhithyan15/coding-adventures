/** `main`, driven through an in-memory host. */
import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { CLI_USAGE, main, type CliIo } from "../src/cli.js";
import { CLI_ERROR_CODE, inspectNetlistJson, runNetlistJson } from "../src/index.js";

const DECK = "V1 in 0 DC 1\nR1 in 0 1k\n.op\n";

function host(files: Record<string, string>, standardInput = "") {
  const seen = { out: "", err: "" };
  const io: CliIo = {
    readText: async (path) => {
      const text = files[path];
      if (text === undefined) throw new Error(`no such file: ${path}`);
      return text;
    },
    readStandardInput: async () => standardInput,
    out: (text) => void (seen.out += text),
    err: (text) => void (seen.err += text),
  };
  return { io, seen };
}

describe("CLI main", () => {
  it("runs a deck read from a file", async () => {
    const { io, seen } = host({ "a.cir": DECK });
    expect(await main(["run", "--json", "a.cir"], io)).toBe(0);
    expect(seen).toEqual({ out: runNetlistJson(DECK), err: "" });
  });

  it("inspects a deck read from standard input", async () => {
    const { io, seen } = host({}, DECK);
    expect(await main(["inspect", "--json", "-"], io)).toBe(0);
    expect(seen.out).toBe(inspectNetlistJson(DECK));
  });

  it("prints usage and exits 2 for anything else", async () => {
    for (const argv of [[], ["walk", "--json", "a.cir"], ["run", "--yaml", "a.cir"]]) {
      const { io, seen } = host({});
      expect(await main(argv, io)).toBe(2);
      expect(seen).toEqual({ out: "", err: CLI_USAGE });
    }
  });

  it("reports a failure with the stable error code and exits 1", async () => {
    const { io, seen } = host({});
    expect(await main(["run", "--json", "gone.cir"], io)).toBe(1);
    expect(seen.err).toBe(`${CLI_ERROR_CODE}: no such file: gone.cir\n`);
  });
});
