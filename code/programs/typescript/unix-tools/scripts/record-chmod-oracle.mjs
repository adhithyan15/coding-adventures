/**
 * Record what GNU chmod does, so that the tests can compare us with it
 * without running it.
 *
 * === Why record? ===
 *
 * Our chmod re-implements a small language ("g=u-w,+X"). The best description
 * of that language is GNU chmod's behaviour. Calling /usr/bin/chmod from a
 * test would make the result depend on whatever the host has installed, so
 * this script runs it *once*, by hand, and writes down the answers:
 *
 *     node scripts/record-chmod-oracle.mjs > tests/fixtures/chmod-gnu-oracle.json
 *
 * It is a developer's tool, not part of the program. It needs Linux and GNU
 * coreutils, and it only touches a fresh temporary directory. The cases come
 * from a seeded generator, so a re-run on the same coreutils gives the same
 * file.
 *
 * Each case is `[mode, start, isDir, umask, status, result]`: the mode words
 * (separated by a space), the mode before, 1 for a directory, the umask, GNU's
 * exit status and the mode afterwards.
 */

import { execFileSync, spawnSync } from "node:child_process";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";

const SEED = 23066;
const RANDOM_CASES = 1500;

/** Where we differ from GNU on purpose, and why. */
const DELIBERATE = {
  "-x -w": "a second mode starting with '-' is refused; write '-x,-w'",
  "-r -x": "a second mode starting with '-' is refused; write '-r,-x'",
};

// A small seeded random generator (mulberry32).
let state = SEED;
function random() {
  state = (state + 0x6d2b79f5) | 0;
  let t = Math.imul(state ^ (state >>> 15), 1 | state);
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
}
const below = (n) => Math.floor(random() * n);
const pick = (items) => items[below(items.length)];
const repeat = (times, make) => Array.from({ length: times }, make);

const octal = (digits) => repeat(digits, () => below(8)).join("");

function action(who) {
  const operator = pick(["+", "-", "="]);
  const kind = random();
  if (kind < 0.15) return operator + pick(["u", "g", "o"]);
  // Octal after an operator is only legal without "who"; try it with, too.
  if (kind < (who === "" ? 0.25 : 0.16)) return operator + octal(1 + below(4));
  return operator + repeat(pick([0, 1, 1, 2, 2, 3]), () => pick([..."rwxXst"])).join("");
}

function clause() {
  const who = pick(["", "", "", "u", "g", "o", "a", "ug", "go", "uo", "ugo", "ua"]);
  return who + repeat(pick([1, 1, 1, 2, 3]), () => action(who)).join("");
}

function mode() {
  const kind = random();
  if (kind < 0.12) return octal(1 + below(4));
  if (kind < 0.15) return "0".repeat(1 + below(3)) + octal(3 + below(2));
  if (kind < 0.17) return pick(["u+q", "8", "17777", "u", "a+r,", ",+x", "g=ur", "+x-8", "-a+x,z"]);
  return repeat(pick([1, 1, 1, 2, 3]), clause).join(",");
}

const START = [0, 0o644, 0o755, 0o666, 0o777, 0o600, 0o700, 0o2755, 0o4755, 0o1777, 0o6000, 0o7777, 0o2542];
const UMASK = [0, 0o022, 0o022, 0o022, 0o002, 0o027, 0o077, 0o333, 0o777];

/** Cases someone has already had reason to care about. */
const CHOSEN = [
  "+2542,=624", "=624", "=0", "=755", "755", "0755", "00755", "000755", "u=rwx", "g=rx", "o=t",
  "u=t", "g=t", "a=t", "=t", "+t", "u+t", "o+t", "ug+t", "o=s", "u=s", "g=u", "u=o", "a+X",
  "-x", "-w", "-rwx", "-w,u+x", "-X", "-s", "-t", "-0", "-022", "-u+x", "-=w", "+w", "=rw",
  "+x+111", "=r+1", "+7-1", "u=644", "a-x,+X",
];

function cases() {
  const out = [];
  for (const chosen of CHOSEN)
    for (const [start, dir] of [[0o755, 1], [0o2755, 1], [0o6644, 0], [0o666, 0]])
      out.push([chosen, start, dir, 0o022]);
  for (let i = 0; i < RANDOM_CASES; i++) {
    const start = random() < 0.6 ? pick(START) : below(0o10000);
    const umask = random() < 0.85 ? pick(UMASK) : below(0o1000);
    out.push([mode(), start, below(2), umask]);
  }
  for (const two of Object.keys(DELIBERATE)) out.push([two, 0o777, 0, 0o022]);
  return out;
}

const version = execFileSync("chmod", ["--version"], { encoding: "utf8" }).split("\n")[0];
if (!version.includes("GNU coreutils")) throw new Error(`need GNU chmod, found: ${version}`);

const scratch = fs.mkdtempSync(path.join(os.tmpdir(), "chmod-oracle-"));
const rows = cases().map(([words, start, dir, umask], i) => {
  const target = path.join(scratch, `t${i}`);
  if (dir) fs.mkdirSync(target);
  else fs.writeFileSync(target, "");
  fs.chmodSync(target, start);
  if ((fs.statSync(target).mode & 0o7777) !== start) throw new Error("this filesystem drops mode bits");
  process.umask(umask); // inherited by the child
  const { status } = spawnSync("chmod", [...words.split(" "), target], { stdio: "ignore" });
  process.umask(0o022);
  return [words, start, dir, umask, status, fs.statSync(target).mode & 0o7777];
});
fs.rmSync(scratch, { recursive: true, force: true });

const header = JSON.stringify({ generator: "scripts/record-chmod-oracle.mjs", version, seed: SEED, deliberate: DELIBERATE });
process.stdout.write(`${header.slice(0, -1)},"cases":[\n${rows.map((r) => JSON.stringify(r)).join(",\n")}\n]}\n`);
