/**
 * ignored-flags.test.ts -- options that were accepted and then ignored (#23990).
 *
 * An option that is silently dropped is fail-open: the caller believes a
 * filter or a format was applied. Each option here must either do its job or
 * be refused. The tools run twice over: in-process, with a fake host (and, for
 * df, a fake system df), and as real programs from a command line.
 */

import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { spawnReal } from "./real-cli.js";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";
import { fileURLToPath } from "node:url";
import type { ToolHost } from "../src/tool-io.js";
import { run as df, type SystemDf } from "../src/df.js";
import { run as uniq } from "../src/uniq.js";
import { run as md5sum } from "../src/md5sum.js";
import { run as sha256sum } from "../src/sha256sum.js";

const root = fileURLToPath(new URL("..", import.meta.url));

/** Stands for the process ending: thrown by the fake `exit`. */
class Exited extends Error {}

/** Run a tool on a fake process and report what it did. */
function invoke(
  run: (host: ToolHost) => void,
  args: string[],
  { stdin = "", platform = "linux" }: { stdin?: string; platform?: string } = {},
) {
  let out = "";
  let err = "";
  const host = {
    argv: ["node", "tool", ...args],
    platform,
    env: {},
    stdout: { write: (chunk: string) => ((out += chunk), true) },
    stderr: { write: (chunk: string) => (err += chunk) },
    readStdin: () => Buffer.from(stdin),
    readFile: (name: string | Buffer) => fs.readFileSync(name),
    isStandardInput: () => "no",
    exitCode: 0,
    exit: (status?: number) => {
      host.exitCode = status ?? host.exitCode;
      throw new Exited();
    },
  };
  try {
    run(host as unknown as ToolHost);
  } catch (e) {
    if (!(e instanceof Exited)) throw e;
  }
  return { code: host.exitCode, out, err };
}

/** A system df that prints what it is told to and remembers how it was asked. */
function fakeDf(output: string) {
  const calls: string[][] = [];
  const systemDf: SystemDf = (args) => {
    calls.push(args);
    return output;
  };
  return { calls, run: (host: ToolHost) => df(host, systemDf) };
}

const BLOCKS =
  "Filesystem 1024-blocks Used Available Capacity Mounted on\n" +
  "/dev/a 2048 1024 1024 50% /mnt/a b\n";

describe("df passes each option to the system df", () => {
  it.each<[string[], string[]]>([
    [[], ["-P", "-k", "--"]],
    [["-T"], ["-P", "-k", "-T", "--"]],
    [["-a"], ["-P", "-k", "-a", "--"]],
    [["--all"], ["-P", "-k", "-a", "--"]],
    [["-l"], ["-P", "-k", "-l", "--"]],
    [["--total"], ["-P", "-k", "--total", "--"]],
    [["-t", "ext4", "--type=tmpfs"], ["-P", "-k", "-t", "ext4", "-t", "tmpfs", "--"]],
    [["-x", "tmpfs", "-xproc"], ["-P", "-k", "-x", "tmpfs", "-x", "proc", "--"]],
    [["-t", "-rf"], ["-P", "-k", "-t", "-rf", "--"]],
    [["-i"], ["-i", "--"]],
    [["-i", "-P"], ["-P", "-i", "--"]],
    [["-i", "-h"], ["-i", "-h", "--"]],
    [["-i", "-H"], ["-i", "-H", "--"]],
    [["-B", "1M"], ["-B", "1M", "--"]],
    [["-h", "--block-size=1M"], ["-B", "1M", "--"]],
    [["-B1M", "-h"], ["-P", "-k", "--"]],
    [["-P", "-B1M"], ["-P", "-B", "1M", "--"]],
    [["--", "-a"], ["-P", "-k", "--", "-a"]],
  ])("df %j runs df %j", (args, expected) => {
    const typed = expected.includes("-T") ? BLOCKS.replace("Filesystem", "Filesystem Type").replace("/dev/a", "/dev/a ext4") : BLOCKS;
    const fake = fakeDf(typed);
    expect(invoke(fake.run, args)).toMatchObject({ code: 0, err: "" });
    expect(fake.calls).toEqual([expected]);
  });
});

describe("df prints what was asked for", () => {
  const header = (args: string[], output = BLOCKS) =>
    invoke(fakeDf(output).run, args).out.split("\n")[0].split(/\s+/);

  it("heads the columns as GNU df does, with and without -P", () => {
    expect(header([])).toEqual(["Filesystem", "1K-blocks", "Used", "Available", "Use%", "Mounted", "on"]);
    expect(header(["-P"])).toEqual(["Filesystem", "1024-blocks", "Used", "Available", "Capacity", "Mounted", "on"]);
    expect(header(["-P", "-h"])).toEqual(["Filesystem", "Size", "Used", "Avail", "Use%", "Mounted", "on"]);
  });

  it("takes the headings and values of -i and -B from the system df", () => {
    const inodes = "Filesystem Inodes IUsed IFree IUse% Mounted on\n/dev/a 16M 2.5M 14M 16% /\n";
    expect(header(["-i", "-h"], inodes)).toEqual(["Filesystem", "Inodes", "IUsed", "IFree", "IUse%", "Mounted", "on"]);
    const blocks = "Filesystem 1M-blocks Used Available Use% Mounted on\n/dev/a 258020M 59195M 11197M 85% /\n";
    expect(invoke(fakeDf(blocks).run, ["-BM"]).out).toMatch(/1M-blocks[^]*258020M +59195M +11197M +85% \/\n$/);
  });

  it("keeps a row of dashes, a spaced name and the total line", () => {
    const output =
      "Filesystem 1024-blocks Used Available Capacity Mounted on\n" +
      "my disk 2048 1024 1024 50% /mnt/a b\n" +
      "gone - - - - /x\n" +
      "total 2048 1024 1024 50% -\n";
    const got = invoke(fakeDf(output).run, ["-h", "-a", "--total"]);
    expect(got.out).toMatch(/my disk +2\.0M +1\.0M +1\.0M +50% \/mnt\/a b\n/);
    expect(got.out).toMatch(/gone +- +- +- +- \/x\n/);
    expect(got.out).toMatch(/total +2\.0M +1\.0M +1\.0M +50% -\n$/);
  });

  it("reports a row it cannot read instead of dropping it", () => {
    const got = invoke(fakeDf(BLOCKS + "half a row\x1b\n").run, []);
    expect(got).toMatchObject({ code: 1, err: "df: cannot read this line from df: half a row\\x1b\n" });
    expect(got.out).toContain("/dev/a");
  });

  it("says command not found once when there is no df", () => {
    const missing: SystemDf = () => {
      throw Object.assign(new Error("spawn df ENOENT"), { code: "ENOENT" });
    };
    expect(invoke((host) => df(host, missing), [])).toEqual({ code: 1, out: "", err: "df: command not found\n" });
  });

  it.each([["-a"], ["-i"], ["-B1M"], ["-l"], ["-text4"], ["-xext4"], ["--total"]])(
    "refuses %s where it cannot be honoured",
    (option) => {
      const fake = fakeDf(BLOCKS);
      const got = invoke(fake.run, [option], { platform: "darwin" });
      expect(got).toMatchObject({ code: 1, out: "", err: expect.stringContaining("is not supported on darwin") });
      expect(fake.calls).toEqual([]);
    },
  );

  it("accepts -P everywhere", () => {
    expect(invoke(fakeDf(BLOCKS).run, ["-P"], { platform: "darwin" })).toMatchObject({ code: 0, err: "" });
  });
});

describe("uniq -D", () => {
  // "a a b c c c": two groups of repeats and one line on its own.
  const stdin = "a\nA\nb\nc\nc\nc\n";
  it.each<[string[], string]>([
    [["-D"], "c\nc\nc\n"],
    [["-i", "-D"], "a\nA\nc\nc\nc\n"],
    [["-i", "--all-repeated"], "a\nA\nc\nc\nc\n"],
    [["-i", "--all-repeated=none"], "a\nA\nc\nc\nc\n"],
    [["-i", "--all-repeated=prepend"], "\na\nA\n\nc\nc\nc\n"],
    [["-i", "--all-repeated=separate"], "a\nA\n\nc\nc\nc\n"],
    [["-i", "--all-repeated=prepend", "-D"], "a\nA\nc\nc\nc\n"],
    [["-i", "-D", "-d"], "a\nA\nc\nc\nc\n"],
    // GNU: with -u the last line of each group is left out.
    [["-i", "-D", "-u"], "a\nc\nc\n"],
    [["-i", "-D", "-d", "-u"], "a\nc\nc\n"],
  ])("uniq %j", (args, out) => {
    expect(invoke(uniq, args, { stdin })).toEqual({ code: 0, out, err: "" });
  });

  it("separates groups with NUL under -z", () => {
    const got = invoke(uniq, ["-z", "--all-repeated=separate"], { stdin: "a\0a\0b\0c\0c\0" });
    expect(got.out).toBe("a\0a\0\0c\0c\0");
  });

  it("refuses -c, as GNU does", () => {
    expect(invoke(uniq, ["-c", "-D"], { stdin })).toEqual({
      code: 1,
      out: "",
      err:
        "uniq: printing all duplicated lines and repeat counts is meaningless\n" +
        "Try 'uniq --help' for more information.\n",
    });
  });

  it("refuses a method it does not know", () => {
    expect(invoke(uniq, ["--all-repeated=both"], { stdin })).toMatchObject({ code: 1, out: "" });
  });
});

describe.each([
  ["md5sum", md5sum],
  ["sha256sum", sha256sum],
])("%s -c on a list with no checksum lines", (tool, run) => {
  const nothing = (name: string) => `${tool}: ${name}: no properly formatted checksum lines found\n`;

  it.each(["", "\n\n", "junk\n", "# only a comment\n"])("fails on %j", (stdin) => {
    for (const args of [["-c"], ["-c", "--status"], ["-c", "--quiet"]]) {
      expect(invoke(run, args, { stdin })).toEqual({ code: 1, out: "", err: nothing("'standard input'") });
    }
  });

  it("names the list, with control characters escaped", () => {
    const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "sums-"));
    try {
      const list = path.join(tmp, "a\x1b[2J");
      fs.writeFileSync(list, "");
      expect(invoke(run, ["-c", list])).toEqual({ code: 1, out: "", err: nothing(`'${tmp}/a'$'\\033''[2J'`) });
    } finally {
      fs.rmSync(tmp, { recursive: true, force: true });
    }
  });
});

describe("from the command line", () => {
  let tmp: string;
  beforeAll(() => {
    tmp = fs.mkdtempSync(path.join(os.tmpdir(), "ignored-flags-"));
    fs.writeFileSync(path.join(tmp, "empty"), "");
    fs.writeFileSync(path.join(tmp, "separate"), "a\na\nb\n");
  });
  afterAll(() => fs.rmSync(tmp, { recursive: true, force: true }));

  const cli = (tool: string, args: string[], input = "") => {
    const tsx = path.join(root, "node_modules", "tsx", "dist", "cli.mjs");
    const got = spawnReal(process.execPath, [tsx, path.join(root, "src", `${tool}.ts`), ...args], {
      cwd: tmp,
      input,
      encoding: "utf-8",
    });
    return { code: got.status, out: got.stdout, err: got.stderr };
  };

  // As in GNU, a method is only ever attached with `=`: the next word is a file.
  it.each(["-D", "--all-repeated"])("uniq %s separate reads the file called separate", (option) => {
    expect(cli("uniq", [option, "separate"])).toEqual({ code: 0, out: "a\na\n", err: "" });
  });

  it.each(["md5sum", "sha256sum"])("%s -c fails on an empty list", (tool) => {
    expect(cli(tool, ["-c", "empty"])).toEqual({
      code: 1,
      out: "",
      err: `${tool}: empty: no properly formatted checksum lines found\n`,
    });
  });

  // One program per test. Each start compiles the tool afresh, so a test that
  // starts several runs past its time limit when the machine is busy.
  describe.runIf(process.platform === "linux")("df really filters and formats", () => {
    /** The type of `/`, to include and exclude. */
    let type: string;
    beforeAll(() => {
      type = cli("df", ["-T", "/"]).out.split("\n")[1].split(/\s+/)[1];
    });

    it("-i counts inodes", () => {
      expect(cli("df", ["-i", "/"]).out).toMatch(/^Filesystem +Inodes +IUsed +IFree +IUse% +Mounted on\n/);
    });

    it("-B sets the block size", () => {
      expect(cli("df", ["-B1M", "/"]).out).toMatch(/1M-blocks/);
    });

    it("-B refuses a size of zero", () => {
      expect(cli("df", ["-B", "0", "/"])).toMatchObject({ code: 1, out: "" });
    });

    it("--total adds a total line", () => {
      expect(cli("df", ["--total", "-T", "/"]).out).toMatch(/\ntotal +- +\d+[^\n]* -\n$/);
    });

    it("-x leaves a type out", () => {
      expect(cli("df", ["-x", type, "/"])).toMatchObject({ code: 1, out: "" });
    });

    it("-t keeps a type, with -a, -l and -P", () => {
      expect(cli("df", ["-t", type, "-a", "-l", "-P", "/"])).toMatchObject({ code: 0, err: "" });
    });
  });
});
