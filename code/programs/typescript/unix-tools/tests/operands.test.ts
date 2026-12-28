/**
 * operands.test.ts -- what you name on the command line is what gets used.
 *
 * The functions each tool exports were always tested; the few lines of `main`
 * that hand them the parsed operands were not. Twelve tools read
 * `result.args`, a field the parser does not have, so every operand was
 * silently dropped (issue #23043). Only running the tool as a program sees
 * that, so each test here does exactly that: a real process, in its own
 * temporary directory, judged by its output and the files it leaves behind.
 */

import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { spawnSync } from "node:child_process";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";
import { createRequire } from "node:module";
import { fileURLToPath, pathToFileURL } from "node:url";
import { runXargs } from "../src/xargs.js";

/** tsx's loader as a URL, so a child process finds it from any directory. */
const TSX = pathToFileURL(createRequire(import.meta.url).resolve("tsx")).href;

let tmp: string;

beforeEach(() => {
  tmp = fs.mkdtempSync(path.join(os.tmpdir(), "operands-test-"));
});

afterEach(() => {
  fs.rmSync(tmp, { recursive: true, force: true });
});

/** Run a tool as a user would: `tool arg1 arg2 ...` inside `tmp`. */
function run(tool: string, args: string[], overrides: NodeJS.ProcessEnv = {}, input?: string) {
  // The child inherits this environment, VITEST and all: a tool decides
  // whether to run from its command line. This process's environment is not
  // touched.
  const script = fileURLToPath(new URL(`../src/${tool}.ts`, import.meta.url));
  const child = spawnSync(
    process.execPath,
    ["--import", TSX, script, ...args],
    {
      cwd: tmp,
      input,
      env: { ...process.env, ...overrides },
      encoding: "utf-8",
      timeout: 30_000,
      maxBuffer: 16 * 1024 * 1024,
    },
  );
  return { code: child.status, out: child.stdout, err: child.stderr };
}

/** Create a file in `tmp`. */
function file(name: string, content: string): void {
  fs.writeFileSync(path.join(tmp, name), content);
}

/** Read a file in `tmp`. */
function read(name: string): string {
  return fs.readFileSync(path.join(tmp, name), "utf-8");
}

/** Does this name exist in `tmp`? */
function exists(name: string): boolean {
  return fs.existsSync(path.join(tmp, name));
}

describe("positional operands take effect", { timeout: 60_000 }, () => {
  // #23981: each of these printed the wrong thing and reported success.
  it("uniq with no flags keeps one line of each run", () => {
    expect(run("uniq", [], {}, "a\nb\nb\n")).toMatchObject({ code: 0, out: "a\nb\n" });
  });

  // `rev < somedir`: the shell opens a directory happily; reading it fails.
  // cmp and tar reach standard input another way and use their own status.
  it.skipIf(process.platform === "win32").each<[string, string[], number, string]>([
    ["cat", [], 1, "cat: -: "],
    ["cut", ["-c", "1"], 1, "cut: -: "],
    ["expand", [], 1, "expand: -: "],
    ["fold", [], 1, "fold: -: "],
    ["head", [], 1, "head: -: "],
    ["md5sum", [], 1, "md5sum: -: "],
    ["md5sum", ["-c"], 1, "md5sum: -: "],
    ["nl", [], 1, "nl: -: "],
    ["paste", ["-"], 1, "paste: -: "],
    ["rev", [], 1, "rev: -: "],
    ["sha256sum", [], 1, "sha256sum: -: "],
    ["sha256sum", ["-c"], 1, "sha256sum: -: "],
    ["sort", [], 2, "sort: -: "],
    ["tail", [], 1, "tail: -: "],
    ["tee", [], 1, "tee: -: "],
    ["tr", ["a", "b"], 1, "tr: -: "],
    ["unexpand", [], 1, "unexpand: -: "],
    ["uniq", [], 1, "uniq: -: "],
    ["wc", [], 1, "wc: -: "],
    ["cmp", ["empty"], 2, "cmp: "],
    ["tar", ["-t"], 2, "tar: "],
  ])("%s %j fails when standard input cannot be read", (tool, args, status, prefix) => {
    file("empty", "");
    const script = fileURLToPath(new URL(`../src/${tool}.ts`, import.meta.url));
    const directory = fs.openSync(tmp, "r");
    try {
      const child = spawnSync(process.execPath, ["--import", TSX, script, ...args], {
        cwd: tmp,
        stdio: [directory, "pipe", "pipe"],
        encoding: "utf-8",
        timeout: 30_000,
      });
      expect(child).toMatchObject({ status, stdout: "" });
      expect(child.stderr.startsWith(`${prefix}EISDIR`), child.stderr).toBe(true);
    } finally {
      fs.closeSync(directory);
    }
  });

  it("basename NAME SUFFIX strips the suffix", () => {
    expect(run("basename", ["include/stdio.h", ".h"])).toMatchObject({ code: 0, out: "stdio\n" });
  });

  it("rev with no operand reads standard input", () => {
    expect(run("rev", [], {}, "ab\n")).toMatchObject({ code: 0, out: "ba\n" });
  });

  it("df of a missing path says so and fails", () => {
    const result = run("df", ["no-such-file"]);
    expect(result).toMatchObject({ code: 1, out: "" });
    expect(result.err).toContain("no-such-file");
  });

  it("cmp FILE1 FILE2 compares the two named files", () => {
    file("a", "same\nleft\n");
    file("b", "same\nright\n");

    const result = run("cmp", ["a", "b"]);

    expect(result.code).toBe(1);
    expect(result.out).toContain("a b differ: byte 6, line 2");
  });

  it("diff FILE1 FILE2 compares the two named files", () => {
    file("a", "old\n");
    file("b", "new\n");

    // --brief names both files and does not depend on the output format.
    const result = run("diff", ["--brief", "a", "b"]);

    expect(result.code).toBe(1);
    expect(result.out).toBe("Files a and b differ\n");
  });

  it("env NAME=VALUE prints the assignment", () => {
    const result = run("env", ["UNIX_TOOLS_OPERAND=taken"]);

    expect(result.code).toBe(0);
    expect(result.out.split("\n")).toContain("UNIX_TOOLS_OPERAND=taken");
  });

  it("env NAME=VALUE COMMAND ARG... runs it without a shell", () => {
    file(
      "show.cjs",
      "process.stdout.write(`${process.env.GREETING}|${process.argv[2]}`);",
    );
    // A shell would split this at `;` and run the second half.
    const hostile = "a; echo INJECTED";

    const result = run("env", [
      "GREETING=hello",
      process.execPath,
      "show.cjs",
      hostile,
    ]);

    expect(result.code).toBe(0);
    expect(result.out).toBe(`hello|${hostile}`);
  });

  it("env COMMAND reports 127 when there is no such command", () => {
    expect(run("env", ["no-such-command-23043"]).code).toBe(127);
  });

  it("grep PATTERN FILE searches the named file for the pattern", () => {
    file("notes", "hay\nneedle\nhay\n");

    const result = run("grep", ["needle", "notes"]);

    expect(result.code).toBe(0);
    expect(result.out).toBe("needle\n");
  });

  it("join FILE1 FILE2 joins the two named files", () => {
    file("a", "1 apple\n");
    file("b", "1 red\n");

    const result = run("join", ["a", "b"]);

    expect(result.code).toBe(0);
    expect(result.out).toBe("1 apple red\n");
  });

  it("ls DIR lists that directory, not the current one", () => {
    fs.mkdirSync(path.join(tmp, "sub"));
    file("sub/inside", "");
    file("outside", "");

    const result = run("ls", ["sub"]);

    expect(result.code).toBe(0);
    expect(result.out).toBe("inside\n");
  });

  it("xargs COMMAND ARG... runs that command on the input", () => {
    file("items", "a b\n");

    const result = run("xargs", ["-a", "items", "echo", "given"]);

    expect(result.code).toBe(0);
    expect(result.out.trim()).toBe("given a b");
  });

  it("xargs with no command still defaults to echo", () => {
    file("items", "a b\n");

    const result = run("xargs", ["-a", "items"]);

    expect(result.code).toBe(0);
    expect(result.out.trim()).toBe("a b");
  });
});

/** Every name under `tmp`, with its permission bits and contents. */
function snapshot(dir: string = tmp): string[] {
  return fs.readdirSync(dir).sort().flatMap((name) => {
    const full = path.join(dir, name);
    const stat = fs.lstatSync(full);
    const what = stat.isDirectory() ? "" : fs.readFileSync(full, "utf-8");
    const line = `${path.relative(tmp, full)} ${stat.mode} ${what}`;
    return stat.isDirectory() ? [line, ...snapshot(full)] : [line];
  });
}

const linux = process.platform === "linux";

describe.runIf(linux)("the file-changing tools act safely (#23066)", { timeout: 60_000 }, () => {
  beforeEach(() => {
    file("a", "one\ntwo\n");
    file("b", "other\n");
    fs.mkdirSync(path.join(tmp, "dir"));
    file("dir/inside", "kept\n");
  });

  const succeed = (tool: string, args: string[]) => {
    expect(run(tool, args)).toMatchObject({ code: 0, err: "" });
  };

  it("cp copies, with -t and after --", () => {
    succeed("cp", ["a", "c"]);
    succeed("cp", ["-t", "dir", "a"]);
    succeed("cp", ["--", "b", "-rf"]);
    expect([read("c"), read("dir/a"), read("-rf")]).toEqual(["one\ntwo\n", "one\ntwo\n", "other\n"]);
  });

  it("mv moves, with -t", () => {
    succeed("mv", ["-t", "dir", "a", "b"]);
    expect([exists("a"), read("dir/a"), read("dir/b")]).toEqual([false, "one\ntwo\n", "other\n"]);
  });

  it("chmod changes modes", () => {
    succeed("chmod", ["-R", "700", "dir"]);
    expect(fs.statSync(path.join(tmp, "dir/inside")).mode & 0o777).toBe(0o700);
  });

  it("chown to the current owner succeeds", () => {
    succeed("chown", ["-R", "-h", `${process.getuid!()}:${process.getgid!()}`, "dir"]);
  });

  it("CWE-88: chmod and chown ignore a planted `--` link after the operand", () => {
    file("victim", "v");
    fs.chmodSync(path.join(tmp, "victim"), 0o600);
    fs.symlinkSync("victim", path.join(tmp, "--"));
    succeed("chmod", ["666", "--", "a"]);
    succeed("chown", [`${process.getuid!()}`, "--", "a"]);
    expect(fs.statSync(path.join(tmp, "victim")).mode & 0o777).toBe(0o600);
    expect(fs.statSync(path.join(tmp, "a")).mode & 0o777).toBe(0o666);
  });

  for (const [tool, args] of [
    ["chmod", ["666", "-v", "a"]],
    ["chmod", ["666", "a", "-R"]],
    ["chmod", ["666", "-", "a"]],
    ["chown", ["1234", "-v", "a"]],
    ["chown", ["1234", "-R", "a"]],
    ["chown", ["1234", "-", "a"]],
  ] as Array<[string, string[]]>) {
    it(`CWE-88: ${tool} ${args.join(" ")} does not act on a planted link`, () => {
      file("victim", "v");
      const word = args.find((w) => w.startsWith("-"))!;
      fs.symlinkSync("victim", path.join(tmp, word));
      const facts = () => ["victim", "a"].map((n) => fs.statSync(path.join(tmp, n))).map((s) => [s.mode, s.uid]);
      const before = facts();

      const result = run(tool, args);

      expect(result).toMatchObject({ code: 1, err: expect.stringContaining("put options first") });
      expect(facts()).toEqual(before);
    });
  }

  it("chmod -x f takes -x as the mode, even beside a planted link of that name", () => {
    file("victim", "v");
    fs.chmodSync(path.join(tmp, "victim"), 0o755);
    fs.chmodSync(path.join(tmp, "a"), 0o755);
    fs.symlinkSync("victim", path.join(tmp, "-x"));
    succeed("chmod", ["-x", "a"]);
    expect(["a", "victim"].map((n) => fs.statSync(path.join(tmp, n)).mode & 0o777)).toEqual([0o644, 0o755]);
  });

  it("F9: a stray VITEST variable does not turn a tool into a no-op", () => {
    expect(run("cp", ["a", "c"], { VITEST: "true" })).toMatchObject({ code: 0, err: "" });
    expect(read("c")).toBe("one\ntwo\n");
  });

  it("split -n works on a redirected file", () => {
    succeed("split", ["-n", "2", "a", "n-"]);
    expect(read("n-aa") + read("n-ab")).toBe("one\ntwo\n");
  });

  it("split writes pieces, also from standard input", () => {
    succeed("split", ["-l", "1", "a", "part-"]);
    expect([read("part-aa"), read("part-ab")]).toEqual(["one\n", "two\n"]);
    succeed("split", []);
  });

  /** Commands that must change nothing: [tool, args, exit status, stderr]. */
  const refused: Array<[string, string[], number, RegExp]> = [
    ["cp", ["-f", "a", "a"], 1, /same file/],
    ["cp", ["-R", "-f", "dir", "dir"], 1, /into itself/],
    ["cp", ["a", "b", "c"], 1, /not a directory/],
    ["cp", ["a"], 1, /missing destination/],
    ["cp", ["-i", "a", "b"], 2, /-i is not supported/],
    ["cp", ["-a", "dir", "d2"], 2, /-a is not supported/],
    ["cp", ["-R", "-L", "dir", "d2"], 2, /-L with -R/],
    ["cp", ["-T", "a", "b", "dir"], 1, /extra operand/],
    ["mv", ["-i", "a", "b"], 2, /-i is not supported/],
    ["mv", ["a", "a"], 1, /same file/],
    ["mv", ["a", "b", "c"], 1, /not a directory/],
    ["mv", ["a"], 1, /missing destination/],
    ["chmod", ["--reference=a", "600", "b"], 2, /--reference is not supported/],
    ["chmod", ["u+q", "a"], 1, /invalid mode/],
    ["chown", ["12abc", "a"], 1, /invalid user/],
    ["chown", ["0:", "a"], 2, /login group/],
    ["chown", ["-R", "--dereference", "0", "dir"], 2, /--dereference with -R/],
    ["split", ["-l", "0", "a"], 1, /number of lines/],
    ["split", ["--additional-suffix=/x", "a"], 1, /separator/],
  ];

  for (const [tool, args, code, message] of refused) {
    it(`${[tool, ...args].join(" ")} changes nothing`, () => {
      const before = snapshot();

      const result = run(tool, args);

      expect(result.code).toBe(code);
      expect(result.err).toMatch(message);
      expect(snapshot()).toEqual(before);
    });
  }
});

describe("the file-changing tools answer --help and --version", { timeout: 60_000 }, () => {
  for (const tool of ["chmod", "chown", "cp", "mv", "split"]) {
    it(`${tool} still answers --help and --version`, () => {
      const help = run(tool, ["--help"]);
      const version = run(tool, ["--version"]);

      expect(help.code).toBe(0);
      expect(help.out).toContain(tool);
      expect(version.code).toBe(0);
      expect(version.out).toMatch(/\d+\.\d+/);
    });
  }
});

describe("xargs -I takes whole lines", { timeout: 60_000 }, () => {
  it("removes `my file` and leaves `my` alone", () => {
    file("my file", "");
    file("my", "");
    file("file", "");
    file("items", "my file\n");
    file("rm.cjs", "require('node:fs').rmSync(process.argv[2]);");

    const result = run("xargs", [
      "-a", "items", "-I", "{}", process.execPath, "rm.cjs", "{}",
    ]);

    expect(result.code).toBe(0);
    expect(exists("my file")).toBe(false);
    expect(exists("my")).toBe(true);
    expect(exists("file")).toBe(true);
  });

  it("drops leading blanks and empty lines, and keeps inner ones", () => {
    file("items", "  a  b\n\n\tc d\n");

    const result = run("xargs", ["-a", "items", "-I", "{}", "echo", "<{}>"]);

    expect(result.code).toBe(0);
    expect(result.out).toBe("<a  b>\n<c d>\n");
  });
});

describe("xargs refuses what it does not do", { timeout: 60_000 }, () => {
  for (const [option, name] of [
    [["-p"], "-p (--interactive)"],
    [["-E", "END"], "-E (--eof)"],
    [["-L", "1"], "-L (--max-lines)"],
    [["-P", "4"], "-P (--max-procs)"],
    [["--max-procs=1"], "-P (--max-procs)"],
    [["-s", "100"], "-s (--max-chars)"],
    [["-x"], "-x (--exit)"],
  ] as Array<[string[], string]>) {
    it(`${option.join(" ")} runs nothing`, () => {
      file("items", "a\n");
      file("mark.cjs", "require('node:fs').writeFileSync('RAN', '');");

      const result = run("xargs", [
        "-a", "items", ...option, process.execPath, "mark.cjs",
      ]);

      expect(result.code).toBe(2);
      expect(result.err).toBe(`xargs: ${name} is not supported\n`);
      expect(exists("RAN")).toBe(false);
    });
  }
});

describe("xargs stops at an unmatched quote", { timeout: 60_000 }, () => {
  // Read on regardless and `it's here` loses its quote and swallows the lines
  // after it, so the command is handed names nobody wrote.
  for (const [input, kind] of [
    ["it's here\n", "single"],
    // A later quote does not pair up across lines.
    ["first\nit's here\nbob's\n", "single"],
    ['say "hi\n', "double"],
    ["it's here", "single"],
  ]) {
    for (const options of [[], ["-I", "{}"], ["-n", "1"]]) {
      it(`${JSON.stringify(input)} ${options.join(" ")} runs nothing`, () => {
        file("items", input);
        file("mark.cjs", "require('node:fs').writeFileSync('RAN', '');");

        const result = run("xargs", [
          "-a", "items", ...options, process.execPath, "mark.cjs",
        ]);

        expect(result.code).toBe(1);
        expect(result.err).toBe(`xargs: unmatched ${kind} quote\n`);
        expect(exists("RAN")).toBe(false);
      });
    }
  }
});

describe("xargs splits items as GNU does", { timeout: 60_000 }, () => {
  // Reading an item differently from GNU hands a command such as rm a name
  // that was not written.

  /** The arguments a command is given for this input. */
  function itemsFrom(input: string) {
    file("args.cjs", "process.stdout.write(JSON.stringify(process.argv.slice(2)));");
    file("items", input);
    return run("xargs", ["-a", "items", process.execPath, "args.cjs"]);
  }

  for (const [input, items] of [
    // Inside quotes a backslash is an ordinary character.
    ["'a\\b'\n", ["a\\b"]],
    ['"a\\b"\n', ["a\\b"]],
    ['"a\\"\n', ["a\\"]],
    // Outside them it still takes the next character literally.
    ["a\\ b c\\'d\n", ["a b", "c'd"]],
    // Only space, tab and newline separate items.
    ["a\u00a0b\n", ["a\u00a0b"]],
    ["a\vb\fc\rd\n", ["a\vb\fc\rd"]],
    ["a b\tc\nd\n", ["a", "b", "c", "d"]],
  ] as Array<[string, string[]]>) {
    it(`reads ${JSON.stringify(input)}`, () => {
      const result = itemsFrom(input);

      expect(result.code).toBe(0);
      expect(JSON.parse(result.out)).toEqual(items);
    });
  }

  it("does not let a backslash carry a quote over to the next line", () => {
    const result = itemsFrom("'a\\\nb'\n");

    expect(result.code).toBe(1);
    expect(result.err).toBe("xargs: unmatched single quote\n");
    expect(result.out).toBe("");
  });

  it("says the list is too long when there are very many items", () => {
    const result = itemsFrom("a\n".repeat(500_000));

    expect(result.code).toBe(126);
    expect(result.err).toContain("argument list too long");
  });
});

describe("xargs exit status is GNU's", { timeout: 60_000 }, () => {
  /** Run one command per item; each item says how that command ends. */
  function endings(items: string[]) {
    file(
      "end.cjs",
      `const how = process.argv[2];
       require("node:fs").appendFileSync("ran", how + " ");
       if (how === "kill") process.kill(process.pid, "SIGKILL");
       else process.exitCode = Number(how);`,
    );
    file("items", items.join("\n"));
    return run("xargs", ["-a", "items", "-n", "1", process.execPath, "end.cjs"]);
  }

  it("is 123 when any command fails, after running them all", () => {
    for (const status of ["1", "3", "125", "126", "200"]) {
      fs.rmSync(path.join(tmp, "ran"), { force: true });

      expect(endings(["0", status, "0"]).code).toBe(123);
      expect(read("ran")).toBe(`0 ${status} 0 `);
    }
  });

  it("is 124, and stops, when a command exits 255", () => {
    const result = endings(["255", "0"]);

    expect(result.code).toBe(124);
    expect(result.err).toContain("exited with status 255");
    expect(read("ran")).toBe("255 ");
  });

  // Windows has no signals: a killed process there just has an exit status.
  it.skipIf(process.platform === "win32")(
    "is 125, and stops, when a signal kills a command",
    () => {
      const result = endings(["kill", "0"]);

      expect(result.code).toBe(125);
      expect(result.err).toContain("terminated by signal SIGKILL");
      expect(read("ran")).toBe("kill ");
    },
  );
});

describe("xargs does not lose output", { timeout: 60_000 }, () => {
  const SIZE = 2 * 1024 * 1024;

  it("passes 2 MiB from the command through a pipe", () => {
    file("big.cjs", `process.stdout.write("x".repeat(${SIZE}));`);
    file("items", "a\n");

    const result = run("xargs", ["-a", "items", process.execPath, "big.cjs"]);

    expect(result.code).toBe(0);
    expect(result.out.length).toBe(SIZE);
  });

  it("keeps the command's standard error", () => {
    file("warn.cjs", "process.stderr.write('careful'); process.exitCode = 3;");
    file("items", "a\n");

    const result = run("xargs", ["-a", "items", process.execPath, "warn.cjs"]);

    expect(result.code).toBe(123);
    expect(result.err).toBe("careful");
  });

  it("says when the system will not take the argument list", () => {
    // Longer than any system accepts in one argument.
    file("items", "x".repeat(SIZE));

    const result = run("xargs", ["-a", "items", process.execPath, "-v"]);

    expect(result.code).toBe(126);
    expect(result.err).toContain("argument list too long");
  });

  it("says when captured output passes the library's limit", () => {
    // runXargs, unlike the command line, returns the output as a string.
    const script = path.join(tmp, "big.cjs");
    file("big.cjs", `process.stdout.write("x".repeat(${SIZE}));`);

    const written: string[] = [];
    const result = runXargs("", [process.execPath, script], {
      nullDelimiter: false,
      delimiter: null,
      maxArgs: 0,
      replaceStr: null,
      verbose: false,
      noRunIfEmpty: false,
      warn: (message) => written.push(message),
    });

    expect(result.exitCode).toBe(126);
    expect(written.join("")).toContain("too much output to capture");
  });
});

describe("grep refuses -e and -f rather than ignoring them", { timeout: 60_000 }, () => {
  for (const args of [["-e", "needle", "notes"], ["--file=patterns", "notes"]]) {
    it(`grep ${args.join(" ")}`, () => {
      file("notes", "needle\n");
      file("patterns", "needle\n");

      const result = run("grep", args);

      expect(result.code).toBe(2);
      expect(result.err).toMatch(/^grep: -[ef] \(--\w+\) is not supported\n$/);
      expect(result.out).toBe("");
    });
  }
});

describe("xargs passes input to the command, never to a shell", { timeout: 60_000 }, () => {
  // CWE-78. Input lines are data, very often file names that someone else
  // chose. Both payloads would create PWNED if a shell read the command line.
  const payloads = ["$(touch PWNED)", "; touch PWNED"];

  /** A command that reports the arguments it was really given. */
  const showArgs = (): void =>
    file("args.cjs", "process.stdout.write(JSON.stringify(process.argv.slice(2)));");

  /** xargs over a NUL-separated list, so each item arrives whole. */
  function xargsOver(items: string[], options: string[] = [], rest: string[] = []) {
    showArgs();
    file("items", items.map((item) => `${item}\0`).join(""));
    return run("xargs", [
      "-0", "-a", "items", ...options, process.execPath, "args.cjs", ...rest,
    ]);
  }

  for (const payload of payloads) {
    it(`runs nothing hidden in ${payload}`, () => {
      const result = xargsOver([payload]);

      expect(result.code).toBe(0);
      expect(JSON.parse(result.out)).toEqual([payload]);
      expect(exists("PWNED")).toBe(false);
    });

    it(`runs nothing hidden in ${payload} with -I`, () => {
      const result = xargsOver([payload], ["-I", "{}"], ["<{}>"]);

      expect(result.code).toBe(0);
      expect(JSON.parse(result.out)).toEqual([`<${payload}>`]);
      expect(exists("PWNED")).toBe(false);
    });

    it(`runs nothing hidden in ${payload} with whitespace splitting`, () => {
      file("items", `${payload}\n`);

      // The default command, echo, only prints the words.
      const result = run("xargs", ["-a", "items"]);

      expect(result.code).toBe(0);
      expect(result.out).toBe(`${payload}\n`);
      expect(exists("PWNED")).toBe(false);
    });
  }

  it("keeps spaces and quotes inside one argument", () => {
    const items = ["two words", 'say "hi"', "it's", "a  b\tc"];

    const result = xargsOver(items, [], ["first arg"]);

    expect(result.code).toBe(0);
    expect(JSON.parse(result.out)).toEqual(["first arg", ...items]);
  });

  it("leaves every option after the command to the command", () => {
    showArgs();
    file("items", "item\n");
    const theirs = ["-n", "x", "-I", "{}", "-a", "--", "--max-args=2", "--help", "--version"];

    const result = run("xargs", [
      "-a", "items", process.execPath, "args.cjs", ...theirs,
    ]);

    expect(result.code).toBe(0);
    expect(JSON.parse(result.out)).toEqual([...theirs, "item"]);
  });

  // The command is the first word that is neither an option nor the value of
  // one, however the value is attached.
  for (const options of [
    ["-n", "1"], ["-n1"], ["--max-args", "1"], ["--max-args=1"], ["-tn", "1"],
  ]) {
    it(`reads ${options.join(" ")} before the command as its own`, () => {
      showArgs();
      file("items", "p q\n");

      const result = run("xargs", [
        "-a", "items", ...options, process.execPath, "args.cjs", "-n",
      ]);

      expect(result.code).toBe(0);
      // One invocation for each item, each handed the command's own -n.
      expect(result.out).toBe('["-n","p"]["-n","q"]');
    });
  }

  it("reports 127 when there is no such command", () => {
    file("items", "a\n");

    expect(run("xargs", ["-a", "items", "no-such-command-23043"]).code).toBe(127);
  });
});

describe("diff output format", { timeout: 60_000 }, () => {
  /** Two files of five lines that differ in the middle one. */
  function twoFiles(): void {
    file("a", "1\n2\nold\n4\n5\n");
    file("b", "1\n2\nnew\n4\n5\n");
  }

  it("is normal when no format is asked for", () => {
    twoFiles();

    const result = run("diff", ["a", "b"]);

    expect(result.code).toBe(1);
    expect(result.out).toBe("3c3\n< old\n---\n> new\n");
  });

  it("-c is context with three lines of context", () => {
    twoFiles();

    const result = run("diff", ["-c", "a", "b"]);

    expect(result.code).toBe(1);
    expect(result.out).toContain("*** a\n--- b\n***************\n");
    expect(result.out).toContain("  1\n  2\n! old\n  4\n");
  });

  it("-C NUM and --context=NUM give NUM lines of context", () => {
    twoFiles();

    for (const args of [["-C", "1"], ["--context=1"]]) {
      const result = run("diff", [...args, "a", "b"]);

      expect(result.code).toBe(1);
      expect(result.out).toContain(
        "*** 2,4 ****\n  2\n! old\n  4\n--- 2,4 ----\n  2\n! new\n  4\n",
      );
    }
  });

  it("-u is unified with three lines of context", () => {
    twoFiles();

    const result = run("diff", ["-u", "a", "b"]);

    expect(result.code).toBe(1);
    expect(result.out).toContain("--- a\n+++ b\n@@ ");
    expect(result.out).toContain("\n 1\n 2\n-old\n+new\n 4\n");
  });

  it("-U NUM is unified with NUM lines of context", () => {
    twoFiles();

    for (const args of [["-U", "1"], ["--unified=1"]]) {
      const result = run("diff", [...args, "a", "b"]);

      expect(result.code).toBe(1);
      expect(result.out).toContain("@@ -2,3 +2,3 @@\n 2\n-old\n+new\n 4\n");
    }
  });
});

describe("df hands a path to df, never to a shell", { timeout: 60_000 }, () => {
  // CWE-78. Each payload would create PWNED if a shell read the command line.
  for (const payload of ["$(touch PWNED)", "; touch PWNED", "`touch PWNED`", '"; touch PWNED; "']) {
    it(`runs nothing hidden in ${payload}`, () => {
      const result = run("df", [payload]);

      expect(exists("PWNED")).toBe(false);
      // df was asked about a file of that name, or is not installed.
      expect(result.err).toMatch(/PWNED|command not found/);
    });
  }

  it("takes a path that looks like an option as a path", () => {
    const result = run("df", ["--", "--no-such-option"]);

    expect(result.err).not.toContain("unrecognized option");
    expect(result.err).toMatch(/--no-such-option|command not found/);
  });

  it("says so when there is no df to run", () => {
    // A search path holding only the empty temporary directory. Windows
    // spells the variable `Path`, so every spelling is replaced.
    const noSearchPath = Object.fromEntries(
      Object.keys(process.env)
        .filter((name) => name.toUpperCase() === "PATH")
        .concat("PATH")
        .map((name) => [name, tmp]),
    );

    for (const args of [[], ["."]]) {
      const result = run("df", args, noSearchPath);

      expect(result.code).toBe(1);
      expect(result.err).toBe("df: df: command not found\n");
    }
  });
});

describe("operands are read in one place", () => {
  it("no tool names the parse result's operand field itself", () => {
    // The mistake behind #23043 was spelling that field at each use. Tools
    // go through operands() in unix-parser.ts, where the compiler checks it.
    const sources = import.meta.glob("../src/*.ts", {
      query: "?raw",
      import: "default",
      eager: true,
    }) as Record<string, string>;
    // tar.ts is being changed separately and reads the field directly.
    const exempt = ["/unix-parser.ts", "/tar.ts"];
    const offenders = Object.entries(sources)
      .filter(([file]) => !exempt.some((name) => file.endsWith(name)))
      .filter(([, text]) => /\bresult\b[^;\n]*?\.arg(s|uments)\b/.test(text))
      .map(([file]) => file);
    expect(offenders).toEqual([]);
  });
});
