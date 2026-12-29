/**
 * The closed Spec 13 taxonomy and target grammars, checked against the shared
 * fixtures, and the loader's fail-closed behaviour.
 */

import { describe, it, expect } from "@coding-adventures/test-bootstrap";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";
import { fileURLToPath } from "node:url";
import { loadManifest } from "../src/manifest.js";
import { CAPABILITY_RULES } from "../src/rules.js";
import {
  CAPABILITY_TAXONOMY,
  isDeviceCategory,
  isValidPair,
  isValidTarget,
} from "../src/taxonomy.js";

// Compiled to dist-test/tests/, five levels below code/.
const FIXTURES = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "../../../../../specs/fixtures/capability-security-v1"
);

const fixture = (name: string) =>
  JSON.parse(fs.readFileSync(path.join(FIXTURES, name), "utf-8"));

const taxonomy = fixture("taxonomy.json") as {
  all_actions: string[];
  categories: Record<string, string[]>;
};
const targets = fixture("targets.json") as {
  valid: [string, string, string][];
  invalid: [string, string, string][];
};

function load(manifest: unknown) {
  const directory = fs.mkdtempSync(path.join(os.tmpdir(), "ca-taxonomy-"));
  try {
    fs.writeFileSync(
      path.join(directory, "required_capabilities.json"),
      JSON.stringify(manifest),
      "utf-8"
    );
    return loadManifest(directory);
  } finally {
    fs.rmSync(directory, { recursive: true, force: true });
  }
}

const declare = (...capabilities: unknown[]) => load({ capabilities }).declaredCapabilities;

describe("closed taxonomy", () => {
  it("has exactly 36 valid and 270 invalid pairs", () => {
    let valid = 0;
    let invalid = 0;
    for (const [category, allowed] of Object.entries(taxonomy.categories)) {
      for (const action of taxonomy.all_actions) {
        const want = allowed.includes(action);
        expect(isValidPair(category, action)).toBe(want);
        const target = category === "hid" ? "1050:0407" : category === "serial" ? "COM3"
          : category === "bluetooth" ? "*" : "default";
        const attempt = () => declare({ category, action, target });
        if (want) {
          expect(attempt).not.toThrow();
          valid++;
        } else {
          expect(attempt).toThrow(/Unknown capability/);
          invalid++;
        }
      }
    }
    expect([valid, invalid]).toEqual([36, 270]);
    expect(Object.keys(CAPABILITY_TAXONOMY).sort()).toEqual(
      Object.keys(taxonomy.categories).sort()
    );
  });

  it("matches the shared target grammar vectors", () => {
    expect(targets.valid.length).toBeGreaterThanOrEqual(40);
    expect(targets.invalid.length).toBeGreaterThanOrEqual(100);
    for (const [category, action, target] of targets.valid) {
      expect(isValidTarget(category, action, target)).toBe(true);
      expect(() => declare({ category, action, target })).not.toThrow();
    }
    for (const [category, action, target] of targets.invalid) {
      expect(isValidTarget(category, action, target)).toBe(false);
      expect(() =>
        declare({ category: "fs", action: "read", target: "ok" }, { category, action, target })
      ).toThrow();
    }
  });
});

describe("frozen table", () => {
  it("cannot be widened by an importer", () => {
    const table = CAPABILITY_TAXONOMY as unknown as Record<string, string[]>;
    expect(() => table.audio.push("read")).toThrow();
    expect(() => {
      table.audio = ["read"];
    }).toThrow();
    expect(() => {
      table.camera = ["read"];
    }).toThrow();
    for (const row of Object.values(table)) {
      expect(Object.isFrozen(row)).toBe(true);
    }
    expect(isValidPair("audio", "read")).toBe(false);
    expect(isValidPair("camera", "read")).toBe(false);
  });
});

describe("frozen shorthand rules", () => {
  it("cannot be added to or repointed by an importer", () => {
    const rules = CAPABILITY_RULES as unknown as Record<string, Record<string, string>>;
    expect(() => {
      rules["device:any"] = rules["fs:read"];
    }).toThrow();
    expect(() => {
      rules["fs:read"] = rules["fs:write"];
    }).toThrow();
    expect(() => {
      rules["fs:read"].action = "write";
    }).toThrow();
    for (const rule of Object.values(rules)) {
      expect(Object.isFrozen(rule)).toBe(true);
    }
    expect(CAPABILITY_RULES["fs:read"].action).toBe("read");
    expect(() => declare("device:any")).toThrow();
  });
});

describe("fail-closed loader", () => {
  it("rejects the whole manifest for one bad entry", () => {
    const entries: unknown[] = [
    [{ category: "device", action: "write", target: "default" }],
    [{ category: "camera", action: "read", target: "default" }],
    [{ category: "audio", action: "read", target: "default" }],
    [{ category: "audio", action: "write" }],
    [{ category: "fs", action: "read", target: 7 }],
    [{ category: "fs", action: "read", target: "" }],
    [{ category: "fs" }],
    [{ category: "constructor", action: "read" }],
    ["filesystem:read"],
    ["fs:watch"],
    ["device:write:default"],
    ["audio:write"],
    ["clipboard:read:*"],
    ["fs:read:"],
    ["net:socket:extra"],
    ["   "],
    [12345],
    [null],
    [["fs:read"]],
    ];
    for (const entry of entries) {
      expect(() => declare("fs:read", entry)).toThrow();
    }
  });

  it("rejects non-arrays and non-string legacy entries", () => {
    expect(() => load({ capabilities: "fs:read" })).toThrow(/array/);
    expect(() => load(["fs:read", { category: "fs", action: "read" }])).toThrow(/strings/);
    expect(load({}).declaredCapabilities.size).toBe(0);
  });

  it("accepts legacy shorthands and taxonomy strings", () => {
    expect(declare("net:socket").has("net:connect")).toBe(true);
    expect(declare("proc:exec").has("process:spawn")).toBe(true);
    expect(declare("audio:write:default").has("audio:write")).toBe(true);
  });

  it("never widens a targeted non-device string to its pair", () => {
    const declared = declare("fs:read:/etc/hosts");
    expect(declared.has("fs:read:/etc/hosts")).toBe(true);
    expect(declared.has("fs:read")).toBe(false);
  });

  it("keeps browser storage out of filesystem coverage", () => {
    for (const entry of [
      { category: "fs", action: "read", target: "web-storage:progress" },
      "fs:read:web-storage:progress",
    ]) {
      expect([...declare(entry)]).toEqual(["fs:read:web-storage:progress"]);
    }
    expect(isDeviceCategory("hid")).toBe(true);
    expect(isDeviceCategory("fs")).toBe(false);
  });
});
