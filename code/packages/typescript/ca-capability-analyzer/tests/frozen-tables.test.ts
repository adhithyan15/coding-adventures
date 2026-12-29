/**
 * The exported detection tables cannot be changed by an importer (issue #24244).
 *
 * Each test tries a way of editing a table, expects it to fail, and checks that
 * the analyzer still reports exactly what it reported before.
 */

import { describe, it, expect } from "@coding-adventures/test-bootstrap";
import { analyzeSource } from "../src/analyzer.js";
import { FrozenSet } from "../src/frozen-set.js";
import {
  AMBIGUOUS_FS_METHODS,
  BANNED_PROTO_PROPERTIES,
  FS_READ_METHODS,
  FS_WRITE_METHODS,
  NET_MODULES,
  PROCESS_METHODS,
} from "../src/index.js";

const TABLES: ReadonlyArray<readonly [string, ReadonlySet<string>, string]> = [
  ["FS_READ_METHODS", FS_READ_METHODS, "readFileSync"],
  ["FS_WRITE_METHODS", FS_WRITE_METHODS, "writeFileSync"],
  ["AMBIGUOUS_FS_METHODS", AMBIGUOUS_FS_METHODS, "rename"],
  ["NET_MODULES", NET_MODULES, "node:net"],
  ["PROCESS_METHODS", PROCESS_METHODS, "spawn"],
  ["BANNED_PROTO_PROPERTIES", BANNED_PROTO_PROPERTIES, "__proto__"],
];

const SOURCE = `
import * as fs from "node:fs";
import * as net from "node:net";
import { spawn } from "node:child_process";
fs.readFileSync("x");
fs.writeFileSync("y", "z");
net.connect(80);
spawn("ls");
const o: any = {};
o["__proto__"] = 1;
`;

/** The mutators a caller reaches after casting the read-only type away. */
const writable = (set: ReadonlySet<string>): Set<string> => set as Set<string>;

describe("frozen detection tables", () => {
  for (const [name, table, member] of TABLES) {
    it(`${name} refuses every mutation`, () => {
      const before = [...table];
      const report = JSON.stringify(analyzeSource(SOURCE));

      expect(() => writable(table).add("extra")).toThrow("frozen");
      expect(() => writable(table).delete(member)).toThrow("frozen");
      expect(() => writable(table).clear()).toThrow("frozen");
      // Borrowing Set's own methods fails: the wrapper is not a Set.
      expect(() => Set.prototype.add.call(table, "extra")).toThrow();
      expect(() => Set.prototype.delete.call(table, member)).toThrow();
      expect(() => Set.prototype.clear.call(table)).toThrow();
      // Nor can a reader be replaced, on the instance or for all instances.
      expect(() => Object.defineProperty(table, "has", { value: () => false })).toThrow();
      expect(Object.isFrozen(FrozenSet.prototype)).toBe(true);
      expect(Object.isFrozen(FrozenSet)).toBe(true);
      // forEach hands back the wrapper, never the set inside it.
      table.forEach((_value, _value2, seen) => expect(seen).toBe(table));

      expect([...table]).toEqual(before);
      expect(table.has(member)).toBe(true);
      expect(JSON.stringify(analyzeSource(SOURCE))).toBe(report);
    });
  }

  it("reads like a ReadonlySet", () => {
    const set = new FrozenSet(["a", "b", "a"]);
    expect(set.size).toBe(2);
    expect([...set]).toEqual(["a", "b"]);
    expect([...set.keys()]).toEqual(["a", "b"]);
    expect([...set.values()]).toEqual(["a", "b"]);
    expect([...set.entries()]).toEqual([["a", "a"], ["b", "b"]]);
  });

  it("does not compile a direct mutation", () => {
    // tsc checks these lines; the arrow is never called.
    const attempt = () => {
      // @ts-expect-error ReadonlySet has no add
      FS_READ_METHODS.add("extra");
      // @ts-expect-error ReadonlySet has no delete
      NET_MODULES.delete("net");
      // @ts-expect-error ReadonlySet has no clear
      PROCESS_METHODS.clear();
    };
    expect(typeof attempt).toBe("function");
  });
});
