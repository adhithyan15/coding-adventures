import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";

import { SplitMix64, checkProperty } from "@coding-adventures/test-bootstrap";

import {
  InstrumentKind,
  SUBNORMAL_THRESHOLD,
  StudioProject,
  StudioSession,
  defaultTrackFxConfig,
  projectFromJson,
  projectToJson,
  validateIdentByte,
} from "../src/index.js";

const PACKAGE_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..", "..");
const SRC_DIR = path.join(PACKAGE_ROOT, "src");

const ALL_INSTRUMENTS = Object.values(InstrumentKind);

describe("daw-studio-web PBT & capability/static security verification", () => {
  it("PBT: SplitMix64 project JSON roundtrip and deterministic bounded renderBlock", () => {
    const srChoices = [22050, 44100, 48000];
    const verdict = checkProperty(
      0xda07_0001n,
      { numTests: 25 },
      (rng: SplitMix64) => {
        const sr = srChoices[rng.bounded(srChoices.length)];
        const bpm = 60 + rng.bounded(121);
        const kind = ALL_INSTRUMENTS[rng.bounded(ALL_INSTRUMENTS.length)];
        const note = 48 + rng.bounded(25);
        const vel = 40 + rng.bounded(81);
        const midiChannel = rng.bounded(16);
        const gainDb = -6.0 + rng.bounded(7);
        const pan = -1.0 + rng.bounded(21) / 10.0;
        const trackNum = 1 + rng.bounded(9999);
        const clipNum = 1 + rng.bounded(9999);
        return { sr, bpm, kind, note, vel, midiChannel, gainDb, pan, trackNum, clipNum };
      },
      ({ sr, bpm, kind, note, vel, midiChannel, gainDb, pan, trackNum, clipNum }) => {
        const isPerc =
          kind === InstrumentKind.Tabla ||
          kind === InstrumentKind.Mridangam ||
          kind === InstrumentKind.Pakhawaj ||
          kind === InstrumentKind.Ghatam ||
          kind === InstrumentKind.Kanjira ||
          kind === InstrumentKind.Dholak;

        const project = new StudioProject({
          sampleRateHz: sr,
          tempoBpm: bpm,
          ppqn: 480,
          tracks: [
            {
              id: `track_${trackNum}`,
              name: "PBT Track",
              instrument: kind,
              midiChannel,
              gainDb,
              pan,
              mute: false,
              solo: false,
              fx: defaultTrackFxConfig(),
              clips: [
                {
                  id: `clip_${clipNum}`,
                  startTick: 0,
                  durationTicks: 960,
                  notes: isPerc
                    ? []
                    : [{ startTick: 0, durationTicks: 480, note, velocity: vel, pitchBendCents: 0 }],
                  bols: isPerc ? "Dha Dhin Ta Na" : undefined,
                },
              ],
            },
          ],
        });

        const json = projectToJson(project);
        const rt = projectFromJson(json);
        if (projectToJson(rt) !== json) {
          return false;
        }

        const s1 = StudioSession.fromProject(project);
        const s2 = StudioSession.fromProject(rt);
        s1.play();
        s2.play();

        const l1 = new Float64Array(256);
        const r1 = new Float64Array(256);
        const l2 = new Float64Array(256);
        const r2 = new Float64Array(256);
        s1.renderBlock(l1, r1);
        s2.renderBlock(l2, r2);

        for (let i = 0; i < l1.length; i += 1) {
          if (!Number.isFinite(l1[i]) || Math.abs(l1[i]) > 1.0) {
            return false;
          }
          if (!Number.isFinite(r1[i]) || Math.abs(r1[i]) > 1.0) {
            return false;
          }
          if (l1[i] !== 0.0 && Math.abs(l1[i]) < SUBNORMAL_THRESHOLD) {
            return false;
          }
          if (!Object.is(l1[i], l2[i]) || !Object.is(r1[i], r2[i])) {
            return false;
          }
        }
        return true;
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: validateIdentByte matches [0-9A-Za-z_-] across all 256 byte values", () => {
    for (let b = 0; b <= 255; b += 1) {
      const ch = String.fromCharCode(b);
      const expected =
        (ch >= "0" && ch <= "9") ||
        (ch >= "A" && ch <= "Z") ||
        (ch >= "a" && ch <= "z") ||
        ch === "-" ||
        ch === "_";
      assert.equal(validateIdentByte(b), expected, `byte ${b} mismatch`);
    }
  });

  it("verifies required_capabilities.json = [], byte-identical warrant, and zero node:/RegExp in src/", () => {
    const capPath = path.join(PACKAGE_ROOT, "required_capabilities.json");
    const cap = JSON.parse(fs.readFileSync(capPath, "utf-8")) as {
      package: string;
      capabilities: unknown[];
      justification: string;
    };
    assert.equal(cap.package, "typescript/daw-studio-web");
    assert.deepEqual(cap.capabilities, []);
    assert.ok(typeof cap.justification === "string" && cap.justification.length > 0);

    const pkgWarrant = fs.readFileSync(path.join(PACKAGE_ROOT, "daw-studio-web.warrant"));
    const specWarrant = fs.readFileSync(
      path.resolve(PACKAGE_ROOT, "..", "..", "..", "specs", "daw-studio-web.warrant"),
    );
    assert.equal(Buffer.compare(pkgWarrant, specWarrant), 0);

    const srcFiles = fs.readdirSync(SRC_DIR).filter((f) => f.endsWith(".ts"));
    assert.ok(srcFiles.length >= 8);
    for (const file of srcFiles) {
      const content = fs.readFileSync(path.join(SRC_DIR, file), "utf-8");
      assert.equal(content.includes("node:"), false, `${file} must not import node:*`);
      assert.equal(content.includes("RegExp"), false, `${file} must not reference RegExp`);
      assert.equal(content.includes("JSON.parse"), false, `${file} must not call JSON.parse`);
      assert.equal(content.includes("eval("), false, `${file} must not call eval`);
      assert.equal(content.includes("new Function"), false, `${file} must not call new Function`);
    }
  });
});
