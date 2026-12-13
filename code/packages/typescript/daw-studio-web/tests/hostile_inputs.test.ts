import assert from "node:assert/strict";
import { describe, it } from "node:test";

import {
  InstrumentKind,
  MAX_BLOCK_FRAMES,
  MAX_CLIPS,
  MAX_ID_LEN,
  MAX_JSON_DEPTH,
  MAX_JSON_TOKENS,
  MAX_NOTES_PER_CLIP,
  MAX_PROJECT_BYTES,
  MAX_TRACKS,
  StudioAudioWorkletHost,
  StudioProject,
  StudioSession,
  WebHostError,
  clampUnitOutput,
  defaultTrackFxConfig,
  flushDenormal,
  parseJsonValue,
  projectFromJson,
  projectToJson,
  renderSessionToPcmPlaybackBuffer,
  safeFormatValue,
  validateBolString,
  validateBoolean,
  validateDisplayName,
  validateFiniteInRange,
  validateIdentByte,
  validateIdentifier,
  validateInstrumentKind,
  validateJsonDepth,
  validateProjectBytes,
  validateSafeIntInRange,
  validateStudioClip,
  validateStudioNote,
  validateTrackFxConfig,
  validateTrackSpec,
  validateWavBounceParams,
  validateWorkletFrames,
  type TrackSpec,
} from "../src/index.js";

function assertWebError(fn: () => unknown, expectedCode?: string): void {
  let caught: unknown;
  try {
    fn();
  } catch (err: unknown) {
    caught = err;
  }
  assert.ok(caught instanceof WebHostError, `expected WebHostError, got ${String(caught)}`);
  if (expectedCode !== undefined) {
    assert.equal(caught.code, expectedCode);
  }
}

function minimalTrack(id = "t1"): TrackSpec {
  return {
    id,
    name: "Track 1",
    instrument: InstrumentKind.Subtractive,
    midiChannel: 0,
    gainDb: 0.0,
    pan: 0.0,
    mute: false,
    solo: false,
    fx: defaultTrackFxConfig(),
    clips: [],
  };
}

describe("daw-studio-web hostile inputs & Zero-CVE security invariants", () => {
  it("rejects prototype-pollution keys and duplicate keys in JSON and identifiers", () => {
    for (const badKey of ["__proto__", "constructor", "prototype"]) {
      const payload = `{"sampleRateHz":44100,"tempoBpm":120,"ppqn":480,"tracks":[],"${badKey}":1}`;
      assertWebError(() => parseJsonValue(payload), "PROTOTYPE_KEY");
      assertWebError(() => projectFromJson(payload), "PROTOTYPE_KEY");
      assertWebError(() => validateIdentifier("id", badKey), "PROTOTYPE_KEY");
      assertWebError(() => validateDisplayName("name", badKey), "PROTOTYPE_KEY");
    }

    const dupPayload = `{"sampleRateHz":44100,"sampleRateHz":48000,"tempoBpm":120,"ppqn":480,"tracks":[]}`;
    assertWebError(() => parseJsonValue(dupPayload), "JSON_SYNTAX");

    const conflictAlias = `{"sampleRateHz":44100,"sample_rate_hz":48000,"tempoBpm":120,"ppqn":480,"tracks":[]}`;
    assertWebError(() => projectFromJson(conflictAlias), "JSON_SYNTAX");

    const unknownKey = `{"sampleRateHz":44100,"tempoBpm":120,"ppqn":480,"tracks":[],"extra":1}`;
    assertWebError(() => projectFromJson(unknownKey), "JSON_SYNTAX");
  });

  it("rejects path traversal, control characters, and oversized IDs", () => {
    for (const badId of [
      "../etc",
      "a/b",
      "a\\b",
      "a..b",
      "bad\u0000id",
      "bad\u001fid",
      "bad\u007fid",
      "bad\u0085id",
      "bad\u009bid",
      "bad\uD800id",
      "bad\uDC00id",
      "",
    ]) {
      assertWebError(() => validateIdentifier("id", badId), "INVALID_PARAMETER");
    }
    assertWebError(() => validateIdentifier("id", "x".repeat(MAX_ID_LEN + 1)), "LIMIT_EXCEEDED");
    assertWebError(() => validateDisplayName("name", "bad\nname"), "INVALID_PARAMETER");
    assertWebError(() => validateDisplayName("name", "bad\u0085name"), "INVALID_PARAMETER");
    assertWebError(() => validateDisplayName("name", "bad\uD800name"), "INVALID_PARAMETER");
    assertWebError(() => validateDisplayName("name", ""), "INVALID_PARAMETER");
    assertWebError(() => validateDisplayName("name", "y".repeat(MAX_ID_LEN + 1)), "LIMIT_EXCEEDED");
    assertWebError(() => validateBolString("Dha\u0000"), "INVALID_PARAMETER");
    assertWebError(() => validateBolString("Dha\tDhin\nNa"), "INVALID_PARAMETER");
    assertWebError(() => validateBolString("Dha\u009b"), "INVALID_PARAMETER");
    assertWebError(() => validateBolString("Dha\uD800"), "INVALID_PARAMETER");
    assertWebError(() => validateBolString("a".repeat(2000)), "LIMIT_EXCEEDED");
  });

  it("rejects malformed JSON syntax, trailing tokens, non-finite numbers, invalid UTF-8, and depth bombs", () => {
    const badJsonCases = [
      '{"a":1} trailing',
      '{"a":1,}',
      "[1,]",
      '{"a":01}',
      '{"a":-}',
      '{"a":1.}',
      '{"a":1e+}',
      '{"a":1e400}',
      '{"a":NaN}',
      '{"a":Infinity}',
      '{"a":"unterminated',
      '{"a":"bad\\x"}',
      '{"a":"\\u12"}',
      '{"a":"\\uZZZZ"}',
      '{"a":"\\uD800"}',
      '{"a":"\\uDC00"}',
      '{"a":"\\uD800\\u0041"}',
      '{"a":"\\u0000"}',
      '{"a":"\\u0085"}',
      '{"a":"\\u009B"}',
      '{"a":"\\n"}',
      '{"a":"\\t"}',
      '{"a":"raw\nnewline"}',
      '{"a":"raw\u009bc1"}',
      '{"a":"raw\uD800surr"}',
      "{123:1}",
      '{"a" 1}',
      '{"a":1 "b":2}',
      "[1 2]",
      "{",
      "",
    ];
    for (const bad of badJsonCases) {
      assert.throws(() => parseJsonValue(bad), WebHostError, `expected reject for: ${bad}`);
    }

    // Invalid UTF-8 byte sequence
    const invalidUtf8 = new Uint8Array([0x7b, 0xff, 0xfe, 0x7d]);
    assertWebError(() => parseJsonValue(invalidUtf8), "JSON_SYNTAX");

    // Depth bomb: 33 nested arrays (> MAX_JSON_DEPTH = 32)
    const tooDeep = "[".repeat(MAX_JSON_DEPTH + 1) + "]".repeat(MAX_JSON_DEPTH + 1);
    assertWebError(() => parseJsonValue(tooDeep), "JSON_DEPTH");

    // Byte size caps
    assertWebError(() => validateProjectBytes(1), "LIMIT_EXCEEDED");
    assertWebError(() => validateProjectBytes(MAX_PROJECT_BYTES + 1), "LIMIT_EXCEEDED");
    assertWebError(() => validateJsonDepth(0), "JSON_DEPTH");
    assertWebError(() => validateJsonDepth(MAX_JSON_DEPTH + 1), "JSON_DEPTH");
  });

  it("enforces Warrant bounds and rejects aliasing, non-Float64Array, and capacity overflows", () => {
    assertWebError(() => validateWorkletFrames(0), "LIMIT_EXCEEDED");
    assertWebError(() => validateWorkletFrames(MAX_BLOCK_FRAMES + 1), "LIMIT_EXCEEDED");
    assertWebError(() => validateWorkletFrames(-1), "INVALID_PARAMETER");
    assertWebError(() => validateWavBounceParams(384000, 1), "INVALID_FORMAT");
    assertWebError(() => validateWavBounceParams(44100.5, 1), "INVALID_FORMAT");
    assertWebError(() => validateWavBounceParams(44100, 0), "INVALID_PARAMETER");
    assertWebError(() => validateWavBounceParams(44100, 601), "LIMIT_EXCEEDED");
    assertWebError(() => validateWavBounceParams(192000, 200), "LIMIT_EXCEEDED");
    assertWebError(() => validateIdentByte(256), "INVALID_PARAMETER");
    assertWebError(() => flushDenormal(Number.NaN), "INVALID_PARAMETER");
    assertWebError(() => flushDenormal(Number.POSITIVE_INFINITY), "INVALID_PARAMETER");

    const session = StudioSession.fromProject(
      new StudioProject({
        sampleRateHz: 44100,
        tempoBpm: 120,
        ppqn: 480,
        tracks: [minimalTrack("t1")],
      }),
    );

    // Aliasing and invalid buffers on renderBlock
    const shared = new Float64Array(256);
    assertWebError(() => session.renderBlock(shared, shared), "INVALID_PARAMETER");
    assertWebError(
      () => session.renderBlock(shared.subarray(0, 128), shared.subarray(64, 192)),
      "INVALID_PARAMETER",
    );
    assertWebError(
      () => session.renderBlock(new Float64Array(128), new Float64Array(64)),
      "INVALID_PARAMETER",
    );
    assertWebError(
      () => session.renderBlock(new Float32Array(64) as unknown as Float64Array, new Float64Array(64)),
      "INVALID_PARAMETER",
    );
    assertWebError(
      () => session.renderBlock(new Float64Array(0), new Float64Array(0)),
      "LIMIT_EXCEEDED",
    );

    // AudioWorkletHost validation
    const host = new StudioAudioWorkletHost(session);
    assertWebError(() => host.processQuantum([]), "INVALID_PARAMETER");
    assertWebError(() => host.processQuantum([[new Float32Array(128)]]), "INVALID_PARAMETER");
    const f32Shared = new Float32Array(128);
    assertWebError(() => host.processQuantum([[f32Shared, f32Shared]]), "INVALID_PARAMETER");

    // Transactional loadProject failure leaves existing session untouched
    assertWebError(() => session.loadProject("{bad json"), "JSON_SYNTAX");
    assert.equal(session.trackCount, 1);
    assert.ok(session.getTrack("t1") !== undefined);

    // Track/clip/note capacity limits
    const tooManyTracks: TrackSpec[] = [];
    for (let i = 0; i <= MAX_TRACKS; i += 1) {
      tooManyTracks.push(minimalTrack(`tr-${i}`));
    }
    assertWebError(
      () => new StudioProject({ sampleRateHz: 44100, tempoBpm: 120, ppqn: 480, tracks: tooManyTracks }),
      "LIMIT_EXCEEDED",
    );

    const tooManyNotes = Array.from({ length: MAX_NOTES_PER_CLIP + 1 }, (_, i) => ({
      startTick: i,
      durationTicks: 1,
      note: 60,
      velocity: 100,
      pitchBendCents: 0,
    }));
    assertWebError(
      () =>
        new StudioProject({
          sampleRateHz: 44100,
          tempoBpm: 120,
          ppqn: 480,
          tracks: [
            {
              ...minimalTrack("tr-notes"),
              clips: [{ id: "big-clip", startTick: 0, durationTicks: 10000, notes: tooManyNotes }],
            },
          ],
        }),
      "LIMIT_EXCEEDED",
    );

    // Total clips across tracks > MAX_CLIPS
    const clipsHalf = Array.from({ length: 2049 }, (_, i) => ({
      id: `cA-${i}`,
      startTick: 0,
      durationTicks: 480,
      notes: [],
    }));
    const clipsHalfB = Array.from({ length: 2049 }, (_, i) => ({
      id: `cB-${i}`,
      startTick: 0,
      durationTicks: 480,
      notes: [],
    }));
    assert.ok(clipsHalf.length + clipsHalfB.length > MAX_CLIPS);
    assertWebError(
      () =>
        new StudioProject({
          sampleRateHz: 44100,
          tempoBpm: 120,
          ppqn: 480,
          tracks: [
            { ...minimalTrack("tA"), clips: clipsHalf },
            { ...minimalTrack("tB"), clips: clipsHalfB },
          ],
        }),
      "LIMIT_EXCEEDED",
    );

    // Misc parameter guards
    assertWebError(() => validateTrackFxConfig(null), "INVALID_PARAMETER");
    assertWebError(() => projectToJson({} as StudioProject), "INVALID_PARAMETER");
    assertWebError(() => renderSessionToPcmPlaybackBuffer({} as StudioSession, 1.0), "INVALID_PARAMETER");
    assertWebError(() => new StudioAudioWorkletHost({} as StudioSession), "INVALID_PARAMETER");
  });

  it("covers remaining validation, JSON parser, and StudioSession error branches", () => {
    // safeFormatValue, clampUnitOutput, primitive validators
    assert.equal(safeFormatValue(Symbol("x")), "Symbol(x)");
    assert.equal(safeFormatValue({ toString() { throw new Error("boom"); } }), "[object Object]");
    assert.equal(clampUnitOutput(1.5), 1.0);
    assert.equal(clampUnitOutput(-1.5), -1.0);
    assert.equal(clampUnitOutput(1e-35), 0.0);

    assertWebError(() => validateWorkletFrames(1.5), "INVALID_PARAMETER");
    assertWebError(() => validateWavBounceParams(Number.NaN, 1), "INVALID_FORMAT");
    assertWebError(() => validateWavBounceParams(44100, Number.NaN), "INVALID_PARAMETER");
    assertWebError(() => validateProjectBytes(-1), "INVALID_PARAMETER");
    assertWebError(() => validateJsonDepth(-1), "INVALID_PARAMETER");
    assertWebError(() => validateIdentByte(-1), "INVALID_PARAMETER");
    assertWebError(() => validateFiniteInRange("x", Number.NaN, 0, 1), "INVALID_PARAMETER");
    assertWebError(() => validateFiniteInRange("x", 2, 0, 1), "INVALID_PARAMETER");
    assertWebError(() => validateSafeIntInRange("x", 1.5, 0, 10), "INVALID_PARAMETER");
    assertWebError(() => validateSafeIntInRange("x", 11, 0, 10), "INVALID_PARAMETER");
    assertWebError(() => validateBoolean("flag", "true"), "INVALID_PARAMETER");
    assertWebError(() => validateIdentifier("id", 123), "INVALID_PARAMETER");
    assertWebError(() => validateDisplayName("name", 123), "INVALID_PARAMETER");
    assertWebError(() => validateBolString(123), "INVALID_PARAMETER");
    assertWebError(() => validateInstrumentKind("InvalidKind"), "INVALID_PARAMETER");

    // Note, Clip, Track, Project validation errors
    assertWebError(() => validateStudioNote(null, 480), "INVALID_PARAMETER");
    assertWebError(
      () =>
        validateStudioNote(
          { startTick: Number.MAX_SAFE_INTEGER, durationTicks: 200, note: 60, velocity: 100 },
          480,
        ),
      "INVALID_PARAMETER",
    );
    assertWebError(
      () =>
        validateStudioNote(
          { startTick: 0, durationTicks: 200, note: 60, velocity: 100, pitchBendCents: 4801 },
          480,
        ),
      "INVALID_PARAMETER",
    );
    assert.equal(
      validateStudioNote({ startTick: 400, durationTicks: 200, note: 60, velocity: 100 }, 480)
        .durationTicks,
      200,
    );
    assertWebError(() => validateStudioClip(null), "INVALID_PARAMETER");
    assertWebError(
      () =>
        validateStudioClip({
          id: "c1",
          startTick: Number.MAX_SAFE_INTEGER,
          durationTicks: 10,
          notes: [],
        }),
      "INVALID_PARAMETER",
    );
    assertWebError(
      () => validateStudioClip({ id: "c1", startTick: 0, durationTicks: 480, notes: "bad" }),
      "INVALID_PARAMETER",
    );
    assertWebError(
      () => validateStudioClip({ id: "c1", startTick: 0, durationTicks: 480, notes: [], bols: "badboltoken" }),
      "INVALID_PARAMETER",
    );
    assertWebError(() => validateTrackSpec(null), "INVALID_PARAMETER");
    assertWebError(
      () => validateTrackSpec({ ...minimalTrack("t1"), clips: "bad" }),
      "INVALID_PARAMETER",
    );
    assertWebError(
      () =>
        validateTrackSpec({
          ...minimalTrack("t1"),
          clips: Array.from({ length: MAX_CLIPS + 1 }, (_, i) => ({
            id: `c-${i}`,
            startTick: 0,
            durationTicks: 10,
            notes: [],
          })),
        }),
      "LIMIT_EXCEEDED",
    );
    assertWebError(() => new StudioProject(null as unknown as StudioProject), "INVALID_PARAMETER");
    assertWebError(
      () => new StudioProject({ sampleRateHz: 44100, tempoBpm: 120, ppqn: 480, tracks: "bad" as unknown as TrackSpec[] }),
      "INVALID_PARAMETER",
    );
    assertWebError(
      () =>
        new StudioProject({
          sampleRateHz: 44100,
          tempoBpm: 120,
          ppqn: 480,
          tracks: [minimalTrack("dup"), minimalTrack("dup")],
        }),
      "INVALID_PARAMETER",
    );
    assertWebError(
      () =>
        new StudioProject({
          sampleRateHz: 44100,
          tempoBpm: 120,
          ppqn: 480,
          tracks: [
            { ...minimalTrack("t1"), clips: [{ id: "dup-clip", startTick: 0, durationTicks: 10, notes: [] }] },
            { ...minimalTrack("t2"), clips: [{ id: "dup-clip", startTick: 0, durationTicks: 10, notes: [] }] },
          ],
        }),
      "INVALID_PARAMETER",
    );

    // Iterative JSON parser escapes, containers, and token limits
    const parsedEscapes = parseJsonValue(
      '{"s":"\\"\\\\\\/\\u0041\\u0061\\uD834\\uDD1E","emptyObj":{},"emptyArr":[],"flag":false,"nil":null,"neg":-1.5e2}',
    ) as Map<string, unknown>;
    assert.equal(parsedEscapes.get("s"), '"\\/Aa\u{1D11E}');
    assert.equal(parsedEscapes.get("flag"), false);
    assert.equal(parsedEscapes.get("nil"), null);
    assert.equal(parsedEscapes.get("neg"), -150);
    for (const badEsc of ['{"s":"\\b"}', '{"s":"\\f"}', '{"s":"\\n"}', '{"s":"\\r"}', '{"s":"\\t"}']) {
      assertWebError(() => parseJsonValue(badEsc), "JSON_SYNTAX");
    }
    assertWebError(
      () => new StudioProject({ sampleRateHz: 44100, tempoBpm: 120, ppqn: 480, timeSigDen: 3, tracks: [] }),
      "INVALID_PARAMETER",
    );

    assertWebError(() => parseJsonValue(123 as unknown as string), "INVALID_PARAMETER");
    assertWebError(() => projectFromJson("[1,2]"), "INVALID_PARAMETER");
    assertWebError(
      () => projectFromJson('{"sampleRateHz":44100,"tempoBpm":120,"ppqn":480,"tracks":{}}'),
      "INVALID_PARAMETER",
    );
    assertWebError(
      () => parseJsonValue(`[${"1,".repeat(MAX_JSON_TOKENS)}]`),
      "LIMIT_EXCEEDED",
    );

    // StudioSession error branches
    assertWebError(() => StudioSession.fromProject({} as StudioProject), "INVALID_PARAMETER");
    const s = new StudioSession(44100, 120, 480);
    s.addTrack(minimalTrack("t1"));
    assertWebError(() => s.addTrack(minimalTrack("t1")), "INVALID_PARAMETER");
    assertWebError(
      () =>
        s.addTrack({
          ...minimalTrack("t2"),
          clips: Array.from({ length: MAX_CLIPS + 1 }, (_, i) => ({
            id: `c-${i}`,
            startTick: 0,
            durationTicks: 10,
            notes: [],
          })),
        }),
      "LIMIT_EXCEEDED",
    );
    assert.equal(s.getTrack("missing"), undefined);
    assert.equal(s.getClip("missing"), undefined);
    assertWebError(() => s.setLoopRegion(100, 100), "INVALID_PARAMETER");
    assertWebError(() => s.triggerNoteOn("missing", 60, 0.8), "INVALID_PARAMETER");

    // Host Float32 buffer edge checks
    const host = new StudioAudioWorkletHost(s);
    assertWebError(
      () => host.processQuantum([[new Float32Array(128), new Float32Array(64)]]),
      "INVALID_PARAMETER",
    );
    assertWebError(
      () => host.processQuantum([[new Float64Array(128) as unknown as Float32Array, new Float32Array(128)]]),
      "INVALID_PARAMETER",
    );
    assertWebError(
      () => host.processQuantum([[new Float32Array(128), new Float64Array(128) as unknown as Float32Array]]),
      "INVALID_PARAMETER",
    );
  });
});
