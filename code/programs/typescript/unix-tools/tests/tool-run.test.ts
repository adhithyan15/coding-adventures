/**
 * tool-run.test.ts -- every tool that is run with a `ToolHost`, in-process.
 *
 * `run(host)` gets a fake process: a command line, what standard input holds,
 * an environment, and a terminal that remembers what was written to it. The
 * files are real ones in a scratch directory. The five file-changing tools
 * have their own seam and their own tests (`run.test.ts`).
 */

import { afterAll, beforeAll, describe, expect, it } from "vitest";
import * as fs from "node:fs";
import { fileURLToPath } from "node:url";
import * as os from "node:os";
import * as path from "node:path";
import type { ToolHost } from "../src/tool-io.js";
import type { SystemDf } from "../src/df.js";
import { createToolHost, sameAsStdin, runAsTool, type HostProcess } from "../src/node-io.js";

const src = new URL("../src/", import.meta.url);
const FILE_TOOLS = ["chmod", "chown", "cp", "mv", "split"];
const TOOLS = fs
  .readdirSync(src)
  .map((file) => file.replace(/\.ts$/, ""))
  .filter((name) => fs.existsSync(new URL(`../${name}.json`, src)))
  .filter((name) => !FILE_TOOLS.includes(name));

type Run = (host: ToolHost) => void | Promise<void>;
const runs: Record<string, Run> = {};

let tmp: string;
/** A path in the scratch directory. */
const at = (name: string) => `${tmp}/${name}`;
const write = (name: string, text: string | Buffer) => fs.writeFileSync(at(name), text);
const read = (name: string) => fs.readFileSync(at(name), "utf-8");

/**
 * df is given a system df with fixed output, so that neither the machine's
 * mounts nor its `PATH` plays a part. It fails on a path named `missing` as df
 * does: after listing the others, if there are any.
 */
const fakeSystemDf: SystemDf = (args) => {
  const typed = args.includes("-T");
  const header = `Filesystem ${typed ? "Type " : ""}1024-blocks Used Available Capacity Mounted on\n`;
  const row = `/dev/sda1 ${typed ? "ext4 " : ""}2048 1024 1024 50% /\n`;
  const paths = args.slice(args.indexOf("--") + 1);
  const missing = paths.find((p) => p.endsWith("/missing"));
  if (missing === undefined) return header + row;
  throw Object.assign(new Error("df failed"), {
    status: 1,
    stdout: paths.length > 1 ? header + row : "",
    stderr: `df: ${missing}: No such file or directory\n`,
  });
};

beforeAll(async () => {
  for (const tool of TOOLS) runs[tool] = (await import(`../src/${tool}.ts`)).run;
  const { run: df } = await import("../src/df.js");
  runs.df = (host) => df(host, fakeSystemDf);
  tmp = fs.mkdtempSync(path.join(os.tmpdir(), "tool-run-"));
  write("abc", "c\na\nb\n");
  write("sorted", "a\nb\nc\n");
  write("other", "a\nx\nc\n");
  write("k1", "1 one\n2 two\n3 three\n");
  write("k2", "1 uno\n3 tres\n4 cuatro\n");
  write("tabbed", "\tx\ty\n        z\n");
  write("dups", "a\na\nb\nc\nc\n");
  write("odd", "one\t\x01\x7f\x80\x9b\xa9\xff\n\n\n\ntwo");
  write("long", "aaa bbb ccc ddd\nshort\n");
  write("sections", "\\:\\:\\:\nhead\n\\:\\:\nbody\n\n\\:\nfoot\n");
  fs.mkdirSync(at("dir/sub"), { recursive: true });
  write("dir/f.txt", "hello\n");
  write("dir/.hidden", "h\n");
  write("dir/sub/g", "there\n");
  fs.mkdirSync(at("dir2/sub"), { recursive: true });
  write("dir2/f.txt", "changed\n");
  write("dir2/only", "o\n");
  write("dir2/sub/g", "there\n");
  fs.symlinkSync("f.txt", at("dir/link"));
});

afterAll(() => {
  fs.rmSync(tmp, { recursive: true, force: true });
});

interface Options {
  stdin?: string | Buffer;
  env?: Record<string, string>;
  /** Standard input cannot be read at all. */
  noStdin?: boolean;
  /** Stands in for reading standard input, whatever it then does. */
  read?: () => Buffer;
  tty?: boolean;
  /** What the host says it runs on. */
  platform?: string;
}

/** Stands for the process ending: thrown by the fake `exit`. */
class Exited extends Error {}

/**
 * A fake process. Once `exit` has been called nothing more is heard from it,
 * even if the tool's own `catch` swallows the throw, as with the real one.
 */
function fake(tool: string, args: string[], options: Options = {}) {
  let status: number | undefined;
  const seen = {
    out: "",
    err: "",
    waits: [] as number[],
    ticks: [] as Array<() => void>,
    signals: [] as Array<() => void>,
    onError: [] as Array<(err: NodeJS.ErrnoException) => void>,
    drain: [] as Array<() => void>,
    /** How many writes are accepted before the pipe is full. */
    room: 3,
  };
  const gone = () => status !== undefined;
  const stdin = () => {
    if (options.noStdin) throw new Error("no standard input");
    return Buffer.from(options.stdin ?? "");
  };
  const host: ToolHost = {
    argv: ["node", tool, ...args],
    platform: options.platform ?? process.platform,
    env: options.env ?? {},
    cwd: () => tmp,
    stdout: {
      write: (chunk) => {
        if (!gone()) seen.out += chunk.toString();
        return --seen.room > 0;
      },
      on: (_, listener) => seen.onError.push(listener),
      once: (_, listener) => seen.drain.push(listener),
    },
    stderr: { write: (chunk) => void (gone() || (seen.err += String(chunk))) },
    stdin: { isTTY: options.tty },
    readStdin: options.read ?? stdin,
    readDevStdin: stdin,
    readFile: (name) => fs.readFileSync(name),
    isStandardInput: () => "no",
    getgroups: () => [0],
    on: (_, listener) => seen.signals.push(listener),
    after: (ms, then) => {
      seen.waits.push(ms);
      then();
    },
    every: (_, tick) => void seen.ticks.push(tick),
    exit: (code) => {
      if (status === undefined) status = code ?? Number(host.exitCode ?? 0);
      throw new Exited();
    },
  };
  const result = () => ({ code: status ?? Number(host.exitCode ?? 0), out: seen.out, err: seen.err });
  return { host, seen, result };
}

async function invoke(tool: string, args: string[], options: Options = {}) {
  const { host, seen, result } = fake(tool, args, options);
  try {
    await runs[tool](host);
  } catch (err) {
    if (!(err instanceof Exited)) throw err;
  }
  return { ...result(), seen };
}

describe.each(TOOLS)("%s", (tool) => {
  it("answers --help and --version", async () => {
    // `true` and `false` keep their own status even here.
    expect(await invoke(tool, ["--help"])).toMatchObject({ code: 0, out: expect.stringContaining(tool) });
    expect(await invoke(tool, ["--version"])).toMatchObject({ code: 0, out: expect.stringMatching(/\d\.\d/) });
  });

  it("does not ignore an unknown flag", async () => {
    const result = await invoke(tool, ["--no-such-flag"]);
    if (tool === "true") expect(result).toMatchObject({ code: 0, out: "" });
    else if (tool === "echo") expect(result.code).toBeDefined();
    else expect(result.code).not.toBe(0);
  });
});

/** `[tool, arguments, what must come of it, options]`; `@` is the scratch directory. */
type Case = [string, string[], { code?: number; out?: string | RegExp; err?: string | RegExp }, Options?];

/** What a tool says, and how it leaves, when standard input cannot be had. */
const unreadable = (tool: string) => ({ code: 1, out: "", err: `${tool}: -: no standard input\n` });

const CASES: Case[] = [
  ["true", [], { code: 0, out: "" }],
  ["false", [], { code: 1, out: "" }],
  ["basename", ["/usr/bin/x.sh"], { out: "x.sh\n" }],
  // Exactly two operands: the second is a suffix, unless it is the whole name.
  ["basename", ["include/stdio.h", ".h"], { out: "stdio\n" }],
  ["basename", ["d/.h", ".h"], { out: ".h\n" }],
  ["basename", ["x.sh", ".c"], { out: "x.sh\n" }],
  ["basename", ["a.h", ".h", "b.h"], { code: 1, out: "", err: /extra operand/ }],
  ["basename", ["-a", "d/a.h", "b.h"], { out: "a.h\nb.h\n" }],
  ["basename", ["-s", ".h", "d/a.h", "b.h"], { out: "a\nb\n" }],
  ["basename", ["-z", "-s", ".c", "a.c", "d/b.c"], { out: "a\0b\0" }],
  ["basename", ["///"], { out: "/\n" }],
  ["basename", ["-s", ".h", ".h"], { out: ".h\n" }],
  ["dirname", ["/usr/bin/x", "y", "/", "a//b/"], { out: "/usr/bin\n.\n/\na\n" }],
  ["dirname", ["-z", "a/b"], { out: "a\0" }],
  ["echo", ["a", "b"], { out: "a b\n" }],
  ["echo", ["-n", "-e", "a\\tb\\n\\\\\\a\\b\\f\\r\\v\\0101\\x41\\q"], { out: /^a\tb\n\\/ }],
  ["echo", ["-e", "a\\cb"], { out: /^a/ }],
  ["cat", ["@/abc", "@/sorted"], { out: "c\na\nb\na\nb\nc\n" }],
  ["cat", ["-n"], { out: "     1\tq\n" }, { stdin: "q\n" }],
  ["cat", ["-A", "-s", "-b", "@/odd"], { out: /\^I\^A/ }],
  ["cat", ["-v", "@/odd"], { out: /two/ }],
  ["cat", ["-"], unreadable("cat"), { noStdin: true }],
  ["cat", ["@/missing"], { code: 1, err: /missing/ }],
  ["head", ["-n", "2", "@/abc"], { out: "c\na\n" }],
  ["head", ["-c", "3", "@/abc"], { out: "c\na" }],
  ["head", ["@/abc", "-"], { out: /==> standard input <==\nz/ }, { stdin: "z\n" }],
  ["head", ["-q", "@/abc", "@/missing"], { code: 1, err: /head: / }],
  ["head", [], unreadable("head"), { noStdin: true }],
  ["tail", ["-n", "1", "@/abc"], { out: "b\n" }],
  ["tail", ["-n", "+2", "@/abc"], { out: "a\nb\n" }],
  ["tail", ["-c", "2", "@/abc"], { out: "b\n" }],
  ["tail", ["-v", "@/abc", "@/missing"], { code: 1, err: /tail: / }],
  ["tail", [], { out: "z\n" }, { stdin: "z\n" }],
  ["tail", [], unreadable("tail"), { noStdin: true }],
  ["tail", ["-f"], { out: "z\n" }, { stdin: "z\n" }],
  ["sort", ["@/abc"], { out: "a\nb\nc\n" }],
  ["sort", ["-r", "-", "@/abc"], { out: "d\nc\nb\na\n" }, { stdin: "d\n" }],
  ["sort", ["@/missing"], { code: 2, err: /sort: / }],
  ["sort", [], { ...unreadable("sort"), code: 2 }, { noStdin: true }],
  // No flags: one line for each run of equal *adjacent* lines.
  ["uniq", [], { out: "a\nb\n" }, { stdin: "a\nb\nb\n" }],
  ["uniq", ["@/dups"], { out: "a\nb\nc\n" }],
  ["uniq", [], { out: "a\nb\na\n" }, { stdin: "a\nb\na\n" }],
  // A last line without a newline still counts, and gets one.
  ["uniq", [], { out: "a\nb\n" }, { stdin: "a\nb\nb" }],
  ["uniq", [], { out: "" }, { stdin: "" }],
  ["uniq", ["-c"], { out: "" }, { stdin: "" }],
  ["uniq", [], { out: "\n" }, { stdin: "\n\n" }],
  ["uniq", ["-c", "-d", "@/dups"], { out: "      2 a\n      2 c\n" }],
  ["uniq", ["-u"], { out: "b\n" }, { stdin: "a\na\nb\n" }],
  ["uniq", ["-w", "9", "@/dups"], { out: "a\nb\nc\n" }],
  ["uniq", ["-c", "-d", "-w", "9", "@/dups"], { out: "      2 a\n      2 c\n" }],
  ["uniq", ["-u", "-w", "9"], { out: "b\n" }, { stdin: "a\na\nb\n" }],
  ["uniq", [], { code: 1, out: "", err: "uniq: -: no standard input\n" }, { noStdin: true }],
  ["uniq", ["@/missing"], { code: 1, err: /uniq: / }],
  ["uniq", ["@/dups", "@/no/such/dir"], { code: 1, err: /uniq: / }],
  ["comm", ["@/sorted", "@/other"], { out: /b\n/ }],
  ["comm", ["-z", "-1", "-", "@/sorted"], { code: 0 }, { stdin: "a\0" }],
  ["comm", ["@/missing", "@/sorted"], { code: 1, err: /comm: .*missing/ }],
  ["comm", ["@/sorted", "@/missing"], { code: 1, err: /comm: .*missing/ }],
  ["cut", ["-c", "1", "@/k1"], { out: "1\n2\n3\n" }],
  ["cut", ["-d", " ", "-f", "2"], { out: "b\n" }, { stdin: "a b\n" }],
  ["cut", ["-c", "1", "@/missing"], { code: 1, err: /cut: / }],
  ["cut", ["-c", "1"], unreadable("cut"), { noStdin: true }],
  ["join", ["@/k1", "@/k2"], { out: "1 one uno\n3 three tres\n" }],
  ["join", ["-a", "1", "@/k1", "@/k2"], { out: /2 two/ }],
  ["join", ["-v", "2", "@/k1", "@/k2"], { out: "4 cuatro\n" }],
  ["join", ["@/k1", "@/missing"], { code: 1, err: /join: / }],
  ["paste", ["@/sorted", "@/abc"], { out: "a\tc\nb\ta\nc\tb\n" }],
  ["paste", ["-s", "-d", ",", "-"], { out: "x,y\n" }, { stdin: "x\ny\n" }],
  ["paste", ["@/missing"], { code: 1, err: /paste: / }],
  ["paste", ["-"], unreadable("paste"), { noStdin: true }],
  ["wc", ["-l", "@/abc"], { out: "3 " + "@/abc\n" }],
  ["wc", ["@/abc", "@/sorted"], { out: /total/ }],
  ["wc", ["-m", "-L"], { out: /2/ }, { stdin: "ab\n" }],
  ["wc", ["@/missing"], { code: 1, err: /wc: / }],
  ["wc", [], unreadable("wc"), { noStdin: true }],
  ["nl", ["@/abc"], { out: "     1\tc\n     2\ta\n     3\tb\n" }],
  ["nl", ["-h", "a", "-f", "a", "@/sections"], { out: /head[\s\S]*body[\s\S]*foot/ }],
  ["nl", ["-p", "-b", "a"], { out: /1\tq/ }, { stdin: "q" }],
  ["nl", ["@/missing"], { code: 1, err: /nl: / }],
  ["nl", [], unreadable("nl"), { noStdin: true }],
  ["fold", ["-w", "5", "-s", "@/long"], { out: /aaa / }],
  ["fold", ["-w", "2"], { out: "ab\nc" }, { stdin: "abc" }],
  ["fold", ["@/missing"], { code: 1, err: /fold: / }],
  ["fold", [], unreadable("fold"), { noStdin: true }],
  ["expand", ["-t", "4", "@/tabbed"], { out: /^ {4}x {3}y\n/ }],
  ["expand", ["-i"], { out: / {8}a\tb/ }, { stdin: "\ta\tb" }],
  ["expand", ["@/missing"], { code: 1, err: /expand: / }],
  ["expand", [], unreadable("expand"), { noStdin: true }],
  ["unexpand", ["-a", "@/tabbed"], { out: /\tz\n/ }],
  ["unexpand", ["-t", "4"], { out: "\ta" }, { stdin: "    a" }],
  ["unexpand", ["@/missing"], { code: 1, err: /unexpand: / }],
  ["unexpand", [], unreadable("unexpand"), { noStdin: true }],
  ["rev", ["@/k1"], { out: /^eno 1\n/ }],
  ["rev", ["-"], { out: "ba\n" }, { stdin: "ab" }],
  // No operand means standard input.
  ["rev", [], { out: "ba\ndc\n" }, { stdin: "ab\ncd\n" }],
  ["rev", [], { out: "" }, { stdin: "" }],
  ["rev", ["@/missing"], { code: 1, err: /rev: / }],
  ["rev", ["-"], { code: 1, out: "", err: "rev: -: no standard input\n" }, { noStdin: true }],
  ["rev", [], { code: 1, out: "", err: "rev: -: no standard input\n" }, { noStdin: true }],
  // The files that can be read are still reversed.
  ["rev", ["-", "@/k1"], { code: 1, out: /^eno 1\n/, err: /^rev: -: / }, { noStdin: true }],
  ["tr", ["a-c", "x-z"], { out: "xyz" }, { stdin: "abc" }],
  ["tr", ["-d", "a"], { out: "bc" }, { stdin: "abc" }],
  ["tr", ["-s", "a"], { out: "ab" }, { stdin: "aab" }],
  ["tr", ["-c", "-d", "a"], { out: "aa" }, { stdin: "aba" }],
  ["tr", ["-t", "abc", "x"], { out: "xbc" }, { stdin: "abc" }],
  ["tr", ["a", "b"], unreadable("tr"), { noStdin: true }],
  ["seq", ["3"], { out: "1\n2\n3\n" }],
  ["seq", ["-s", ",", "2", "4"], { out: "2,3,4\n" }],
  ["seq", ["-w", "8", "2", "10"], { out: "08\n10\n" }],
  ["seq", ["5", "1"], { code: 0, out: "" }],
  ["seq", ["x"], { code: 1, err: /invalid floating point/ }],
  ["seq", ["1", "0", "2"], { code: 1, err: /Zero increment/ }],
  ["md5sum", [], { out: "900150983cd24fb0d6963f7d28e17f72  -\n" }, { stdin: "abc" }],
  ["md5sum", ["-b", "-z", "@/abc"], { out: /^[0-9a-f]{32} \*.*\0$/ }],
  ["md5sum", ["@/missing"], { code: 1, err: /md5sum: / }],
  ["md5sum", [], unreadable("md5sum"), { noStdin: true }],
  ["md5sum", ["-c"], unreadable("md5sum"), { noStdin: true }],
  ["md5sum", ["-c", "@/missing"], { code: 1, err: /md5sum: / }],
  ["md5sum", ["-c", "-w", "--strict"], { code: 1, err: /improperly formatted/ }, { stdin: "junk\n" }],
  ["sha256sum", [], { out: /^ba7816bf.* {2}-\n$/ }, { stdin: "abc" }],
  ["sha256sum", ["-b", "-z", "@/abc"], { out: /^[0-9a-f]{64} \*.*\0$/ }],
  ["sha256sum", ["@/missing"], { code: 1, err: /sha256sum: / }],
  ["sha256sum", [], unreadable("sha256sum"), { noStdin: true }],
  ["sha256sum", ["-c"], unreadable("sha256sum"), { noStdin: true }],
  ["sha256sum", ["-c", "@/missing"], { code: 1, err: /sha256sum: / }],
  ["sha256sum", ["-c", "-w", "--strict"], { code: 1, err: /improperly formatted/ }, { stdin: "junk\n" }],
  ["cmp", ["@/abc", "@/abc"], { code: 0, out: "" }],
  ["cmp", ["@/abc", "@/sorted"], { code: 1, out: /differ/ }],
  ["cmp", ["-s", "@/abc", "@/sorted"], { code: 1, out: "" }],
  ["cmp", ["-l", "@/abc", "@/sorted"], { code: 1, out: /1 / }],
  ["cmp", ["@/abc"], { code: 1, err: /EOF/, out: "" }, { stdin: "c\n" }],
  ["cmp", ["-", "@/abc"], { code: 2, err: /cmp: / }],
  ["cmp", ["@/missing", "@/abc"], { code: 2, err: /cmp: / }],
  ["diff", ["@/abc", "@/abc"], { code: 0, out: "" }],
  ["diff", ["@/sorted", "@/other"], { code: 1, out: /x/ }],
  ["diff", ["-u", "@/sorted", "@/other"], { code: 1, out: /^---/ }],
  ["diff", ["-c", "@/sorted", "@/other"], { code: 1, out: /^\*\*\*/ }],
  ["diff", ["-q", "@/sorted", "@/other"], { code: 1, out: /differ/ }],
  ["diff", ["-r", "@/dir", "@/dir2"], { code: 1, out: /only/ }],
  ["diff", ["-r", "@/dir/sub", "@/dir2/sub"], { code: 0, out: "" }],
  ["diff", ["@/missing", "@/abc"], { code: 2, err: /diff: / }],
  ["grep", ["a", "@/abc"], { code: 0, out: "a\n" }],
  ["grep", ["zz", "@/abc"], { code: 1, out: "" }],
  ["grep", ["-l", "a", "@/abc", "@/k1"], { code: 0, out: /abc\n$/ }],
  ["grep", ["-L", "a", "@/abc", "@/k1"], { code: 1, out: /k1\n$/ }],
  ["grep", ["-n", "a", "@/abc", "@/sorted"], { out: /:2:a\n/ }],
  ["grep", ["(", "@/abc"], { code: 2, err: /./ }],
  ["grep", ["-e", "a", "@/abc"], { code: 2, err: /not supported/ }],
  ["ls", ["@/dir"], { out: /f\.txt/ }],
  ["ls", ["-l", "-h", "-a", "@/dir", "@/dir2"], { out: /\.hidden[\s\S]*only/ }],
  ["ls", ["-1", "-F", "@/dir"], { out: /sub\/\n/ }],
  ["ls", ["@/missing"], { code: 1, err: /./ }],
  ["du", ["-a", "-c", "@/dir"], { out: /total\n$/ }],
  ["du", ["-s", "-0", "-h", "@/dir"], { out: /\0$/ }],
  ["du", [], { code: 0 }],
  ["df", [], { out: /Filesystem/ }],
  ["df", ["-h", "/"], { out: /Filesystem/ }],
  ["df", ["@/missing"], { code: 1, out: "", err: /df: .*missing/ }],
  // The paths that do exist are still reported.
  ["df", ["/", "@/missing"], { code: 1, out: /Filesystem/, err: /missing/ }],
  ["realpath", ["@/dir/link"], { out: /dir\/f\.txt\n$/ }],
  ["realpath", ["-z", "--relative-to=@/dir", "@/dir/sub"], { out: "sub\0" }],
  ["realpath", ["--relative-base=@/dir", "@/dir/sub", "/"], { out: "sub\n/\n" }],
  ["realpath", ["-e", "@/missing"], { code: 1, err: /realpath: / }],
  ["realpath", ["-q", "-e", "@/missing"], { code: 1, err: "" }],
  ["printenv", [], { out: "A=1\nB=2\n" }, { env: { B: "2", A: "1" } }],
  ["printenv", ["-0", "A", "NOPE"], { code: 1, out: "1\0" }, { env: { A: "1" } }],
  ["env", ["-i", "A=1"], { out: "A=1\n" }],
  ["env", ["-u", "B"], { out: "A=1\n" }, { env: { A: "1", B: "2" } }],
  ["env", ["true"], { code: 0 }],
  ["env", ["false"], { code: 1 }],
  ["env", ["no-such-program-xyz"], { code: 127, err: /No such file/ }],
  ["logname", [], { out: "al\n" }, { env: { LOGNAME: "al" } }],
  ["logname", [], { code: 1, err: /no login name/ }],
  ["whoami", [], { out: /^\S+\n$/ }],
  ["id", [], { out: /^uid=\d+/ }],
  ["id", ["-u"], { out: /^\d+\n$/ }],
  ["id", ["-u", "-n"], { out: /^\S+\n$/ }],
  ["id", ["-g"], { out: /^\d+\n$/ }],
  ["id", ["-G", "-z"], { out: /\d/ }],
  ["groups", [], { out: /\S\n$/ }],
  ["groups", ["root"], { out: /^root : / }],
  ["groups", ["no_such_user_xyz"], { code: 1, err: /no such user/ }],
  ["uname", [], { out: /^\S+\n$/ }],
  ["uname", ["-a"], { out: / / }],
  ["nproc", [], { out: /^\d+\n$/ }],
  ["nproc", ["--ignore=100000"], { out: "1\n" }],
  ["tty", [], { code: 0, out: "/dev/tty\n" }, { tty: true }],
  ["tty", [], { code: 1, out: "not a tty\n" }],
  ["tty", ["-s"], { code: 1, out: "" }],
  ["pwd", ["-P"], { out: /^\/.*\n$/ }],
  ["pwd", [], { out: /^\/.*\n$/ }],
  ["pwd", [], { out: /^\/.*\n$/ }, { env: { PWD: "/no/such/place" } }],
  ["pwd", [], { out: /^\/.*\n$/ }, { env: { PWD: process.cwd() } }],
  ["xargs", ["echo"], { code: 0 }, { stdin: "a b" }],
  ["xargs", ["-a", "@/abc"], { code: 0 }],
  ["xargs", ["-r", "-t", "false"], { code: 0, err: "" }],
  ["xargs", ["false"], { code: 123 }, { stdin: "a" }],
  ["xargs", ["-t", "true"], { code: 0, err: "true a\n" }, { stdin: "a" }],
  ["xargs", ["-p"], { code: 2, err: /not supported/ }],
  ["tar", [], { code: 2, err: /is required/ }],
  ["tar", ["-z", "-t"], { code: 2, err: /not supported/ }],
  ["tar", ["-t", "-f", "@/missing"], { code: 2, err: /tar: / }],
  ["sleep", ["0"], { code: 0 }],
  ["sleep", ["x"], { code: 1, err: /sleep: / }],
  ["mkdir", ["@/abc"], { code: 1, err: /mkdir: / }],
  ["rmdir", ["@/dir"], { code: 1, err: /rmdir: / }],
  ["rm", ["@/missing"], { code: 1, err: /cannot remove/ }],
  ["rm", ["-f", "@/missing"], { code: 0, err: "" }],
  ["rm", ["@/dir"], { code: 1, err: /Is a directory/ }],
  ["touch", ["-d", "not a date", "@/t"], { code: 1, err: /invalid date/ }],
  ["touch", ["-r", "@/missing", "@/t"], { code: 1, err: /touch: / }],
  ["touch", ["-t", "bad", "@/t"], { code: 1, err: /touch: / }],
  ["touch", ["@/no/such/file"], { code: 1, err: /touch: / }],
  ["ln", ["a", "b", "@/abc"], { code: 1, err: /not a directory/ }],
  ["ln", ["@/missing", "@/hard"], { code: 1, err: /ln: / }],
  ["tee", [], unreadable("tee"), { noStdin: true }],
  ["tr", ["-d", "-s", "a", "b"], { out: "b" }, { stdin: "abbb" }],
  ["tr", ["-s", "ab", "xy"], { out: "xy" }, { stdin: "aabb" }],
  ["touch", ["-t", "01020304", "@/stamp"], { code: 0 }],
  ["touch", ["-t", "7001020304.05", "@/stamp"], { code: 0 }],
  ["touch", ["-t", "200001020304", "@/stamp"], { code: 0 }],
  ["uniq", ["-i", "-f", "1", "-s", "1", "-w", "9"], { out: "1 xA\n" }, { stdin: "1 xA\n2 xa\n" }],
  ["nl", ["-n", "ln", "-w", "3"], { out: "1  \tq\n" }, { stdin: "q\n" }],
  ["nl", ["-n", "rz", "-w", "3"], { out: "001\tq\n" }, { stdin: "q\n" }],
  ["expand", ["-t", "2,6"], { out: "  a   b c\n" }, { stdin: "\ta\tb\tc\n" }],
  ["xargs", [], { code: 1, err: /unmatched/ }, { stdin: "'a" }],
];

describe("what each tool does", () => {
  it.each(CASES)("%s %j", async (tool, args, expected, options) => {
    const real = (text: string) => text.replaceAll("@", tmp);
    const result = await invoke(tool, args.map(real), options);
    expect(result.code, result.err).toBe(expected.code ?? 0);
    for (const stream of ["out", "err"] as const) {
      const want = expected[stream];
      if (want instanceof RegExp) expect(result[stream]).toMatch(want);
      else if (want !== undefined) expect(result[stream]).toBe(real(want));
    }
  });
});

describe("df -T", () => {
  // The type column comes from the system's df, which spells it -T on Linux.
  it("adds a Type column", async () => {
    const plain = await invoke("df", ["/"], { platform: "linux" });
    const typed = await invoke("df", ["-T", "/"], { platform: "linux" });
    expect(typed.code, typed.err).toBe(0);
    const [header, row] = typed.out.split("\n").map((line) => line.split(/\s+/));
    expect(header.slice(0, 3)).toEqual(["Filesystem", "Type", "1K-blocks"]);
    expect(row[1]).toMatch(/^[a-z][\w.]*$/i);
    expect(row[2]).toMatch(/^\d+$/);
    expect(plain.out).not.toContain("Type");
  });

  it("is refused, not ignored, where the type cannot be had", async () => {
    const result = await invoke("df", ["-T", "/"], { platform: "darwin" });
    expect(result).toMatchObject({ code: 1, out: "", err: expect.stringContaining("not supported") });
  });
});

describe("standard input that cannot be had", () => {
  /** Every tool that goes through the shared reader and decodes what it got. */
  const DECODERS: Array<[string, string[]]> = [
    // With no option `cat` copies bytes and decodes nothing.
    ["cat", ["-n"]],
    ["cut", ["-c", "1"]],
    ["expand", []],
    ["fold", []],
    ["head", []],
    ["md5sum", ["-c"]],
    ["nl", []],
    ["paste", ["-"]],
    ["rev", []],
    ["sha256sum", ["-c"]],
    ["sort", []],
    ["tail", []],
    ["tr", ["a", "b"]],
    ["unexpand", []],
    ["uniq", []],
    ["wc", []],
  ];

  // Reading may work and decoding still fail: input longer than the longest
  // string Node can make. The message is escaped before it reaches a terminal.
  const undecodable = () =>
    ({
      toString: () => {
        throw new RangeError("too long\x1b[2J");
      },
    }) as unknown as Buffer;

  it.each(DECODERS)("%s %j reports a failed decode", async (tool, args) => {
    const got = await invoke(tool, args, { read: undecodable });
    // `sort` keeps 1 for "out of order"; trouble is 2.
    const code = tool === "sort" ? 2 : 1;
    expect(got).toMatchObject({ code, out: "", err: `${tool}: -: too long\\x1b[2J\n` });
  });

  // Not everything thrown is an Error; the reason is still given.
  it("reports a reason that is not an Error", async () => {
    const read = () => {
      throw "gone";
    };
    expect(await invoke("cat", [], { read })).toMatchObject({ code: 1, err: "cat: -: gone\n" });
  });

  // One operand is lost; the others are still done, and the status says so.
  // Not `sort`: its output is one result made of every input (#23996).
  it.each<[string, string[], RegExp | string]>([
    ["cat", ["-", "@/abc"], "c\na\nb\n"],
    ["cut", ["-c", "1", "-", "@/abc"], "c\na\nb\n"],
    ["expand", ["-", "@/abc"], "c\na\nb\n"],
    ["fold", ["-", "@/abc"], "c\na\nb\n"],
    ["head", ["-q", "-", "@/abc"], "c\na\nb\n"],
    ["md5sum", ["-", "@/abc"], /^[0-9a-f]{32} {2}\S*abc\n$/],
    ["nl", ["-", "@/abc"], "     1\tc\n     2\ta\n     3\tb\n"],
    ["paste", ["-", "@/abc"], "\tc\n\ta\n\tb\n"],
    ["rev", ["-", "@/abc"], "c\na\nb\n"],
    ["sha256sum", ["-", "@/abc"], /^[0-9a-f]{64} {2}\S*abc\n$/],
    ["tail", ["-q", "-", "@/abc"], "c\na\nb\n"],
    ["unexpand", ["-", "@/abc"], "c\na\nb\n"],
    ["wc", ["-l", "-", "@/abc"], /^3 \S*abc\n$/],
  ])("%s %j still does the other operands", async (tool, args, out) => {
    const named = args.map((arg) => arg.replace(/^@\//, `${tmp}/`));
    const got = await invoke(tool, named, { noStdin: true });
    expect(got).toMatchObject({ code: 1, err: `${tool}: -: no standard input\n` });
    if (typeof out === "string") expect(got.out).toBe(out);
    else expect(got.out).toMatch(out);
  });

  it.each(["md5sum", "sha256sum"])("%s -c still checks the other lists", async (tool) => {
    const sums = (await invoke(tool, [at("abc")])).out;
    write(`${tool}.sums`, sums);
    const got = await invoke(tool, ["-c", "-", at(`${tool}.sums`)], { noStdin: true });
    expect(got).toMatchObject({ code: 1, err: `${tool}: -: no standard input\n` });
    expect(got.out).toMatch(/abc: OK\n$/);
  });

  // As GNU tee does: the files are still opened, and get what was read, which
  // here is nothing. `-a` therefore keeps what a file already held.
  it("tee still writes what it can, and reports", async () => {
    write("tee-new", "old\n");
    write("tee-append", "old\n");
    expect(await invoke("tee", [at("tee-new")], { noStdin: true })).toMatchObject(unreadable("tee"));
    expect(read("tee-new")).toBe("");
    expect(await invoke("tee", ["-a", at("tee-append")], { noStdin: true })).toMatchObject(unreadable("tee"));
    expect(read("tee-append")).toBe("old\n");
    const both = await invoke("tee", [at("no/such/file")], { noStdin: true });
    expect(both.code).toBe(1);
    // The file is opened first, as GNU opens it, so it is reported first.
    expect(both.err).toMatch(/^tee: .*no\/such\/file: .*\ntee: -: no standard input\n$/);
  });

  // tee has no business decoding: every byte goes through, text or not.
  it("tee copies bytes, not text", async () => {
    const bytes = Buffer.from([0x00, 0xff, 0xfe, 0x0a]);
    const { host } = fake("tee", [at("tee-bytes")], { stdin: bytes });
    const chunks: Array<string | Uint8Array> = [];
    host.stdout.write = (chunk) => chunks.push(chunk) > 0;
    await runs["tee"](host);
    expect(chunks).toEqual([bytes]);
    expect(fs.readFileSync(at("tee-bytes"))).toEqual(bytes);
  });
});

describe("tools that change files", () => {
  it("mkdir, rmdir and rm", async () => {
    expect((await invoke("mkdir", ["-v", "-m", "700", at("m")])).out).toContain("created");
    expect((await invoke("mkdir", ["-p", at("p/q/r")])).code).toBe(0);
    expect((await invoke("rmdir", ["-v", at("m")])).out).toContain("removing");
    expect((await invoke("rmdir", ["-p", "--ignore-fail-on-non-empty", at("p/q/r")])).code).toBeLessThanOrEqual(1);
    expect(fs.existsSync(at("p"))).toBe(false);

    fs.mkdirSync(at("r/s"), { recursive: true });
    fs.mkdirSync(at("e"));
    write("r/f", "f");
    write("g", "g");
    expect((await invoke("rm", ["-v", "-d", at("e")])).out).toContain("removed directory");
    expect((await invoke("rm", ["-v", "-r", at("r")])).out).toContain("removed directory");
    expect((await invoke("rm", ["-v", at("g")])).out).toContain("removed");
    expect(fs.existsSync(at("r")) || fs.existsSync(at("g"))).toBe(false);
  });

  it("touch", async () => {
    write("ref", "r");
    fs.utimesSync(at("ref"), new Date(1000), new Date(1000));
    await invoke("touch", ["-r", at("ref"), at("t1")]);
    expect(fs.statSync(at("t1")).mtimeMs).toBe(1000);
    await invoke("touch", ["-d", "2001-02-03T00:00:00Z", at("t1")]);
    expect(fs.statSync(at("t1")).mtime.getUTCFullYear()).toBe(2001);
    await invoke("touch", ["-a", "-t", "200202030405", at("t1")]);
    expect(fs.statSync(at("t1")).atime.getFullYear()).toBe(2002);
    await invoke("touch", ["-m", at("t1")]);
    expect((await invoke("touch", ["-c", at("t2")])).code).toBe(0);
    expect(fs.existsSync(at("t2"))).toBe(false);
  });

  it("ln", async () => {
    fs.mkdirSync(at("links"));
    write("target", "t");
    write("second", "2");
    expect((await invoke("ln", ["-v", at("target"), at("hard")])).out).toContain("=>");
    expect((await invoke("ln", ["-s", "-v", at("target"), at("soft")])).out).toContain("->");
    await invoke("ln", ["-s", "-f", at("second"), at("soft")]);
    expect(read("soft")).toBe("2");
    expect((await invoke("ln", ["-n", at("target"), at("links")])).code).toBe(0);
    // `-f` refuses to replace another hard link to its source, so put a
    // different file in the way first.
    fs.rmSync(at("links/target"));
    write("links/target", "old");
    expect((await invoke("ln", ["-s", "-f", at("target"), at("second"), at("links")])).code).toBe(0);
    expect(fs.readdirSync(at("links")).sort()).toEqual(["second", "target"]);
  });

  it("ln with one operand links into the working directory", async () => {
    // The name is relative, so this one is refused rather than creating a file:
    // the working directory already holds a `package.json`.
    const result = await invoke("ln", [at("nowhere/package.json")]);
    expect(result).toMatchObject({ code: 1, err: expect.stringContaining("ln: ") });
  });

  it("tee copies, appends and reports a bad file", async () => {
    expect((await invoke("tee", [at("tee1")], { stdin: "a" })).out).toBe("a");
    const result = await invoke("tee", ["-a", "-i", at("tee1"), at("no/such")], { stdin: "b" });
    expect(result).toMatchObject({ code: 1, err: expect.stringContaining("tee: ") });
    expect(read("tee1")).toBe("ab");
    expect(result.seen.signals).toHaveLength(1);
    result.seen.signals[0]();
  });

  it("sort -o and uniq with an output file", async () => {
    await invoke("sort", ["-o", at("so"), at("abc")]);
    expect(read("so")).toBe("a\nb\nc\n");
    await invoke("uniq", ["-w", "9", at("dups"), at("uo")]);
    expect(read("uo")).toBe("a\nb\nc\n");
  });

  it("tar creates, lists and extracts", async () => {
    const created = await invoke("tar", ["-c", "-v", "-f", at("a.tar"), "-C", at("dir"), "f.txt", "sub"]);
    expect(created).toMatchObject({ code: 0, err: expect.stringContaining("f.txt") });
    expect((await invoke("tar", ["-t", "-f", at("a.tar")])).out).toContain("sub/g");
    expect((await invoke("tar", ["-t", "-v"], { stdin: fs.readFileSync(at("a.tar")) })).out).toContain("f.txt");
    fs.mkdirSync(at("x"));
    const extracted = await invoke("tar", ["-x", "-v", "-f", at("a.tar"), "-C", at("x")]);
    expect(extracted.code, extracted.err).toBe(0);
    expect(read("x/sub/g")).toBe("there\n");
    // Without -C, standard input and the working directory are used.
    const again = await invoke("tar", ["-x", "-k"], { stdin: fs.readFileSync(at("a.tar")) });
    expect(again.code, again.err).toBe(0);
    expect((await invoke("tar", ["-c", "f.txt"])).out).toContain("f.txt");
  });
});

describe("tools that wait or never finish", () => {
  it("sleep waits for the sum of its arguments", async () => {
    expect((await invoke("sleep", ["1", "2m"])).seen.waits).toEqual([121_000]);
  });

  it("tail -f prints what is appended, and rides out a missing file", async () => {
    write("log", "one\n");
    const { seen, host, result } = fake("tail", ["-f", at("log"), at("later")]);
    await runs.tail(host);
    fs.appendFileSync(at("log"), "two\n");
    seen.ticks[0]();
    seen.ticks[0]();
    expect(result().out.endsWith("two\n")).toBe(true);
  });

  it.each([
    [[], "y\n"],
    [["a"], "a\n"],
    [["a", "b"], "a b\n"],
  ])("yes %j writes until the pipe is full, then again when it drains", async (args, line) => {
    const { host, seen, result } = fake("yes", args);
    await runs.yes(host);
    expect(result().out).toBe(line.repeat(3));
    seen.drain[0]();
    expect(result().out).toBe(line.repeat(4));
  });

  it.each([
    ["EPIPE", 0],
    ["EIO", 1],
  ])("yes leaves on %s with status %i", async (code, status) => {
    const { host, seen, result } = fake("yes", []);
    await runs.yes(host);
    expect(() => seen.onError[0](Object.assign(new Error(), { code }))).toThrow(Exited);
    expect(result().code).toBe(status);
  });
});

describe("createToolHost and runAsTool", () => {
  const stream = { write: () => true, on: () => {}, once: () => {} };
  const process_ = (argv: string[]) => {
    const calls: unknown[] = [];
    const host: HostProcess = {
      argv,
      platform: "linux",
      env: { A: "1" },
      cwd: () => "/here",
      stdout: stream,
      stderr: stream,
      stdin: {},
      getgroups: () => [7],
      on: (event) => calls.push(event),
      exit: (status) => {
        calls.push(status);
        throw new Exited();
      },
    };
    return { host, calls };
  };

  it("passes each request on to the process", async () => {
    const { host, calls } = process_(["node", "x"]);
    const tool = createToolHost(host, (from) => Buffer.from(String(from)));
    expect([tool.argv, tool.platform, tool.env, tool.cwd(), tool.getgroups!()]).toEqual([
      host.argv, "linux", { A: "1" }, "/here", [7],
    ]);
    expect([tool.stdout, tool.stdin]).toEqual([stream, host.stdin]);
    // Standard error goes through a last escaping step (#23067).
    const said: string[] = [];
    const speaking = { ...host, stderr: { write: (text: string) => said.push(text) } };
    createToolHost(speaking).stderr.write("a\x1b\x07\u009b\u202e\tb\nc\n");
    expect(said).toEqual(["a\\x1b\\x07\\x9b\\u{202e}\tb\nc\n"]);
    expect([String(tool.readStdin()), String(tool.readDevStdin())]).toEqual(["0", "/dev/stdin"]);
    tool.exitCode = 4;
    expect([host.exitCode, tool.exitCode]).toEqual([4, 4]);
    tool.on("SIGINT", () => {});
    expect(() => tool.exit(3)).toThrow(Exited);
    expect(calls).toEqual(["SIGINT", 3]);
    await new Promise<void>((done) => tool.after(0, done));
  });

  it("reads a file by its path, given as text or bytes", () => {
    const tool = createToolHost(process_(["node", "x"]).host, (from) => Buffer.from(String(from)));
    expect([String(tool.readFile("a")), String(tool.readFile(Buffer.from("b")))]).toEqual(["a", "b"]);
    const real = createToolHost(process_(["node", "x"]).host);
    const self = fileURLToPath(new URL("yes.ts", src));
    expect(real.readFile(self)).toEqual(fs.readFileSync(self));
  });

  // Whatever this process has as descriptor 0, /dev/stdin names it.
  it.skipIf(!fs.existsSync("/dev/stdin"))("knows standard input by identity, not by name", () => {
    const tool = createToolHost(process_(["node", "x"]).host);
    expect(tool.isStandardInput("/dev/stdin")).toBe("yes");
    expect(tool.isStandardInput(fileURLToPath(new URL("yes.ts", src)))).toBe("no");
    expect(tool.isStandardInput("/no/such/file")).toBe("no");
  });

  // Not knowing what standard input is must not pass for either answer.
  it.each<[string, string | null, string | null, "yes" | "no" | "unknown"]>([
    ["the same file", "1:2", "1:2", "yes"],
    ["another file", "1:2", "1:3", "no"],
    ["another device", "1:2", "9:2", "no"],
    ["a path that cannot be asked about", "1:2", null, "no"],
    ["standard input that cannot be asked about", null, "1:2", "unknown"],
    ["neither", null, null, "unknown"],
  ])("compares identities: %s", (_, input, named, same) => {
    const answer = (id: string | null) => () => {
      if (id === null) throw new Error("no stat");
      const [dev, ino] = id.split(":").map(BigInt);
      return { dev, ino };
    };
    expect(sameAsStdin("list", { stat: answer(named), input: answer(input) })).toBe(same);
  });

  it("runs the tool only when its module is the program", () => {
    const module = new URL("yes.ts", src).href;
    let runsSeen = 0;
    runAsTool(module, () => runsSeen++, process_(["node", "/elsewhere"]).host);
    expect(runsSeen).toBe(0);
    runAsTool(module, () => runsSeen++, process_(["node", new URL("yes.ts", src).pathname]).host);
    expect(runsSeen).toBe(1);
  });
});
