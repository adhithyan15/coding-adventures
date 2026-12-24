import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  BeatAnchor,
  COLA_NORM_FLOOR,
  MAX_BEAT_ANCHORS,
  MAX_BUFFERED_INPUT_FRAMES,
  MAX_CHANNELS,
  MAX_FRAME_SIZE,
  MAX_INPUT_FRAMES,
  MAX_OUTPUT_FRAMES,
  MAX_PITCH_SEMITONES,
  MAX_SAMPLE_AMPLITUDE,
  MAX_SAMPLE_RATE_HZ,
  MAX_SEARCH_WINDOW,
  MAX_TIME_RATIO,
  MAX_TRANSIENT_THRESHOLD,
  MAX_WORK_BUDGET,
  MIN_CHANNELS,
  MIN_FRAME_SIZE,
  MIN_PITCH_SEMITONES,
  MIN_SAMPLE_RATE_HZ,
  MIN_TIME_RATIO,
  MIN_TRANSIENT_THRESHOLD,
  PhaseVocoder,
  PhaseVocoderConfig,
  PitchShifter,
  PitchShifterConfig,
  RingFloat64,
  SUBNORMAL_THRESHOLD,
  TimePitchConfig,
  TimePitchError,
  TimePitchMode,
  TimePitchProcessor,
  VarispeedResampler,
  WindowType,
  WorkBudget,
  WsolaConfig,
  WsolaTimeStretcher,
  beatSyncWarp,
  canonicalizeInputSample,
  canonicalizeOutputSample,
  chargeWorkBudget,
  checkedInterleavedLen,
  checkedOutputFrames,
  checkedOutputFramesU64,
  clampSampleMicro,
  flushDenormal,
  flushSubnormalAbs,
  irfftScalar,
  measurePeakFrequencyHz,
  rfftScalar,
  tempoRampWarp,
  validateChannels,
  validateFloat64Array,
  validateFrameSize,
  validateInputFrames,
  validatePitchMilli,
  validatePitchSemitones,
  validateSampleRate,
  validateSampleRateInt,
  validateSearchWindow,
  validateTimeRatio,
  validateTimeRatioMilli,
  validateTransientThreshold,
  varispeedRamp,
  varispeedResample,
} from "../src/index.js";

function sineWave(
  freqHz: number,
  sr: number,
  frames: number,
  amp: number = 0.5,
): Float64Array {
  const out = new Float64Array(frames);
  for (let i = 0; i < frames; i++) {
    out[i] = amp * Math.sin((2.0 * Math.PI * freqHz * i) / sr);
  }
  return out;
}

describe("AUD02 Unit Tests — Error, Warrant Ops, RingFloat64 & FFT", () => {
  it("exports all AUD02 bounded constants", () => {
    assert.equal(MIN_CHANNELS, 1);
    assert.equal(MAX_CHANNELS, 16);
    assert.equal(MIN_SAMPLE_RATE_HZ, 8_000.0);
    assert.equal(MAX_SAMPLE_RATE_HZ, 384_000.0);
    assert.equal(MIN_TIME_RATIO, 0.25);
    assert.equal(MAX_TIME_RATIO, 4.0);
    assert.equal(MIN_PITCH_SEMITONES, -24.0);
    assert.equal(MAX_PITCH_SEMITONES, 24.0);
    assert.equal(MIN_FRAME_SIZE, 64);
    assert.equal(MAX_FRAME_SIZE, 8_192);
    assert.equal(MAX_SEARCH_WINDOW, 1_024);
    assert.equal(MAX_BEAT_ANCHORS, 4_096);
    assert.equal(MAX_INPUT_FRAMES, 1_048_576);
    assert.equal(MAX_OUTPUT_FRAMES, 4_194_304);
    assert.equal(
      MAX_BUFFERED_INPUT_FRAMES,
      MAX_INPUT_FRAMES + MAX_FRAME_SIZE + MAX_SEARCH_WINDOW,
    );
    assert.equal(MAX_WORK_BUDGET, 268_435_456);
    assert.equal(MAX_SAMPLE_AMPLITUDE, 1.0e6);
    assert.equal(SUBNORMAL_THRESHOLD, 1.0e-30);
    assert.equal(COLA_NORM_FLOOR, 1.0e-3);
    assert.equal(MIN_TRANSIENT_THRESHOLD, 1.0);
    assert.equal(MAX_TRANSIENT_THRESHOLD, 20.0);
  });

  it("validates Warrant exact-domain and scalar operations", () => {
    assert.equal(validateSampleRate(48_000.0), 48_000.0);
    assert.equal(validateSampleRateInt(48_000), 48_000);
    assert.equal(validateChannels(2), 2);
    assert.equal(validateTimeRatio(1.5), 1.5);
    assert.equal(validateTimeRatioMilli(2_000), 2_000);
    assert.equal(validatePitchSemitones(-12.0), -12.0);
    assert.equal(validatePitchMilli(12_000), 12_000);
    assert.equal(validatePitchMilli(-24_000), -24_000);
    assert.equal(validateFrameSize(1_024), 1_024);
    assert.equal(validateSearchWindow(256), 256);
    assert.equal(validateTransientThreshold(2.5), 2.5);
    assert.equal(validateInputFrames(MAX_INPUT_FRAMES), MAX_INPUT_FRAMES);
    assert.equal(checkedOutputFramesU64(48_000, 2_000), 96_000);
    assert.equal(checkedOutputFrames(48_000, 2.0), 96_004);
    assert.equal(checkedInterleavedLen(1_000, 16), 16_000);
    assert.equal(chargeWorkBudget(1_000, 250), 750);
    assert.equal(clampSampleMicro(2_000_000), 1_000_000);
    assert.equal(clampSampleMicro(-2_000_000), -1_000_000);
    assert.equal(clampSampleMicro(42), 42);
    assert.equal(flushSubnormalAbs(5, 10), 0);
    assert.equal(flushSubnormalAbs(10, 10), 10);
    assert.equal(flushDenormal(-0.0), 0.0);
    assert.equal(Object.is(flushDenormal(-0.0), 0.0), true);
    assert.equal(canonicalizeInputSample(1.0e-31), 0.0);
    assert.equal(canonicalizeOutputSample(2.0e6), MAX_SAMPLE_AMPLITUDE);
    assert.equal(canonicalizeOutputSample(-2.0e6), -MAX_SAMPLE_AMPLITUDE);

    const f64 = validateFloat64Array(new Float64Array([0.5, -0.0, 1.0e-35]));
    assert.equal(f64.length, 3);
    assert.equal(f64[0], 0.5);
    assert.equal(Object.is(f64[1], 0.0), true);
    assert.equal(f64[2], 0.0);
  });

  it("RingFloat64 handles wrap-around, growth, copySlice, dropLeft, clone, and clear", () => {
    const ring = new RingFloat64(16);
    assert.equal(ring.isEmpty(), true);
    ring.extendFrom(new Float64Array([1, 2, 3, 4, 5, 6, 7, 8, 9, 10]));
    assert.equal(ring.length, 10);
    assert.equal(ring.popLeft(), 1);
    ring.dropLeft(4);
    assert.equal(ring.length, 5);
    assert.equal(ring.at(0), 6);

    // Force wrap-around and dynamic capacity doubling.
    ring.extendFrom([11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23]);
    ring.extendZeros(2);
    assert.equal(ring.length, 20);
    const dst = new Float64Array(6);
    ring.copySlice(2, 6, dst, 0);
    assert.deepEqual(Array.from(dst), [8, 9, 10, 11, 12, 13]);

    const cloned = ring.clone();
    assert.equal(cloned.length, ring.length);
    assert.equal(cloned.at(19), 0);
    ring.clear();
    assert.equal(ring.isEmpty(), true);
    assert.equal(cloned.length, 20);
  });

  it("WorkBudget tracks remaining units accurately", () => {
    const b = new WorkBudget(500);
    assert.equal(b.limit(), 500);
    assert.equal(b.remaining(), 500);
    b.charge(125);
    assert.equal(b.remaining(), 375);
    b.charge(0);
    assert.equal(b.remaining(), 375);
  });

  it("rfftScalar and irfftScalar roundtrip multi-tone signals accurately", () => {
    const n = 512;
    const sig = new Float64Array(n);
    for (let i = 0; i < n; i++) {
      sig[i] =
        0.5 * Math.cos((2.0 * Math.PI * 7 * i) / n) +
        0.3 * Math.sin((2.0 * Math.PI * 23 * i) / n) +
        0.1;
    }
    const budget = new WorkBudget();
    const spec = rfftScalar(sig, budget);
    assert.equal(spec instanceof Float64Array, true);
    assert.equal(spec.length, (n / 2 + 1) * 2);
    const rec = irfftScalar(spec, n, budget);
    assert.equal(rec instanceof Float64Array, true);
    assert.equal(rec.length, n);
    let maxErr = 0.0;
    for (let i = 0; i < n; i++) {
      maxErr = Math.max(maxErr, Math.abs(rec[i] - sig[i]));
    }
    assert.ok(maxErr < 1.0e-12, `roundtrip maxErr=${maxErr}`);
  });
});

describe("AUD02 Unit Tests — WSOLA Time-Stretcher", () => {
  it("stretches 2.0x and compresses 0.5x preserving 440 Hz pitch", () => {
    const sr = 48_000.0;
    const frames = 24_000;
    const input = sineWave(440.0, sr, frames, 0.5);

    const out2x = WsolaTimeStretcher.renderOffline(
      { sampleRateHz: sr, channels: 1, timeRatio: 2.0, frameSize: 1_024, searchWindow: 256 },
      input,
    );
    assert.equal(out2x instanceof Float64Array, true);
    assert.equal(out2x.length, 2 * frames);
    const f2x = measurePeakFrequencyHz(out2x.subarray(2048, out2x.length - 2048), sr, 4_096);
    assert.ok(Math.abs(f2x - 440.0) <= 5.0, `got ${f2x}`);

    const outHalf = WsolaTimeStretcher.renderOffline(
      new WsolaConfig({ sampleRateHz: sr, channels: 1, timeRatio: 0.5, frameSize: 1_024, searchWindow: 256 }),
      input,
    );
    assert.equal(outHalf.length, frames / 2);
    const fHalf = measurePeakFrequencyHz(outHalf.subarray(1024, outHalf.length - 1024), sr, 4_096);
    assert.ok(Math.abs(fHalf - 440.0) <= 5.0, `got ${fHalf}`);
  });

  it("streams 16 channels in chunks with setTimeRatio, flush, and reset", () => {
    const sr = 48_000.0;
    const ch = MAX_CHANNELS;
    const frames = 2_048;
    const interleaved = new Float64Array(frames * ch);
    for (let f = 0; f < frames; f++) {
      for (let c = 0; c < ch; c++) {
        interleaved[f * ch + c] = 0.25 * Math.sin((2.0 * Math.PI * (220.0 + 20.0 * c) * f) / sr);
      }
    }
    const proc = new WsolaTimeStretcher({
      sampleRateHz: sr,
      channels: ch,
      timeRatio: 1.5,
      frameSize: 512,
      searchWindow: 128,
    });
    assert.equal(proc.config().channels, ch);
    const chunks: Float64Array[] = [];
    const step = 500 * ch;
    for (let off = 0; off < interleaved.length; off += step) {
      chunks.push(proc.process(interleaved.subarray(off, Math.min(interleaved.length, off + step))));
    }
    assert.equal(proc.totalInFrames(), frames);
    const tail = proc.flush();
    assert.equal(proc.totalInFrames(), 0);
    assert.equal(proc.totalOutFrames(), 0);

    const totalSamples = chunks.reduce((acc, c) => acc + c.length, tail.length);
    assert.equal(totalSamples, Math.round(frames * 1.5) * ch);

    // Dynamic ratio update + reset.
    proc.process(interleaved.subarray(0, 600 * ch));
    proc.setTimeRatio(0.75);
    assert.equal(proc.config().timeRatio, 0.75);
    proc.reset();
    assert.equal(proc.totalInFrames(), 0);
    assert.equal(proc.flush().length, 0);
    assert.equal(proc.process([]).length, 0);
    assert.equal(WsolaTimeStretcher.renderOffline({}, []).length, 0);
    assert.equal(PhaseVocoder.renderOffline({}, []).length, 0);
  });
});

describe("AUD02 Unit Tests — Phase Vocoder & Pitch Shifter", () => {
  it("shifts +12 and -12 semitones at original length and stretches 2x", () => {
    const sr = 48_000.0;
    const frames = 24_000;
    const input440 = sineWave(440.0, sr, frames, 0.5);

    const up12 = PhaseVocoder.renderOffline(
      {
        sampleRateHz: sr,
        channels: 1,
        timeRatio: 1.0,
        pitchSemitones: 12.0,
        frameSize: 2_048,
        phaseLocking: true,
        transientReset: true,
      },
      input440,
    );
    assert.equal(up12 instanceof Float64Array, true);
    assert.equal(up12.length, frames);
    const fUp = measurePeakFrequencyHz(up12.subarray(4096, up12.length - 4096), sr, 4_096);
    assert.ok(Math.abs(fUp - 880.0) <= 8.0, `expected ~880 Hz, got ${fUp}`);

    const input880 = sineWave(880.0, sr, frames, 0.5);
    const down12 = PhaseVocoder.renderOffline(
      {
        sampleRateHz: sr,
        channels: 1,
        timeRatio: 1.0,
        pitchSemitones: -12.0,
        frameSize: 2_048,
        phaseLocking: false,
        window: WindowType.Hamming,
      },
      input880,
    );
    assert.equal(down12.length, frames);
    const fDown = measurePeakFrequencyHz(down12.subarray(4096, down12.length - 4096), sr, 4_096);
    assert.ok(Math.abs(fDown - 440.0) <= 8.0, `expected ~440 Hz, got ${fDown}`);

    const stretch2x = PhaseVocoder.renderOffline(
      new PhaseVocoderConfig({
        sampleRateHz: sr,
        channels: 1,
        timeRatio: 2.0,
        pitchSemitones: 0.0,
        frameSize: 2_048,
        window: WindowType.Blackman,
      }),
      input440,
    );
    assert.equal(stretch2x.length, 2 * frames);
    const fSt = measurePeakFrequencyHz(stretch2x.subarray(4096, stretch2x.length - 4096), sr, 4_096);
    assert.ok(Math.abs(fSt - 440.0) <= 5.0, `expected ~440 Hz, got ${fSt}`);
  });

  it("preserves transient burst energy and supports formant-preserving PitchShifter", () => {
    const sr = 48_000.0;
    const frames = 8_192;
    const impulse = new Float64Array(frames);
    for (let i = 4096; i < 4160; i++) {
      impulse[i] = 0.9 * Math.exp(-(i - 4096) / 16.0);
    }
    const pvOut = PhaseVocoder.renderOffline(
      {
        sampleRateHz: sr,
        channels: 1,
        timeRatio: 1.5,
        pitchSemitones: 0.0,
        frameSize: 512,
        phaseLocking: true,
        transientReset: true,
        transientThreshold: 2.0,
        window: WindowType.Rectangular,
      },
      impulse,
    );
    assert.equal(pvOut.length, 12_288);
    let peak = 0.0;
    for (let i = 0; i < pvOut.length; i++) {
      peak = Math.max(peak, Math.abs(pvOut[i]));
    }
    assert.ok(peak > 0.25, `transient smeared: peak=${peak}`);

    const harmonic = new Float64Array(8_192);
    for (let i = 0; i < harmonic.length; i++) {
      harmonic[i] =
        0.4 * Math.sin((2.0 * Math.PI * 220.0 * i) / sr) +
        0.3 * Math.sin((2.0 * Math.PI * 660.0 * i) / sr) +
        0.2 * Math.sin((2.0 * Math.PI * 1320.0 * i) / sr);
    }
    const shifter = new PitchShifter(
      new PitchShifterConfig({
        sampleRateHz: sr,
        channels: 1,
        pitchSemitones: 5.0,
        frameSize: 1_024,
        formantPreserving: true,
        cepstralOrder: 24,
      }),
    );
    const p1 = shifter.process(harmonic.subarray(0, 4_096));
    shifter.setPitchSemitones(7.0);
    const p2 = shifter.process(harmonic.subarray(4_096));
    const p3 = shifter.flush();
    assert.ok(p1.length + p2.length + p3.length > 0);
    shifter.reset();

    const offlineShift = PitchShifter.renderOffline(
      { sampleRateHz: sr, channels: 1, pitchSemitones: -4.0, frameSize: 512, formantPreserving: true },
      harmonic,
    );
    assert.equal(offlineShift.length, harmonic.length);
  });

  it("supports streaming PhaseVocoder setTimeRatio, setPitchSemitones, and reset", () => {
    const pv = new PhaseVocoder({
      sampleRateHz: 48_000.0,
      channels: 2,
      timeRatio: 1.0,
      pitchSemitones: 0.0,
      frameSize: 512,
    });
    const stereo = new Float64Array(2_048 * 2);
    for (let i = 0; i < 2_048; i++) {
      const s = 0.3 * Math.sin((2.0 * Math.PI * 440.0 * i) / 48_000.0);
      stereo[i * 2] = s;
      stereo[i * 2 + 1] = s;
    }
    pv.process(stereo.subarray(0, 1024 * 2));
    pv.setTimeRatio(1.5);
    pv.setPitchSemitones(3.0);
    assert.equal(pv.config().timeRatio, 1.5);
    assert.equal(pv.config().pitchSemitones, 3.0);
    assert.equal(pv.totalInFrames(), 1_024);
    pv.process(stereo.subarray(1024 * 2));
    const tail = pv.flush();
    assert.ok(tail.length > 0);
    pv.reset();
    assert.equal(pv.totalOutFrames(), 0);
    assert.equal(pv.flush().length, 0);
  });
});

describe("AUD02 Unit Tests — Varispeed, Tempo Ramp & Beat-Sync Warp", () => {
  it("varispeedResample and VarispeedResampler scale pitch & duration together", () => {
    const sr = 48_000.0;
    const input = sineWave(440.0, sr, 12_000, 0.5);
    const fast = varispeedResample(input, 1, 2.0, sr);
    assert.equal(fast instanceof Float64Array, true);
    assert.equal(fast.length, 6_000);
    const fFast = measurePeakFrequencyHz(fast.subarray(512, fast.length - 512), sr, 2_048);
    assert.ok(Math.abs(fFast - 880.0) <= 10.0, `got ${fFast}`);

    const resampler = new VarispeedResampler(sr, 1, 0.5);
    assert.equal(resampler.sampleRateHz(), sr);
    assert.equal(resampler.channels(), 1);
    assert.equal(resampler.speedRatio(), 0.5);
    const slow = resampler.process(input);
    assert.equal(slow.length, 24_000);
    resampler.setSpeedRatio(1.0);
    assert.equal(resampler.speedRatio(), 1.0);
    assert.equal(varispeedResample([], 1, 1.0).length, 0);
  });

  it("varispeedRamp, tempoRampWarp, and beatSyncWarp produce valid Float64Array audio", () => {
    const sr = 48_000.0;
    const input = sineWave(440.0, sr, 4_800, 0.4);
    const vr = varispeedRamp(input, 1, 0.5, 2.0, sr);
    assert.equal(vr instanceof Float64Array, true);
    assert.ok(vr.length > 2_400 && vr.length < 9_600);
    assert.equal(varispeedRamp([], 1, 1.0, 2.0).length, 0);

    const tr = tempoRampWarp(input, 1, 0.75, 1.5, { sampleRateHz: sr, frameSize: 512, searchWindow: 128 });
    assert.equal(tr instanceof Float64Array, true);
    assert.ok(tr.length > 3_600 && tr.length < 7_200);
    assert.equal(tempoRampWarp([], 1, 1.0, 1.5).length, 0);

    const anchors = [
      new BeatAnchor(0, 0),
      new BeatAnchor(2_400, 3_600),
      new BeatAnchor(4_800, 6_000),
    ];
    const bw = beatSyncWarp(input, 1, anchors, { sampleRateHz: sr, frameSize: 512, searchWindow: 128 });
    assert.equal(bw instanceof Float64Array, true);
    assert.equal(bw.length, 6_000);
    assert.equal(beatSyncWarp([], 1, anchors).length, 0);
  });
});

describe("AUD02 Unit Tests — Unified TimePitchProcessor & WAV Export", () => {
  it("dispatches Wsola and PhaseVocoder modes and exports canonical 16-bit WAV", () => {
    const sr = 48_000.0;
    const input = sineWave(440.0, sr, 4_800, 0.5);

    const proc = new TimePitchProcessor({
      mode: TimePitchMode.Wsola,
      sampleRateHz: sr,
      channels: 1,
      timeRatio: 1.25,
      frameSize: 512,
      searchWindow: 128,
    });
    assert.equal(proc.mode(), TimePitchMode.Wsola);
    const p1 = proc.process(input.subarray(0, 2_400));
    const p2 = proc.process(input.subarray(2_400));
    assert.ok(proc.totalOutFrames() >= 0);
    const p3 = proc.flush();
    assert.equal(p1.length + p2.length + p3.length, 6_000);
    proc.reset();
    assert.equal(proc.totalInFrames(), 0);

    const pvProc = new TimePitchProcessor({
      mode: TimePitchMode.PhaseVocoder,
      sampleRateHz: sr,
      channels: 1,
      timeRatio: 1.0,
      pitchSemitones: 5.0,
      frameSize: 1_024,
    });
    assert.equal(pvProc.mode(), TimePitchMode.PhaseVocoder);
    const pvChunk = pvProc.process(input);
    const pvTail = pvProc.flush();
    assert.equal(pvChunk.length + pvTail.length, 4_800);
    pvProc.reset();

    const pvOff = TimePitchProcessor.renderOffline(
      new TimePitchConfig({
        mode: TimePitchMode.PhaseVocoder,
        sampleRateHz: sr,
        channels: 1,
        timeRatio: 1.0,
        pitchSemitones: 12.0,
        frameSize: 1_024,
      }),
      input,
    );
    assert.equal(pvOff.length, 4_800);

    const clipInput = new Float64Array(input);
    clipInput[10] = 5.0;
    clipInput[11] = -5.0;
    const wav = TimePitchProcessor.renderOfflineWav(
      {
        mode: TimePitchMode.Wsola,
        sampleRateHz: sr,
        channels: 1,
        timeRatio: 1.25,
        frameSize: 512,
        searchWindow: 128,
      },
      clipInput,
    );
    assert.equal(wav instanceof Uint8Array, true);
    assert.equal(String.fromCharCode(wav[0], wav[1], wav[2], wav[3]), "RIFF");
    assert.equal(String.fromCharCode(wav[8], wav[9], wav[10], wav[11]), "WAVE");
    assert.equal(String.fromCharCode(wav[12], wav[13], wav[14], wav[15]), "fmt ");
    assert.equal(String.fromCharCode(wav[36], wav[37], wav[38], wav[39]), "data");
    const view = new DataView(wav.buffer, wav.byteOffset, wav.byteLength);
    assert.equal(view.getUint16(20, true), 1);
    assert.equal(view.getUint16(22, true), 1);
    assert.equal(view.getUint32(24, true), 48_000);
    assert.equal(view.getUint16(34, true), 16);
    assert.equal(view.getUint32(40, true), 6_000 * 2);
    assert.equal(wav.length, 44 + 6_000 * 2);
  });
});
