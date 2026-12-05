/**
 * Sitar physical/waveguide synthesizer (`IND02`).
 *
 * - **Main *baj* melody string**: Plucked waveguide with *jawari* curved-bridge
 *   nonlinearity and continuous *meend* string-pulling pitch bend up to `+700` cents.
 * - ***Chikari* rhythmic drone strings**: 2–3 high-pitched rhythmic drone strings.
 * - **Sympathetic *taraf* bank**: 11–13 (up to `MAX_TARAF_STRINGS = 16`)
 *   sympathetic strings coupled passively to the main bridge via admittance `|k| < 1.0`.
 * - ***Tumba* / *tabli* body**: Parallel coupled-form modal body resonator.
 */

import {
  clampStringFreqHz,
  flushDenormalUnchecked,
  readOwn,
  renderStagedInto,
  validateConfigObject,
  validateInputBlockAgainstOutput,
  validateMutableOutputBlock,
  validateNumberArray,
  validateSafeNonNegInt,
  validateSeed,
} from "./_internal.js";
import {
  InvalidInputError,
  OutOfRangeError,
  safeFormatValue,
  validateFreqHz,
  validateFrequency,
  validateMeendCents,
  validateRange,
  validateSampleRate,
  validateStringCount,
  validateTarafCount,
  validateUnitInterval,
} from "./error.js";
import { ModalBodyResonator } from "./instruments.js";
import {
  type JawariConfig,
  sitarJawariConfig,
  validateJawariConfig,
} from "./jawari.js";
import {
  TarafBank,
  type TarafConfig,
  sitarBhairav13TarafConfig,
  sitarYaman11TarafConfig,
} from "./taraf.js";
import { PluckedString } from "./waveguide.js";

/** Configuration for `SitarSynth`. */
export interface SitarConfig {
  /** Tonic *Sa* frequency in Hz. */
  saHz: number;
  /** Initial main *baj* string frequency in Hz. */
  bajFreqHz: number;
  /** Rhythmic *chikari* drone string frequencies in Hz. */
  chikariFreqsHz: number[];
  /** Sympathetic *taraf* string configuration (`11..=13` typical, max `16`). */
  taraf: TarafConfig;
  /** Curved *jawari* bridge configuration. */
  jawari: JawariConfig;
  /** *Tumba* / *tabli* modal body wet mix in `[0.0, 1.0]`. */
  bodyResonance: number;
  /** Deterministic PRNG seed (`bigint` or non-negative safe integer). */
  seed: bigint | number;
}

/** Return default 11-*taraf* Raga Yaman Sitar preset tuned to `saHz`. */
export function yaman11SitarConfig(saHz: number): SitarConfig {
  const sa = validateFreqHz("sa_hz", saHz);
  return {
    saHz: sa,
    bajFreqHz: sa,
    chikariFreqsHz: [
      clampStringFreqHz(sa * 2.0),
      clampStringFreqHz(sa * 3.0),
      clampStringFreqHz(sa * 4.0),
    ],
    taraf: sitarYaman11TarafConfig(sa),
    jawari: sitarJawariConfig(),
    bodyResonance: 0.34,
    seed: 0x517a_0011n,
  };
}

/** Return default 13-*taraf* Raga Bhairav Sitar preset tuned to `saHz`. */
export function bhairav13SitarConfig(saHz: number): SitarConfig {
  const sa = validateFreqHz("sa_hz", saHz);
  return {
    saHz: sa,
    bajFreqHz: sa,
    chikariFreqsHz: [clampStringFreqHz(sa * 2.0), clampStringFreqHz(sa * 3.0)],
    taraf: sitarBhairav13TarafConfig(sa),
    jawari: sitarJawariConfig(),
    bodyResonance: 0.34,
    seed: 0x517a_0013n,
  };
}

/**
 * Sitar waveguide synthesizer with continuous *meend*, *chikari* drones, and
 * passively coupled *taraf* sympathetic string bank.
 */
export class SitarSynth {
  readonly #sampleRateHz: number;
  #baj: PluckedString;
  #chikari: PluckedString[];
  #taraf: TarafBank;
  #body: ModalBodyResonator;

  /** Construct a validated `SitarSynth`. */
  constructor(sampleRateHz: number, config: SitarConfig) {
    const sr = validateSampleRate(sampleRateHz);
    const cfg = validateConfigObject("SitarConfig", config);
    validateFrequency("sa_hz", readOwn(cfg, "saHz"), sr);
    const chikariFreqsHz = validateNumberArray("chikari_freq_hz", readOwn(cfg, "chikariFreqsHz"));
    const rawTaraf = validateConfigObject("TarafConfig", readOwn(cfg, "taraf"));
    const rawTarafFreqs = readOwn(rawTaraf, "frequenciesHz");
    if (!Array.isArray(rawTarafFreqs)) {
      throw new InvalidInputError(
        `taraf.frequenciesHz must be an array; got ${safeFormatValue(rawTarafFreqs)}`,
      );
    }
    validateTarafCount(rawTarafFreqs.length);
    const total = 1 + chikariFreqsHz.length + rawTarafFreqs.length;
    validateStringCount("sitar_total_strings", total);

    const jawari = validateJawariConfig(readOwn(cfg, "jawari"));
    const bodyRes = validateUnitInterval("body_resonance", readOwn(cfg, "bodyResonance"));
    const seedU64 = validateSeed(readOwn(cfg, "seed"));

    const baj = new PluckedString(
      sr,
      {
        freqHz: readOwn(cfg, "bajFreqHz") as number,
        decay: 0.9968,
        damping: 0.20,
        pluckPos: 0.14,
        bendSmoothingSeconds: 0.010,
        jawari,
      },
      seedU64,
    );

    const chikari: PluckedString[] = [];
    for (let i = 0; i < chikariFreqsHz.length; i++) {
      const cSeed = seedU64 ^ BigInt.asUintN(64, (BigInt(i) + 1n) * 0x9e37_79b9n);
      chikari.push(
        new PluckedString(
          sr,
          {
            freqHz: chikariFreqsHz[i],
            decay: 0.9942,
            damping: 0.22,
            pluckPos: 0.15,
            bendSmoothingSeconds: 0.0,
            jawari,
          },
          cSeed,
        ),
      );
    }

    const taraf = new TarafBank(sr, rawTaraf as TarafConfig, seedU64 ^ 0x517a_ffffn);
    const body = ModalBodyResonator.sitarTumba(sr, bodyRes);

    this.#sampleRateHz = sr;
    this.#baj = baj;
    this.#chikari = chikari;
    this.#taraf = taraf;
    this.#body = body;
  }

  /** Configured sample rate in Hz. */
  get sampleRateHz(): number {
    return this.#sampleRateHz;
  }

  /** Current instantaneous effective frequency of the *baj* string in Hz. */
  get bajEffectiveFreqHz(): number {
    return this.#baj.effectiveFreqHz();
  }

  /** Current delay length of the *baj* string in fractional samples. */
  get bajDelaySamples(): number {
    return this.#baj.currentDelaySamples();
  }

  /** Cloned snapshot of the *taraf* sympathetic string bank. */
  get taraf(): TarafBank {
    return this.#taraf.clone();
  }

  /** Number of *taraf* sympathetic strings. */
  get tarafLength(): number {
    return this.#taraf.length;
  }

  /** Total string count (`1 baj + chikari + taraf`). */
  get totalStrings(): number {
    return 1 + this.#chikari.length + this.#taraf.length;
  }

  /**
   * Pluck the main *baj* string at `freqHz` with normalized `velocity` and `pluckPos` (`[0.02, 0.5]`).
   *
   * Transactional: validates all arguments before mutating string state.
   */
  pluckBaj(freqHz: number, velocity: number, pluckPos: number): void {
    const freq = validateFrequency("freq_hz", freqHz, this.#sampleRateHz);
    const vel = validateUnitInterval("velocity", velocity);
    const pos = validateRange("pluck_pos", pluckPos, 0.02, 0.5);
    this.#baj.setTargetFrequency(freq, 0.0);
    this.#baj.pluck(vel, pos, 0.84);
  }

  /** Set continuous *meend* string-pull pitch bend in `[0.0, 700.0]` cents. */
  setMeendCents(cents: number): void {
    const c = validateMeendCents(cents);
    this.#baj.setPitchBendCentsBounded(c, 0.0, 700.0);
  }

  /** Strum all *chikari* rhythmic drone strings. */
  strumChikari(velocity: number): void {
    const vel = validateUnitInterval("velocity", velocity);
    for (let i = 0; i < this.#chikari.length; i++) {
      this.#chikari[i].pluck(vel * 0.72, null, 0.76);
    }
  }

  /** Pluck a single *chikari* drone string by index. */
  pluckChikari(index: number, velocity: number): void {
    const idx = validateSafeNonNegInt("chikari_index", index);
    const vel = validateUnitInterval("velocity", velocity);
    const len = this.#chikari.length;
    if (idx >= len) {
      throw new OutOfRangeError(
        "chikari_index",
        `index ${idx} out of bounds for ${len} chikari strings`,
      );
    }
    this.#chikari[idx].pluck(vel, null, 0.76);
  }

  /** Pluck a specific *taraf* sympathetic string by index. */
  pluckTaraf(index: number, velocity: number): void {
    this.#taraf.pluckString(index, velocity);
  }

  /** Update the *taraf* bridge admittance (`|k| < 1.0`). */
  setTarafBridgeAdmittance(k: number): void {
    this.#taraf.setBridgeAdmittance(k);
  }

  /** Return exact instantaneous delay-line energy of *taraf* string `index`. */
  tarafDelayLineEnergy(index: number): number | undefined {
    return this.#taraf.delayLineEnergy(index);
  }

  /** Return smoothed instantaneous squared energy of *taraf* string `index`. */
  tarafStringEnergy(index: number): number | undefined {
    return this.#taraf.stringEnergy(index);
  }

  /** Reset all strings, sympathetic bank, and body resonator. */
  reset(): void {
    this.#baj.reset();
    for (let i = 0; i < this.#chikari.length; i++) {
      this.#chikari[i].reset();
    }
    this.#taraf.reset();
    this.#body.reset();
  }

  /** Render one Sitar audio sample. */
  processSample(): number {
    const [, bajAudio] = this.#baj.tickWithExcitation(0.0);
    let chikariSum = 0.0;
    for (let i = 0; i < this.#chikari.length; i++) {
      chikariSum += this.#chikari[i].processSample();
    }
    const tarafOut = this.#taraf.processSample(bajAudio);
    const mix = bajAudio * 0.72 + chikariSum * 0.16 + tarafOut * 0.42;
    return flushDenormalUnchecked(Math.max(-1.0, Math.min(1.0, this.#body.processSample(mix))));
  }

  #snapshotState() {
    return {
      baj: this.#baj.clone(),
      chikari: this.#chikari.map((s) => s.clone()),
      taraf: this.#taraf.clone(),
      body: this.#body.clone(),
    };
  }

  #restoreState(backup: {
    baj: PluckedString;
    chikari: PluckedString[];
    taraf: TarafBank;
    body: ModalBodyResonator;
  }): void {
    this.#baj = backup.baj;
    this.#chikari = backup.chikari;
    this.#taraf = backup.taraf;
    this.#body = backup.body;
  }

  /**
   * Render a block of Sitar samples (`output.length <= MAX_BLOCK_SAMPLES`).
   *
   * Transactional: stages samples into a temporary buffer and rolls back state
   * on error before committing to `output`.
   */
  renderBlock(output: Float64Array): void {
    const out = validateMutableOutputBlock(output);
    renderStagedInto(
      out,
      () => this.#snapshotState(),
      (backup) => this.#restoreState(backup),
      () => this.processSample(),
    );
  }

  /**
   * Render a block driven by a per-sample continuous *meend* pitch-bend curve (`[0.0, 700.0]` cents).
   *
   * **Transactional**: validates `output` (`<= MAX_BLOCK_SAMPLES`), `meendCentsCurve` (`Float64Array`,
   * matching length, non-aliasing), and every element in `[0.0, 700.0]` BEFORE mutating any DSP state
   * or touching `output`, and stages rendered samples with state rollback on error.
   */
  renderBlockWithMeend(meendCentsCurve: Float64Array, output: Float64Array): void {
    const out = validateMutableOutputBlock(output);
    const curve = validateInputBlockAgainstOutput("meend_cents_curve", meendCentsCurve, out);
    for (let i = 0; i < curve.length; i++) {
      validateMeendCents(curve[i]);
    }
    renderStagedInto(
      out,
      () => this.#snapshotState(),
      (backup) => this.#restoreState(backup),
      (i) => {
        this.#baj.setPitchBendImmediateBounded(curve[i], 0.0, 700.0);
        return this.processSample();
      },
    );
  }
}
