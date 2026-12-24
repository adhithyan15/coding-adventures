/**
 * Unified composable `RestorationChain` (`AUD03`).
 *
 * ## Literate Design Overview
 *
 * `RestorationChain` composes up to `MAX_CHAIN_STAGES = 16` restoration stages
 * across `1..=16` audio channels with:
 *
 * 1. **Shared `WorkBudget` Threading**: Every sample scan, buffer copy, FFT
 *    butterfly, biquad step, and interpolation step charges one shared
 *    `WorkBudget` directly (no rollback on budget exhaustion).
 * 2. **Transactional Staging & Atomic Writeback**: All input channels are
 *    validated upfront before copying; stages execute on cloned processor state
 *    and staged `Float64Array` buffers; all channels are written back atomically
 *    (with multi-channel rollback on error) *before* committing internal state.
 */

import { DcRemover, DcRemoverConfig, DcRemoverConfigOptions } from "./dc_remover.js";
import { DeClicker, DeClickerConfig, DeClickerConfigOptions } from "./declicker.js";
import { DeClipper, DeClipperConfig, DeClipperConfigOptions } from "./declipper.js";
import { DeEsser, DeEsserConfig, DeEsserConfigOptions } from "./deesser.js";
import { DeHummer, DeHummerConfig, DeHummerConfigOptions } from "./dehummer.js";
import { SpectralDenoiser } from "./denoiser.js";
import {
  MAX_CHAIN_STAGES,
  MAX_WORK_BUDGET,
  RestorationError,
  WorkBudget,
  safeFormatValue,
  validateChannels,
  validateMonoSamplesWithBudget,
  validateMutableAudioBlockWithBudget,
  validateSafeInt,
  validateSampleRate,
  writeBackInplace,
} from "./error.js";

const hasOwn = Object.prototype.hasOwnProperty;

/** One configured stage inside `RestorationChain`. */
export type RestorationStage =
  | { readonly kind: "DcRemove"; readonly processor: DcRemover }
  | { readonly kind: "DeHum"; readonly processor: DeHummer }
  | { readonly kind: "DeClick"; readonly processor: readonly DeClicker[] }
  | { readonly kind: "DeClip"; readonly processor: readonly DeClipper[] }
  | { readonly kind: "DeEss"; readonly processor: DeEsser }
  | { readonly kind: "Denoise"; readonly processor: readonly SpectralDenoiser[] };

/** Composable, transactional multi-channel audio restoration pipeline. */
export class RestorationChain {
  private readonly _sampleRateHz: number;
  private readonly _channels: number;
  private _stages: RestorationStage[] = [];

  constructor(sampleRateHz: number, channels: number) {
    this._sampleRateHz = validateSampleRate(sampleRateHz);
    this._channels = validateChannels(channels);
  }

  /** Configured sample rate in Hertz. */
  sampleRateHz(): number {
    return this._sampleRateHz;
  }

  /** Configured channel count. */
  channels(): number {
    return this._channels;
  }

  /** Number of configured stages (`0..=MAX_CHAIN_STAGES`). */
  stageCount(): number {
    return this._stages.length;
  }

  private checkStageCapacity(): void {
    if (this._stages.length >= MAX_CHAIN_STAGES) {
      throw RestorationError.limitExceeded(
        "MAX_CHAIN_STAGES",
        this._stages.length + 1,
        MAX_CHAIN_STAGES,
      );
    }
  }

  /** Append a `DcRemover` stage (atomic on error). */
  addDcRemover(config?: DcRemoverConfig | DcRemoverConfigOptions): void {
    this.checkStageCapacity();
    const proc = new DcRemover(this._channels, config);
    this._stages.push({ kind: "DcRemove", processor: proc });
  }

  /** Append a `DeHummer` stage (atomic on error). */
  addDeHummer(config?: DeHummerConfig | DeHummerConfigOptions): void {
    this.checkStageCapacity();
    const proc = new DeHummer(this._sampleRateHz, this._channels, config);
    this._stages.push({ kind: "DeHum", processor: proc });
  }

  /** Append a `DeClicker` stage replicated per channel (atomic on error). */
  addDeClicker(config?: DeClickerConfig | DeClickerConfigOptions): void {
    this.checkStageCapacity();
    const proc = new DeClicker(config);
    const perCh: DeClicker[] = [];
    for (let c = 0; c < this._channels; c++) {
      perCh.push(proc.clone());
    }
    this._stages.push({ kind: "DeClick", processor: perCh });
  }

  /** Append a `DeClipper` stage replicated per channel (atomic on error). */
  addDeClipper(config?: DeClipperConfig | DeClipperConfigOptions): void {
    this.checkStageCapacity();
    const proc = new DeClipper(config);
    const perCh: DeClipper[] = [];
    for (let c = 0; c < this._channels; c++) {
      perCh.push(proc.clone());
    }
    this._stages.push({ kind: "DeClip", processor: perCh });
  }

  /** Append a `DeEsser` stage (atomic on error). */
  addDeEsser(config?: DeEsserConfig | DeEsserConfigOptions): void {
    this.checkStageCapacity();
    const proc = new DeEsser(this._sampleRateHz, this._channels, config);
    this._stages.push({ kind: "DeEss", processor: proc });
  }

  /** Append a pre-profiled `SpectralDenoiser` stage (atomic on error). */
  addSpectralDenoiser(denoiser: SpectralDenoiser): void {
    this.checkStageCapacity();
    if (!(denoiser instanceof SpectralDenoiser)) {
      throw RestorationError.invalidParameter(
        "denoiser",
        "must be a SpectralDenoiser",
      );
    }
    if (!denoiser.hasNoiseProfile()) {
      throw RestorationError.missingNoiseProfile();
    }
    if (Math.abs(denoiser.config().sampleRateHz - this._sampleRateHz) > 1.0e-6) {
      throw RestorationError.shapeMismatch(
        `denoiser sample rate ${denoiser.config().sampleRateHz} Hz does not match chain ${this._sampleRateHz} Hz`,
      );
    }
    const perCh: SpectralDenoiser[] = [];
    for (let c = 0; c < this._channels; c++) {
      const copy = denoiser.clone();
      copy.resetTemporalState();
      perCh.push(copy);
    }
    this._stages.push({ kind: "Denoise", processor: perCh });
  }

  /** Reset temporal/filter state across all stages (retaining noise profiles). */
  reset(): void {
    for (let i = 0; i < this._stages.length; i++) {
      const st = this._stages[i];
      switch (st.kind) {
        case "DcRemove":
        case "DeHum":
        case "DeEss":
          st.processor.reset();
          break;
        case "Denoise":
          for (let c = 0; c < st.processor.length; c++) {
            st.processor[c].resetTemporalState();
          }
          break;
        case "DeClick":
        case "DeClip":
          break;
      }
    }
  }

  private cloneStages(): RestorationStage[] {
    const cloned: RestorationStage[] = [];
    for (let i = 0; i < this._stages.length; i++) {
      const st = this._stages[i];
      switch (st.kind) {
        case "DcRemove":
          cloned.push({ kind: "DcRemove", processor: st.processor.clone() });
          break;
        case "DeHum":
          cloned.push({ kind: "DeHum", processor: st.processor.clone() });
          break;
        case "DeClick":
          cloned.push({
            kind: "DeClick",
            processor: st.processor.map((p) => p.clone()),
          });
          break;
        case "DeClip":
          cloned.push({
            kind: "DeClip",
            processor: st.processor.map((p) => p.clone()),
          });
          break;
        case "DeEss":
          cloned.push({ kind: "DeEss", processor: st.processor.clone() });
          break;
        case "Denoise":
          cloned.push({
            kind: "Denoise",
            processor: st.processor.map((p) => p.clone()),
          });
          break;
      }
    }
    return cloned;
  }

  /**
   * Process a multi-channel block returning newly allocated `Float64Array`
   * buffers (validating all inputs upfront before allocating).
   */
  process(
    channels: readonly (Float64Array | readonly number[])[],
  ): Float64Array[] {
    if (
      !Array.isArray(channels) ||
      Object.getPrototypeOf(channels) !== Array.prototype
    ) {
      throw RestorationError.shapeMismatch(
        `channels must be an Array, got ${safeFormatValue(channels)}`,
      );
    }
    if (channels.length !== this._channels) {
      throw RestorationError.shapeMismatch(
        `expected ${this._channels} channels, got ${channels.length}`,
      );
    }
    const budget = new WorkBudget();
    const staged: Float64Array[] = [];
    let expectedFrames: number | null = null;
    for (let idx = 0; idx < this._channels; idx++) {
      if (!hasOwn.call(channels, idx)) {
        throw RestorationError.shapeMismatch(`channels[${idx}] is missing`);
      }
      const clean = validateMonoSamplesWithBudget(
        channels[idx],
        `channels[${idx}]`,
        budget,
      );
      if (expectedFrames === null) {
        expectedFrames = clean.length;
      } else if (clean.length !== expectedFrames) {
        throw RestorationError.shapeMismatch(
          `channel ${idx} length ${clean.length} != channel 0 length ${expectedFrames}`,
        );
      }
      staged.push(clean);
    }
    this.processBlockWithBudget(staged, budget);
    return staged;
  }

  /** Process a multi-channel `Float64Array[]` block in-place atomically under default budget. */
  processBlock(channels: readonly Float64Array[]): void {
    this.processBlockWithBudget(channels, MAX_WORK_BUDGET);
  }

  /**
   * Process a multi-channel `Float64Array[]` block in-place under an explicit
   * shared `WorkBudget` (or integer budget limit), writing back atomically with
   * rollback before committing internal stage state.
   */
  processBlockWithBudget(
    channels: readonly Float64Array[],
    budgetOrLimit: WorkBudget | number,
  ): void {
    let budget: WorkBudget;
    if (budgetOrLimit instanceof WorkBudget) {
      budget = budgetOrLimit;
    } else if (typeof budgetOrLimit === "number") {
      const lim = validateSafeInt("budget_limit", budgetOrLimit);
      budget = new WorkBudget(lim);
    } else {
      throw RestorationError.invalidParameter(
        "budget",
        "must be a WorkBudget or safe integer limit",
      );
    }
    const frames = validateMutableAudioBlockWithBudget(
      this._channels,
      channels,
      budget,
    );
    budget.charge(this._channels * frames);

    const stagedStages = this.cloneStages();
    const stagedBufs: Float64Array[] = [];
    for (let c = 0; c < this._channels; c++) {
      stagedBufs.push(new Float64Array(channels[c]));
    }

    for (let s = 0; s < stagedStages.length; s++) {
      const st = stagedStages[s];
      for (let chIdx = 0; chIdx < this._channels; chIdx++) {
        budget.charge(1);
        const buf = stagedBufs[chIdx];
        switch (st.kind) {
          case "DcRemove":
          case "DeHum":
          case "DeEss":
            st.processor.processChannelWithBudget(chIdx, buf, budget);
            break;
          case "DeClick":
          case "DeClip":
          case "Denoise":
            st.processor[chIdx].processWithBudget(buf, budget);
            break;
        }
      }
    }

    const backups = channels.map((ch) => new Float64Array(ch));
    let writtenCh = 0;
    try {
      for (let chIdx = 0; chIdx < this._channels; chIdx++) {
        writeBackInplace(channels[chIdx], stagedBufs[chIdx]);
        writtenCh = chIdx + 1;
      }
    } catch (err) {
      for (let c = 0; c < writtenCh; c++) {
        const dst = channels[c];
        const bak = backups[c];
        for (let i = 0; i < bak.length; i++) {
          dst[i] = bak[i];
        }
      }
      throw err;
    }

    this._stages = stagedStages;
  }
}
