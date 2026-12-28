/**
 * Tests for df -- report file system disk space usage.
 *
 * We test the exported business logic functions: formatSize,
 * getFilesystemInfo, and formatDfTable. df reports the state of the machine,
 * so the tests stand a fake in for it; one runs the real program.
 */

import { describe, it, expect } from "vitest";
import { createRequire } from "node:module";
import * as os from "node:os";
import { fileURLToPath, pathToFileURL } from "node:url";
import { spawnReal } from "./real-cli.js";
import type { ToolHost } from "../src/tool-io.js";
import {
  run,
  systemDfFrom,
  formatSize,
  getFilesystemInfo,
  formatDfTable,
  FsInfo,
} from "../src/df.js";

// ---------------------------------------------------------------------------
// formatSize.
// ---------------------------------------------------------------------------

describe("formatSize", () => {
  it("should format small sizes as K", () => {
    expect(formatSize(500)).toBe("500K");
  });

  it("should format sizes in megabytes", () => {
    // 2048 KB = 2 MB (in powers of 1024).
    const result = formatSize(2048);
    expect(result).toBe("2.0M");
  });

  it("should format sizes in gigabytes", () => {
    // 2 * 1024 * 1024 KB = 2 GB.
    const result = formatSize(2 * 1024 * 1024);
    expect(result).toBe("2.0G");
  });

  it("should format large sizes in terabytes", () => {
    // 2 * 1024^3 KB = 2 TB.
    const result = formatSize(2 * 1024 * 1024 * 1024);
    expect(result).toBe("2.0T");
  });

  it("should use one decimal for values less than 10", () => {
    // 1.5 MB = 1536 KB.
    expect(formatSize(1536)).toBe("1.5M");
  });

  it("should round values 10 and above", () => {
    // 15 MB = 15360 KB.
    expect(formatSize(15360)).toBe("15M");
  });

  it("should handle zero", () => {
    expect(formatSize(0)).toBe("0K");
  });

  it("should use powers of 1000 with si flag", () => {
    // 2000 KB with si: 2000 * 1024 bytes = 2,048,000 bytes.
    // In SI (1000^2 = 1M), 2048000 / 1000000 = 2.048 => "2.0M".
    const result = formatSize(2000, true);
    expect(result).toBe("2.0M");
  });
});

// ---------------------------------------------------------------------------
// getFilesystemInfo, given a df that prints what it is told to. What the
// machine running the tests has mounted, or calls `df`, plays no part.
// ---------------------------------------------------------------------------

const PRINTED =
  "Filesystem 1024-blocks    Used Available Capacity Mounted on\n" +
  "/dev/sda1      2097152 1048576   1048576      50% /\n" +
  "none                 0       0         0        - /a dir\n";

describe("getFilesystemInfo", () => {
  const listed = (paths?: string[], humanReadable = false) => {
    const asked: string[][] = [];
    const systemDf = (args: string[]) => (asked.push(args), PRINTED);
    const infos = getFilesystemInfo(paths, humanReadable, false, false, undefined, { systemDf });
    return { asked, infos };
  };

  it("reads each row, keeping a name with a space whole", () => {
    const { asked, infos } = listed();
    expect(asked).toEqual([["-P", "-k", "--"]]);
    expect(infos).toEqual([
      { filesystem: "/dev/sda1", size: "2097152", used: "1048576", available: "1048576", usePercent: "50%", mountedOn: "/" },
      { filesystem: "none", size: "0", used: "0", available: "0", usePercent: "-", mountedOn: "/a dir" },
    ]);
  });

  it("asks about the paths it is given, after --", () => {
    expect(listed(["/", "-x"]).asked).toEqual([["-P", "-k", "--", "/", "-x"]]);
  });

  // df exits 1 for one missing path after listing the others. With nobody to
  // tell, the list is still returned.
  it("keeps what df listed when it also failed", () => {
    const systemDf = () => {
      throw Object.assign(new Error("df failed"), { stdout: PRINTED, stderr: "df: x: No such file" });
    };
    expect(getFilesystemInfo(["/", "x"], false, false, false, undefined, { systemDf })).toHaveLength(2);
  });

  it("returns human-readable sizes when requested", () => {
    expect(listed(undefined, true).infos[0]).toMatchObject({ size: "2.0G", used: "1.0G" });
  });
});

// ---------------------------------------------------------------------------
// The system's df.
// ---------------------------------------------------------------------------

describe("the system's df", () => {
  it("is started by its full path, with no shell and nothing on standard input", () => {
    const started: unknown[] = [];
    const systemDf = systemDfFrom((...call) => (started.push(call), "printed"), () => "/bin/df");
    expect(systemDf(["-P"])).toBe("printed");
    expect(started).toEqual([["/bin/df", ["-P"], { encoding: "utf-8", stdio: ["ignore", "pipe", "pipe"] }]]);
  });

  // The bare name is never started, so a `df` here cannot stand in (CWE-427).
  it("is not started at all where PATH has none", () => {
    const systemDf = systemDfFrom(() => expect.unreachable(), () => undefined);
    expect(() => systemDf([])).toThrow(expect.objectContaining({ code: "ENOENT" }));
  });

  it("is the default of run, which starts nothing to say its version", () => {
    let out = "";
    const host = {
      argv: ["df", "--version"],
      stdout: { write: (text: string) => void (out += text) },
      exit: (status?: number) => {
        throw new Error(`exit ${status}`);
      },
    };
    expect(() => run(host as unknown as ToolHost)).toThrow("exit 0");
    expect(out).toMatch(/\d\.\d/);
  });

  // The one test here that runs the real df, so that what it really prints is
  // still read. The child's PATH is fixed (`real-cli.ts`), not the runner's.
  it.skipIf(process.platform === "win32")("prints something df can read", () => {
    const script = fileURLToPath(new URL("../src/df.ts", import.meta.url));
    const tsx = pathToFileURL(createRequire(import.meta.url).resolve("tsx")).href;
    const got = spawnReal(process.execPath, ["--import", tsx, script, "/"], {
      cwd: os.tmpdir(),
      encoding: "utf-8",
      timeout: 30_000,
    });
    expect([got.status, got.stderr]).toEqual([0, ""]);
    expect(got.stdout).toMatch(/^Filesystem +1K-blocks[^\n]*\n\S[^\n]* +\d+ +\d+ +\d+ +(\d+%|-) +\S/);
  }, 40_000);
});

// ---------------------------------------------------------------------------
// formatDfTable.
// ---------------------------------------------------------------------------

describe("formatDfTable", () => {
  it("should format an empty array as empty string", () => {
    expect(formatDfTable([])).toBe("");
  });

  it("should include header line", () => {
    const infos: FsInfo[] = [
      {
        filesystem: "/dev/sda1",
        size: "1000000",
        used: "500000",
        available: "500000",
        usePercent: "50%",
        mountedOn: "/",
      },
    ];
    const result = formatDfTable(infos);
    expect(result).toContain("Filesystem");
    expect(result).toContain("1K-blocks");
    expect(result).toContain("Use%");
    expect(result).toContain("Mounted on");
  });

  it("should include data rows", () => {
    const infos: FsInfo[] = [
      {
        filesystem: "/dev/sda1",
        size: "1000000",
        used: "500000",
        available: "500000",
        usePercent: "50%",
        mountedOn: "/",
      },
    ];
    const result = formatDfTable(infos);
    expect(result).toContain("/dev/sda1");
    expect(result).toContain("1000000");
    expect(result).toContain("50%");
  });

  it("should use human-readable headers when specified", () => {
    const infos: FsInfo[] = [
      {
        filesystem: "/dev/sda1",
        size: "932G",
        used: "224G",
        available: "708G",
        usePercent: "24%",
        mountedOn: "/",
      },
    ];
    const result = formatDfTable(infos, true);
    expect(result).toContain("Size");
    expect(result).not.toContain("1K-blocks");
  });

  it("should end with a newline", () => {
    const infos: FsInfo[] = [
      {
        filesystem: "/dev/sda1",
        size: "1000",
        used: "500",
        available: "500",
        usePercent: "50%",
        mountedOn: "/",
      },
    ];
    const result = formatDfTable(infos);
    expect(result.endsWith("\n")).toBe(true);
  });
});
