import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { Bol } from "@coding-adventures/indian-percussion";
import { fromWavBytes, validateWavHeader } from "@coding-adventures/pcm-audio";
import type {
  AudioBufferLike,
  AudioBufferSourceNodeLike,
  AudioContextLike,
  GainNodeLike,
  WebAudioSinkOptions,
} from "@coding-adventures/web-audio-sink";

import {
  InstrumentKind,
  MAX_BLOCK_FRAMES,
  MAX_JSON_DEPTH,
  MAX_PROJECT_BYTES,
  SUBNORMAL_THRESHOLD,
  StudioAudioWorkletHost,
  StudioProject,
  StudioSession,
  TrackFxChain,
  defaultTrackFxConfig,
  isValidInstrumentKind,
  midiAndCentsToHz,
  projectFromJson,
  projectToJson,
  renderSessionToPcmPlaybackBuffer,
  renderToWebAudioSink,
  validateIdentByte,
  validateJsonDepth,
  validateProjectBytes,
  validateWavBounceParams,
  validateWorkletFrames,
  type TrackSpec,
} from "../src/index.js";

class MockAudioBuffer implements AudioBufferLike {
  readonly length: number;
  readonly sampleRate: number;
  readonly numberOfChannels: number;
  readonly data: Float32Array;

  constructor(numberOfChannels: number, length: number, sampleRate: number) {
    this.numberOfChannels = numberOfChannels;
    this.length = length;
    this.sampleRate = sampleRate;
    this.data = new Float32Array(length);
  }

  getChannelData(_channel: number): Float32Array {
    return this.data;
  }
}

class MockAudioBufferSourceNode implements AudioBufferSourceNodeLike {
  buffer: AudioBufferLike | null = null;
  onended: ((this: unknown, event: Event) => void) | null = null;
  started = false;
  destination: unknown = null;

  connect(destination: unknown): unknown {
    this.destination = destination;
    return destination;
  }

  start(_when?: number): void {
    this.started = true;
    queueMicrotask(() => {
      if (this.onended) {
        this.onended.call(this, {} as Event);
      }
    });
  }
}

class MockGainNode implements GainNodeLike {
  readonly gain = { value: 1.0 };
  destination: unknown = null;

  connect(destination: unknown): unknown {
    this.destination = destination;
    return destination;
  }
}

class MockAudioContext implements AudioContextLike {
  readonly sampleRate: number;
  readonly currentTime = 0.0;
  state = "suspended";
  readonly destination = { kind: "destination" };
  resumed = false;
  closed = false;
  lastBuffer: MockAudioBuffer | null = null;

  constructor(sampleRate: number) {
    this.sampleRate = sampleRate;
  }

  createBuffer(numberOfChannels: number, length: number, sampleRate: number): AudioBufferLike {
    const buf = new MockAudioBuffer(numberOfChannels, length, sampleRate);
    this.lastBuffer = buf;
    return buf;
  }

  createBufferSource(): AudioBufferSourceNodeLike {
    return new MockAudioBufferSourceNode();
  }

  createGain(): GainNodeLike {
    return new MockGainNode();
  }

  resume(): void {
    this.resumed = true;
    this.state = "running";
  }

  close(): void {
    this.closed = true;
  }
}

function makeTrack(
  id: string,
  instrument: InstrumentKind,
  opts: Partial<TrackSpec> = {},
): TrackSpec {
  return {
    id,
    name: `Track ${id}`,
    instrument,
    midiChannel: opts.midiChannel ?? 0,
    gainDb: opts.gainDb ?? -3.0,
    pan: opts.pan ?? 0.0,
    mute: opts.mute ?? false,
    solo: opts.solo ?? false,
    fx: opts.fx ?? defaultTrackFxConfig(),
    clips: opts.clips ?? [
      {
        id: `${id}-clip-1`,
        startTick: 0,
        durationTicks: 960,
        notes: [
          { startTick: 0, durationTicks: 480, note: 60, velocity: 100, pitchBendCents: 0 },
          { startTick: 480, durationTicks: 480, note: 64, velocity: 90, pitchBendCents: 50 },
        ],
      },
    ],
  };
}

function assertCleanAudio(left: Float64Array, right: Float64Array): { peak: number } {
  assert.equal(left.length, right.length);
  let peak = 0.0;
  for (let i = 0; i < left.length; i += 1) {
    const l = left[i];
    const r = right[i];
    assert.ok(Number.isFinite(l) && Number.isFinite(r), `non-finite sample at ${i}`);
    assert.ok(Math.abs(l) <= 1.0 && Math.abs(r) <= 1.0, `out-of-bounds sample at ${i}`);
    assert.ok(l === 0.0 || Math.abs(l) >= SUBNORMAL_THRESHOLD, `subnormal L at ${i}: ${l}`);
    assert.ok(r === 0.0 || Math.abs(r) >= SUBNORMAL_THRESHOLD, `subnormal R at ${i}: ${r}`);
    assert.ok(!Object.is(l, -0.0) && !Object.is(r, -0.0), `-0.0 at ${i}`);
    peak = Math.max(peak, Math.abs(l), Math.abs(r));
  }
  return { peak };
}

describe("daw-studio-web core engine & host suite", () => {
  it("renders all 18 instrument kinds with finite bounded non-silent audio", () => {
    const allKinds = Object.values(InstrumentKind);
    assert.equal(allKinds.length, 18);
    assert.equal(isValidInstrumentKind("Subtractive"), true);
    assert.equal(isValidInstrumentKind("NonExistent"), false);

    for (const kind of allKinds) {
      const isPerc =
        kind === InstrumentKind.Tabla ||
        kind === InstrumentKind.Mridangam ||
        kind === InstrumentKind.Pakhawaj ||
        kind === InstrumentKind.Ghatam ||
        kind === InstrumentKind.Kanjira ||
        kind === InstrumentKind.Dholak;

      const project = new StudioProject({
        sampleRateHz: 22050,
        tempoBpm: 120,
        ppqn: 480,
        tracks: [
          makeTrack(`tr-${kind.toLowerCase()}`, kind, {
            clips: [
              {
                id: `clip-${kind.toLowerCase()}`,
                startTick: 0,
                durationTicks: 1920,
                notes: isPerc
                  ? []
                  : [{ startTick: 0, durationTicks: 960, note: 60, velocity: 110, pitchBendCents: 25 }],
                bols: isPerc ? "Dha Dhin | Na Tin" : undefined,
              },
            ],
          }),
        ],
      });

      const session = StudioSession.fromProject(project);
      session.play();
      const left = new Float64Array(4096);
      const right = new Float64Array(4096);
      session.renderBlock(left, right);
      const { peak } = assertCleanAudio(left, right);
      assert.ok(peak > 1e-4, `expected audible output for ${kind}, got peak=${peak}`);

      // Trigger noteOff and verify reset/stop cleans up cleanly
      session.triggerNoteOn(`tr-${kind.toLowerCase()}`, 62, 0.8, 10);
      session.triggerNoteOn(`tr-${kind.toLowerCase()}`, 62, 0.0, 0); // velocity=0 acts as noteOff
      session.triggerBol(`tr-${kind.toLowerCase()}`, Bol.Dha, 0.9);
      session.triggerNoteOff(`tr-${kind.toLowerCase()}`, 60);
      session.stop();
    }
  });

  it("handles chunked renderBlock > 4096 frames, FX chain, mute/solo, loop wrap, and transport", () => {
    const fx = {
      ...defaultTrackFxConfig(),
      eqLowGainDb: 3.0,
      eqMidGainDb: -2.0,
      eqHighGainDb: 2.5,
      compThresholdDb: -16.0,
      compRatio: 3.0,
      delayMix: 0.25,
      delaySeconds: 0.1,
      delayFeedback: 0.3,
      reverbMix: 0.2,
      reverbRt60: 1.2,
    };

    const p = new StudioProject({
      sampleRateHz: 44100,
      tempoBpm: 120,
      ppqn: 480,
      tracks: [
        makeTrack("synth", InstrumentKind.Subtractive, { fx, pan: -0.5 }),
        makeTrack("tabla", InstrumentKind.Tabla, {
          pan: 0.5,
          clips: [
            {
              id: "tabla-bols",
              startTick: 0,
              durationTicks: 1920,
              notes: [],
              bols: "Dha Ge Na - | Dhin [Ti Ra Ki Ta]",
            },
          ],
        }),
      ],
    });

    const session = StudioSession.fromProject(p);
    assert.equal(session.trackCount, 2);
    assert.equal(session.clipCount, 2);
    assert.ok(session.getTrack("synth") !== undefined);
    assert.ok(session.getClip("tabla-bols") !== undefined);
    assert.deepEqual(p.trackIds(), ["synth", "tabla"]);
    assert.deepEqual(p.clipIds(), ["synth-clip-1", "tabla-bols"]);

    // Render 8192 frames (> SUB_BLOCK_FRAMES = 4096) across loop wrap (loop [0, 120))
    session.setLoopRegion(0, 120);
    session.setLoopEnabled(true);
    session.play();
    assert.equal(session.transportState, "Playing");

    const left = new Float64Array(8192);
    const right = new Float64Array(8192);
    session.renderBlock(left, right);
    const { peak } = assertCleanAudio(left, right);
    assert.ok(peak > 1e-3);
    assert.ok(session.positionTicks >= 0);

    // Track controls & solo-in-place
    session.setTrackGainDb("synth", 0.0);
    session.setTrackPan("synth", 0.25);
    session.setTrackSolo("tabla", true);
    session.setTrackMute("tabla", false);
    session.setTrackFx("synth", { ...fx, delayMix: 0.0, reverbMix: 0.0 });
    session.renderBlock(left, right);
    assertCleanAudio(left, right);

    session.pause();
    assert.equal(session.transportState, "Paused");
    session.seekTick(240);
    assert.equal(session.positionTicks, 240);
    session.stop();
    assert.equal(session.transportState, "Stopped");
    assert.equal(session.positionTicks, 0);

    // Also test TrackFxChain directly
    const chain = new TrackFxChain(44100, fx);
    const cL = new Float64Array(256).fill(0.1);
    const cR = new Float64Array(256).fill(-0.1);
    chain.processStereo([cL, cR]);
    assert.deepEqual(chain.config, fx);
    chain.updateConfig(defaultTrackFxConfig());
    chain.reset();
  });

  it("serializes and deserializes StudioProject deterministically via iterative zero-regex JSON", () => {
    const project = new StudioProject({
      sampleRateHz: 48000,
      tempoBpm: 132.5,
      ppqn: 960,
      tracks: [
        makeTrack("sitar-main", InstrumentKind.Sitar, {
          clips: [
            {
              id: "alap-1",
              startTick: 0,
              durationTicks: 1920,
              notes: [
                { startTick: 0, durationTicks: 960, note: 60, velocity: 100, pitchBendCents: 120 },
              ],
            },
          ],
        }),
        makeTrack("tabla-main", InstrumentKind.Tabla, {
          clips: [
            {
              id: "teental-1",
              startTick: 0,
              durationTicks: 1920,
              notes: [],
              bols: "Dha Dhin Dhin Dha",
            },
          ],
        }),
      ],
    });

    const json = projectToJson(project);
    const parsed = projectFromJson(json);
    assert.equal(parsed.sampleRateHz, 48000);
    assert.equal(parsed.tempoBpm, 132.5);
    assert.equal(parsed.ppqn, 960);
    assert.equal(parsed.trackCount, 2);
    assert.equal(parsed.clipCount, 2);
    assert.equal(parsed.getTrack("sitar-main")?.instrument, InstrumentKind.Sitar);
    assert.equal(parsed.getClip("teental-1")?.bols, "Dha Dhin Dhin Dha");

    // Re-serialize produces identical JSON
    assert.equal(projectToJson(parsed), json);

    // Uint8Array UTF-8 roundtrip and StudioSession.fromJson/saveJson
    const bytes = new TextEncoder().encode(json);
    const session = StudioSession.fromJson(bytes);
    assert.equal(session.saveJson(), json);

    // Canonical snake_case JSON compatibility + Rust daw-studio-engine wire interop + surrogate pairs
    const snakeJson = JSON.stringify({
      id: "studio-session",
      name: "Studio Session",
      sample_rate_hz: 44100,
      tempo_bpm: 100,
      ppqn: 480,
      time_sig_num: 4,
      time_sig_den: 4,
      tracks: [
        {
          id: "b1",
          name: 'Bansuri "Solo" \\/ 𝄞',
          instrument: "Bansuri",
          midi_channel: 1,
          gain_db: -6,
          pan: 0,
          mute: false,
          solo: false,
          fx: { eq_low_gain_db: 2, delay_seconds: 0.001 },
          clips: [
            {
              id: "c1",
              start_tick: 0,
              duration_ticks: 960,
              notes: [{ start_tick: 0, duration_ticks: 1200, note: 64, velocity: 90, pitch_bend_cents: -4800 }],
              bols: "Dha Dhin Na Tin",
            },
          ],
        },
      ],
    });
    const snakeProject = projectFromJson(snakeJson);
    assert.equal(snakeProject.id, "studio-session");
    assert.equal(snakeProject.name, "Studio Session");
    assert.equal(snakeProject.timeSigNum, 4);
    assert.equal(snakeProject.timeSigDen, 4);
    assert.equal(snakeProject.getTrack("b1")?.fx.eqLowGainDb, 2);
    assert.equal(snakeProject.getTrack("b1")?.fx.delaySeconds, 0.001);
    assert.equal(snakeProject.getTrack("b1")?.name, 'Bansuri "Solo" \\/ 𝄞');
    assert.equal(snakeProject.getClip("c1")?.notes[0].pitchBendCents, -4800);
    assert.equal(snakeProject.getClip("c1")?.bols, "Dha Dhin Na Tin");
    const snakeReJson = projectToJson(snakeProject);
    assert.ok(snakeReJson.includes('"sample_rate_hz":44100'));
    assert.equal(projectFromJson(snakeReJson).getClip("c1")?.bols, "Dha Dhin Na Tin");

    // Valid UTF-16 surrogate pair escape (\uD834\uDD1E = U+1D11E) roundtrips losslessly
    const escapedSurrogate =
      '{"sample_rate_hz":48000,"tempo_bpm":120,"ppqn":480,"tracks":[{"id":"t1","name":"Clef \\uD834\\uDD1E","instrument":"Sitar","midi_channel":0,"gain_db":0,"pan":0,"mute":false,"solo":false,"clips":[]}]}';
    const clefProj = projectFromJson(escapedSurrogate);
    assert.equal(clefProj.getTrack("t1")?.name, "Clef \u{1D11E}");
    assert.equal(projectFromJson(new TextEncoder().encode(projectToJson(clefProj))).getTrack("t1")?.name, "Clef \u{1D11E}");

    // Cross-engine exact Rust daw-studio-engine::to_json output loads cleanly and renders audio
    const rustCanonical =
      '{"id":"studio-session","name":"Studio Session","sample_rate_hz":48000,"tempo_bpm":120,"ppqn":480,"time_sig_num":4,"time_sig_den":4,"tracks":[]}';
    const fromRust = projectFromJson(rustCanonical);
    assert.equal(projectToJson(fromRust), rustCanonical);

    // Note extending past clip duration schedules and clamps cleanly in StudioSession
    const clampedSession = StudioSession.fromProject(snakeProject);
    clampedSession.play();
    const clL = new Float64Array(512);
    const clR = new Float64Array(512);
    clampedSession.renderBlock(clL, clR);
    assertCleanAudio(clL, clR);
  });

  it("bounces valid RIFF/WAVE bytes via pcm-audio and plays via web-audio-sink + AudioWorkletHost", async () => {
    const project = new StudioProject({
      sampleRateHz: 22050,
      tempoBpm: 120,
      ppqn: 480,
      tracks: [makeTrack("fm", InstrumentKind.FmWavetable)],
    });
    const session = StudioSession.fromProject(project);
    const wavBytes = session.bounceWavBytes(0.25);

    const header = validateWavHeader(wavBytes);
    assert.equal(header.channels, 1);
    assert.equal(header.sampleRate, 22050);
    assert.equal(header.bitDepth, 16);

    const decoded = fromWavBytes(wavBytes);
    assert.equal(decoded.sampleCount(), Math.round(22050 * 0.25));
    let maxAbs = 0;
    for (const s of decoded.samples) {
      maxAbs = Math.max(maxAbs, Math.abs(s));
    }
    assert.ok(maxAbs > 10, `expected audible WAV bounce, got maxAbs=${maxAbs}`);

    // AudioWorklet host adapter
    const host = new StudioAudioWorkletHost(session);
    session.play();
    const outL = new Float32Array(256); // > initial 128 scratch to cover growth path
    const outR = new Float32Array(256);
    assert.equal(host.processQuantum([[outL, outR]]), true);
    let f32Peak = 0;
    for (let i = 0; i < outL.length; i += 1) {
      assert.ok(Number.isFinite(outL[i]) && Math.abs(outL[i]) <= 1.0);
      assert.ok(Number.isFinite(outR[i]) && Math.abs(outR[i]) <= 1.0);
      f32Peak = Math.max(f32Peak, Math.abs(outL[i]), Math.abs(outR[i]));
    }
    assert.ok(f32Peak > 1e-4);

    // Web Audio sink bridge
    const pcmPlayback = renderSessionToPcmPlaybackBuffer(session, 0.1);
    assert.equal(pcmPlayback.samples.length, 2205);

    const ctx = new MockAudioContext(22050);
    const report = await host.renderToWebAudioSink(0.1, {
      audioContext: ctx,
      gain: 0.8,
      closeContextWhenDone: true,
    });
    assert.equal(ctx.resumed, true);
    assert.equal(ctx.closed, true);
    assert.equal(report.framesPlayed, 2205);
    assert.equal(report.backendName, "web-audio");

    const report2 = await renderToWebAudioSink(session, 0.05, { audioContext: ctx });
    assert.equal(report2.framesPlayed, Math.round(22050 * 0.05));

    // There is no default device: untyped callers who omit it are refused.
    const none = {} as unknown as WebAudioSinkOptions;
    await assert.rejects(renderToWebAudioSink(session, 0.05, none), /audioContext is required/);
    await assert.rejects(host.renderToWebAudioSink(0.05, none), /audioContext is required/);
  });

  it("supports live session track addition and Warrant v1 boundary validators", () => {
    const session = new StudioSession(44100, 120, 480);
    session.addTrack(makeTrack("live-1", InstrumentKind.PhysicalGranular));
    assert.equal(session.trackCount, 1);

    assert.equal(validateWorkletFrames(128), 128);
    assert.equal(validateWorkletFrames(MAX_BLOCK_FRAMES), MAX_BLOCK_FRAMES);
    assert.equal(validateWavBounceParams(44100, 1), 44100);
    assert.equal(validateProjectBytes(2), 2);
    assert.equal(validateProjectBytes(MAX_PROJECT_BYTES), MAX_PROJECT_BYTES);
    assert.equal(validateJsonDepth(1), 1);
    assert.equal(validateJsonDepth(MAX_JSON_DEPTH), MAX_JSON_DEPTH);
    assert.equal(validateIdentByte(95), true); // '_'
    assert.equal(validateIdentByte(45), true); // '-'
    assert.equal(validateIdentByte(65), true); // 'A'
    assert.equal(validateIdentByte(47), false); // '/'
    assert.ok(midiAndCentsToHz(69, 0) > 439.9 && midiAndCentsToHz(69, 0) < 440.1);
  });
});
