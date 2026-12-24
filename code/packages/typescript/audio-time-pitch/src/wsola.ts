/**
 * @module wsola
 *
 * WSOLA (Waveform-Similarity Overlap-Add) time-stretcher (`AUD02`).
 *
 * Per-channel, deterministic, iterative (**CWE-674** safe), streaming-safe
 * WSOLA supporting `1..=MAX_CHANNELS` (`16`) interleaved channels, `timeRatio`
 * in `[0.25, 4.0]`, bounded similarity search window (`<= MAX_SEARCH_WINDOW`),
 * periodic Hann COLA analysis/synthesis, flat candidate window slicing prior
 * to the NCC inner loop, `RingFloat64` queues, shared per-call `WorkBudget`,
 * and atomic rollback on error.
 */

import {
  MAX_BUFFERED_INPUT_FRAMES,
  MAX_OUTPUT_FRAMES,
  MAX_TIME_RATIO,
  RingFloat64,
  TimePitchError,
  WorkBudget,
  assertAudioSequence,
  assertPlainRecord,
  assertWorkBudget,
  canonicalizeOutputSample,
  checkedOutputFrames,
  checkedProjectedOutputFrames,
  deinterleaveAndValidate,
  interleaveCanonicalOutput,
  readOwnProp,
  validateChannels,
  validateFrameSize,
  validateSampleRate,
  validateSearchWindow,
  validateTimeRatio,
} from "./error.js";

/** Partial configuration fields accepted by `WsolaConfig`. */
export interface WsolaConfigInit {
  sampleRateHz?: number;
  channels?: number;
  timeRatio?: number;
  frameSize?: number;
  searchWindow?: number;
}

const validWsolaConfigs = new WeakSet<WsolaConfig>();

/** Validated immutable configuration for `WsolaTimeStretcher`. */
export class WsolaConfig {
  readonly sampleRateHz: number;
  readonly channels: number;
  readonly timeRatio: number;
  readonly frameSize: number;
  readonly searchWindow: number;

  constructor(init: WsolaConfigInit = {}) {
    const rec = assertPlainRecord(
      init,
      "config",
      "must be a WsolaConfig",
      (v) => validWsolaConfigs.has(v as WsolaConfig),
    );
    const rawSr = readOwnProp(rec, "sampleRateHz");
    const rawCh = readOwnProp(rec, "channels");
    const rawTr = readOwnProp(rec, "timeRatio");
    const rawFs = readOwnProp(rec, "frameSize");
    const rawSw = readOwnProp(rec, "searchWindow");
    this.sampleRateHz = validateSampleRate(
      rawSr === undefined ? 48_000.0 : rawSr,
    );
    this.channels = validateChannels(rawCh === undefined ? 1 : rawCh);
    this.timeRatio = validateTimeRatio(rawTr === undefined ? 1.0 : rawTr);
    this.frameSize = validateFrameSize(rawFs === undefined ? 1_024 : rawFs);
    this.searchWindow = validateSearchWindow(rawSw === undefined ? 256 : rawSw);
    Object.freeze(this);
    validWsolaConfigs.add(this);
  }

  /** Validate all configuration bounds upfront (**CWE-20 / CWE-369 / CWE-400**). */
  validate(): WsolaConfig {
    return new WsolaConfig(this);
  }
}

function normalizeWsolaConfig(config: unknown): WsolaConfig {
  if (validWsolaConfigs.has(config as WsolaConfig)) {
    return config as WsolaConfig;
  }
  return new WsolaConfig(config as WsolaConfigInit);
}

class WsolaChannelState {
  inBuf: RingFloat64;
  inBase: number;
  nextAPos: number;
  olaBuf: Float64Array;
  olaNorm: Float64Array;
  refOverlap: Float64Array;
  initialized: boolean;

  constructor(frameSize: number) {
    const hs = frameSize >> 1;
    this.inBuf = new RingFloat64(Math.max(1024, frameSize * 2));
    this.inBase = 0;
    this.nextAPos = 0.0;
    this.olaBuf = new Float64Array(frameSize);
    this.olaNorm = new Float64Array(frameSize);
    this.refOverlap = new Float64Array(hs);
    this.initialized = false;
  }

  clone(frameSize: number, budget: WorkBudget): WsolaChannelState {
    budget.charge(this.inBuf.length + frameSize * 2);
    const st = new WsolaChannelState(frameSize);
    st.inBuf = this.inBuf.clone();
    st.inBase = this.inBase;
    st.nextAPos = this.nextAPos;
    st.olaBuf.set(this.olaBuf);
    st.olaNorm.set(this.olaNorm);
    st.refOverlap.set(this.refOverlap);
    st.initialized = this.initialized;
    return st;
  }

  reset(): void {
    this.inBuf.clear();
    this.inBase = 0;
    this.nextAPos = 0.0;
    this.olaBuf.fill(0.0);
    this.olaNorm.fill(0.0);
    this.refOverlap.fill(0.0);
    this.initialized = false;
  }
}

/** Build a periodic Hann window (`w[n] + w[n + N/2] == 1.0` for even `N`). */
function buildPeriodicHann(frameSize: number): Float64Array {
  const win = new Float64Array(frameSize);
  const nf = frameSize;
  for (let n = 0; n < frameSize; n++) {
    win[n] = 0.5 * (1.0 - Math.cos((2.0 * Math.PI * n) / nf));
  }
  return win;
}

function trimConsumedInput(
  state: WsolaChannelState,
  searchWindow: number,
  budget: WorkBudget,
): void {
  const aNext = Math.max(0, Math.round(state.nextAPos));
  const keepFrom = Math.max(0, aNext - searchWindow);
  if (keepFrom > state.inBase) {
    const dropCount = Math.min(keepFrom - state.inBase, state.inBuf.length);
    if (dropCount > 0) {
      budget.charge(dropCount);
      state.inBuf.dropLeft(dropCount);
      state.inBase += dropCount;
    }
  }
}

function runWsolaChannelHops(
  state: WsolaChannelState,
  window: Float64Array,
  frameSize: number,
  searchWindow: number,
  timeRatio: number,
  allowEdgeSearch: boolean,
  budget: WorkBudget,
): Float64Array {
  const hs = frameSize >> 1;
  const haF = hs / timeRatio;
  const emitted: number[] = [];

  while (true) {
    budget.charge(1);
    const aNomGlobal = Math.max(0, Math.round(state.nextAPos));
    if (aNomGlobal < state.inBase) {
      break;
    }
    const aNomLocal = aNomGlobal - state.inBase;
    const requiredEnd = allowEdgeSearch
      ? aNomLocal + frameSize
      : aNomLocal + searchWindow + frameSize;
    if (state.inBuf.length < requiredEnd) {
      break;
    }

    if (!state.initialized) {
      budget.charge(hs * 2);
      for (let i = 0; i < hs; i++) {
        emitted.push(canonicalizeOutputSample(state.inBuf.at(i)));
      }
      for (let i = 0; i < hs; i++) {
        const idx = hs + i;
        const sample = state.inBuf.at(idx);
        state.olaBuf[i] = sample * window[idx];
        state.olaNorm[i] = window[idx];
        state.refOverlap[i] = sample;
      }
      for (let i = hs; i < frameSize; i++) {
        state.olaBuf[i] = 0.0;
        state.olaNorm[i] = 0.0;
      }
      state.initialized = true;
      state.nextAPos += haF;
      trimConsumedInput(state, searchWindow, budget);
      continue;
    }

    const maxValidStart = state.inBuf.length - frameSize;
    const minCand = Math.max(0, aNomLocal - searchWindow);
    const maxCand = Math.min(aNomLocal + searchWindow, maxValidStart);
    if (minCand > maxCand) {
      break;
    }

    budget.charge(hs);
    const ref = state.refOverlap;
    let eRef = 0.0;
    for (let i = 0; i < hs; i++) {
      const r = ref[i];
      eRef += r * r;
    }

    let bestCand = Math.max(minCand, Math.min(maxCand, aNomLocal));
    let bestScore = Number.NEGATIVE_INFINITY;
    let bestDist = Number.MAX_SAFE_INTEGER;

    // Materialize the bounded candidate window into a flat Float64Array once per hop
    // before the inner NCC loop, charging budget upfront prior to allocation.
    const winEnd = Math.min(state.inBuf.length, maxCand + frameSize);
    const winLen = Math.max(0, winEnd - minCand);
    budget.charge(winLen);
    const winFlat = new Float64Array(winLen);
    state.inBuf.copySlice(minCand, winLen, winFlat, 0);

    for (let cand = minCand; cand <= maxCand; cand++) {
      budget.charge(1 + hs);
      const baseOff = cand - minCand;
      let num = 0.0;
      let eCand = 0.0;
      for (let k = 0; k < hs; k++) {
        const cVal = winFlat[baseOff + k];
        const rVal = ref[k];
        num += cVal * rVal;
        eCand += cVal * cVal;
      }
      let score: number;
      if (eRef <= 1.0e-24 && eCand <= 1.0e-24) {
        score = 1.0;
      } else {
        const denom = Math.sqrt(eCand * eRef);
        if (denom <= 1.0e-24 || !Number.isFinite(denom)) {
          score = 0.0;
        } else {
          score = num / denom;
        }
      }
      const dist = Math.abs(cand - aNomLocal);
      if (
        score > bestScore + 1.0e-12 ||
        (Math.abs(score - bestScore) <= 1.0e-12 && dist < bestDist)
      ) {
        bestScore = score;
        bestCand = cand;
        bestDist = dist;
      }
    }

    const candOff = bestCand - minCand;
    budget.charge(frameSize);
    for (let i = 0; i < frameSize; i++) {
      const wVal = winFlat[candOff + i];
      state.olaBuf[i] += wVal * window[i];
      state.olaNorm[i] += window[i];
    }

    budget.charge(hs);
    for (let i = 0; i < hs; i++) {
      const norm = state.olaNorm[i];
      const sample = norm > 1.0e-12 ? state.olaBuf[i] / norm : state.olaBuf[i];
      emitted.push(canonicalizeOutputSample(sample));
    }

    budget.charge(hs);
    for (let i = 0; i < hs; i++) {
      state.olaBuf[i] = state.olaBuf[hs + i];
      state.olaNorm[i] = state.olaNorm[hs + i];
      state.olaBuf[hs + i] = 0.0;
      state.olaNorm[hs + i] = 0.0;
    }

    const natOff = candOff + hs;
    budget.charge(hs);
    for (let i = 0; i < hs; i++) {
      state.refOverlap[i] = natOff + i < winLen ? winFlat[natOff + i] : 0.0;
    }

    state.nextAPos += haF;
    trimConsumedInput(state, searchWindow, budget);
  }

  return Float64Array.from(emitted);
}

/**
 * Streaming-safe, per-channel WSOLA time-stretcher (`AUD02`).
 */
export class WsolaTimeStretcher {
  private _config: WsolaConfig;
  private readonly _window: Float64Array;
  private _channelsState: WsolaChannelState[];
  private _totalInFrames: number;
  private _totalOutFrames: number;
  private _targetOutFramesF: number;

  constructor(config: WsolaConfig | WsolaConfigInit = {}) {
    const validated = normalizeWsolaConfig(config);
    this._config = validated;
    this._window = buildPeriodicHann(validated.frameSize);
    this._channelsState = Array.from(
      { length: validated.channels },
      () => new WsolaChannelState(validated.frameSize),
    );
    this._totalInFrames = 0;
    this._totalOutFrames = 0;
    this._targetOutFramesF = 0.0;
  }

  /** Return active validated configuration. */
  config(): WsolaConfig {
    return this._config;
  }

  /** Total input frames accepted since construction / `reset`. */
  totalInFrames(): number {
    return this._totalInFrames;
  }

  /** Total output frames emitted since construction / `reset`. */
  totalOutFrames(): number {
    return this._totalOutFrames;
  }

  /** Atomically update `timeRatio` and re-price buffered input. */
  setTimeRatio(ratio: number): void {
    const r = validateTimeRatio(ratio);
    const unconsumedIn = this._totalInFrames - this._channelsState[0].nextAPos;
    this._targetOutFramesF = this._totalOutFrames + unconsumedIn * r;
    this._config = new WsolaConfig({
      sampleRateHz: this._config.sampleRateHz,
      channels: this._config.channels,
      timeRatio: r,
      frameSize: this._config.frameSize,
      searchWindow: this._config.searchWindow,
    });
  }

  /** Reset all streaming buffers and cursors. */
  reset(): void {
    for (let i = 0; i < this._channelsState.length; i++) {
      this._channelsState[i].reset();
    }
    this._totalInFrames = 0;
    this._totalOutFrames = 0;
    this._targetOutFramesF = 0.0;
  }

  /** Process interleaved samples; state remains bit-for-bit unchanged on error. */
  process(inputSamples: Float64Array | readonly number[]): Float64Array {
    return this.processWithBudget(inputSamples, new WorkBudget());
  }

  /**
   * Internal `process` sharing an existing `WorkBudget` (used by `warp.ts`
   * so multi-block / multi-anchor calls cannot bypass `MAX_WORK_BUDGET`).
   */
  processWithBudget(
    inputSamples: Float64Array | readonly number[],
    budget: WorkBudget,
  ): Float64Array {
    assertWorkBudget(budget);
    const chCount = this._config.channels;
    const seq = assertAudioSequence(inputSamples, chCount);
    const inputFrames = seq.length / chCount;
    checkedOutputFrames(inputFrames, this._config.timeRatio);
    if (inputFrames === 0) {
      return new Float64Array(0);
    }

    const bufferedBefore = this._channelsState[0].inBuf.length;
    const projectedBuf = bufferedBefore + inputFrames;
    if (projectedBuf > MAX_BUFFERED_INPUT_FRAMES) {
      throw TimePitchError.limitExceeded(
        "MAX_BUFFERED_INPUT_FRAMES",
        projectedBuf,
        MAX_BUFFERED_INPUT_FRAMES,
      );
    }
    checkedProjectedOutputFrames(
      projectedBuf,
      this._config.timeRatio,
      MAX_TIME_RATIO,
    );

    const planar = deinterleaveAndValidate(seq, chCount, budget);
    const nextStates = this._channelsState.map((st) =>
      st.clone(this._config.frameSize, budget),
    );

    const chOutputs: Float64Array[] = [];
    for (let c = 0; c < nextStates.length; c++) {
      budget.charge(1);
      const st = nextStates[c];
      st.inBuf.extendFrom(planar[c]);
      const emitted = runWsolaChannelHops(
        st,
        this._window,
        this._config.frameSize,
        this._config.searchWindow,
        this._config.timeRatio,
        false,
        budget,
      );
      chOutputs.push(emitted);
    }

    const outFrames = chOutputs.length > 0 ? chOutputs[0].length : 0;
    for (let c = 0; c < chOutputs.length; c++) {
      if (chOutputs[c].length !== outFrames) {
        throw TimePitchError.shapeMismatch(
          "channel output frame mismatch in WSOLA",
        );
      }
    }

    const out = interleaveCanonicalOutput(chOutputs, outFrames, chCount, budget);
    this._channelsState = nextStates;
    this._totalInFrames += inputFrames;
    this._targetOutFramesF += inputFrames * this._config.timeRatio;
    this._totalOutFrames += outFrames;
    return out;
  }

  /** Flush remaining buffered audio at end of stream; atomic on error. */
  flush(): Float64Array {
    return this.flushWithBudget(new WorkBudget());
  }

  /** Internal `flush` sharing an existing `WorkBudget`. */
  flushWithBudget(budget: WorkBudget): Float64Array {
    assertWorkBudget(budget);
    if (
      this._totalInFrames === 0 &&
      this._channelsState[0].inBuf.length === 0
    ) {
      return new Float64Array(0);
    }

    const targetTotal = Math.max(0, Math.round(this._targetOutFramesF));
    const remainingFrames = Math.max(0, targetTotal - this._totalOutFrames);
    if (remainingFrames > MAX_OUTPUT_FRAMES) {
      throw TimePitchError.limitExceeded(
        "MAX_OUTPUT_FRAMES",
        remainingFrames,
        MAX_OUTPUT_FRAMES,
      );
    }

    const chCount = this._config.channels;
    const frameSize = this._config.frameSize;
    const hs = frameSize >> 1;
    const searchWindow = this._config.searchWindow;
    const nextStates = this._channelsState.map((st) =>
      st.clone(frameSize, budget),
    );
    const chOutputs: Float64Array[] = [];

    for (let c = 0; c < nextStates.length; c++) {
      budget.charge(1);
      const st = nextStates[c];
      const outArr = new Float64Array(remainingFrames);
      let written = 0;

      const initial = runWsolaChannelHops(
        st,
        this._window,
        frameSize,
        searchWindow,
        this._config.timeRatio,
        true,
        budget,
      );
      const initTake = Math.min(initial.length, remainingFrames);
      outArr.set(initial.subarray(0, initTake), 0);
      written += initTake;

      while (written < remainingFrames) {
        budget.charge(1);
        const aNomGlobal = Math.max(0, Math.round(st.nextAPos));
        const aNomLocal = Math.max(0, aNomGlobal - st.inBase);
        const needed = aNomLocal + searchWindow + frameSize;
        if (st.inBuf.length < needed) {
          const pad = needed - st.inBuf.length;
          budget.charge(pad);
          st.inBuf.extendZeros(pad);
        }
        const hopOut = runWsolaChannelHops(
          st,
          this._window,
          frameSize,
          searchWindow,
          this._config.timeRatio,
          true,
          budget,
        );
        if (hopOut.length === 0) {
          const need = remainingFrames - written;
          const take = Math.min(need, hs);
          for (let i = 0; i < take; i++) {
            budget.charge(1);
            const sample =
              st.olaNorm[i] > 1.0e-12
                ? st.olaBuf[i] / st.olaNorm[i]
                : st.olaBuf[i];
            outArr[written++] = canonicalizeOutputSample(sample);
          }
          break;
        }
        const take = Math.min(hopOut.length, remainingFrames - written);
        outArr.set(hopOut.subarray(0, take), written);
        written += take;
      }

      chOutputs.push(outArr);
    }

    const out = interleaveCanonicalOutput(
      chOutputs,
      remainingFrames,
      chCount,
      budget,
    );
    for (let c = 0; c < nextStates.length; c++) {
      nextStates[c].reset();
    }
    this._channelsState = nextStates;
    this._totalInFrames = 0;
    this._totalOutFrames = 0;
    this._targetOutFramesF = 0.0;
    return out;
  }

  /** Single-shot offline WSOLA rendering with upfront bounds checking. */
  static renderOffline(
    config: WsolaConfig | WsolaConfigInit,
    inputSamples: Float64Array | readonly number[],
  ): Float64Array {
    const validated = normalizeWsolaConfig(config);
    const chCount = validated.channels;
    const seq = assertAudioSequence(inputSamples, chCount);
    const inputFrames = seq.length / chCount;
    checkedOutputFrames(inputFrames, validated.timeRatio);
    if (inputFrames === 0) {
      return new Float64Array(0);
    }
    const proc = new WsolaTimeStretcher(validated);
    const budget = new WorkBudget();
    const head = proc.processWithBudget(seq, budget);
    const tail = proc.flushWithBudget(budget);
    const out = new Float64Array(head.length + tail.length);
    out.set(head, 0);
    out.set(tail, head.length);
    return out;
  }
}
