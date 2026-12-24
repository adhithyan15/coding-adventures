import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { checkProperty } from "@coding-adventures/test-bootstrap";
import {
  AssetKind,
  AssetRef,
  AudacityLabel,
  AutosaveJournal,
  EdlDocument,
  EdlEditType,
  EdlEvent,
  EdlFrameRate,
  JournalOpKind,
  JsonValue,
  MAX_ALLOC_BYTES,
  MAX_ASSETS,
  MAX_EDL_EVENTS,
  MAX_JOURNAL_ENTRIES,
  MAX_JSON_DEPTH,
  MAX_LABELS,
  MAX_MANIFEST_BYTES,
  MAX_PATH_BYTES,
  MAX_PATH_SEGMENTS,
  MAX_SEGMENT_BYTES,
  MAX_WORK_BUDGET,
  ProjectManifest,
  Sha256Hasher,
  Timecode,
  WorkBudget,
  formatAudacityLabels,
  formatCmx3600Edl,
  parseAudacityLabels,
  parseCmx3600Edl,
  parseJsonBudgeted,
  recoverJournal,
  serializeCanonicalJsonBudgeted,
  sha256Bytes,
  validateAllocBudgetU64,
  validateAssetBudgetU64,
  validateEdlLabelBoundsU64,
  validateJournalStepU64,
  validateManifestBytesU64,
  validatePathBoundsU64,
  validateWorkBudgetU64,
  verifyAssetBytes,
  verifyChainStepU64,
  verifyJournalStrict,
} from "../src/index.js";

const IDENT_ALPHABET = "abcdefghijklmnopqrstuvwxyz0123456789_";
const enc = new TextEncoder();
const dec = new TextDecoder();

function genIdent(
  rng: { bounded(n: number): number },
  length: number,
): string {
  let out = "";
  for (let i = 0; i < length; i++) {
    out += IDENT_ALPHABET[rng.bounded(IDENT_ALPHABET.length)];
  }
  return out;
}

function genJsonValue(
  rng: { bounded(n: number): number; nextU64(): bigint },
  depth: number,
): JsonValue {
  const maxKind = depth + 1 >= MAX_JSON_DEPTH ? 5 : 7;
  const choice = rng.bounded(maxKind);
  if (choice === 0) return null;
  if (choice === 1) return rng.bounded(2) === 1;
  if (choice === 2) return Number(rng.nextU64() % 2_000_000n) - 1_000_000;
  if (choice === 3) {
    const v = rng.bounded(10_000) / 100.0;
    return v === 0.0 ? 0.0 : v;
  }
  if (choice === 4) return genIdent(rng, rng.bounded(16));
  if (choice === 5) {
    const count = rng.bounded(5);
    const arr: JsonValue[] = [];
    for (let i = 0; i < count; i++) {
      arr.push(genJsonValue(rng, depth + 1));
    }
    return arr;
  }
  const count = rng.bounded(5);
  const out = new Map<string, JsonValue>();
  for (let i = 0; i < count; i++) {
    const k = `k_${i}_${genIdent(rng, 4)}`;
    out.set(k, genJsonValue(rng, depth + 1));
  }
  return out;
}

function jsonEqual(a: JsonValue, b: JsonValue): boolean {
  if (a === b) return true;
  if (Array.isArray(a) && Array.isArray(b)) {
    if (a.length !== b.length) return false;
    for (let i = 0; i < a.length; i++) {
      if (!jsonEqual(a[i], b[i])) return false;
    }
    return true;
  }
  if (a instanceof Map && b instanceof Map) {
    if (a.size !== b.size) return false;
    for (const [k, v] of a.entries()) {
      if (!b.has(k) || !jsonEqual(v, b.get(k)!)) return false;
    }
    return true;
  }
  return false;
}

describe("AUD10 Property-Based Tests (SplitMix64)", () => {
  it("PBT: canonical JSON roundtrip and idempotence", () => {
    const verdict = checkProperty(
      0x4155_4431_305f_4a53n,
      { numTests: 250 },
      (rng) => genJsonValue(rng, 0),
      (val) => {
        const budget = WorkBudget.new();
        const b1 = serializeCanonicalJsonBudgeted(val, budget);
        const parsed = parseJsonBudgeted(b1, budget);
        const b2 = serializeCanonicalJsonBudgeted(parsed, budget);
        if (b1.byteLength !== b2.byteLength) return false;
        for (let i = 0; i < b1.byteLength; i++) {
          if (b1[i] !== b2[i]) return false;
        }
        return jsonEqual(parsed, val);
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: streaming Sha256Hasher matches one-shot sha256Bytes across arbitrary splits", () => {
    const verdict = checkProperty(
      0x5348_4132_3536_5042n,
      { numTests: 200 },
      (rng) => {
        const length = rng.bounded(512);
        const data = new Uint8Array(length);
        for (let i = 0; i < length; i++) {
          data[i] = rng.bounded(256);
        }
        const steps: number[] = [];
        let pos = 0;
        while (pos < length) {
          const step = 1 + rng.bounded(Math.max(1, Math.min(64, length - pos)));
          steps.push(step);
          pos += step;
        }
        return { data, steps };
      },
      ({ data, steps }) => {
        const oneshot = sha256Bytes(data);
        const h = new Sha256Hasher();
        let pos = 0;
        for (const step of steps) {
          const end = Math.min(data.byteLength, pos + step);
          h.update(data.subarray(pos, end));
          pos = end;
        }
        const streamed = h.finalize();
        if (streamed.byteLength !== oneshot.byteLength) return false;
        for (let i = 0; i < streamed.byteLength; i++) {
          if (streamed[i] !== oneshot[i]) return false;
        }
        return true;
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: journal replay equivalence and crash-prefix recovery", () => {
    const verdict = checkProperty(
      0x4a4f_5552_4e41_4c31n,
      { numTests: 40 },
      (rng) => ({
        steps: 5 + rng.bounded(15),
        ops: Array.from({ length: 20 }, () => rng.bounded(5)),
        payloadSeeds: Array.from({ length: 20 }, () => ({
          len: 16 + rng.bounded(64),
          fill: rng.bounded(256),
          tracks: 1 + rng.bounded(32),
          dt: (1 + rng.bounded(100)) / 10.0,
          dur: (1 + rng.bounded(50)) / 10.0,
          pick: rng.bounded(16),
        })),
        cutFactor: rng.bounded(100),
      }),
      (d) => {
        const budget = WorkBudget.new();
        const base = ProjectManifest.new("Base", 48_000, EdlFrameRate.FPS_24, 2);
        const oracle = base.clone();
        const journal = AutosaveJournal.new();
        journal.append(
          JournalOpKind.CHECKPOINT_MANIFEST,
          oracle.toCanonicalJsonBytes(budget),
          budget,
        );

        let nextAssetId = 0;
        let lastLabelTime = 0.0;
        for (let step = 0; step < d.steps; step++) {
          const op = d.ops[step];
          const ps = d.payloadSeeds[step];
          if (op === 0) {
            const aid = `clip_${nextAssetId++}`;
            const rel = `audio/s_${step}/${aid}.wav`;
            const payload = new Uint8Array(ps.len).fill(ps.fill);
            const asset = AssetRef.fromBytes(
              aid,
              AssetKind.AUDIO_PCM,
              rel,
              payload,
              budget,
            );
            verifyAssetBytes(asset, payload, budget);
            const assetJson = serializeCanonicalJsonBudgeted(
              asset.toJsonValue(),
              budget,
            );
            oracle.addAsset(asset, budget);
            journal.append(JournalOpKind.ADD_ASSET, assetJson, budget);
          } else if (op === 1 && oracle.assets.length > 0) {
            const pick = ps.pick % oracle.assets.length;
            const aid = oracle.assets[pick].assetId;
            oracle.removeAsset(aid, budget);
            journal.append(
              JournalOpKind.REMOVE_ASSET,
              enc.encode(aid),
              budget,
            );
          } else if (op === 2) {
            const newName = `Proj_${step}`;
            oracle.setProjectName(newName);
            oracle.setTracksCount(ps.tracks);
            journal.append(
              JournalOpKind.UPDATE_METADATA,
              enc.encode(
                `{"project_name":"${newName}","tracks_count":${ps.tracks}}`,
              ),
              budget,
            );
          } else if (op === 3) {
            const start = lastLabelTime + ps.dt;
            const end = start + ps.dur;
            lastLabelTime = start;
            const lbl = AudacityLabel.create(start, end, `L${step}`);
            oracle.appendLabels([lbl]);
            journal.append(
              JournalOpKind.ADD_LABEL,
              enc.encode(formatAudacityLabels([lbl], budget)),
              budget,
            );
          } else {
            const edlTxt =
              `TITLE: E_${step}\nFCM: NON-DROP FRAME\n` +
              `001 R1 A1 C 00:00:00:00 00:00:01:00 00:00:00:00 00:00:01:00\n`;
            oracle.setEdl(parseCmx3600Edl(edlTxt, EdlFrameRate.FPS_24, budget));
            journal.append(JournalOpKind.UPDATE_EDL, enc.encode(edlTxt), budget);
          }
        }

        const raw = journal.encodeBytes(budget);
        const strict = verifyJournalStrict(raw, budget);
        const replayed = AutosaveJournal.replayManifest(
          base,
          strict.entries(),
          budget,
        );
        if (!replayed.equals(oracle)) return false;

        // Prefix crash-truncation at random cut point
        if (raw.byteLength > 10) {
          const cut = 6 + (d.cutFactor % (raw.byteLength - 6));
          const rec = recoverJournal(raw.subarray(0, cut), budget);
          if (rec.bytesConsumed > cut) return false;
          if (rec.bytesConsumed === cut) {
            if (rec.stopReason.kind !== "CleanEof") return false;
          } else if (rec.stopReason.kind !== "TruncatedTail") {
            return false;
          }
          const prefixManifest = AutosaveJournal.replayManifest(
            base,
            rec.entries,
            budget,
          );
          const round = ProjectManifest.fromJsonBytes(
            prefixManifest.toCanonicalJsonBytes(budget),
            budget,
          );
          if (!round.equals(prefixManifest)) return false;
        }
        return true;
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: CMX 3600 EDL and Audacity label track roundtrip", () => {
    const verdict = checkProperty(
      0x4544_4c5f_4c41_4250n,
      { numTests: 50 },
      (rng) => {
        const fpsChoices = [
          EdlFrameRate.FPS_24,
          EdlFrameRate.FPS_25,
          EdlFrameRate.FPS_29_97,
          EdlFrameRate.FPS_30,
        ] as const;
        const fps = fpsChoices[rng.bounded(fpsChoices.length)];
        const dropFrame = fps === EdlFrameRate.FPS_29_97 && rng.bounded(2) === 1;
        const nominal = fps === EdlFrameRate.FPS_24 ? 24 : fps === EdlFrameRate.FPS_25 ? 25 : 30;
        const genTc = (minFrame: number): Timecode => {
          const fIdx = minFrame + rng.bounded(300);
          const mm = Math.floor(fIdx / (nominal * 60)) % 60;
          const ss = Math.floor(fIdx / nominal) % 60;
          let ff = fIdx % nominal;
          if (dropFrame && ss === 0 && mm % 10 !== 0 && ff < 2) {
            ff = 2;
          }
          return Timecode.create(0, mm, ss, ff, fps, dropFrame);
        };

        const nEvents = 1 + rng.bounded(6);
        const events: EdlEvent[] = [];
        for (let i = 0; i < nEvents; i++) {
          const srcIn = genTc(0);
          const srcOut = genTc(srcIn.toFrameCount(fps, dropFrame) + 5);
          const recIn = genTc(0);
          const recOut = genTc(recIn.toFrameCount(fps, dropFrame) + 5);
          const kind = rng.bounded(3);
          const editType =
            kind === 0
              ? EdlEditType.cut()
              : kind === 1
                ? EdlEditType.dissolve()
                : EdlEditType.wipe(1 + rng.bounded(99));
          const tf = kind === 0 ? 0 : 1 + rng.bounded(60);
          events.push(
            new EdlEvent({
              eventNum: i + 1,
              reel: `R${String(rng.bounded(999)).padStart(3, "0")}`,
              track: "AA/V",
              editType,
              transitionFrames: tf,
              srcIn,
              srcOut,
              recIn,
              recOut,
              clipName: rng.bounded(2) === 1 ? `CLIP_${i}.WAV` : null,
            }),
          );
        }
        const doc = new EdlDocument({
          title: `SESSION_${rng.bounded(100)}`,
          frameRate: fps,
          dropFrame,
          events,
        });

        const nLbl = rng.bounded(12);
        const labels: AudacityLabel[] = [];
        let curT = 0.0;
        for (let i = 0; i < nLbl; i++) {
          curT += rng.bounded(50) / 10.0;
          const endT = curT + rng.bounded(50) / 10.0;
          labels.push(AudacityLabel.create(curT, endT, `Tag_${i}`));
        }
        return { doc, fps, labels };
      },
      ({ doc, fps, labels }) => {
        const budget = WorkBudget.new();
        const edlTxt = formatCmx3600Edl(doc, budget);
        const parsedEdl = parseCmx3600Edl(edlTxt, fps, budget);
        if (formatCmx3600Edl(parsedEdl, budget) !== edlTxt) return false;

        const lblTxt = formatAudacityLabels(labels, budget);
        const parsedLbl = parseAudacityLabels(lblTxt, budget);
        return formatAudacityLabels(parsedLbl, budget) === lblTxt;
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: all 8 Warrant v1 U64 operations match exact formal models", () => {
    const verdict = checkProperty(
      0x5741_5252_414e_5431n,
      { numTests: 300 },
      (rng) => ({
        mLen: BigInt(rng.bounded(MAX_MANIFEST_BYTES + 500)),
        curA: BigInt(rng.bounded(MAX_ASSETS + 100)),
        deltaA: BigInt(rng.bounded(200)),
        curJ: BigInt(rng.bounded(MAX_JOURNAL_ENTRIES + 20)),
        expS: BigInt(rng.bounded(MAX_JOURNAL_ENTRIES + 20)),
        entMismatch: rng.bounded(4) === 0,
        entRand: BigInt(rng.bounded(MAX_JOURNAL_ENTRIES + 20)),
        t1: rng.nextU64(),
        tFlip: rng.bounded(3) === 0,
        s1: BigInt(rng.bounded(MAX_JOURNAL_ENTRIES + 10)),
        sMismatch: rng.bounded(4) === 0,
        pb: BigInt(rng.bounded(MAX_PATH_BYTES + 20)),
        segs: BigInt(rng.bounded(MAX_PATH_SEGMENTS + 5)),
        msb: BigInt(rng.bounded(MAX_SEGMENT_BYTES + 20)),
        maxW: BigInt(rng.bounded(MAX_WORK_BUDGET + 100)),
        spentW: BigInt(rng.bounded(MAX_WORK_BUDGET + 50)),
        chargeW: BigInt(rng.bounded(500)),
        maxA: BigInt(rng.bounded(MAX_ALLOC_BYTES + 100)),
        usedA: BigInt(rng.bounded(MAX_ALLOC_BYTES + 50)),
        chargeA: BigInt(rng.bounded(1024)),
        edlEv: BigInt(rng.bounded(MAX_EDL_EVENTS + 50)),
        lblCnt: BigInt(rng.bounded(MAX_LABELS + 50)),
      }),
      (d) => {
        // 1. validateManifestBytesU64
        const mOk = d.mLen >= 1n && d.mLen <= BigInt(MAX_MANIFEST_BYTES);
        try {
          const r = validateManifestBytesU64(d.mLen);
          if (!mOk || r.bytes !== d.mLen) return false;
        } catch {
          if (mOk) return false;
        }

        // 2. validateAssetBudgetU64
        const aOk = d.curA + d.deltaA <= BigInt(MAX_ASSETS);
        try {
          const r = validateAssetBudgetU64(d.curA, d.deltaA);
          if (!aOk || r.assets !== d.curA + d.deltaA) return false;
        } catch {
          if (aOk) return false;
        }

        // 3. validateJournalStepU64
        const entS = d.entMismatch ? d.entRand : d.expS;
        const jOk = d.curJ < BigInt(MAX_JOURNAL_ENTRIES) && entS === d.expS;
        try {
          const r = validateJournalStepU64(d.curJ, d.expS, entS);
          if (!jOk || r.countAfter !== d.curJ + 1n || r.nextSeq !== d.expS + 1n)
            return false;
        } catch {
          if (jOk) return false;
        }

        // 4. verifyChainStepU64
        const t2 = d.tFlip ? d.t1 ^ 1n : d.t1;
        const s2 = d.sMismatch ? d.s1 + 1n : d.s1;
        const cOk =
          d.s1 === s2 && d.t1 === t2 && d.s1 < BigInt(MAX_JOURNAL_ENTRIES);
        try {
          const r = verifyChainStepU64(d.t1, t2, d.s1, s2);
          if (!cOk || r.nextSeq !== d.s1 + 1n) return false;
        } catch {
          if (cOk) return false;
        }

        // 5. validatePathBoundsU64
        const pOk =
          d.pb >= 1n &&
          d.segs >= 1n &&
          d.msb >= 1n &&
          d.pb <= BigInt(MAX_PATH_BYTES) &&
          d.segs <= BigInt(MAX_PATH_SEGMENTS) &&
          d.msb <= BigInt(MAX_SEGMENT_BYTES) &&
          d.pb >= 2n * d.segs - 1n &&
          d.msb <= d.pb;
        try {
          const r = validatePathBoundsU64(d.pb, d.segs, d.msb);
          if (!pOk || r.pathBytes !== d.pb || r.segments !== d.segs) return false;
        } catch {
          if (pOk) return false;
        }

        // 6. validateWorkBudgetU64
        const wOk =
          d.maxW <= BigInt(MAX_WORK_BUDGET) &&
          d.spentW <= d.maxW &&
          d.spentW + d.chargeW <= d.maxW;
        try {
          const r = validateWorkBudgetU64(d.spentW, d.chargeW, d.maxW);
          if (
            !wOk ||
            r.usedAfter !== d.spentW + d.chargeW ||
            r.usedAfter + r.remaining !== d.maxW
          )
            return false;
        } catch {
          if (wOk) return false;
        }

        // 7. validateAllocBudgetU64
        const alOk =
          d.maxA <= BigInt(MAX_ALLOC_BYTES) &&
          d.usedA <= d.maxA &&
          d.usedA + d.chargeA <= d.maxA;
        try {
          const r = validateAllocBudgetU64(d.usedA, d.chargeA, d.maxA);
          if (
            !alOk ||
            r.usedAfter !== d.usedA + d.chargeA ||
            r.usedAfter + r.remaining !== d.maxA
          )
            return false;
        } catch {
          if (alOk) return false;
        }

        // 8. validateEdlLabelBoundsU64
        const eOk =
          d.edlEv <= BigInt(MAX_EDL_EVENTS) && d.lblCnt <= BigInt(MAX_LABELS);
        try {
          const [e, l] = validateEdlLabelBoundsU64(d.edlEv, d.lblCnt);
          if (!eOk || e !== d.edlEv || l !== d.lblCnt) return false;
        } catch {
          if (eOk) return false;
        }

        return true;
      },
    );
    assert.equal(verdict.status, "pass");
    assert.equal(dec.decode(enc.encode("ok")), "ok");
  });
});
