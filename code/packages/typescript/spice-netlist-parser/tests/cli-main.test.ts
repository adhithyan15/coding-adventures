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

  it("CWE-770: passes --max-points through to the run", async () => {
    const stepped = "V1 in 0 DC 1\nR1 in 0 1k\n.dc V1 0 1 1\n";
    const run = async (count: string) => {
      const { io, seen } = host({ "a.cir": stepped });
      return { status: await main(["run", "--json", "--max-points", count, "a.cir"], io), ...seen };
    };
    expect(await run("2")).toEqual({ status: 0, out: runNetlistJson(stepped), err: "" });
    expect((await run("1")).err).toContain("exceeds the limit of 1");
    for (const bad of ["1000001", "many", "", "1.5"]) {
      const result = await run(bad);
      expect(result.status).toBe(1);
      expect(result.err).toContain("must be a whole number from 1 to 1000000");
    }
  });

  it("CWE-20: --max-points belongs to run only", async () => {
    const { io, seen } = host({ "a.cir": DECK });
    expect(await main(["inspect", "--json", "--max-points", "2", "a.cir"], io)).toBe(2);
    expect(seen).toEqual({ out: "", err: CLI_USAGE });
  });

  it("reports a failure with the stable error code and exits 1", async () => {
    const { io, seen } = host({});
    expect(await main(["run", "--json", "gone.cir"], io)).toBe(1);
    expect(seen.err).toBe(`${CLI_ERROR_CODE}: no such file: gone.cir\n`);
  });

  it("CWE-703: reports standard input that fails part way, even when the failure is late", async () => {
    const { io, seen } = host({});
    const failing: CliIo = {
      ...io,
      readStandardInput: () =>
        new Promise((_resolve, reject) => setImmediate(() => reject(new Error("EIO: read interrupted")))),
    };
    expect(await main(["run", "--json", "-"], failing)).toBe(1);
    expect(seen).toEqual({ out: "", err: `${CLI_ERROR_CODE}: EIO: read interrupted\n` });
  });

  it("CWE-703: reports a refused deck file without running anything", async () => {
    const { io, seen } = host({});
    const refusing: CliIo = {
      ...io,
      readText: async () => {
        throw new Error("EACCES: permission denied");
      },
    };
    expect(await main(["inspect", "--json", "secret.cir"], refusing)).toBe(1);
    expect(seen).toEqual({ out: "", err: `${CLI_ERROR_CODE}: EACCES: permission denied\n` });
  });

  it("CWE-703: reports a standard output that cannot be written", async () => {
    const { io, seen } = host({ "a.cir": DECK });
    const broken: CliIo = {
      ...io,
      out: () => {
        throw new Error("EPIPE: broken pipe");
      },
    };
    expect(await main(["run", "--json", "a.cir"], broken)).toBe(1);
    expect(seen.err).toBe(`${CLI_ERROR_CODE}: EPIPE: broken pipe\n`);
  });

  it("CWE-703: rejects, rather than claiming success, when standard error is broken too", async () => {
    const broken: CliIo = {
      ...host({}).io,
      err: () => {
        throw new Error("EPIPE: broken pipe");
      },
    };
    await expect(main(["run", "--json", "gone.cir"], broken)).rejects.toThrow("EPIPE");
    await expect(main([], broken)).rejects.toThrow("EPIPE");
  });
});
